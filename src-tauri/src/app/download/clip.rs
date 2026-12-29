use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::{Arc, OnceLock};
use std::time::{Duration, Instant};

use reqwest::header::{HeaderMap, HeaderValue, COOKIE, RANGE, REFERER, USER_AGENT};
use serde_json::Value as JsonValue;
use tauri::AppHandle;
use tokio::fs as tokio_fs;
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader as TokioBufReader};
use tokio::sync::Mutex as AsyncMutex;

use super::danmaku::is_bilibili_danmaku_file_name;
use super::ffmpeg_merge::{emit_internal_ffmpeg_progress, parse_ffmpeg_progress_out_time_us};
use super::post_assets::{is_download_sidecar_file_name, matches_task_output_file_name};
use super::probe::{
    calibrate_fast_clip_subtitle_window, merge_probe_info, probe_media_file_async,
    probe_nearest_keyframe_pts_before_async, MediaProbeInfo,
};
use super::runner_helpers::{
    append_bili_merge_debug_log, build_ffmpeg_progress_message, replace_running_process,
};
use crate::app::models::{DownloadRequest, DownloadTask};
use crate::app::runtime::{
    clear_progress_emit_state, compute_history_task_elapsed_seconds, configure_background_command,
    configure_bilibili_http_client_builder, normalize_hardware_accel, remove_process,
    resolve_ffmpeg_command, take_control_action,
};
use crate::app::state::DownloadStore;
use crate::app::BILI_USER_AGENT;

/// 当前内置/系统 FFmpeg 的能力探测快照（启动后缓存一次）。
#[derive(Debug, Clone, Copy, Default)]
pub(in crate::app) struct FfmpegCapabilities {
    pub(in crate::app) has_https_protocol: bool,
    pub(in crate::app) has_video_decoders: bool,
    pub(in crate::app) has_libx264: bool,
    pub(in crate::app) has_libvpx_vp9: bool,
    pub(in crate::app) has_h264_nvenc: bool,
    pub(in crate::app) has_h264_qsv: bool,
    pub(in crate::app) has_h264_amf: bool,
    pub(in crate::app) has_h264_videotoolbox: bool,
    pub(in crate::app) has_hevc_nvenc: bool,
    pub(in crate::app) has_hevc_qsv: bool,
    pub(in crate::app) has_hevc_amf: bool,
    pub(in crate::app) has_hevc_videotoolbox: bool,
}

impl FfmpegCapabilities {
    pub(in crate::app) fn supports_precise_video_reencode(&self) -> bool {
        self.has_video_decoders
            && (self.has_libx264
                || self.has_h264_nvenc
                || self.has_h264_qsv
                || self.has_h264_amf
                || self.has_h264_videotoolbox)
    }

    pub(in crate::app) fn supports_precise_hdr_reencode(&self) -> bool {
        self.has_video_decoders
            && (self.has_hevc_videotoolbox
                || self.has_hevc_nvenc
                || self.has_hevc_qsv
                || self.has_hevc_amf)
    }
}

fn run_ffmpeg_probe_output(arg: &str) -> String {
    let mut cmd = Command::new(resolve_ffmpeg_command());
    configure_background_command(&mut cmd);
    cmd.arg("-hide_banner").arg(arg);
    match cmd.output() {
        Ok(out) => String::from_utf8_lossy(&out.stdout).to_string(),
        Err(_) => String::new(),
    }
}

/// 探测当前可用 FFmpeg 是否支持网络协议与视频编解码器（结果全局缓存）。
pub(in crate::app) fn ffmpeg_capabilities() -> FfmpegCapabilities {
    static CAPS: OnceLock<FfmpegCapabilities> = OnceLock::new();
    *CAPS.get_or_init(|| {
        let protocols = run_ffmpeg_probe_output("-protocols").to_ascii_lowercase();
        let decoders = run_ffmpeg_probe_output("-decoders").to_ascii_lowercase();
        let encoders = run_ffmpeg_probe_output("-encoders").to_ascii_lowercase();

        let has_https_protocol = protocols
            .lines()
            .any(|line| line.trim() == "https" || line.trim() == "http");
        let has_video_decoders = decoders.contains(" h264 ") || decoders.contains(" hevc ");
        let has_libx264 = encoders.contains(" libx264 ");
        let has_libvpx_vp9 = encoders.contains(" libvpx-vp9 ");
        let has_h264_nvenc = encoders.contains(" h264_nvenc ");
        let has_h264_qsv = encoders.contains(" h264_qsv ");
        let has_h264_amf = encoders.contains(" h264_amf ");
        let has_h264_videotoolbox = encoders.contains(" h264_videotoolbox ");
        let has_hevc_nvenc = encoders.contains(" hevc_nvenc ");
        let has_hevc_qsv = encoders.contains(" hevc_qsv ");
        let has_hevc_amf = encoders.contains(" hevc_amf ");
        let has_hevc_videotoolbox = encoders.contains(" hevc_videotoolbox ");

        FfmpegCapabilities {
            has_https_protocol,
            has_video_decoders,
            has_libx264,
            has_libvpx_vp9,
            has_h264_nvenc,
            has_h264_qsv,
            has_h264_amf,
            has_h264_videotoolbox,
            has_hevc_nvenc,
            has_hevc_qsv,
            has_hevc_amf,
            has_hevc_videotoolbox,
        }
    })
}

/// 判断当前 FFmpeg 是否支持 HTTP/HTTPS 网络拉流（精简版 `--disable-network` 返回 `false`）。
pub(in crate::app) fn ffmpeg_supports_https_protocol() -> bool {
    ffmpeg_capabilities().has_https_protocol
}

/// 时间片下字幕/弹幕处理策略。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(in crate::app) enum ClipAssetMode {
    /// 跳过字幕与弹幕下载。
    Skip,
    /// 保留完整原视频的字幕与弹幕。
    Full,
    /// 按时间片区间同步裁剪并平移时间轴。
    Clip,
}

impl ClipAssetMode {
    pub(in crate::app) fn from_option(value: Option<&str>) -> Self {
        match value.map(str::trim).map(str::to_ascii_lowercase).as_deref() {
            Some("skip") => Self::Skip,
            Some("full") => Self::Full,
            _ => Self::Clip,
        }
    }
}

/// 解析后的有效时间片配置。
#[derive(Debug, Clone, Copy, PartialEq)]
pub(in crate::app) struct ClipConfig {
    pub(in crate::app) start: f64,
    pub(in crate::app) end: f64,
    pub(in crate::app) precise: bool,
    pub(in crate::app) subtitle_danmaku_mode: ClipAssetMode,
}

impl ClipConfig {
    pub(in crate::app) fn duration(&self) -> f64 {
        (self.end - self.start).max(0.0)
    }

    /// 生成适合 `yt-dlp --download-sections` 的区间参数（例如 `*12.500-95.000`）。
    pub(in crate::app) fn yt_dlp_section_arg(&self) -> String {
        format!("*{:.3}-{:.3}", self.start, self.end)
    }

    /// 生成附加到文件名末尾的时间片后缀（例如 `_[00-01-20~00-02-35]`），避免同视频多片段互相覆盖。
    pub(in crate::app) fn file_name_suffix(&self) -> String {
        format!(
            "_[{}~{}]",
            format_clip_filename_timestamp(self.start),
            format_clip_filename_timestamp(self.end)
        )
    }
}

/// 从 `DownloadRequest` 解析有效的时间片配置（合集模式或非法区间返回 `None`）。
pub(in crate::app) fn resolve_clip_config(request: &DownloadRequest) -> Option<ClipConfig> {
    if !request.clip_enabled || request.download_collection {
        return None;
    }
    let start = request.clip_start?;
    let end = request.clip_end?;
    if !start.is_finite() || !end.is_finite() || start < 0.0 || end <= start {
        return None;
    }
    let precise = !matches!(
        request
            .clip_mode
            .as_deref()
            .map(str::trim)
            .map(str::to_ascii_lowercase)
            .as_deref(),
        Some("fast")
    );
    let subtitle_danmaku_mode =
        ClipAssetMode::from_option(request.clip_subtitle_danmaku_mode.as_deref());
    Some(ClipConfig {
        start,
        end,
        precise,
        subtitle_danmaku_mode,
    })
}

/// 将秒数格式化为文件名安全的 `HH-MM-SS`（带小数时为 `HH-MM-SS.mmm`）。
pub(in crate::app) fn format_clip_filename_timestamp(seconds: f64) -> String {
    let clamped = seconds.max(0.0);
    let total_ms = (clamped * 1000.0).round() as u64;
    let ms = total_ms % 1000;
    let total_secs = total_ms / 1000;
    let hours = total_secs / 3600;
    let minutes = (total_secs % 3600) / 60;
    let secs = total_secs % 60;
    if ms == 0 {
        format!("{hours:02}-{minutes:02}-{secs:02}")
    } else {
        format!("{hours:02}-{minutes:02}-{secs:02}.{ms:03}")
    }
}

/// 为文件名主干追加时间片后缀（已包含相同后缀时不重复追加）。
pub(in crate::app) fn append_clip_suffix_to_file_name(
    base_name: &str,
    clip: &ClipConfig,
) -> String {
    let suffix = clip.file_name_suffix();
    if base_name.ends_with(&suffix) {
        return base_name.to_string();
    }
    format!("{base_name}{suffix}")
}

// ========================= fMP4 (DASH .m4s) sidx 索引解析与按需 HTTP Range 下载 =========================

#[derive(Debug, Clone, PartialEq)]
pub(in crate::app) struct Fmp4ClipBytePlan {
    /// 去掉 `sidx` 后的初始化头部字节（`ftyp + moov`），供本地拼接成合法 fMP4。
    pub(in crate::app) init_header_bytes: Vec<u8>,
    /// 需要通过 HTTP Range 下载的媒体分片起始字节偏移（含）。
    pub(in crate::app) media_byte_start: u64,
    /// 需要通过 HTTP Range 下载的媒体分片结束字节偏移（含，用于 `Range: bytes=start-end`）。
    pub(in crate::app) media_byte_end_inclusive: u64,
    /// 首个下载分片的真实起始时间（秒），供本地 FFmpeg 计算相对 `-ss` 偏移。
    pub(in crate::app) segment_start_seconds: f64,
}

fn read_be_u16(buf: &[u8], offset: usize) -> Option<u16> {
    let slice: [u8; 2] = buf.get(offset..offset + 2)?.try_into().ok()?;
    Some(u16::from_be_bytes(slice))
}

fn read_be_u32(buf: &[u8], offset: usize) -> Option<u32> {
    let slice: [u8; 4] = buf.get(offset..offset + 4)?.try_into().ok()?;
    Some(u32::from_be_bytes(slice))
}

fn read_be_u64(buf: &[u8], offset: usize) -> Option<u64> {
    let slice: [u8; 8] = buf.get(offset..offset + 8)?.try_into().ok()?;
    Some(u64::from_be_bytes(slice))
}

/// 从 fMP4 文件头部字节解析 `ftyp`/`moov`/`sidx`，计算覆盖 `[clip_start, clip_end]` 所需的精确字节区间。
/// 若头部未包含完整 `sidx` 或格式不符合 DASH fMP4，返回 `None`。
pub(in crate::app) fn parse_fmp4_sidx_clip_plan(
    head_bytes: &[u8],
    clip_start: f64,
    clip_end: f64,
) -> Option<Fmp4ClipBytePlan> {
    let mut offset = 0_usize;
    let mut init_header_bytes = Vec::new();
    let mut has_ftyp_or_moov = false;

    while offset + 8 <= head_bytes.len() {
        let size32 = read_be_u32(head_bytes, offset)? as u64;
        let box_type = &head_bytes[offset + 4..offset + 8];
        let (box_size, header_len) = if size32 == 1 {
            let size64 = read_be_u64(head_bytes, offset + 8)?;
            (size64 as usize, 16_usize)
        } else if size32 == 0 {
            (head_bytes.len() - offset, 8_usize)
        } else {
            (size32 as usize, 8_usize)
        };

        if box_size < header_len || offset + box_size > head_bytes.len() {
            return None;
        }

        if box_type == b"ftyp" || box_type == b"moov" {
            has_ftyp_or_moov = true;
            init_header_bytes.extend_from_slice(&head_bytes[offset..offset + box_size]);
        } else if box_type == b"sidx" {
            if !has_ftyp_or_moov {
                return None;
            }
            // 若紧随其后仍存在串联 sidx（daisy-chained），安全回退全量下载避免漏截
            let next_box_offset = offset + box_size;
            if next_box_offset + 8 <= head_bytes.len()
                && &head_bytes[next_box_offset + 4..next_box_offset + 8] == b"sidx"
            {
                return None;
            }
            let sidx = &head_bytes[offset + header_len..offset + box_size];
            let sidx_end_offset = (offset + box_size) as u64;
            let version = *sidx.first()?;
            let timescale = read_be_u32(sidx, 8)?;
            if timescale == 0 {
                return None;
            }
            let (earliest_pts, first_offset, ref_cursor) = if version == 0 {
                (
                    read_be_u32(sidx, 12)? as u64,
                    read_be_u32(sidx, 16)? as u64,
                    20_usize,
                )
            } else {
                (
                    read_be_u64(sidx, 12)?,
                    read_be_u64(sidx, 20)?,
                    28_usize,
                )
            };
            let ref_count = read_be_u16(sidx, ref_cursor + 2)? as usize;
            let entries_start = ref_cursor + 4;
            if ref_count == 0 || entries_start + ref_count * 12 > sidx.len() {
                return None;
            }

            let mut cur_byte = sidx_end_offset.checked_add(first_offset)?;
            let mut cur_pts = earliest_pts;
            let mut segments = Vec::with_capacity(ref_count);

            for i in 0..ref_count {
                let pos = entries_start + i * 12;
                let word0 = read_be_u32(sidx, pos)?;
                let ref_type = (word0 >> 31) & 1;
                if ref_type != 0 {
                    // 二级索引暂回退全量下载
                    return None;
                }
                let ref_size = (word0 & 0x7FFF_FFFF) as u64;
                let sub_dur = read_be_u32(sidx, pos + 4)? as u64;
                let start_sec = cur_pts as f64 / timescale as f64;
                let end_sec = (cur_pts.saturating_add(sub_dur)) as f64 / timescale as f64;
                segments.push((cur_byte, cur_byte.saturating_add(ref_size), start_sec, end_sec));
                cur_byte = cur_byte.saturating_add(ref_size);
                cur_pts = cur_pts.saturating_add(sub_dur);
            }

            // 查找覆盖 [clip_start, clip_end] 的分片索引范围（起始端往前多留 1 个分片余量以防关键帧偏差）
            let first_idx = segments
                .iter()
                .position(|&(_, _, _, seg_end)| seg_end > clip_start)
                .unwrap_or(0);
            let padded_first_idx = first_idx.saturating_sub(1);
            let last_idx = segments
                .iter()
                .rposition(|&(_, _, seg_start, _)| seg_start < clip_end)
                .unwrap_or(segments.len().saturating_sub(1))
                .max(padded_first_idx);

            let media_byte_start = segments[padded_first_idx].0;
            let media_byte_end_exclusive = segments[last_idx].1;
            if media_byte_end_exclusive <= media_byte_start {
                return None;
            }
            let segment_start_seconds = segments[padded_first_idx].2;

            return Some(Fmp4ClipBytePlan {
                init_header_bytes,
                media_byte_start,
                media_byte_end_inclusive: media_byte_end_exclusive - 1,
                segment_start_seconds,
            });
        } else if box_type == b"moof" || box_type == b"mdat" {
            // 已经进入媒体数据区仍未见到 sidx
            return None;
        }

        offset += box_size;
    }

    None
}

/// 通用纯 Rust fMP4 (`sidx`) 按需 HTTP Range 片段下载器（适用于 B 站 DASH 与 YouTube DASH MP4/M4A 直链）。
/// 不依赖 FFmpeg 网络协议（完全兼容 `--disable-network` 精简版 FFmpeg），只拉取目标时间片字节。
/// 返回 `Ok(Some(segment_start_seconds))` 表示成功；`Ok(None)` 表示该流不含 `sidx`（如 WebM），调用方可回退原有并发下载。
pub(in crate::app) async fn try_download_http_fmp4_clip_range_async(
    client: &reqwest::Client,
    url: &str,
    base_headers: &HeaderMap,
    target_path: &Path,
    clip: &ClipConfig,
) -> Result<Option<f64>, String> {
    // 第一步：拉取开头 128 KB 探测 ftyp + moov + sidx（对超长视频自动扩展到 512 KB）
    let mut plan = None;
    for probe_end in [131_071_u64, 524_287_u64] {
        let mut req_headers = base_headers.clone();
        req_headers.insert(
            RANGE,
            HeaderValue::from_str(&format!("bytes=0-{probe_end}"))
                .map_err(|err| format!("构造 Range 请求头失败: {err}"))?,
        );
        let resp = client
            .get(url)
            .headers(req_headers)
            .send()
            .await
            .map_err(|err| format!("探测时间片索引失败: {err}"))?;
        if !resp.status().is_success() {
            return Err(format!("探测时间片索引响应异常: {}", resp.status()));
        }
        let head_bytes = resp
            .bytes()
            .await
            .map_err(|err| format!("读取时间片索引失败: {err}"))?;
        if let Some(parsed) = parse_fmp4_sidx_clip_plan(&head_bytes, clip.start, clip.end) {
            plan = Some(parsed);
            break;
        }
        if (head_bytes.len() as u64) < probe_end + 1 {
            break;
        }
    }

    let Some(plan) = plan else {
        return Ok(None);
    };

    if let Some(parent) = target_path.parent() {
        tokio_fs::create_dir_all(parent)
            .await
            .map_err(|err| format!("创建输出目录失败: {err}"))?;
    }

    // 第二步：仅通过 HTTP Range 拉取覆盖目标时间片的媒体分片数据，并与 init_header 拼接落盘
    let mut media_headers = base_headers.clone();
    media_headers.insert(
        RANGE,
        HeaderValue::from_str(&format!(
            "bytes={}-{}",
            plan.media_byte_start, plan.media_byte_end_inclusive
        ))
        .map_err(|err| format!("构造媒体分片 Range 失败: {err}"))?,
    );
    let mut media_resp = client
        .get(url)
        .headers(media_headers)
        .send()
        .await
        .map_err(|err| format!("下载时间片媒体数据失败: {err}"))?;
    if !media_resp.status().is_success() {
        return Err(format!(
            "下载时间片媒体数据响应异常: {}",
            media_resp.status()
        ));
    }

    let mut file = tokio_fs::File::create(target_path)
        .await
        .map_err(|err| format!("创建临时时间片文件失败: {err}"))?;
    file.write_all(&plan.init_header_bytes)
        .await
        .map_err(|err| format!("写入时间片头部失败: {err}"))?;

    while let Some(chunk) = media_resp
        .chunk()
        .await
        .map_err(|err| format!("读取时间片媒体分片失败: {err}"))?
    {
        file.write_all(&chunk)
            .await
            .map_err(|err| format!("写入时间片媒体分片失败: {err}"))?;
    }
    file.flush()
        .await
        .map_err(|err| format!("刷新时间片临时文件失败: {err}"))?;

    Ok(Some(plan.segment_start_seconds))
}

/// 纯 Rust 通过 HTTP Range 拉取 B 站 DASH `.m4s` 的指定时间片到本地文件。
pub(in crate::app) async fn try_download_bili_fmp4_clip_range_async(
    request: &DownloadRequest,
    url: &str,
    cookie_header: Option<&str>,
    target_path: &Path,
    clip: &ClipConfig,
) -> Result<Option<f64>, String> {
    let client = configure_bilibili_http_client_builder(
        reqwest::Client::builder()
            .connect_timeout(Duration::from_secs(12))
            .read_timeout(Duration::from_secs(30))
            .no_gzip()
            .no_brotli()
            .no_deflate(),
        request,
    )?
    .build()
    .map_err(|err| format!("创建 B 站时间片下载客户端失败: {err}"))?;

    let mut headers = HeaderMap::new();
    headers.insert(REFERER, HeaderValue::from_static("https://www.bilibili.com"));
    if let Ok(ua) = HeaderValue::from_str(BILI_USER_AGENT) {
        headers.insert(USER_AGENT, ua);
    }
    if let Some(cookie) = cookie_header
        .map(str::trim)
        .filter(|value| !value.is_empty())
    {
        if let Ok(val) = HeaderValue::from_str(cookie) {
            headers.insert(COOKIE, val);
        }
    }

    try_download_http_fmp4_clip_range_async(&client, url, &headers, target_path, clip).await
}

// ========================= 本地 FFmpeg 裁剪执行器（兼容精简版与完整版 FFmpeg） =========================

#[derive(Debug, Clone)]
pub(in crate::app) struct LocalClipOutcome {
    pub(in crate::app) output_path: PathBuf,
    /// 若用户选了精准模式，但因精简版 FFmpeg 缺编码器、杜比视界或无 10-bit HDR 硬编而降级为无损拷贝，则为 `true`。
    pub(in crate::app) degraded_to_copy: bool,
    /// 通过 `ffprobe -show_packets` 查到的真实关键帧校准时间窗 `(effective_start, effective_end)`，供字幕/弹幕零误差对齐。
    pub(in crate::app) calibrated_subtitle_window: Option<(f64, f64)>,
}

fn resolve_precise_hdr_encoder_args(
    caps: FfmpegCapabilities,
    hardware_accel: Option<&str>,
) -> Option<Vec<String>> {
    if !caps.supports_precise_hdr_reencode() {
        return None;
    }
    let accel = normalize_hardware_accel(hardware_accel);
    // 按用户指定优先，其次按平台可用 10-bit HEVC 硬编自动选择；绝不使用 8-bit libx264 压 HDR10
    if matches!(accel.as_deref(), Some("videotoolbox") | Some("auto") | None)
        && caps.has_hevc_videotoolbox
    {
        return Some(vec![
            "-c:v".to_string(),
            "hevc_videotoolbox".to_string(),
            "-profile:v".to_string(),
            "main10".to_string(),
            "-pix_fmt".to_string(),
            "p010le".to_string(),
            "-q:v".to_string(),
            "65".to_string(),
            "-tag:v".to_string(),
            "hvc1".to_string(),
        ]);
    }
    if matches!(accel.as_deref(), Some("cuda") | Some("auto") | None) && caps.has_hevc_nvenc {
        return Some(vec![
            "-c:v".to_string(),
            "hevc_nvenc".to_string(),
            "-profile:v".to_string(),
            "main10".to_string(),
            "-pix_fmt".to_string(),
            "p010le".to_string(),
            "-preset".to_string(),
            "p4".to_string(),
            "-cq".to_string(),
            "20".to_string(),
            "-tag:v".to_string(),
            "hvc1".to_string(),
        ]);
    }
    if matches!(accel.as_deref(), Some("qsv") | Some("auto") | None) && caps.has_hevc_qsv {
        return Some(vec![
            "-c:v".to_string(),
            "hevc_qsv".to_string(),
            "-profile:v".to_string(),
            "main10".to_string(),
            "-pix_fmt".to_string(),
            "p010le".to_string(),
            "-global_quality".to_string(),
            "20".to_string(),
            "-tag:v".to_string(),
            "hvc1".to_string(),
        ]);
    }
    if caps.has_hevc_amf {
        return Some(vec![
            "-c:v".to_string(),
            "hevc_amf".to_string(),
            "-profile:v".to_string(),
            "main10".to_string(),
            "-pix_fmt".to_string(),
            "p010le".to_string(),
            "-tag:v".to_string(),
            "hvc1".to_string(),
        ]);
    }
    None
}

fn resolve_precise_video_encoder_args(
    caps: FfmpegCapabilities,
    is_hdr: bool,
    hardware_accel: Option<&str>,
    target_ext: &str,
    force_software: bool,
) -> Option<Vec<String>> {
    if !caps.has_video_decoders {
        return None;
    }

    // HDR10 / HLG：仅允许 10-bit HEVC 硬编，无 10-bit 硬编时返回 None 自动切回无损流拷贝保护画质
    if is_hdr {
        if force_software {
            return None;
        }
        return resolve_precise_hdr_encoder_args(caps, hardware_accel);
    }

    if target_ext == "webm" && caps.has_libvpx_vp9 {
        return Some(vec![
            "-c:v".to_string(),
            "libvpx-vp9".to_string(),
            "-crf".to_string(),
            "30".to_string(),
            "-b:v".to_string(),
            "0".to_string(),
            "-deadline".to_string(),
            "realtime".to_string(),
            "-cpu-used".to_string(),
            "4".to_string(),
        ]);
    }

    if !force_software {
        match normalize_hardware_accel(hardware_accel).as_deref() {
            Some("cuda") if caps.has_h264_nvenc => {
                return Some(vec![
                    "-c:v".to_string(),
                    "h264_nvenc".to_string(),
                    "-preset".to_string(),
                    "p4".to_string(),
                    "-cq".to_string(),
                    "20".to_string(),
                ]);
            }
            Some("qsv") if caps.has_h264_qsv => {
                return Some(vec![
                    "-c:v".to_string(),
                    "h264_qsv".to_string(),
                    "-global_quality".to_string(),
                    "20".to_string(),
                ]);
            }
            Some("videotoolbox") if caps.has_h264_videotoolbox => {
                return Some(vec![
                    "-c:v".to_string(),
                    "h264_videotoolbox".to_string(),
                    "-q:v".to_string(),
                    "65".to_string(),
                ]);
            }
            Some("auto") => {
                if caps.has_h264_videotoolbox {
                    return Some(vec![
                        "-c:v".to_string(),
                        "h264_videotoolbox".to_string(),
                        "-q:v".to_string(),
                        "65".to_string(),
                    ]);
                }
                if caps.has_h264_nvenc {
                    return Some(vec![
                        "-c:v".to_string(),
                        "h264_nvenc".to_string(),
                        "-preset".to_string(),
                        "p4".to_string(),
                        "-cq".to_string(),
                        "20".to_string(),
                    ]);
                }
                if caps.has_h264_qsv {
                    return Some(vec![
                        "-c:v".to_string(),
                        "h264_qsv".to_string(),
                        "-global_quality".to_string(),
                        "20".to_string(),
                    ]);
                }
                if caps.has_h264_amf {
                    return Some(vec![
                        "-c:v".to_string(),
                        "h264_amf".to_string(),
                    ]);
                }
            }
            _ => {}
        }
    }

    if caps.has_libx264 {
        return Some(vec![
            "-c:v".to_string(),
            "libx264".to_string(),
            "-preset".to_string(),
            "veryfast".to_string(),
            "-crf".to_string(),
            "18".to_string(),
            "-pix_fmt".to_string(),
            "yuv420p".to_string(),
        ]);
    }

    None
}

fn resolve_precise_audio_encoder_args(target_ext: &str) -> Vec<String> {
    match target_ext {
        "mp3" => vec![
            "-c:a".to_string(),
            "libmp3lame".to_string(),
            "-b:a".to_string(),
            "192k".to_string(),
        ],
        "opus" | "webm" => vec![
            "-c:a".to_string(),
            "libopus".to_string(),
            "-b:a".to_string(),
            "160k".to_string(),
        ],
        _ => vec![
            "-c:a".to_string(),
            "aac".to_string(),
            "-b:a".to_string(),
            "192k".to_string(),
        ],
    }
}

/// 构建本地文件 FFmpeg 时间片裁剪参数（完全不依赖网络协议，100% 兼容精简版 FFmpeg）。
///
/// - `video_offset_secs` / `audio_offset_secs`：各自输入文件的起始时间偏移（如果是完整文件则为 `0.0`，
///   如果是 `sidx` 截取的局部 `.m4s` 则为该流首个分片的起始时间）。
pub(in crate::app) fn build_ffmpeg_local_clip_args(
    video_path: Option<&Path>,
    video_offset_secs: f64,
    audio_path: Option<&Path>,
    audio_offset_secs: f64,
    output_path: &Path,
    clip: &ClipConfig,
    caps: FfmpegCapabilities,
    probe_info: Option<&MediaProbeInfo>,
    hardware_accel: Option<&str>,
    force_software_video: bool,
    force_copy_video: bool,
    transcode_audio_for_fast_fallback: bool,
) -> (Vec<String>, bool) {
    let target_ext = output_path
        .extension()
        .and_then(|value| value.to_str())
        .map(|value| value.to_ascii_lowercase())
        .unwrap_or_else(|| "mp4".to_string());

    let duration = clip.duration();
    let is_dolby_vision = probe_info.is_some_and(|p| p.is_dolby_vision);
    let is_hdr = probe_info.is_some_and(|p| p.is_hdr);
    let video_encoder_args =
        if clip.precise && video_path.is_some() && !force_copy_video && !is_dolby_vision {
            resolve_precise_video_encoder_args(
                caps,
                is_hdr,
                hardware_accel,
                &target_ext,
                force_software_video,
            )
        } else {
            None
        };
    let effective_precise_video = video_encoder_args.is_some();
    let degraded_to_copy = clip.precise && video_path.is_some() && !effective_precise_video;

    let mut args = vec![
        "-y".to_string(),
        "-hide_banner".to_string(),
        "-loglevel".to_string(),
        "error".to_string(),
        "-nostats".to_string(),
        "-progress".to_string(),
        "pipe:1".to_string(),
    ];

    let video_rel_start = (clip.start - video_offset_secs).max(0.0);
    let audio_rel_start = (clip.start - audio_offset_secs).max(0.0);

    // 现代 FFmpeg（2.1+）在重编码模式下，输入侧 `-ss` 默认启用 `-accurate_seek`，
    // 每路输入各自独立定位，彻底消除双流 `sidx` 起点不同导致的共享输出 `-ss` 音画偏移！
    match (video_path, audio_path) {
        (Some(v), Some(a)) => {
            args.extend([
                "-ss".to_string(),
                format!("{video_rel_start:.3}"),
                "-i".to_string(),
                v.to_string_lossy().to_string(),
            ]);
            args.extend([
                "-ss".to_string(),
                format!("{audio_rel_start:.3}"),
                "-i".to_string(),
                a.to_string_lossy().to_string(),
            ]);
            args.extend([
                "-map".to_string(),
                "0:v:0".to_string(),
                "-map".to_string(),
                "1:a:0".to_string(),
            ]);
        }
        (Some(v), None) => {
            args.extend([
                "-ss".to_string(),
                format!("{video_rel_start:.3}"),
                "-i".to_string(),
                v.to_string_lossy().to_string(),
            ]);
            args.extend([
                "-map".to_string(),
                "0:v:0?".to_string(),
                "-map".to_string(),
                "0:a:0?".to_string(),
            ]);
        }
        (None, Some(a)) => {
            args.extend([
                "-ss".to_string(),
                format!("{audio_rel_start:.3}"),
                "-i".to_string(),
                a.to_string_lossy().to_string(),
            ]);
            args.extend(["-map".to_string(), "0:a:0".to_string()]);
        }
        (None, None) => {}
    }

    args.extend(["-t".to_string(), format!("{duration:.3}")]);

    if let Some(v_enc) = video_encoder_args {
        args.extend(v_enc);
        // HDR10 / HLG 色彩三元组透传，防止精准重编码后画面发灰
        if let Some(info) = probe_info.filter(|p| p.is_hdr) {
            if let Some(primaries) = info.color_primaries.as_deref() {
                args.extend(["-color_primaries".to_string(), primaries.to_string()]);
            }
            if let Some(trc) = info.color_transfer.as_deref() {
                args.extend(["-color_trc".to_string(), trc.to_string()]);
            }
            if let Some(space) = info.color_space.as_deref() {
                args.extend(["-colorspace".to_string(), space.to_string()]);
            }
        }
        if audio_path.is_some() || video_path.is_some() {
            let audio_codec = probe_info.and_then(|p| p.audio_codec.as_deref());
            let is_high_res = probe_info.is_some_and(|p| p.is_high_res_audio);
            if is_high_res && !transcode_audio_for_fast_fallback {
                if target_ext == "mkv" {
                    // MKV 全放行所有高规格/无损音轨
                    args.extend(["-c:a".to_string(), "copy".to_string()]);
                } else if matches!(target_ext.as_str(), "mp4" | "mov") {
                    match audio_codec {
                        Some("eac3" | "ac3" | "alac") => {
                            args.extend(["-c:a".to_string(), "copy".to_string()]);
                        }
                        Some("flac") => {
                            // MP4/MOV 中 FLAC 兼容性差，转无损 ALAC（100% 无损且原生兼容）
                            args.extend(["-c:a".to_string(), "alac".to_string()]);
                        }
                        _ => {
                            args.extend([
                                "-c:a".to_string(),
                                "aac".to_string(),
                                "-b:a".to_string(),
                                "256k".to_string(),
                            ]);
                        }
                    }
                } else {
                    args.extend(resolve_precise_audio_encoder_args(&target_ext));
                }
            } else {
                args.extend(resolve_precise_audio_encoder_args(&target_ext));
            }
        }
    } else if video_path.is_none() && audio_path.is_some() {
        if clip.precise || matches!(target_ext.as_str(), "mp3") {
            args.extend(resolve_precise_audio_encoder_args(&target_ext));
        } else {
            args.extend(["-c:a".to_string(), "copy".to_string()]);
        }
    } else {
        if transcode_audio_for_fast_fallback {
            args.extend([
                "-c:v".to_string(),
                "copy".to_string(),
                "-c:a".to_string(),
                "aac".to_string(),
                "-b:a".to_string(),
                "192k".to_string(),
            ]);
        } else {
            args.extend(["-c".to_string(), "copy".to_string()]);
        }
    }

    args.extend(["-avoid_negative_ts".to_string(), "make_zero".to_string()]);

    if video_path.is_some() && matches!(target_ext.as_str(), "mp4" | "mov") {
        args.extend(["-movflags".to_string(), "+faststart".to_string()]);
    }

    args.push(output_path.to_string_lossy().to_string());
    (args, degraded_to_copy)
}

/// 使用本地 FFmpeg 对本地音视频文件执行时间片裁剪并实时上报进度。
pub(in crate::app) async fn run_ffmpeg_local_clip_with_progress(
    app: &AppHandle,
    store: &DownloadStore,
    task: &DownloadTask,
    request: &DownloadRequest,
    video_path: Option<&Path>,
    video_offset_secs: f64,
    audio_path: Option<&Path>,
    audio_offset_secs: f64,
    output_path: &Path,
    clip: &ClipConfig,
    stage_start: f64,
    stage_end: f64,
) -> Result<LocalClipOutcome, String> {
    let caps = ffmpeg_capabilities();
    let (v_probe, a_probe) = tokio::join!(
        async {
            match video_path {
                Some(p) => probe_media_file_async(p).await,
                None => None,
            }
        },
        async {
            match audio_path {
                Some(p) => probe_media_file_async(p).await,
                None => None,
            }
        }
    );
    // 若 sidx 剥离后 ffprobe 读到的实际 start_time 与 sidx 计算值有微小偏差（如 elst/tfdt 偏移），
    // 收紧阈值到 <= 2.0s 且防御归零误判（sidx > 2.0s 时拒绝 0.0s 覆盖）
    let calibrate_offset = |sidx_offset: f64, probed_start: Option<f64>| -> f64 {
        if sidx_offset > 0.0 {
            if let Some(st) = probed_start.filter(|v| *v >= 0.0) {
                let is_zero_reset = sidx_offset > 2.0 && st <= 0.1;
                if !is_zero_reset && (st - sidx_offset).abs() <= 2.0 {
                    return st;
                }
            }
        }
        sidx_offset
    };
    let v_probed_start = v_probe.as_ref().and_then(|p| p.start_time);
    let a_probed_start = a_probe.as_ref().and_then(|p| p.start_time);
    let effective_video_offset = calibrate_offset(video_offset_secs, v_probed_start);
    let effective_audio_offset = calibrate_offset(audio_offset_secs, a_probed_start);

    let probe_info = merge_probe_info(v_probe, a_probe);
    let is_hdr = probe_info.as_ref().is_some_and(|p| p.is_hdr);
    if let Some(info) = probe_info.as_ref() {
        if info.is_dolby_vision && clip.precise {
            append_bili_merge_debug_log(
                task,
                "ffprobe detected Dolby Vision stream: protecting with lossless stream copy",
            );
        } else if info.is_hdr && clip.precise && !caps.supports_precise_hdr_reencode() {
            append_bili_merge_debug_log(
                task,
                "ffprobe detected HDR10/HLG without 10-bit HEVC hw encoder: protecting with lossless stream copy",
            );
        }
    }
    let can_precise_reencode = video_path.is_none()
        || (!probe_info.as_ref().is_some_and(|p| p.is_dolby_vision)
            && if is_hdr {
                caps.supports_precise_hdr_reencode()
            } else {
                caps.supports_precise_video_reencode()
            });
    let mode_label = if clip.precise && can_precise_reencode {
        "精准时间片裁剪"
    } else {
        "极速时间片裁剪"
    };

    let (primary_args, degraded_to_copy) = build_ffmpeg_local_clip_args(
        video_path,
        effective_video_offset,
        audio_path,
        effective_audio_offset,
        output_path,
        clip,
        caps,
        probe_info.as_ref(),
        request.hardware_accel.as_deref(),
        false,
        false,
        false,
    );

    // 若最终走无损关键帧裁剪（极速模式或因 DOVI/HDR/精简版 FFmpeg 降级），
    // 直接用 ffprobe -show_packets 查本地源视频在目标起点前最近关键帧 PTS，实现 0 误差字幕/弹幕校准
    let keyframe_calibrated_window = if (!clip.precise || degraded_to_copy)
        && clip.subtitle_danmaku_mode == ClipAssetMode::Clip
    {
        if let Some(v_path) = video_path {
            let target_pts = if v_probed_start.unwrap_or(0.0) <= 0.1 && effective_video_offset > 0.1 {
                (clip.start - effective_video_offset).max(0.0)
            } else {
                clip.start
            };
            if let Some(kf_pts) = probe_nearest_keyframe_pts_before_async(v_path, target_pts).await {
                let true_lead_in = (target_pts - kf_pts).max(0.0);
                let eff_start = (clip.start - true_lead_in).max(0.0);
                Some((eff_start, clip.end))
            } else {
                None
            }
        } else {
            None
        }
    } else {
        None
    };

    match run_single_ffmpeg_clip_attempt(
        app,
        store,
        task,
        primary_args,
        output_path,
        clip,
        mode_label,
        stage_start,
        stage_end,
    )
    .await
    {
        Ok(()) => {
            return Ok(LocalClipOutcome {
                output_path: output_path.to_path_buf(),
                degraded_to_copy,
                calibrated_subtitle_window: keyframe_calibrated_window,
            });
        }
        Err(first_err) => {
            if first_err == "任务已暂停" || first_err == "任务已取消" {
                return Err(first_err);
            }

            // HDR 10-bit 硬编在老显卡/驱动上运行时失败时，优先平滑降级为纯无损 -c copy（绝不掉进 8-bit libx264）
            if clip.precise && is_hdr && video_path.is_some() && !degraded_to_copy {
                append_bili_merge_debug_log(
                    task,
                    format!("HDR 10-bit hw encoder failed at runtime ({first_err}), falling back to lossless copy"),
                );
                let (hdr_copy_args, _) = build_ffmpeg_local_clip_args(
                    video_path,
                    effective_video_offset,
                    audio_path,
                    effective_audio_offset,
                    output_path,
                    clip,
                    caps,
                    probe_info.as_ref(),
                    None,
                    true,
                    true,
                    false,
                );
                if run_single_ffmpeg_clip_attempt(
                    app,
                    store,
                    task,
                    hdr_copy_args,
                    output_path,
                    clip,
                    "极速时间片裁剪",
                    stage_start,
                    stage_end,
                )
                .await
                .is_ok()
                {
                    return Ok(LocalClipOutcome {
                        output_path: output_path.to_path_buf(),
                        degraded_to_copy: true,
                        calibrated_subtitle_window: keyframe_calibrated_window,
                    });
                }
            }

            // 若 SDR 硬件编码器失败，回退软件 libx264（HDR 绝不回退 8-bit libx264，直接走无损保护）
            if clip.precise
                && !is_hdr
                && video_path.is_some()
                && !degraded_to_copy
                && normalize_hardware_accel(request.hardware_accel.as_deref()).is_some()
                && caps.has_libx264
            {
                append_bili_merge_debug_log(
                    task,
                    format!("local clip hw encoder failed ({first_err}), falling back to libx264"),
                );
                let (sw_args, _) = build_ffmpeg_local_clip_args(
                    video_path,
                    effective_video_offset,
                    audio_path,
                    effective_audio_offset,
                    output_path,
                    clip,
                    caps,
                    probe_info.as_ref(),
                    None,
                    true,
                    false,
                    false,
                );
                if run_single_ffmpeg_clip_attempt(
                    app,
                    store,
                    task,
                    sw_args,
                    output_path,
                    clip,
                    mode_label,
                    stage_start,
                    stage_end,
                )
                .await
                .is_ok()
                {
                    return Ok(LocalClipOutcome {
                        output_path: output_path.to_path_buf(),
                        degraded_to_copy: false,
                        calibrated_subtitle_window: None,
                    });
                }
            }

            // 容器封装不兼容时：mp4/mov 尝试音频转 AAC，最后回退无损 MKV
            if video_path.is_some() {
                let target_ext = output_path
                    .extension()
                    .and_then(|v| v.to_str())
                    .map(|v| v.to_ascii_lowercase())
                    .unwrap_or_default();
                if matches!(target_ext.as_str(), "mp4" | "mov") {
                    let (aac_args, deg) = build_ffmpeg_local_clip_args(
                        video_path,
                        effective_video_offset,
                        audio_path,
                        effective_audio_offset,
                        output_path,
                        clip,
                        caps,
                        probe_info.as_ref(),
                        None,
                        true,
                        true,
                        true,
                    );
                    if run_single_ffmpeg_clip_attempt(
                        app,
                        store,
                        task,
                        aac_args,
                        output_path,
                        clip,
                        "极速时间片裁剪",
                        stage_start,
                        stage_end,
                    )
                    .await
                    .is_ok()
                    {
                        return Ok(LocalClipOutcome {
                            output_path: output_path.to_path_buf(),
                            degraded_to_copy: deg || clip.precise,
                            calibrated_subtitle_window: keyframe_calibrated_window,
                        });
                    }
                }
                if target_ext != "mkv" {
                    let fallback_mkv = output_path.with_extension("mkv");
                    let (mkv_args, deg) = build_ffmpeg_local_clip_args(
                        video_path,
                        effective_video_offset,
                        audio_path,
                        effective_audio_offset,
                        &fallback_mkv,
                        clip,
                        caps,
                        probe_info.as_ref(),
                        None,
                        true,
                        true,
                        false,
                    );
                    if run_single_ffmpeg_clip_attempt(
                        app,
                        store,
                        task,
                        mkv_args,
                        &fallback_mkv,
                        clip,
                        "极速时间片裁剪",
                        stage_start,
                        stage_end,
                    )
                    .await
                    .is_ok()
                    {
                        let _ = tokio_fs::remove_file(output_path).await;
                        return Ok(LocalClipOutcome {
                            output_path: fallback_mkv,
                            degraded_to_copy: deg || clip.precise,
                            calibrated_subtitle_window: keyframe_calibrated_window,
                        });
                    }
                }
            }

            Err(first_err)
        }
    }
}

/// 在 `yt-dlp` 下载完本地文件后（精简版 FFmpeg 无网络协议时）就地执行本地时间片裁剪并替换原文件。
pub(in crate::app) async fn clip_local_single_file_in_place_async(
    app: &AppHandle,
    store: &DownloadStore,
    task: &DownloadTask,
    request: &DownloadRequest,
    hinted_path: Option<&str>,
    clip: &ClipConfig,
) -> Result<Option<LocalClipOutcome>, String> {
    let source_path = resolve_downloaded_media_file_async(task, hinted_path).await;
    let Some(source_path) = source_path else {
        return Ok(None);
    };

    let ext = source_path
        .extension()
        .and_then(|v| v.to_str())
        .unwrap_or("mp4");
    let stem = source_path
        .file_stem()
        .and_then(|v| v.to_str())
        .unwrap_or("clip");
    let temp_output = source_path.with_file_name(format!("{stem}.clip_tmp.{ext}"));
    let is_audio_only = request.media_mode == "audio";

    let outcome = run_ffmpeg_local_clip_with_progress(
        app,
        store,
        task,
        request,
        if is_audio_only { None } else { Some(source_path.as_path()) },
        0.0,
        if is_audio_only { Some(source_path.as_path()) } else { None },
        0.0,
        &temp_output,
        clip,
        92.0,
        99.0,
    )
    .await?;

    let final_target = if outcome.output_path == temp_output {
        source_path.clone()
    } else {
        // 若容器回退为 mkv，则同步调整最终文件名后缀
        let final_ext = outcome
            .output_path
            .extension()
            .and_then(|v| v.to_str())
            .unwrap_or(ext);
        source_path.with_extension(final_ext)
    };

    let _ = tokio_fs::remove_file(&source_path).await;
    if final_target != source_path {
        let _ = tokio_fs::remove_file(&final_target).await;
    }
    tokio_fs::rename(&outcome.output_path, &final_target)
        .await
        .map_err(|err| format!("替换时间片输出文件失败: {err}"))?;

    Ok(Some(LocalClipOutcome {
        output_path: final_target,
        degraded_to_copy: outcome.degraded_to_copy,
        calibrated_subtitle_window: outcome.calibrated_subtitle_window,
    }))
}

/// 探测已完成的时间片成品视频时长，在极速/无损关键帧裁剪场景下自动校准字幕和弹幕的时间窗口。
pub(in crate::app) async fn resolve_calibrated_clip_window_for_assets_async(
    task: &DownloadTask,
    clip: &ClipConfig,
) -> ClipConfig {
    let media_path = resolve_downloaded_media_file_async(task, None).await;
    let Some(path) = media_path else {
        return *clip;
    };
    let Some(probed) = probe_media_file_async(&path).await else {
        return *clip;
    };
    let (cal_start, cal_end) =
        calibrate_fast_clip_subtitle_window(clip.start, clip.end, probed.duration);
    ClipConfig {
        start: cal_start,
        end: cal_end,
        ..*clip
    }
}

async fn resolve_downloaded_media_file_async(
    task: &DownloadTask,
    hinted_path: Option<&str>,
) -> Option<PathBuf> {
    if let Some(hint) = hinted_path {
        let candidate = PathBuf::from(hint);
        let resolved = if candidate.is_absolute() {
            candidate
        } else {
            PathBuf::from(&task.output_dir).join(candidate)
        };
        if let Some(name) = resolved.file_name().map(|v| v.to_string_lossy().to_string()) {
            if !is_download_sidecar_file_name(&name) && tokio_fs::metadata(&resolved).await.is_ok() {
                return Some(resolved);
            }
        }
    }

    let mut entries = tokio_fs::read_dir(&task.output_dir).await.ok()?;
    let mut best: Option<(std::time::SystemTime, PathBuf)> = None;
    while let Some(entry) = entries.next_entry().await.ok()? {
        if !entry.file_type().await.ok()?.is_file() {
            continue;
        }
        let path = entry.path();
        let name = path.file_name()?.to_string_lossy().to_string();
        if !matches_task_output_file_name(task, &name) || is_download_sidecar_file_name(&name) {
            continue;
        }
        let modified = entry.metadata().await.ok()?.modified().ok()?;
        match &best {
            Some((cur, _)) if *cur >= modified => {}
            _ => best = Some((modified, path)),
        }
    }
    best.map(|(_, path)| path)
}

async fn run_single_ffmpeg_clip_attempt(
    app: &AppHandle,
    store: &DownloadStore,
    task: &DownloadTask,
    args: Vec<String>,
    output_path: &Path,
    clip: &ClipConfig,
    stage_label: &'static str,
    stage_start: f64,
    stage_end: f64,
) -> Result<(), String> {
    if let Some(parent) = output_path.parent() {
        tokio_fs::create_dir_all(parent)
            .await
            .map_err(|err| format!("创建输出目录失败: {err}"))?;
    }

    let mut std_command = Command::new(resolve_ffmpeg_command());
    configure_background_command(&mut std_command);
    std_command
        .args(&args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());

    let mut child = tokio::process::Command::from(std_command)
        .spawn()
        .map_err(|err| format!("启动 ffmpeg 时间片裁剪失败: {err}"))?;

    let stdout = child.stdout.take();
    let stderr = child.stderr.take();
    let shared_child = Arc::new(AsyncMutex::new(child));
    replace_running_process(store, &task.id, shared_child.clone()).await?;

    emit_internal_ffmpeg_progress(
        app,
        store,
        task,
        stage_start,
        None,
        None,
        format!("正在执行{stage_label}..."),
        None,
    );

    let clip_duration_us = (clip.duration() * 1_000_000.0).max(1.0);
    let stage_span = (stage_end - stage_start).max(0.0);

    let stderr_task = tokio::spawn(async move {
        let mut lines = Vec::new();
        if let Some(stderr) = stderr {
            let mut reader = TokioBufReader::new(stderr).lines();
            while let Ok(Some(line)) = reader.next_line().await {
                let trimmed = line.trim();
                if !trimmed.is_empty() {
                    lines.push(trimmed.to_string());
                    if lines.len() > 20 {
                        lines.remove(0);
                    }
                }
            }
        }
        lines
    });

    if let Some(stdout) = stdout {
        let mut reader = TokioBufReader::new(stdout).lines();
        let mut last_emit = Instant::now() - Duration::from_secs(1);
        let mut current_out_time_us = None::<u64>;
        let mut current_speed = None::<String>;
        while let Ok(Some(line)) = reader.next_line().await {
            let trimmed = line.trim();
            if let Some(value) = trimmed.strip_prefix("out_time_us=") {
                current_out_time_us = parse_ffmpeg_progress_out_time_us(value);
            } else if let Some(value) = trimmed.strip_prefix("out_time=") {
                if current_out_time_us.is_none() {
                    current_out_time_us = parse_ffmpeg_progress_out_time_us(value);
                }
            } else if let Some(value) = trimmed.strip_prefix("speed=") {
                let speed = value.trim();
                if !speed.is_empty() && speed != "N/A" {
                    current_speed = Some(speed.to_string());
                }
            } else if trimmed == "progress=continue" || trimmed == "progress=end" {
                let ratio = if trimmed == "progress=end" {
                    1.0
                } else {
                    current_out_time_us
                        .map(|us| (us as f64 / clip_duration_us).clamp(0.0, 0.995))
                        .unwrap_or(0.0)
                };
                if trimmed == "progress=end" || last_emit.elapsed() >= Duration::from_millis(250) {
                    last_emit = Instant::now();
                    let progress = stage_start + stage_span * ratio;
                    let pct = (ratio * 100.0).clamp(0.0, 100.0);
                    let message = build_ffmpeg_progress_message(stage_label, pct);
                    let elapsed = compute_history_task_elapsed_seconds(store, &task.id, task);
                    emit_internal_ffmpeg_progress(
                        app,
                        store,
                        task,
                        progress,
                        current_speed.clone(),
                        None,
                        message,
                        Some(elapsed),
                    );
                }
            }
        }
    }

    let status = {
        let mut guard = shared_child.lock().await;
        guard
            .wait()
            .await
            .map_err(|err| format!("等待 ffmpeg 时间片进程失败: {err}"))?
    };
    let _ = remove_process(store, &task.id).await;
    let _ = clear_progress_emit_state(store, &task.id);

    let stderr_lines = stderr_task.await.unwrap_or_default();

    if let Ok(Some(action)) = take_control_action(store, &task.id).await {
        let _ = tokio_fs::remove_file(output_path).await;
        return Err(match action.as_str() {
            "pause" => "任务已暂停".to_string(),
            _ => "任务已取消".to_string(),
        });
    }

    if !status.success() {
        let _ = tokio_fs::remove_file(output_path).await;
        let detail = stderr_lines.join(" | ");
        return Err(if detail.is_empty() {
            format!("ffmpeg 时间片裁剪失败（退出码 {:?}）", status.code())
        } else {
            format!("ffmpeg 时间片裁剪失败: {detail}")
        });
    }

    Ok(())
}

// ========================= 字幕 & 弹幕时间片同步裁剪 =========================

/// 对任务输出目录下已下载的字幕文件执行时间片裁剪与时间轴平移。
pub(in crate::app) async fn clip_downloaded_subtitle_files_async(
    task: &DownloadTask,
    clip: &ClipConfig,
) -> Result<(), String> {
    let mut entries = tokio_fs::read_dir(&task.output_dir)
        .await
        .map_err(|err| format!("读取下载目录失败: {err}"))?;

    while let Some(entry) = entries
        .next_entry()
        .await
        .map_err(|err| format!("读取下载目录失败: {err}"))?
    {
        let file_type = match entry.file_type().await {
            Ok(ft) => ft,
            Err(_) => continue,
        };
        if !file_type.is_file() {
            continue;
        }
        let path = entry.path();
        let Some(file_name) = path
            .file_name()
            .map(|value| value.to_string_lossy().to_string())
        else {
            continue;
        };
        if !matches_task_output_file_name(task, &file_name) {
            continue;
        }
        let lower = file_name.to_ascii_lowercase();
        if lower.ends_with(".info.json") || lower.ends_with(".chunks.json") {
            continue;
        }

        if lower.ends_with(".srt") {
            if let Ok(text) = tokio_fs::read_to_string(&path).await {
                let clipped = clip_srt_content(&text, clip.start, clip.end);
                let _ = tokio_fs::write(&path, clipped).await;
            }
        } else if lower.ends_with(".vtt") {
            if let Ok(text) = tokio_fs::read_to_string(&path).await {
                let clipped = clip_vtt_content(&text, clip.start, clip.end);
                let _ = tokio_fs::write(&path, clipped).await;
            }
        } else if lower.ends_with(".ass") || lower.ends_with(".ssa") {
            if let Ok(text) = tokio_fs::read_to_string(&path).await {
                let clipped = clip_ass_content(&text, clip.start, clip.end);
                let _ = tokio_fs::write(&path, clipped).await;
            }
        } else if lower.ends_with(".json") || lower.ends_with(".json3") || lower.ends_with(".bcc") {
            if let Ok(text) = tokio_fs::read_to_string(&path).await {
                if let Some(clipped) = clip_json_subtitle_content(&text, clip.start, clip.end) {
                    let _ = tokio_fs::write(&path, clipped).await;
                }
            }
        }
    }

    Ok(())
}

/// 对任务输出目录下已下载的 B 站弹幕 XML 文件执行时间片裁剪与时间轴平移。
pub(in crate::app) async fn clip_downloaded_danmaku_files_async(
    task: &DownloadTask,
    clip: &ClipConfig,
) -> Result<(), String> {
    let mut entries = tokio_fs::read_dir(&task.output_dir)
        .await
        .map_err(|err| format!("读取下载目录失败: {err}"))?;

    while let Some(entry) = entries
        .next_entry()
        .await
        .map_err(|err| format!("读取下载目录失败: {err}"))?
    {
        let file_type = match entry.file_type().await {
            Ok(ft) => ft,
            Err(_) => continue,
        };
        if !file_type.is_file() {
            continue;
        }
        let path = entry.path();
        let Some(file_name) = path
            .file_name()
            .map(|value| value.to_string_lossy().to_string())
        else {
            continue;
        };
        if !matches_task_output_file_name(task, &file_name)
            || !is_bilibili_danmaku_file_name(&file_name)
        {
            continue;
        }
        if let Ok(text) = tokio_fs::read_to_string(&path).await {
            if text.contains("<d p=") {
                let clipped = clip_danmaku_xml_content(&text, clip.start, clip.end);
                let _ = tokio_fs::write(&path, clipped).await;
            }
        }
    }

    Ok(())
}

fn parse_subtitle_timestamp(raw: &str) -> Option<f64> {
    let cleaned = raw.trim().replace(',', ".");
    let parts: Vec<&str> = cleaned.split(':').collect();
    match parts.as_slice() {
        [h, m, s] => {
            let hours: f64 = h.trim().parse().ok()?;
            let minutes: f64 = m.trim().parse().ok()?;
            let secs: f64 = s.trim().parse().ok()?;
            Some(hours * 3600.0 + minutes * 60.0 + secs)
        }
        [m, s] => {
            let minutes: f64 = m.trim().parse().ok()?;
            let secs: f64 = s.trim().parse().ok()?;
            Some(minutes * 60.0 + secs)
        }
        _ => None,
    }
}

fn format_srt_timestamp(seconds: f64) -> String {
    let total_ms = (seconds.max(0.0) * 1000.0).round() as u64;
    let ms = total_ms % 1000;
    let total_secs = total_ms / 1000;
    let hours = total_secs / 3600;
    let minutes = (total_secs % 3600) / 60;
    let secs = total_secs % 60;
    format!("{hours:02}:{minutes:02}:{secs:02},{ms:03}")
}

fn format_vtt_timestamp(seconds: f64) -> String {
    let total_ms = (seconds.max(0.0) * 1000.0).round() as u64;
    let ms = total_ms % 1000;
    let total_secs = total_ms / 1000;
    let hours = total_secs / 3600;
    let minutes = (total_secs % 3600) / 60;
    let secs = total_secs % 60;
    format!("{hours:02}:{minutes:02}:{secs:02}.{ms:03}")
}

/// 裁剪并平移 SRT 字幕内容。
pub(in crate::app) fn clip_srt_content(content: &str, start: f64, end: f64) -> String {
    let normalized = content
        .trim_start_matches('\u{feff}')
        .replace("\r\n", "\n")
        .replace('\r', "\n");
    let mut output_blocks = Vec::new();
    let mut index = 1_usize;

    for block in normalized.split("\n\n") {
        let lines: Vec<&str> = block.lines().collect();
        let Some(arrow_pos) = lines.iter().position(|line| line.contains("-->")) else {
            continue;
        };
        let timing_line = lines[arrow_pos];
        let Some((left, right)) = timing_line.split_once("-->") else {
            continue;
        };
        let right_token = right.split_whitespace().next().unwrap_or("");
        let (Some(cue_start), Some(cue_end)) = (
            parse_subtitle_timestamp(left),
            parse_subtitle_timestamp(right_token),
        ) else {
            continue;
        };
        if cue_end <= start || cue_start >= end {
            continue;
        }
        let shifted_start = (cue_start.max(start) - start).max(0.0);
        let shifted_end = (cue_end.min(end) - start).max(shifted_start + 0.001);
        let body = &lines[(arrow_pos + 1)..];
        if body.is_empty() {
            continue;
        }
        let mut block_out = format!(
            "{index}\n{} --> {}\n{}",
            format_srt_timestamp(shifted_start),
            format_srt_timestamp(shifted_end),
            body.join("\n")
        );
        block_out.push('\n');
        output_blocks.push(block_out);
        index += 1;
    }

    output_blocks.join("\n")
}

/// 裁剪并平移 WebVTT 字幕内容。
pub(in crate::app) fn clip_vtt_content(content: &str, start: f64, end: f64) -> String {
    let normalized = content
        .trim_start_matches('\u{feff}')
        .replace("\r\n", "\n")
        .replace('\r', "\n");
    let mut header_blocks = Vec::new();
    let mut cue_blocks = Vec::new();

    for (idx, block) in normalized.split("\n\n").enumerate() {
        let trimmed = block.trim();
        if trimmed.is_empty() {
            continue;
        }
        if idx == 0 && trimmed.starts_with("WEBVTT") {
            header_blocks.push(trimmed.to_string());
            continue;
        }
        if trimmed.starts_with("NOTE")
            || trimmed.starts_with("STYLE")
            || trimmed.starts_with("REGION")
        {
            header_blocks.push(trimmed.to_string());
            continue;
        }
        let lines: Vec<&str> = block.lines().collect();
        let Some(arrow_pos) = lines.iter().position(|line| line.contains("-->")) else {
            continue;
        };
        let timing_line = lines[arrow_pos];
        let Some((left, right)) = timing_line.split_once("-->") else {
            continue;
        };
        let mut right_parts = right.trim().splitn(2, char::is_whitespace);
        let right_token = right_parts.next().unwrap_or("");
        let trailing_settings = right_parts.next().map(str::trim).unwrap_or("");
        let (Some(cue_start), Some(cue_end)) = (
            parse_subtitle_timestamp(left),
            parse_subtitle_timestamp(right_token),
        ) else {
            continue;
        };
        if cue_end <= start || cue_start >= end {
            continue;
        }
        let shifted_start = (cue_start.max(start) - start).max(0.0);
        let shifted_end = (cue_end.min(end) - start).max(shifted_start + 0.001);
        let timing_out = if trailing_settings.is_empty() {
            format!(
                "{} --> {}",
                format_vtt_timestamp(shifted_start),
                format_vtt_timestamp(shifted_end)
            )
        } else {
            format!(
                "{} --> {} {trailing_settings}",
                format_vtt_timestamp(shifted_start),
                format_vtt_timestamp(shifted_end)
            )
        };
        let mut assembled = Vec::new();
        if arrow_pos > 0 {
            assembled.extend(lines[..arrow_pos].iter().map(|s| (*s).to_string()));
        }
        assembled.push(timing_out);
        assembled.extend(lines[(arrow_pos + 1)..].iter().map(|s| (*s).to_string()));
        cue_blocks.push(assembled.join("\n"));
    }

    if header_blocks.is_empty() {
        header_blocks.push("WEBVTT".to_string());
    }
    let mut all = header_blocks;
    all.extend(cue_blocks);
    let mut result = all.join("\n\n");
    if !result.ends_with('\n') {
        result.push('\n');
    }
    result
}

fn parse_ass_timestamp(raw: &str) -> Option<f64> {
    let parts: Vec<&str> = raw.trim().split(':').collect();
    if parts.len() != 3 {
        return None;
    }
    let h: f64 = parts[0].trim().parse().ok()?;
    let m: f64 = parts[1].trim().parse().ok()?;
    let s: f64 = parts[2].trim().parse().ok()?;
    Some(h * 3600.0 + m * 60.0 + s)
}

fn format_ass_timestamp(seconds: f64) -> String {
    let total_cs = (seconds.max(0.0) * 100.0).round() as u64;
    let cs = total_cs % 100;
    let total_secs = total_cs / 100;
    let hours = total_secs / 3600;
    let minutes = (total_secs % 3600) / 60;
    let secs = total_secs % 60;
    format!("{hours}:{minutes:02}:{secs:02}.{cs:02}")
}

/// 裁剪并平移 ASS/SSA 字幕内容。
pub(in crate::app) fn clip_ass_content(content: &str, start: f64, end: f64) -> String {
    let normalized = content
        .trim_start_matches('\u{feff}')
        .replace("\r\n", "\n")
        .replace('\r', "\n");
    let mut out_lines = Vec::new();
    let mut in_events = false;
    let mut start_col = 1_usize;
    let mut end_col = 2_usize;
    let mut format_cols = 10_usize;

    for line in normalized.lines() {
        let trimmed = line.trim();
        if trimmed.starts_with('[') && trimmed.ends_with(']') {
            in_events = trimmed.eq_ignore_ascii_case("[Events]");
            out_lines.push(line.to_string());
            continue;
        }
        if in_events && trimmed.starts_with("Format:") {
            let fields: Vec<String> = trimmed["Format:".len()..]
                .split(',')
                .map(|s| s.trim().to_ascii_lowercase())
                .collect();
            format_cols = fields.len().max(3);
            if let Some(pos) = fields.iter().position(|f| f == "start") {
                start_col = pos;
            }
            if let Some(pos) = fields.iter().position(|f| f == "end") {
                end_col = pos;
            }
            out_lines.push(line.to_string());
            continue;
        }
        if in_events && trimmed.starts_with("Dialogue:") {
            let payload = trimmed["Dialogue:".len()..].trim_start();
            let mut fields: Vec<String> = payload
                .splitn(format_cols, ',')
                .map(|s| s.to_string())
                .collect();
            if fields.len() > start_col.max(end_col) {
                if let (Some(cue_start), Some(cue_end)) = (
                    parse_ass_timestamp(&fields[start_col]),
                    parse_ass_timestamp(&fields[end_col]),
                ) {
                    if cue_end <= start || cue_start >= end {
                        continue;
                    }
                    let shifted_start = (cue_start.max(start) - start).max(0.0);
                    let shifted_end = (cue_end.min(end) - start).max(shifted_start + 0.01);
                    fields[start_col] = format_ass_timestamp(shifted_start);
                    fields[end_col] = format_ass_timestamp(shifted_end);
                    out_lines.push(format!("Dialogue: {}", fields.join(",")));
                    continue;
                }
            }
        }
        out_lines.push(line.to_string());
    }

    let mut result = out_lines.join("\n");
    if !result.ends_with('\n') {
        result.push('\n');
    }
    result
}

/// 裁剪并平移 B 站弹幕 XML 内容（`<d p="time,...">text</d>`）。
pub(in crate::app) fn clip_danmaku_xml_content(content: &str, start: f64, end: f64) -> String {
    let normalized = content.replace("\r\n", "\n").replace('\r', "\n");
    let mut output = String::with_capacity(normalized.len());
    let mut cursor = 0_usize;

    while let Some(rel_start) = normalized[cursor..].find("<d ") {
        let tag_start = cursor + rel_start;
        output.push_str(&normalized[cursor..tag_start]);

        let Some(rel_end) = normalized[tag_start..].find("</d>") else {
            output.push_str(&normalized[tag_start..]);
            cursor = normalized.len();
            break;
        };
        let element_end = tag_start + rel_end + "</d>".len();
        let element = &normalized[tag_start..element_end];

        if let Some(shifted) = shift_single_danmaku_element(element, start, end) {
            output.push_str(&shifted);
        } else if normalized[element_end..].starts_with('\n') {
            cursor = element_end + 1;
            continue;
        }
        cursor = element_end;
    }

    if cursor < normalized.len() {
        output.push_str(&normalized[cursor..]);
    }
    output
}

fn shift_single_danmaku_element(element: &str, start: f64, end: f64) -> Option<String> {
    let p_marker = "p=\"";
    let p_start = element.find(p_marker)? + p_marker.len();
    let p_end_rel = element[p_start..].find('"')?;
    let p_end = p_start + p_end_rel;
    let p_attr = &element[p_start..p_end];

    let (time_str, rest) = match p_attr.split_once(',') {
        Some((t, r)) => (t, Some(r)),
        None => (p_attr, None),
    };
    let danmaku_time: f64 = time_str.trim().parse().ok()?;
    if danmaku_time < start || danmaku_time > end {
        return None;
    }
    let shifted_time = (danmaku_time - start).max(0.0);
    let new_p = match rest {
        Some(r) => format!("{shifted_time:.5},{r}"),
        None => format!("{shifted_time:.5}"),
    };
    let mut rebuilt = String::with_capacity(element.len());
    rebuilt.push_str(&element[..p_start]);
    rebuilt.push_str(&new_p);
    rebuilt.push_str(&element[p_end..]);
    Some(rebuilt)
}

/// 裁剪并平移 JSON/JSON3/BCC 字幕内容（兼容 B 站 `body` 数组与 YouTube `events` 数组）。
pub(in crate::app) fn clip_json_subtitle_content(
    content: &str,
    start: f64,
    end: f64,
) -> Option<String> {
    let mut root: JsonValue = serde_json::from_str(content).ok()?;
    let mut modified = false;

    if let Some(body) = root.get_mut("body").and_then(JsonValue::as_array_mut) {
        let mut kept = Vec::new();
        for mut item in body.drain(..) {
            let from = item.get("from").and_then(JsonValue::as_f64);
            let to = item.get("to").and_then(JsonValue::as_f64);
            if let (Some(f), Some(t)) = (from, to) {
                if t <= start || f >= end {
                    continue;
                }
                let shifted_from = (f.max(start) - start).max(0.0);
                let shifted_to = (t.min(end) - start).max(shifted_from + 0.001);
                if let Some(obj) = item.as_object_mut() {
                    obj.insert("from".to_string(), JsonValue::from(shifted_from));
                    obj.insert("to".to_string(), JsonValue::from(shifted_to));
                }
                kept.push(item);
            }
        }
        *body = kept;
        modified = true;
    }

    if let Some(events) = root.get_mut("events").and_then(JsonValue::as_array_mut) {
        let start_ms = (start * 1000.0).round() as i64;
        let end_ms = (end * 1000.0).round() as i64;
        let mut kept = Vec::new();
        for mut item in events.drain(..) {
            if let Some(t_start) = item.get("tStartMs").and_then(JsonValue::as_i64) {
                let d_dur = item
                    .get("dDurationMs")
                    .and_then(JsonValue::as_i64)
                    .unwrap_or(0);
                let t_end = t_start + d_dur;
                if t_end <= start_ms || t_start >= end_ms {
                    continue;
                }
                let clamped_start = t_start.max(start_ms);
                let clamped_end = if d_dur > 0 {
                    t_end.min(end_ms)
                } else {
                    clamped_start
                };
                if let Some(obj) = item.as_object_mut() {
                    obj.insert(
                        "tStartMs".to_string(),
                        JsonValue::from((clamped_start - start_ms).max(0)),
                    );
                    if d_dur > 0 {
                        obj.insert(
                            "dDurationMs".to_string(),
                            JsonValue::from((clamped_end - clamped_start).max(1)),
                        );
                    }
                }
                kept.push(item);
            } else {
                kept.push(item);
            }
        }
        *events = kept;
        modified = true;
    }

    if !modified {
        return None;
    }
    serde_json::to_string_pretty(&root).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn make_box(box_type: &[u8; 4], payload: &[u8]) -> Vec<u8> {
        let total = (8 + payload.len()) as u32;
        let mut buf = Vec::with_capacity(total as usize);
        buf.extend_from_slice(&total.to_be_bytes());
        buf.extend_from_slice(box_type);
        buf.extend_from_slice(payload);
        buf
    }

    #[test]
    fn parse_fmp4_sidx_clip_plan_extracts_target_byte_range_and_strips_sidx() {
        let ftyp = make_box(b"ftyp", &[0; 12]);
        let moov = make_box(b"moov", &[1; 16]);
        // 构造 4 个 5 秒分片，每片 1000 字节（timescale = 1000）
        let mut sidx_payload = Vec::new();
        sidx_payload.extend_from_slice(&0_u32.to_be_bytes()); // version=0, flags=0
        sidx_payload.extend_from_slice(&1_u32.to_be_bytes()); // reference_ID
        sidx_payload.extend_from_slice(&1000_u32.to_be_bytes()); // timescale
        sidx_payload.extend_from_slice(&0_u32.to_be_bytes()); // earliest_pts
        sidx_payload.extend_from_slice(&0_u32.to_be_bytes()); // first_offset
        sidx_payload.extend_from_slice(&0_u16.to_be_bytes()); // reserved
        sidx_payload.extend_from_slice(&4_u16.to_be_bytes()); // reference_count=4
        for _ in 0..4 {
            sidx_payload.extend_from_slice(&1000_u32.to_be_bytes()); // ref_type=0, size=1000
            sidx_payload.extend_from_slice(&5000_u32.to_be_bytes()); // dur=5s
            sidx_payload.extend_from_slice(&0_u32.to_be_bytes()); // sap
        }
        let sidx = make_box(b"sidx", &sidx_payload);
        let sidx_end = (ftyp.len() + moov.len() + sidx.len()) as u64;

        let mut head = Vec::new();
        head.extend_from_slice(&ftyp);
        head.extend_from_slice(&moov);
        head.extend_from_slice(&sidx);

        // 裁剪 11s ~ 16s：命中分片 2 (10..15) 和 3 (15..20)，起始往前多留 1 片 -> 分片 1..=3
        let plan = parse_fmp4_sidx_clip_plan(&head, 11.0, 16.0).expect("sidx plan");
        assert_eq!(plan.init_header_bytes.len(), ftyp.len() + moov.len());
        assert_eq!(plan.media_byte_start, sidx_end + 1000);
        assert_eq!(plan.media_byte_end_inclusive, sidx_end + 4000 - 1);
        assert!((plan.segment_start_seconds - 5.0).abs() < 1e-6);
    }

    #[test]
    fn resolve_clip_config_validates_bounds_and_collection() {
        let mut req = DownloadRequest::default();
        assert!(resolve_clip_config(&req).is_none());

        req.clip_enabled = true;
        req.clip_start = Some(10.0);
        req.clip_end = Some(5.0);
        assert!(resolve_clip_config(&req).is_none());

        req.clip_end = Some(25.5);
        req.clip_mode = Some("fast".to_string());
        req.clip_subtitle_danmaku_mode = Some("skip".to_string());
        let cfg = resolve_clip_config(&req).expect("valid clip config");
        assert!(!cfg.precise);
        assert_eq!(cfg.subtitle_danmaku_mode, ClipAssetMode::Skip);
        assert_eq!(cfg.yt_dlp_section_arg(), "*10.000-25.500");
        assert_eq!(cfg.file_name_suffix(), "_[00-00-10~00-00-25.500]");

        req.download_collection = true;
        assert!(resolve_clip_config(&req).is_none());
    }

    #[test]
    fn clip_srt_content_filters_clamps_and_shifts() {
        let srt = "1\n00:00:05,000 --> 00:00:09,000\nBefore\n\n2\n00:00:08,500 --> 00:00:12,500\nOverlap Start\n\n3\n00:00:15,000 --> 00:00:18,000\nInside\n\n4\n00:00:25,000 --> 00:00:30,000\nAfter\n";
        let clipped = clip_srt_content(srt, 10.0, 20.0);
        assert!(!clipped.contains("Before"));
        assert!(!clipped.contains("After"));
        assert!(clipped.contains("1\n00:00:00,000 --> 00:00:02,500\nOverlap Start"));
        assert!(clipped.contains("2\n00:00:05,000 --> 00:00:08,000\nInside"));
    }

    #[test]
    fn clip_vtt_content_preserves_header_and_shifts() {
        let vtt = "WEBVTT\n\n00:00:12.000 --> 00:00:15.500 align:start\nHello\n\n00:00:25.000 --> 00:00:28.000\nLate\n";
        let clipped = clip_vtt_content(vtt, 10.0, 20.0);
        assert!(clipped.starts_with("WEBVTT"));
        assert!(clipped.contains("00:00:02.000 --> 00:00:05.500 align:start\nHello"));
        assert!(!clipped.contains("Late"));
    }

    #[test]
    fn clip_ass_content_shifts_dialogue_times() {
        let ass = "[Script Info]\nTitle: Test\n\n[Events]\nFormat: Layer, Start, End, Style, Text\nDialogue: 0,0:00:05.00,0:00:08.00,Default,Skip\nDialogue: 0,0:00:12.50,0:00:15.00,Default,Keep\n";
        let clipped = clip_ass_content(ass, 10.0, 20.0);
        assert!(!clipped.contains("Skip"));
        assert!(clipped.contains("Dialogue: 0,0:00:02.50,0:00:05.00,Default,Keep"));
    }

    #[test]
    fn clip_danmaku_xml_content_filters_and_shifts() {
        let xml = "<?xml version=\"1.0\" encoding=\"UTF-8\"?><i>\n<d p=\"5.00000,1,25,16777215,0,0,abc,1\">Early</d>\n<d p=\"12.50000,1,25,16777215,0,0,abc,2\">Keep</d>\n<d p=\"25.00000,1,25,16777215,0,0,abc,3\">Late</d>\n</i>";
        let clipped = clip_danmaku_xml_content(xml, 10.0, 20.0);
        assert!(!clipped.contains("Early"));
        assert!(!clipped.contains("Late"));
        assert!(clipped.contains("<d p=\"2.50000,1,25,16777215,0,0,abc,2\">Keep</d>"));
    }

    #[test]
    fn build_ffmpeg_local_clip_args_handles_trimmed_and_full_ffmpeg() {
        let v = PathBuf::from("/tmp/v.m4s");
        let a = PathBuf::from("/tmp/a.m4s");
        let out = PathBuf::from("/tmp/out.mp4");
        let clip = ClipConfig {
            start: 30.0,
            end: 45.0,
            precise: true,
            subtitle_danmaku_mode: ClipAssetMode::Clip,
        };

        // 精简版 FFmpeg（无视频编码器）：自动降级为 copy，不带 -headers
        let trimmed_caps = FfmpegCapabilities::default();
        let (trimmed_args, degraded) = build_ffmpeg_local_clip_args(
            Some(&v),
            25.0,
            Some(&a),
            25.0,
            &out,
            &clip,
            trimmed_caps,
            None,
            None,
            false,
            false,
            false,
        );
        assert!(degraded);
        assert!(!trimmed_args.contains(&"-headers".to_string()));
        assert!(trimmed_args.contains(&"5.000".to_string()));
        assert!(trimmed_args.contains(&"15.000".to_string()));
        assert!(trimmed_args.contains(&"copy".to_string()));

        // 完整版 FFmpeg（含 libx264）：精准模式各自输入侧 -ss 独立定位（无共享输出 -ss），避免双流偏移
        let full_caps = FfmpegCapabilities {
            has_https_protocol: true,
            has_video_decoders: true,
            has_libx264: true,
            ..Default::default()
        };
        let (full_args, degraded_full) = build_ffmpeg_local_clip_args(
            Some(&v),
            29.0,
            Some(&a),
            25.0,
            &out,
            &clip,
            full_caps,
            None,
            None,
            false,
            false,
            false,
        );
        assert!(!degraded_full);
        assert!(full_args.contains(&"libx264".to_string()));
        assert!(full_args.contains(&"1.000".to_string()));
        assert!(full_args.contains(&"5.000".to_string()));
        assert!(full_args.contains(&"-avoid_negative_ts".to_string()));
        // 确保只有 2 个 -ss（各自在 -i 之前），没有第 3 个共享输出侧 -ss
        assert_eq!(full_args.iter().filter(|a| a.as_str() == "-ss").count(), 2);

        // 杜比视界保护：即便在完整版 FFmpeg + 精准模式下也强制无损流拷贝
        let dovi_probe = MediaProbeInfo {
            is_dolby_vision: true,
            is_hdr: true,
            ..Default::default()
        };
        let (dovi_args, dovi_degraded) = build_ffmpeg_local_clip_args(
            Some(&v),
            25.0,
            Some(&a),
            25.0,
            &out,
            &clip,
            full_caps,
            Some(&dovi_probe),
            None,
            false,
            false,
            false,
        );
        assert!(dovi_degraded);
        assert!(dovi_args.contains(&"copy".to_string()));

        // HDR10 无 10-bit HEVC 硬编时：绝不用 8-bit libx264，自动无损保护
        let hdr_flac_probe = MediaProbeInfo {
            is_dolby_vision: false,
            is_hdr: true,
            color_primaries: Some("bt2020".to_string()),
            color_transfer: Some("smpte2084".to_string()),
            color_space: Some("bt2020nc".to_string()),
            audio_codec: Some("flac".to_string()),
            is_high_res_audio: true,
            ..Default::default()
        };
        let (hdr_no_hw_args, hdr_no_hw_degraded) = build_ffmpeg_local_clip_args(
            Some(&v),
            25.0,
            Some(&a),
            25.0,
            &out,
            &clip,
            full_caps,
            Some(&hdr_flac_probe),
            None,
            false,
            false,
            false,
        );
        assert!(hdr_no_hw_degraded);
        assert!(hdr_no_hw_args.contains(&"copy".to_string()));
        assert!(!hdr_no_hw_args.contains(&"libx264".to_string()));

        // HDR10 有 10-bit HEVC 硬编时：走 10-bit hevc_videotoolbox + 色彩三元组透传；MP4 下 FLAC 自动转无损 ALAC，MKV 下直通 copy
        let hdr_hw_caps = FfmpegCapabilities {
            has_video_decoders: true,
            has_hevc_videotoolbox: true,
            ..Default::default()
        };
        let (hdr_args, hdr_degraded) = build_ffmpeg_local_clip_args(
            Some(&v),
            25.0,
            Some(&a),
            25.0,
            &out,
            &clip,
            hdr_hw_caps,
            Some(&hdr_flac_probe),
            Some("videotoolbox"),
            false,
            false,
            false,
        );
        assert!(!hdr_degraded);
        assert!(hdr_args.contains(&"hevc_videotoolbox".to_string()));
        assert!(hdr_args.contains(&"main10".to_string()));
        assert!(hdr_args.contains(&"p010le".to_string()));
        assert!(hdr_args.contains(&"-color_primaries".to_string()));
        assert!(hdr_args.contains(&"bt2020".to_string()));
        assert!(hdr_args.contains(&"-color_trc".to_string()));
        assert!(hdr_args.contains(&"smpte2084".to_string()));
        assert!(hdr_args.contains(&"-c:a".to_string()));
        assert!(hdr_args.contains(&"alac".to_string()));

        let out_mkv = PathBuf::from("/tmp/out.mkv");
        let (hdr_mkv_args, _) = build_ffmpeg_local_clip_args(
            Some(&v),
            25.0,
            Some(&a),
            25.0,
            &out_mkv,
            &clip,
            hdr_hw_caps,
            Some(&hdr_flac_probe),
            Some("videotoolbox"),
            false,
            false,
            false,
        );
        assert!(hdr_mkv_args.contains(&"-c:a".to_string()));
        assert!(hdr_mkv_args.contains(&"copy".to_string()));
    }
}
