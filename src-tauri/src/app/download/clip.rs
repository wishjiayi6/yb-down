use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, OnceLock, RwLock};
use std::time::{Duration, Instant};

use reqwest::header::{HeaderMap, HeaderValue, COOKIE, RANGE, REFERER, USER_AGENT};
use reqwest::StatusCode;
use serde_json::Value as JsonValue;
use tauri::AppHandle;
use tokio::fs as tokio_fs;
use tokio::io::{AsyncBufReadExt, AsyncSeekExt, AsyncWriteExt, BufReader as TokioBufReader};
use tokio::sync::{Mutex as AsyncMutex, Semaphore};
use tokio_util::sync::CancellationToken;

use super::danmaku::is_bilibili_danmaku_file_name;
use super::ffmpeg_merge::{
    emit_internal_ffmpeg_progress, format_download_speed_bytes, parse_ffmpeg_progress_out_time_us,
};
use super::post_assets::{is_download_sidecar_file_name, matches_task_output_file_name};
use super::probe::{
    calibrate_fast_clip_subtitle_window, merge_probe_info, probe_media_file_async,
    probe_nearest_keyframe_pts_before_async, MediaProbeInfo,
};
use super::runner_helpers::{
    append_bili_merge_debug_log, build_ffmpeg_progress_message, emit_download_progress,
    replace_running_process,
};
use super::speed_limit::resolve_runtime_speed_limit_bytes_per_second;
use crate::app::models::{DownloadRequest, DownloadTask, ProgressPayload};
use crate::app::runtime::{
    clear_progress_emit_state, compute_history_task_elapsed_seconds, configure_background_command,
    configure_bilibili_http_client_builder, normalize_hardware_accel, remove_process,
    resolve_ffmpeg_command, take_typed_control_action, update_history_progress, ControlAction,
};
use crate::app::state::DownloadStore;
use crate::app::BILI_USER_AGENT;

/// RAII 临时文件清理守卫：未调用 `disarm()` 前，无论正常结束、错误 `?` 早退还是异步取消，
/// 离开作用域时自动删除所有托管的临时文件与残片。
pub(in crate::app) struct TempFilesGuard {
    paths: Vec<PathBuf>,
    armed: bool,
}

impl TempFilesGuard {
    pub(in crate::app) fn new() -> Self {
        Self {
            paths: Vec::new(),
            armed: true,
        }
    }

    pub(in crate::app) fn track(&mut self, path: impl Into<PathBuf>) {
        let path = path.into();
        if !self.paths.contains(&path) {
            self.paths.push(path);
        }
    }

    pub(in crate::app) fn disarm(&mut self) {
        self.armed = false;
    }
}

impl Drop for TempFilesGuard {
    fn drop(&mut self) {
        if !self.armed {
            return;
        }
        for path in &self.paths {
            let _ = std::fs::remove_file(path);
        }
    }
}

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
    pub(in crate::app) has_h264_mf: bool,
    pub(in crate::app) has_h264_videotoolbox: bool,
    pub(in crate::app) has_hevc_nvenc: bool,
    pub(in crate::app) has_hevc_qsv: bool,
    pub(in crate::app) has_hevc_amf: bool,
    pub(in crate::app) has_hevc_videotoolbox: bool,
}

impl FfmpegCapabilities {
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
        let has_h264_mf = encoders.contains(" h264_mf ");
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
            has_h264_mf,
            has_h264_videotoolbox,
            has_hevc_nvenc,
            has_hevc_qsv,
            has_hevc_amf,
            has_hevc_videotoolbox,
        }
    })
}

fn unavailable_hw_encoders() -> &'static RwLock<HashSet<String>> {
    static BLACKLIST: OnceLock<RwLock<HashSet<String>>> = OnceLock::new();
    BLACKLIST.get_or_init(|| RwLock::new(HashSet::new()))
}

fn is_hw_encoder_blacklisted(encoder: &str) -> bool {
    unavailable_hw_encoders()
        .read()
        .map(|set| set.contains(encoder))
        .unwrap_or(false)
}

/// 仅当 stderr 明确命中硬件/驱动缺失特征时才拉黑该编码器，绝不因单文件分辨率/格式异常误杀。
pub(in crate::app) fn is_hw_encoder_device_missing_error(stderr_detail: &str) -> bool {
    let lower = stderr_detail.to_ascii_lowercase();
    lower.contains("cannot load nvcuda.dll")
        || lower.contains("cannot load libcuda")
        || lower.contains("no capable devices found")
        || lower.contains("no nvenc capable devices found")
        || lower.contains("minimum required nvidia driver")
        || lower.contains("driver does not support the required nvenc api version")
        || lower.contains("amfrt64.dll")
        || lower.contains("failed to load amf")
        || lower.contains("no mft found")
        || lower.contains("mftenumex")
        || lower.contains("-1073741819")
        || lower.contains("error creating a mfx session")
        || lower.contains("mfx_err_unsupported")
        || lower.contains("failed to create a qsv device")
        || (lower.contains("could not find any") && lower.contains("encoder"))
        || lower.contains("device creation failed")
        || lower.contains("cannot open device")
}

fn is_clip_control_error(err: &str) -> bool {
    err == ControlAction::Paused.to_error_message()
        || err == ControlAction::Cancelled.to_error_message()
        || err == ControlAction::Restarting.to_error_message()
}

fn record_hw_encoder_unavailable_if_device_missing(encoder: &str, stderr_detail: &str) {
    if is_hw_encoder_device_missing_error(stderr_detail) {
        if let Ok(mut set) = unavailable_hw_encoders().write() {
            set.insert(encoder.to_string());
        }
    }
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
    let end = offset.checked_add(2)?;
    let slice: [u8; 2] = buf.get(offset..end)?.try_into().ok()?;
    Some(u16::from_be_bytes(slice))
}

fn read_be_u32(buf: &[u8], offset: usize) -> Option<u32> {
    let end = offset.checked_add(4)?;
    let slice: [u8; 4] = buf.get(offset..end)?.try_into().ok()?;
    Some(u32::from_be_bytes(slice))
}

fn read_be_u64(buf: &[u8], offset: usize) -> Option<u64> {
    let end = offset.checked_add(8)?;
    let slice: [u8; 8] = buf.get(offset..end)?.try_into().ok()?;
    Some(u64::from_be_bytes(slice))
}

/// 从 fMP4 文件头部字节解析 `ftyp`/`moov`/`sidx`，计算覆盖 `[clip_start, clip_end]` 所需的精确字节区间。
/// 若头部未包含完整 `sidx` 或格式不符合 DASH fMP4，返回 `None`。
pub(in crate::app) fn parse_fmp4_sidx_clip_plan(
    head_bytes: &[u8],
    clip_start: f64,
    clip_end: f64,
) -> Option<Fmp4ClipBytePlan> {
    if !clip_start.is_finite() || !clip_end.is_finite() || clip_start < 0.0 || clip_end <= clip_start {
        return None;
    }

    let mut offset = 0_usize;
    let mut init_header_bytes = Vec::new();
    let mut has_ftyp_or_moov = false;

    while offset.checked_add(8).is_some_and(|end| end <= head_bytes.len()) {
        let size32 = read_be_u32(head_bytes, offset)? as u64;
        let box_type = head_bytes.get(offset + 4..offset + 8)?;
        let (box_size, header_len) = if size32 == 1 {
            let size64 = read_be_u64(head_bytes, offset.checked_add(8)?)?;
            (usize::try_from(size64).ok()?, 16_usize)
        } else if size32 == 0 {
            (head_bytes.len() - offset, 8_usize)
        } else {
            (usize::try_from(size32).ok()?, 8_usize)
        };

        let box_end = offset.checked_add(box_size)?;
        if box_size < header_len || box_end > head_bytes.len() {
            return None;
        }

        if box_type == b"ftyp" || box_type == b"moov" {
            has_ftyp_or_moov = true;
            init_header_bytes.extend_from_slice(head_bytes.get(offset..box_end)?);
        } else if box_type == b"sidx" {
            if !has_ftyp_or_moov {
                return None;
            }
            // 若紧随其后仍存在串联 sidx（daisy-chained），安全回退全量下载避免漏截
            if box_end
                .checked_add(8)
                .is_some_and(|next_hdr_end| next_hdr_end <= head_bytes.len())
                && head_bytes.get(box_end + 4..box_end + 8) == Some(b"sidx".as_slice())
            {
                return None;
            }
            let payload_start = offset.checked_add(header_len)?;
            let sidx = head_bytes.get(payload_start..box_end)?;
            let sidx_end_offset = u64::try_from(box_end).ok()?;
            let version = *sidx.first()?;
            if version != 0 && version != 1 {
                return None;
            }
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
            let entries_bytes = ref_count.checked_mul(12)?;
            if ref_count == 0 || entries_start.checked_add(entries_bytes)? > sidx.len() {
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
                let next_byte = cur_byte.checked_add(ref_size)?;
                let next_pts = cur_pts.checked_add(sub_dur)?;
                let start_sec = cur_pts as f64 / timescale as f64;
                let end_sec = next_pts as f64 / timescale as f64;
                segments.push((cur_byte, next_byte, start_sec, end_sec));
                cur_byte = next_byte;
                cur_pts = next_pts;
            }

            // 查找覆盖 [clip_start, clip_end] 的分片索引范围（起始端往前多留 1 个分片余量以防关键帧偏差）
            let first_idx = segments
                .iter()
                .position(|&(_, _, _, seg_end)| seg_end > clip_start)?;
            let padded_first_idx = first_idx.saturating_sub(1);
            let last_idx = segments
                .iter()
                .rposition(|&(_, _, seg_start, _)| seg_start < clip_end)?;
            if last_idx < first_idx {
                return None;
            }
            let last_idx = last_idx.max(padded_first_idx);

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

        offset = box_end;
    }

    None
}

async fn resolve_cancelled_control_error(store: &DownloadStore, task_id: &str) -> String {
    match take_typed_control_action(store, task_id).await {
        Ok(Some(action)) => action.to_error_message().to_string(),
        _ => ControlAction::Cancelled.to_error_message().to_string(),
    }
}

/// `sidx` 按需 HTTP Range 拉取阶段的进度上报配置。
#[derive(Clone, Copy)]
pub(in crate::app) struct ClipRangeProgress<'a> {
    pub(in crate::app) app: &'a AppHandle,
    pub(in crate::app) task: &'a DownloadTask,
    pub(in crate::app) stage_label: &'static str,
    pub(in crate::app) stage_start: f64,
    pub(in crate::app) stage_span: f64,
    pub(in crate::app) base_downloaded_bytes: u64,
}

fn emit_clip_range_progress(
    store: &DownloadStore,
    progress_cfg: ClipRangeProgress<'_>,
    downloaded_in_stage: u64,
    stage_total_bytes: u64,
    speed: Option<String>,
) {
    let ratio = if stage_total_bytes > 0 {
        (downloaded_in_stage as f64 / stage_total_bytes as f64).clamp(0.0, 1.0)
    } else {
        0.0
    };
    let progress = (progress_cfg.stage_start + progress_cfg.stage_span * ratio).clamp(0.0, 100.0);
    let pct = (ratio * 100.0).clamp(0.0, 100.0);
    let message = format!("{} {:.1}%", progress_cfg.stage_label, pct);
    let total_downloaded = progress_cfg
        .base_downloaded_bytes
        .saturating_add(downloaded_in_stage);
    let elapsed = compute_history_task_elapsed_seconds(store, &progress_cfg.task.id, progress_cfg.task);
    let _ = update_history_progress(
        store,
        &progress_cfg.task.id,
        progress,
        None,
        Some(total_downloaded),
        speed.clone(),
        None,
        Some(message.clone()),
        Some(elapsed),
    );
    let _ = emit_download_progress(
        progress_cfg.app,
        store,
        ProgressPayload {
            id: progress_cfg.task.id.clone(),
            url: Some(progress_cfg.task.url.clone()),
            output_dir: Some(progress_cfg.task.output_dir.clone()),
            title: progress_cfg.task.title.clone(),
            thumbnail: progress_cfg.task.thumbnail.clone(),
            resolution: progress_cfg.task.resolution.clone(),
            container: progress_cfg.task.container.clone(),
            audio_quality: progress_cfg.task.audio_quality.clone(),
            codec: progress_cfg.task.codec.clone(),
            audio_codec: progress_cfg.task.audio_codec.clone(),
            duration: progress_cfg.task.duration,
            total_bytes: None,
            downloaded_bytes: Some(total_downloaded),
            video_total_bytes: progress_cfg.task.video_total_bytes,
            progress: Some(progress),
            speed,
            max_speed: progress_cfg.task.max_speed.clone(),
            average_speed: progress_cfg.task.average_speed.clone(),
            eta: None,
            message: Some(message),
            status: Some("running".to_string()),
            elapsed_seconds: Some(elapsed),
            download_elapsed_seconds: None,
            video_download_elapsed_seconds: None,
            finished_at: None,
        },
        "clip:sidx_range",
    );
}

/// 返回时间片已完成临时流的复用标记文件路径（`<file>.clip_ready`）。
/// 在 FFmpeg 剪辑阶段暂停后恢复时，凭借该标记可直接跳过网络重下并复用已有流与偏移量。
pub(in crate::app) fn clip_ready_marker_path(target_path: &Path) -> PathBuf {
    let mut os = target_path.as_os_str().to_os_string();
    os.push(".clip_ready");
    PathBuf::from(os)
}

pub(in crate::app) async fn write_clip_ready_marker_async(
    target_path: &Path,
    offset_secs: f64,
    clip: &ClipConfig,
) {
    let Ok(meta) = tokio_fs::metadata(target_path).await else {
        return;
    };
    let size = meta.len();
    if size == 0 {
        return;
    }
    let payload = format!(
        "{offset_secs:.6}|{size}|{:.3}|{:.3}",
        clip.start, clip.end
    );
    let _ = tokio_fs::write(clip_ready_marker_path(target_path), payload).await;
}

pub(in crate::app) async fn read_clip_ready_marker_async(
    target_path: &Path,
    clip: &ClipConfig,
) -> Option<f64> {
    let meta = tokio_fs::metadata(target_path).await.ok()?;
    let actual_size = meta.len();
    if actual_size == 0 {
        return None;
    }
    let raw = tokio_fs::read_to_string(clip_ready_marker_path(target_path))
        .await
        .ok()?;
    let mut parts = raw.trim().split('|');
    let offset_secs: f64 = parts.next()?.parse().ok()?;
    let expected_size: u64 = parts.next()?.parse().ok()?;
    let saved_start: f64 = parts.next()?.parse().ok()?;
    let saved_end: f64 = parts.next()?.parse().ok()?;
    if !offset_secs.is_finite()
        || offset_secs < 0.0
        || expected_size != actual_size
        || (saved_start - clip.start).abs() >= 0.002
        || (saved_end - clip.end).abs() >= 0.002
    {
        return None;
    }
    Some(offset_secs)
}

/// HTTP Range 时间片拉流的任务取消与状态上下文。
#[derive(Clone, Copy)]
pub(in crate::app) struct ClipRangeContext<'a> {
    pub(in crate::app) store: &'a DownloadStore,
    pub(in crate::app) request: &'a DownloadRequest,
    pub(in crate::app) task_id: &'a str,
    pub(in crate::app) cancellation_token: &'a CancellationToken,
    pub(in crate::app) progress: Option<ClipRangeProgress<'a>>,
}

fn resolve_clip_range_workers(concurrent_fragments: Option<u32>, max_workers: usize) -> usize {
    match concurrent_fragments {
        None => max_workers,
        Some(0) | Some(1) => 1,
        Some(value) => (value as usize).clamp(1, max_workers),
    }
}

async fn throttle_clip_range_bytes(
    limiter: &Arc<AsyncMutex<Instant>>,
    speed_limit_bps: &Arc<AtomicU64>,
    bytes: usize,
    cancel_token: &CancellationToken,
) -> Result<(), String> {
    let limit_bps = speed_limit_bps.load(Ordering::Relaxed);
    if limit_bps == 0 || bytes == 0 {
        return Ok(());
    }
    let sleep_until = {
        let mut next_allowed = limiter.lock().await;
        let now = Instant::now();
        let base = if *next_allowed > now { *next_allowed } else { now };
        let delta = Duration::from_secs_f64(bytes as f64 / limit_bps as f64);
        let scheduled = base + delta;
        *next_allowed = scheduled;
        scheduled
    };
    let now = Instant::now();
    if sleep_until > now {
        tokio::select! {
            _ = cancel_token.cancelled() => return Err("cancelled".to_string()),
            _ = tokio::time::sleep(sleep_until - now) => {}
        }
    }
    Ok(())
}

/// 通用纯 Rust fMP4 (`sidx`) 按需 HTTP Range 片段下载器（适用于 B 站 DASH 与 YouTube DASH MP4/M4A 直链）。
/// 不依赖 FFmpeg 网络协议（完全兼容 `--disable-network` 精简版 FFmpeg），只拉取目标时间片字节。
/// 强制校验 `206 Partial Content` 与实际读取字节数防 OOM / 文件损坏，支持 `CancellationToken` 即时中断、
/// 用户限速与并发数设置，并通过 RAII 守卫在错误或取消时自动清理半成品文件。
/// 返回 `Ok(Some(segment_start_seconds))` 表示成功；`Ok(None)` 表示该流不含 `sidx` 或服务端不支持 Range，调用方可回退原有并发下载。
pub(in crate::app) async fn try_download_http_fmp4_clip_range_async(
    ctx: ClipRangeContext<'_>,
    client: &reqwest::Client,
    url: &str,
    base_headers: &HeaderMap,
    target_path: &Path,
    clip: &ClipConfig,
) -> Result<Option<f64>, String> {
    let ClipRangeContext {
        store,
        request,
        task_id,
        cancellation_token,
        progress: progress_cfg,
    } = ctx;
    if cancellation_token.is_cancelled() {
        return Err(resolve_cancelled_control_error(store, task_id).await);
    }

    // 若上一次在 FFmpeg 剪辑阶段暂停并保留了完整的时间片临时流与标记，直接复用跳过重复下载
    if let Some(cached_offset) = read_clip_ready_marker_async(target_path, clip).await {
        if let Some(cfg) = progress_cfg {
            let cached_size = tokio_fs::metadata(target_path)
                .await
                .ok()
                .map(|m| m.len())
                .unwrap_or(0);
            emit_clip_range_progress(store, cfg, cached_size, cached_size.max(1), None);
        }
        return Ok(Some(cached_offset));
    }

    // 第一步：拉取开头 128 KB 探测 ftyp + moov + sidx（对超长视频自动扩展到 512 KB）
    let mut plan = None;
    for probe_end in [131_071_u64, 524_287_u64] {
        let mut req_headers = base_headers.clone();
        req_headers.insert(
            RANGE,
            HeaderValue::from_str(&format!("bytes=0-{probe_end}"))
                .map_err(|err| format!("构造 Range 请求头失败: {err}"))?,
        );
        let mut resp = tokio::select! {
            _ = cancellation_token.cancelled() => {
                return Err(resolve_cancelled_control_error(store, task_id).await);
            }
            res = client.get(url).headers(req_headers).send() => {
                res.map_err(|err| format!("探测时间片索引失败: {err}"))?
            }
        };
        if resp.status() != StatusCode::PARTIAL_CONTENT {
            // 服务端不支持 Range（例如返回 200 OK 全量文件）时绝不读入内存，安全回退常规下载
            if resp.status().is_success() {
                return Ok(None);
            }
            return Err(format!("探测时间片索引响应异常: {}", resp.status()));
        }

        let max_probe_len = (probe_end + 1) as usize;
        let mut head_bytes = Vec::with_capacity(max_probe_len.min(131_072));
        loop {
            let next_chunk = tokio::select! {
                _ = cancellation_token.cancelled() => {
                    return Err(resolve_cancelled_control_error(store, task_id).await);
                }
                chunk = resp.chunk() => {
                    chunk.map_err(|err| format!("读取时间片索引失败: {err}"))?
                }
            };
            let Some(chunk) = next_chunk else {
                break;
            };
            let remaining = max_probe_len.saturating_sub(head_bytes.len());
            if remaining == 0 {
                break;
            }
            if chunk.len() > remaining {
                head_bytes.extend_from_slice(&chunk[..remaining]);
                break;
            }
            head_bytes.extend_from_slice(&chunk);
        }

        if let Some(parsed) = parse_fmp4_sidx_clip_plan(&head_bytes, clip.start, clip.end) {
            plan = Some(parsed);
            break;
        }
        if head_bytes.len() < max_probe_len {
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
    // 大于 4 MiB 且允许并发时自动启用多连接并发 Range 分片（每片 2 MiB、上限 6 路并发，尊重用户 concurrent_fragments 与限速设置）
    const CONCURRENT_CLIP_THRESHOLD: u64 = 4 * 1024 * 1024;
    const CONCURRENT_CLIP_PART_SIZE: u64 = 2 * 1024 * 1024;
    const CONCURRENT_CLIP_MAX_WORKERS: usize = 6;

    let configured_workers =
        resolve_clip_range_workers(request.concurrent_fragments, CONCURRENT_CLIP_MAX_WORKERS);
    let speed_limit_bps = Arc::new(AtomicU64::new(
        resolve_runtime_speed_limit_bytes_per_second(store, request)
            .await
            .unwrap_or(0),
    ));
    let rate_limiter = Arc::new(AsyncMutex::new(Instant::now()));

    let stage_total_bytes = plan
        .media_byte_end_inclusive
        .saturating_sub(plan.media_byte_start)
        .saturating_add(1);

    let mut target_guard = TempFilesGuard::new();
    target_guard.track(target_path);

    let mut file = tokio_fs::File::create(target_path)
        .await
        .map_err(|err| format!("创建临时时间片文件失败: {err}"))?;
    file.write_all(&plan.init_header_bytes)
        .await
        .map_err(|err| format!("写入时间片头部失败: {err}"))?;

    let started_at = Instant::now();
    if let Some(cfg) = progress_cfg {
        emit_clip_range_progress(store, cfg, 0, stage_total_bytes, None);
    }

    if stage_total_bytes > CONCURRENT_CLIP_THRESHOLD && configured_workers > 1 {
        let header_len = plan.init_header_bytes.len() as u64;
        file.set_len(header_len.saturating_add(stage_total_bytes))
            .await
            .map_err(|err| format!("预分配时间片临时文件失败: {err}"))?;
        let shared_file = Arc::new(AsyncMutex::new(file));
        let downloaded_counter = Arc::new(AtomicU64::new(0));
        let semaphore = Arc::new(Semaphore::new(configured_workers));
        let local_cancel = cancellation_token.child_token();

        let mut ranges = Vec::new();
        let mut cursor = plan.media_byte_start;
        while cursor <= plan.media_byte_end_inclusive {
            let part_end = cursor
                .saturating_add(CONCURRENT_CLIP_PART_SIZE - 1)
                .min(plan.media_byte_end_inclusive);
            let file_offset = header_len.saturating_add(cursor - plan.media_byte_start);
            ranges.push((cursor, part_end, file_offset));
            cursor = part_end.saturating_add(1);
        }

        let mut join_set = tokio::task::JoinSet::new();
        for (part_start, part_end, file_offset) in ranges {
            let sem_cloned = semaphore.clone();
            let client_cloned = client.clone();
            let url_owned = url.to_string();
            let headers_cloned = base_headers.clone();
            let file_cloned = shared_file.clone();
            let counter_cloned = downloaded_counter.clone();
            let cancel_cloned = local_cancel.clone();
            let limiter_cloned = rate_limiter.clone();
            let speed_limit_cloned = speed_limit_bps.clone();

            join_set.spawn(async move {
                let _permit = tokio::select! {
                    _ = cancel_cloned.cancelled() => return Err("cancelled".to_string()),
                    p = sem_cloned.acquire_owned() => {
                        p.map_err(|_| "获取时间片并发槽位失败".to_string())?
                    }
                };
                let expected_len = (part_end - part_start + 1) as usize;
                let mut last_err = String::new();
                for attempt in 0..3_u8 {
                    let mut req_headers = headers_cloned.clone();
                    req_headers.insert(
                        RANGE,
                        HeaderValue::from_str(&format!("bytes={part_start}-{part_end}"))
                            .map_err(|err| format!("构造并发分片 Range 失败: {err}"))?,
                    );
                    let resp_res = tokio::select! {
                        _ = cancel_cloned.cancelled() => return Err("cancelled".to_string()),
                        res = client_cloned.get(&url_owned).headers(req_headers).send() => {
                            res.map_err(|err| format!("下载时间片并发分片失败: {err}"))
                        }
                    };
                    let mut resp = match resp_res {
                        Ok(r) => r,
                        Err(err) => {
                            last_err = err;
                            if attempt < 2 {
                                tokio::time::sleep(Duration::from_millis(200 * (attempt as u64 + 1))).await;
                                continue;
                            }
                            return Err(last_err);
                        }
                    };
                    if resp.status() != StatusCode::PARTIAL_CONTENT {
                        last_err = format!("下载时间片并发分片响应异常: {}", resp.status());
                        if attempt < 2 && resp.status().is_server_error() {
                            tokio::time::sleep(Duration::from_millis(200 * (attempt as u64 + 1))).await;
                            continue;
                        }
                        return Err(last_err);
                    }
                    let mut buf = Vec::with_capacity(expected_len);
                    let mut chunk_read_failed = None::<String>;
                    loop {
                        let next_chunk = tokio::select! {
                            _ = cancel_cloned.cancelled() => return Err("cancelled".to_string()),
                            chunk = resp.chunk() => {
                                chunk.map_err(|err| format!("读取时间片并发分片失败: {err}"))
                            }
                        };
                        match next_chunk {
                            Ok(Some(chunk)) => {
                                if buf.len().saturating_add(chunk.len()) > expected_len {
                                    counter_cloned.fetch_sub(buf.len() as u64, Ordering::Relaxed);
                                    chunk_read_failed = Some(format!(
                                        "时间片并发分片响应超长: 预期 {expected_len} 字节，实际超过 {} 字节",
                                        buf.len().saturating_add(chunk.len())
                                    ));
                                    break;
                                }
                                buf.extend_from_slice(&chunk);
                                counter_cloned.fetch_add(chunk.len() as u64, Ordering::Relaxed);
                                if let Err(err) = throttle_clip_range_bytes(
                                    &limiter_cloned,
                                    &speed_limit_cloned,
                                    chunk.len(),
                                    &cancel_cloned,
                                )
                                .await
                                {
                                    return Err(err);
                                }
                            }
                            Ok(None) => break,
                            Err(err) => {
                                // 回滚本次失败尝试已计入的字节数，避免重试时进度虚高
                                counter_cloned.fetch_sub(buf.len() as u64, Ordering::Relaxed);
                                chunk_read_failed = Some(err);
                                break;
                            }
                        }
                    }
                    if chunk_read_failed.is_none() && buf.len() != expected_len {
                        counter_cloned.fetch_sub(buf.len() as u64, Ordering::Relaxed);
                        chunk_read_failed = Some(format!(
                            "时间片并发分片字节不完整: 预期 {expected_len} 字节，实际 {} 字节",
                            buf.len()
                        ));
                    }
                    if let Some(err) = chunk_read_failed {
                        last_err = err;
                        if attempt < 2 {
                            tokio::time::sleep(Duration::from_millis(200 * (attempt as u64 + 1))).await;
                            continue;
                        }
                        return Err(last_err);
                    }
                    let mut f = file_cloned.lock().await;
                    f.seek(std::io::SeekFrom::Start(file_offset))
                        .await
                        .map_err(|err| format!("定位时间片文件偏移失败: {err}"))?;
                    f.write_all(&buf)
                        .await
                        .map_err(|err| format!("写入时间片并发分片失败: {err}"))?;
                    return Ok::<(), String>(());
                }
                Err(last_err)
            });
        }

        let mut tick = tokio::time::interval(Duration::from_millis(150));
        while !join_set.is_empty() {
            tokio::select! {
                _ = cancellation_token.cancelled() => {
                    local_cancel.cancel();
                    join_set.abort_all();
                    return Err(resolve_cancelled_control_error(store, task_id).await);
                }
                _ = tick.tick() => {
                    let latest_limit = resolve_runtime_speed_limit_bytes_per_second(store, request)
                        .await
                        .unwrap_or(0);
                    speed_limit_bps.store(latest_limit, Ordering::Relaxed);
                    if let Some(cfg) = progress_cfg {
                        let done = downloaded_counter.load(Ordering::Relaxed);
                        let secs = started_at.elapsed().as_secs_f64().max(0.05);
                        let bps = (done as f64 / secs) as u64;
                        let speed = Some(format!("{}/s", format_download_speed_bytes(bps)));
                        emit_clip_range_progress(store, cfg, done, stage_total_bytes, speed);
                    }
                }
                joined = join_set.join_next() => {
                    if let Some(res) = joined {
                        match res {
                            Ok(Ok(())) => {}
                            Ok(Err(err)) => {
                                local_cancel.cancel();
                                join_set.abort_all();
                                if cancellation_token.is_cancelled() {
                                    return Err(resolve_cancelled_control_error(store, task_id).await);
                                }
                                return Err(err);
                            }
                            Err(err) => {
                                local_cancel.cancel();
                                join_set.abort_all();
                                return Err(format!("并发时间片任务异常终止: {err}"));
                            }
                        }
                    }
                }
            }
        }

        {
            let mut f = shared_file.lock().await;
            f.flush()
                .await
                .map_err(|err| format!("刷新时间片临时文件失败: {err}"))?;
        }
        if let Some(cfg) = progress_cfg {
            let done = downloaded_counter.load(Ordering::Relaxed);
            let secs = started_at.elapsed().as_secs_f64().max(0.05);
            let bps = (done as f64 / secs) as u64;
            let speed = Some(format!("{}/s", format_download_speed_bytes(bps)));
            emit_clip_range_progress(store, cfg, stage_total_bytes, stage_total_bytes, speed);
        }
    } else {
        let mut media_headers = base_headers.clone();
        media_headers.insert(
            RANGE,
            HeaderValue::from_str(&format!(
                "bytes={}-{}",
                plan.media_byte_start, plan.media_byte_end_inclusive
            ))
            .map_err(|err| format!("构造媒体分片 Range 失败: {err}"))?,
        );
        let mut media_resp = tokio::select! {
            _ = cancellation_token.cancelled() => {
                return Err(resolve_cancelled_control_error(store, task_id).await);
            }
            res = client.get(url).headers(media_headers).send() => {
                res.map_err(|err| format!("下载时间片媒体数据失败: {err}"))?
            }
        };
        if media_resp.status() != StatusCode::PARTIAL_CONTENT {
            if media_resp.status().is_success() {
                return Ok(None);
            }
            return Err(format!(
                "下载时间片媒体数据响应异常: {}",
                media_resp.status()
            ));
        }

        let mut downloaded_in_stage = 0_u64;
        let mut last_emit = Instant::now() - Duration::from_secs(1);
        let mut last_limit_refresh = Instant::now();
        loop {
            let next_chunk = tokio::select! {
                _ = cancellation_token.cancelled() => {
                    drop(file);
                    return Err(resolve_cancelled_control_error(store, task_id).await);
                }
                chunk = media_resp.chunk() => {
                    chunk.map_err(|err| format!("读取时间片媒体分片失败: {err}"))?
                }
            };
            let Some(chunk) = next_chunk else {
                break;
            };
            if downloaded_in_stage.saturating_add(chunk.len() as u64) > stage_total_bytes {
                drop(file);
                return Err(format!(
                    "时间片媒体数据响应超长: 预期 {stage_total_bytes} 字节，实际超过 {} 字节",
                    downloaded_in_stage.saturating_add(chunk.len() as u64)
                ));
            }
            file.write_all(&chunk)
                .await
                .map_err(|err| format!("写入时间片媒体分片失败: {err}"))?;
            downloaded_in_stage = downloaded_in_stage.saturating_add(chunk.len() as u64);
            if last_limit_refresh.elapsed() >= Duration::from_millis(150) {
                last_limit_refresh = Instant::now();
                let latest_limit = resolve_runtime_speed_limit_bytes_per_second(store, request)
                    .await
                    .unwrap_or(0);
                speed_limit_bps.store(latest_limit, Ordering::Relaxed);
            }
            if throttle_clip_range_bytes(
                &rate_limiter,
                &speed_limit_bps,
                chunk.len(),
                cancellation_token,
            )
            .await
            .is_err()
            {
                drop(file);
                return Err(resolve_cancelled_control_error(store, task_id).await);
            }
            if let Some(cfg) = progress_cfg {
                if last_emit.elapsed() >= Duration::from_millis(150) {
                    last_emit = Instant::now();
                    let secs = started_at.elapsed().as_secs_f64().max(0.05);
                    let bps = (downloaded_in_stage as f64 / secs) as u64;
                    let speed = Some(format!("{}/s", format_download_speed_bytes(bps)));
                    emit_clip_range_progress(store, cfg, downloaded_in_stage, stage_total_bytes, speed);
                }
            }
        }
        if downloaded_in_stage != stage_total_bytes {
            drop(file);
            return Err(format!(
                "时间片媒体数据不完整: 预期 {stage_total_bytes} 字节，实际 {downloaded_in_stage} 字节"
            ));
        }
        file.flush()
            .await
            .map_err(|err| format!("刷新时间片临时文件失败: {err}"))?;
        if let Some(cfg) = progress_cfg {
            let secs = started_at.elapsed().as_secs_f64().max(0.05);
            let bps = (downloaded_in_stage as f64 / secs) as u64;
            let speed = Some(format!("{}/s", format_download_speed_bytes(bps)));
            emit_clip_range_progress(store, cfg, stage_total_bytes, stage_total_bytes, speed);
        }
    }
    target_guard.disarm();
    write_clip_ready_marker_async(target_path, plan.segment_start_seconds, clip).await;

    Ok(Some(plan.segment_start_seconds))
}

/// 纯 Rust 通过 HTTP Range 拉取 B 站 DASH `.m4s` 的指定时间片到本地文件。
pub(in crate::app) async fn try_download_bili_fmp4_clip_range_async(
    ctx: ClipRangeContext<'_>,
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

    try_download_http_fmp4_clip_range_async(ctx, &client, url, &headers, target_path, clip).await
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
    if hardware_accel
        .map(str::trim)
        .is_some_and(|v| v.eq_ignore_ascii_case("disabled"))
    {
        return None;
    }
    let accel = normalize_hardware_accel(hardware_accel);
    let allow_auto_windows_gpu = matches!(
        accel,
        Some("auto") | Some("d3d11va") | Some("dxva2") | None
    );
    // 按用户指定优先，其次默认自动按平台可用 10-bit HEVC 硬编选择；绝不使用 8-bit libx264 压 HDR10
    if matches!(accel, Some("videotoolbox") | Some("auto") | None)
        && caps.has_hevc_videotoolbox
        && !is_hw_encoder_blacklisted("hevc_videotoolbox")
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
    if (accel == Some("cuda") || allow_auto_windows_gpu)
        && caps.has_hevc_nvenc
        && !is_hw_encoder_blacklisted("hevc_nvenc")
    {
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
    if (accel == Some("qsv") || allow_auto_windows_gpu)
        && caps.has_hevc_qsv
        && !is_hw_encoder_blacklisted("hevc_qsv")
    {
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
    if allow_auto_windows_gpu
        && caps.has_hevc_amf
        && !is_hw_encoder_blacklisted("hevc_amf")
    {
        return Some(vec![
            "-c:v".to_string(),
            "hevc_amf".to_string(),
            "-profile:v".to_string(),
            "main10".to_string(),
            "-pix_fmt".to_string(),
            "p010le".to_string(),
            "-rc".to_string(),
            "cqp".to_string(),
            "-qp_i".to_string(),
            "20".to_string(),
            "-qp_p".to_string(),
            "20".to_string(),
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

    // HDR10 / HLG：仅允许 10-bit HEVC 硬编，无 10-bit 硬编或用户禁用硬编时返回 None 自动切回无损流拷贝保护画质
    if is_hdr {
        if force_software {
            return None;
        }
        return resolve_precise_hdr_encoder_args(caps, hardware_accel);
    }

    if target_ext == "webm" {
        if caps.has_libvpx_vp9 {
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
        // WebM 容器不支持 H.264，精简版 FFmpeg 无 libvpx-vp9 时直接回退无损拷贝，避免先报错再降级
        return None;
    }

    let hw_explicitly_disabled = hardware_accel
        .map(str::trim)
        .is_some_and(|v| v.eq_ignore_ascii_case("disabled"));
    if !force_software && !hw_explicitly_disabled {
        match normalize_hardware_accel(hardware_accel) {
            Some("cuda") if caps.has_h264_nvenc && !is_hw_encoder_blacklisted("h264_nvenc") => {
                return Some(vec![
                    "-c:v".to_string(),
                    "h264_nvenc".to_string(),
                    "-preset".to_string(),
                    "p4".to_string(),
                    "-cq".to_string(),
                    "20".to_string(),
                    "-pix_fmt".to_string(),
                    "yuv420p".to_string(),
                ]);
            }
            Some("qsv") if caps.has_h264_qsv && !is_hw_encoder_blacklisted("h264_qsv") => {
                return Some(vec![
                    "-c:v".to_string(),
                    "h264_qsv".to_string(),
                    "-preset".to_string(),
                    "veryfast".to_string(),
                    "-global_quality".to_string(),
                    "20".to_string(),
                    "-pix_fmt".to_string(),
                    "nv12".to_string(),
                ]);
            }
            Some("videotoolbox")
                if caps.has_h264_videotoolbox && !is_hw_encoder_blacklisted("h264_videotoolbox") =>
            {
                return Some(vec![
                    "-c:v".to_string(),
                    "h264_videotoolbox".to_string(),
                    "-q:v".to_string(),
                    "65".to_string(),
                ]);
            }
            Some("auto") | Some("d3d11va") | Some("dxva2") | None => {
                if caps.has_h264_videotoolbox && !is_hw_encoder_blacklisted("h264_videotoolbox") {
                    return Some(vec![
                        "-c:v".to_string(),
                        "h264_videotoolbox".to_string(),
                        "-q:v".to_string(),
                        "65".to_string(),
                    ]);
                }
                if caps.has_h264_nvenc && !is_hw_encoder_blacklisted("h264_nvenc") {
                    return Some(vec![
                        "-c:v".to_string(),
                        "h264_nvenc".to_string(),
                        "-preset".to_string(),
                        "p4".to_string(),
                        "-cq".to_string(),
                        "20".to_string(),
                        "-pix_fmt".to_string(),
                        "yuv420p".to_string(),
                    ]);
                }
                if caps.has_h264_qsv && !is_hw_encoder_blacklisted("h264_qsv") {
                    return Some(vec![
                        "-c:v".to_string(),
                        "h264_qsv".to_string(),
                        "-preset".to_string(),
                        "veryfast".to_string(),
                        "-global_quality".to_string(),
                        "20".to_string(),
                        "-pix_fmt".to_string(),
                        "nv12".to_string(),
                    ]);
                }
                if caps.has_h264_amf && !is_hw_encoder_blacklisted("h264_amf") {
                    return Some(vec![
                        "-c:v".to_string(),
                        "h264_amf".to_string(),
                        "-quality".to_string(),
                        "quality".to_string(),
                        "-rc".to_string(),
                        "cqp".to_string(),
                        "-qp_i".to_string(),
                        "20".to_string(),
                        "-qp_p".to_string(),
                        "20".to_string(),
                        "-pix_fmt".to_string(),
                        "yuv420p".to_string(),
                    ]);
                }
                if caps.has_h264_mf && !is_hw_encoder_blacklisted("h264_mf") {
                    return Some(vec![
                        "-c:v".to_string(),
                        "h264_mf".to_string(),
                        "-hw_encoding".to_string(),
                        "1".to_string(),
                        "-rate_control".to_string(),
                        "quality".to_string(),
                        "-quality".to_string(),
                        "75".to_string(),
                        "-pix_fmt".to_string(),
                        "nv12".to_string(),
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

/// 本地时间片裁剪的输入输出路径与偏移配置。
#[derive(Debug, Clone, Copy)]
pub(in crate::app) struct LocalClipInputs<'a> {
    pub(in crate::app) video_path: Option<&'a Path>,
    pub(in crate::app) video_offset_secs: f64,
    pub(in crate::app) audio_path: Option<&'a Path>,
    pub(in crate::app) audio_offset_secs: f64,
    pub(in crate::app) output_path: &'a Path,
}

/// 构建本地 FFmpeg 时间片命令的可选策略参数。
#[derive(Debug, Clone, Copy, Default)]
pub(in crate::app) struct LocalClipBuildOptions<'a> {
    pub(in crate::app) caps: FfmpegCapabilities,
    pub(in crate::app) probe_info: Option<&'a MediaProbeInfo>,
    pub(in crate::app) hardware_accel: Option<&'a str>,
    pub(in crate::app) force_software_video: bool,
    pub(in crate::app) force_copy_video: bool,
    pub(in crate::app) transcode_audio_for_fast_fallback: bool,
    /// 极速/无损拷贝模式下，通过 `ffprobe` 探测到的视频最近关键帧对应的绝对起始时间（秒）。
    /// 用于将分离音频流的 `-ss` 与输出 `-t` 对齐到关键帧起点，消除开头静音与结尾被截断问题。
    pub(in crate::app) aligned_copy_start: Option<f64>,
}

/// 构建本地文件 FFmpeg 时间片裁剪参数（完全不依赖网络协议，100% 兼容精简版 FFmpeg）。
pub(in crate::app) fn build_ffmpeg_local_clip_args(
    inputs: LocalClipInputs<'_>,
    clip: &ClipConfig,
    options: LocalClipBuildOptions<'_>,
) -> (Vec<String>, bool) {
    let LocalClipInputs {
        video_path,
        video_offset_secs,
        audio_path,
        audio_offset_secs,
        output_path,
    } = inputs;
    let LocalClipBuildOptions {
        caps,
        probe_info,
        hardware_accel,
        force_software_video,
        force_copy_video,
        transcode_audio_for_fast_fallback,
        aligned_copy_start,
    } = options;

    let target_ext = output_path
        .extension()
        .and_then(|value| value.to_str())
        .map(|value| value.to_ascii_lowercase())
        .unwrap_or_else(|| "mp4".to_string());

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

    // 极速/无损流拷贝模式下，若已探测到视频目标起点前的真实关键帧时间 eff_start：
    // 1) 音频流同步从 eff_start 起切，消除双流分离拷贝时前 1~5s 无声；
    // 2) 输出时长扩展为 clip.end - eff_start，防止关键帧前移导致结尾 1~5s 被截断。
    let effective_copy_start = if !effective_precise_video && video_path.is_some() {
        aligned_copy_start.filter(|s| s.is_finite() && *s >= 0.0 && *s < clip.start)
    } else {
        None
    };
    let duration = match effective_copy_start {
        Some(eff_start) => (clip.end - eff_start).max(clip.duration()),
        None => clip.duration(),
    };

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
    let audio_seek_target = effective_copy_start.unwrap_or(clip.start);
    let audio_rel_start = (audio_seek_target - audio_offset_secs).max(0.0);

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

async fn probe_nearest_keyframe_effective_start_async(
    video_path: Option<&Path>,
    v_probed_start: Option<f64>,
    effective_video_offset: f64,
    clip_start: f64,
) -> Option<f64> {
    let v_path = video_path?;
    let target_pts = if v_probed_start.unwrap_or(0.0) <= 0.1 && effective_video_offset > 0.1 {
        (clip_start - effective_video_offset).max(0.0)
    } else {
        clip_start
    };
    let kf_pts = probe_nearest_keyframe_pts_before_async(v_path, target_pts).await?;
    let true_lead_in = (target_pts - kf_pts).max(0.0);
    if !true_lead_in.is_finite() || true_lead_in > 15.0 {
        return None;
    }
    Some((clip_start - true_lead_in).max(0.0))
}

fn calibrated_window_from_eff_start(
    eff_start: Option<f64>,
    clip: &ClipConfig,
) -> Option<(f64, f64)> {
    if clip.subtitle_danmaku_mode != ClipAssetMode::Clip {
        return None;
    }
    eff_start.map(|start| (start, clip.end))
}

/// 使用本地 FFmpeg 对本地音视频文件执行时间片裁剪并实时上报进度。
pub(in crate::app) async fn run_ffmpeg_local_clip_with_progress(
    app: &AppHandle,
    store: &DownloadStore,
    task: &DownloadTask,
    request: &DownloadRequest,
    inputs: LocalClipInputs<'_>,
    clip: &ClipConfig,
    stage_range: (f64, f64),
) -> Result<LocalClipOutcome, String> {
    let LocalClipInputs {
        video_path,
        video_offset_secs,
        audio_path,
        audio_offset_secs,
        output_path,
    } = inputs;
    let (stage_start, stage_end) = stage_range;

    emit_internal_ffmpeg_progress(
        app,
        store,
        task,
        stage_start,
        None,
        None,
        "正在分析编码...".to_string(),
        None,
    );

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

    let effective_inputs = LocalClipInputs {
        video_path,
        video_offset_secs: effective_video_offset,
        audio_path,
        audio_offset_secs: effective_audio_offset,
        output_path,
    };

    let probe_info = merge_probe_info(v_probe, a_probe);
    let is_hdr = probe_info.as_ref().is_some_and(|p| p.is_hdr);
    let is_dolby_vision = probe_info.as_ref().is_some_and(|p| p.is_dolby_vision);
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

    let primary_will_copy_video = video_path.is_some()
        && (!clip.precise
            || is_dolby_vision
            || resolve_precise_video_encoder_args(
                caps,
                is_hdr,
                request.hardware_accel.as_deref(),
                &output_path
                    .extension()
                    .and_then(|v| v.to_str())
                    .map(|v| v.to_ascii_lowercase())
                    .unwrap_or_else(|| "mp4".to_string()),
                false,
            )
            .is_none());

    // 若最终走无损关键帧裁剪（极速模式或因 DOVI/HDR/WebM/精简版 FFmpeg 降级），
    // 提前用 ffprobe 探测目标起点前最近关键帧 PTS，同时用于：
    // 1) 双流分离拷贝时音频 -ss 与输出 -t 对齐（消除开头静音与结尾被截断）；
    // 2) 字幕/弹幕零误差时间窗校准。
    let mut probed_copy_eff_start = if primary_will_copy_video {
        probe_nearest_keyframe_effective_start_async(
            video_path,
            v_probed_start,
            effective_video_offset,
            clip.start,
        )
        .await
    } else {
        None
    };

    let (primary_args, degraded_to_copy) = build_ffmpeg_local_clip_args(
        effective_inputs,
        clip,
        LocalClipBuildOptions {
            caps,
            probe_info: probe_info.as_ref(),
            hardware_accel: request.hardware_accel.as_deref(),
            force_software_video: false,
            force_copy_video: false,
            transcode_audio_for_fast_fallback: false,
            aligned_copy_start: probed_copy_eff_start,
        },
    );
    let primary_video_encoder = primary_args
        .windows(2)
        .find(|w| w[0] == "-c:v")
        .map(|w| w[1].clone());
    let primary_used_hw_encoder = clip.precise
        && !degraded_to_copy
        && !primary_args.iter().any(|arg| arg == "libx264" || arg == "libvpx-vp9");
    let primary_used_nvenc = primary_video_encoder.as_deref() == Some("h264_nvenc");
    let primary_used_qsv = primary_video_encoder.as_deref() == Some("h264_qsv");
    let primary_used_mf = primary_video_encoder.as_deref() == Some("h264_mf");
    let mode_label: &'static str = if clip.precise && !degraded_to_copy {
        match primary_video_encoder.as_deref() {
            Some("h264_nvenc" | "hevc_nvenc") => "精准剪辑 (NVENC)",
            Some("h264_amf" | "hevc_amf") => "精准剪辑 (AMF)",
            Some("h264_qsv" | "hevc_qsv") => "精准剪辑 (QSV)",
            Some("h264_videotoolbox" | "hevc_videotoolbox") => "精准剪辑 (VideoToolbox)",
            Some("h264_mf") => "精准剪辑 (核显MF)",
            Some("libx264") => "精准剪辑 (CPU)",
            _ => "精准剪辑",
        }
    } else {
        "极速剪辑"
    };
    append_bili_merge_debug_log(
        task,
        format!(
            "local clip start: mode={mode_label} encoder={:?} precise={} degraded_to_copy={} is_hdr={is_hdr} v_offset={effective_video_offset:.3} a_offset={effective_audio_offset:.3} clip={:.3}..{:.3} caps={{nvenc:{},amf:{},mf:{},x264:{}}}",
            primary_video_encoder, clip.precise, degraded_to_copy, clip.start, clip.end,
            caps.has_h264_nvenc, caps.has_h264_amf, caps.has_h264_mf, caps.has_libx264
        ),
    );

    let keyframe_calibrated_window = if !clip.precise || degraded_to_copy {
        calibrated_window_from_eff_start(probed_copy_eff_start, clip)
    } else {
        None
    };

    match run_single_ffmpeg_clip_attempt(
        app,
        store,
        task,
        SingleClipAttemptParams {
            args: primary_args,
            output_path,
            clip,
            stage_label: mode_label,
            stage_start,
            stage_end,
        },
    )
    .await
    {
        Ok(()) => Ok(LocalClipOutcome {
            output_path: output_path.to_path_buf(),
            degraded_to_copy,
            calibrated_subtitle_window: keyframe_calibrated_window,
        }),
        Err(first_err) => {
            if is_clip_control_error(&first_err) {
                return Err(first_err);
            }

            if primary_used_hw_encoder {
                if let Some(enc) = primary_video_encoder.as_deref() {
                    record_hw_encoder_unavailable_if_device_missing(enc, &first_err);
                }
            }

            // HDR 10-bit 硬编在自动模式下顺延尝试 hevc_qsv -> hevc_amf，全部不可用时再平滑降级为纯无损 -c copy（绝不掉进 8-bit libx264）
            if clip.precise && is_hdr && video_path.is_some() && !degraded_to_copy {
                let primary_used_hevc_nvenc = primary_video_encoder.as_deref() == Some("hevc_nvenc");
                let primary_used_hevc_qsv = primary_video_encoder.as_deref() == Some("hevc_qsv");

                if primary_used_hevc_nvenc
                    && caps.has_hevc_qsv
                    && !is_hw_encoder_blacklisted("hevc_qsv")
                {
                    append_bili_merge_debug_log(
                        task,
                        format!("HDR hevc_nvenc failed ({first_err}), trying Intel hevc_qsv"),
                    );
                    let hdr_qsv_caps = FfmpegCapabilities {
                        has_hevc_nvenc: false,
                        ..caps
                    };
                    let (hdr_qsv_args, _) = build_ffmpeg_local_clip_args(
                        effective_inputs,
                        clip,
                        LocalClipBuildOptions {
                            caps: hdr_qsv_caps,
                            probe_info: probe_info.as_ref(),
                            hardware_accel: None,
                            force_software_video: false,
                            force_copy_video: false,
                            transcode_audio_for_fast_fallback: false,
                            aligned_copy_start: None,
                        },
                    );
                    match run_single_ffmpeg_clip_attempt(
                        app,
                        store,
                        task,
                        SingleClipAttemptParams {
                            args: hdr_qsv_args,
                            output_path,
                            clip,
                            stage_label: "精准剪辑 (QSV)",
                            stage_start,
                            stage_end,
                        },
                    )
                    .await
                    {
                        Ok(()) => {
                            return Ok(LocalClipOutcome {
                                output_path: output_path.to_path_buf(),
                                degraded_to_copy: false,
                                calibrated_subtitle_window: None,
                            });
                        }
                        Err(err) if is_clip_control_error(&err) => return Err(err),
                        Err(err) => {
                            record_hw_encoder_unavailable_if_device_missing("hevc_qsv", &err);
                        }
                    }
                }

                if (primary_used_hevc_nvenc || primary_used_hevc_qsv)
                    && caps.has_hevc_amf
                    && !is_hw_encoder_blacklisted("hevc_amf")
                {
                    append_bili_merge_debug_log(
                        task,
                        format!("HDR hw encoder failed ({first_err}), trying AMD hevc_amf"),
                    );
                    let hdr_amf_caps = FfmpegCapabilities {
                        has_hevc_nvenc: false,
                        has_hevc_qsv: false,
                        ..caps
                    };
                    let (hdr_amf_args, _) = build_ffmpeg_local_clip_args(
                        effective_inputs,
                        clip,
                        LocalClipBuildOptions {
                            caps: hdr_amf_caps,
                            probe_info: probe_info.as_ref(),
                            hardware_accel: None,
                            force_software_video: false,
                            force_copy_video: false,
                            transcode_audio_for_fast_fallback: false,
                            aligned_copy_start: None,
                        },
                    );
                    match run_single_ffmpeg_clip_attempt(
                        app,
                        store,
                        task,
                        SingleClipAttemptParams {
                            args: hdr_amf_args,
                            output_path,
                            clip,
                            stage_label: "精准剪辑 (AMF)",
                            stage_start,
                            stage_end,
                        },
                    )
                    .await
                    {
                        Ok(()) => {
                            return Ok(LocalClipOutcome {
                                output_path: output_path.to_path_buf(),
                                degraded_to_copy: false,
                                calibrated_subtitle_window: None,
                            });
                        }
                        Err(err) if is_clip_control_error(&err) => return Err(err),
                        Err(err) => {
                            record_hw_encoder_unavailable_if_device_missing("hevc_amf", &err);
                        }
                    }
                }

                append_bili_merge_debug_log(
                    task,
                    format!("HDR 10-bit hw encoder failed at runtime ({first_err}), falling back to lossless copy"),
                );
                if probed_copy_eff_start.is_none() {
                    probed_copy_eff_start = probe_nearest_keyframe_effective_start_async(
                        video_path,
                        v_probed_start,
                        effective_video_offset,
                        clip.start,
                    )
                    .await;
                }
                let (hdr_copy_args, _) = build_ffmpeg_local_clip_args(
                    effective_inputs,
                    clip,
                    LocalClipBuildOptions {
                        caps,
                        probe_info: probe_info.as_ref(),
                        hardware_accel: None,
                        force_software_video: true,
                        force_copy_video: true,
                        transcode_audio_for_fast_fallback: false,
                        aligned_copy_start: probed_copy_eff_start,
                    },
                );
                match run_single_ffmpeg_clip_attempt(
                    app,
                    store,
                    task,
                    SingleClipAttemptParams {
                        args: hdr_copy_args,
                        output_path,
                        clip,
                        stage_label: "极速剪辑",
                        stage_start,
                        stage_end,
                    },
                )
                .await
                {
                    Ok(()) => {
                        return Ok(LocalClipOutcome {
                            output_path: output_path.to_path_buf(),
                            degraded_to_copy: true,
                            calibrated_subtitle_window: calibrated_window_from_eff_start(
                                probed_copy_eff_start,
                                clip,
                            ),
                        });
                    }
                    Err(err) if is_clip_control_error(&err) => return Err(err),
                    Err(_) => {}
                }
            }

            // 若 Windows 上 NVENC 不可用且编入了 Intel QSV (libvpl)，优先尝试 h264_qsv（Intel N5095 核显稳定 10x+）
            if clip.precise
                && !is_hdr
                && video_path.is_some()
                && primary_used_nvenc
                && !primary_used_qsv
                && caps.has_h264_qsv
                && !is_hw_encoder_blacklisted("h264_qsv")
            {
                append_bili_merge_debug_log(
                    task,
                    format!("local clip h264_nvenc failed ({first_err}), trying Intel h264_qsv"),
                );
                let qsv_caps = FfmpegCapabilities {
                    has_h264_nvenc: false,
                    ..caps
                };
                let (qsv_args, _) = build_ffmpeg_local_clip_args(
                    effective_inputs,
                    clip,
                    LocalClipBuildOptions {
                        caps: qsv_caps,
                        probe_info: probe_info.as_ref(),
                        hardware_accel: None,
                        force_software_video: false,
                        force_copy_video: false,
                        transcode_audio_for_fast_fallback: false,
                        aligned_copy_start: None,
                    },
                );
                match run_single_ffmpeg_clip_attempt(
                    app,
                    store,
                    task,
                    SingleClipAttemptParams {
                        args: qsv_args,
                        output_path,
                        clip,
                        stage_label: "精准剪辑 (QSV)",
                        stage_start,
                        stage_end,
                    },
                )
                .await
                {
                    Ok(()) => {
                        return Ok(LocalClipOutcome {
                            output_path: output_path.to_path_buf(),
                            degraded_to_copy: false,
                            calibrated_subtitle_window: None,
                        });
                    }
                    Err(qsv_err) if is_clip_control_error(&qsv_err) => return Err(qsv_err),
                    Err(qsv_err) => {
                        record_hw_encoder_unavailable_if_device_missing("h264_qsv", &qsv_err);
                    }
                }
            }

            // 若 Windows 上自动选了 NVENC/QSV 但本机是 AMD 显卡，先顺带尝试 AMF 硬编，再回退 CPU libx264
            if clip.precise
                && !is_hdr
                && video_path.is_some()
                && (primary_used_nvenc || primary_used_qsv)
                && caps.has_h264_amf
                && !is_hw_encoder_blacklisted("h264_amf")
            {
                append_bili_merge_debug_log(
                    task,
                    format!("local clip h264_nvenc failed ({first_err}), trying h264_amf"),
                );
                let amf_caps = FfmpegCapabilities {
                    has_h264_nvenc: false,
                    has_h264_qsv: false,
                    ..caps
                };
                let (amf_args, _) = build_ffmpeg_local_clip_args(
                    effective_inputs,
                    clip,
                    LocalClipBuildOptions {
                        caps: amf_caps,
                        probe_info: probe_info.as_ref(),
                        hardware_accel: None,
                        force_software_video: false,
                        force_copy_video: false,
                        transcode_audio_for_fast_fallback: false,
                        aligned_copy_start: None,
                    },
                );
                match run_single_ffmpeg_clip_attempt(
                    app,
                    store,
                    task,
                    SingleClipAttemptParams {
                        args: amf_args,
                        output_path,
                        clip,
                        stage_label: "精准剪辑 (AMF)",
                        stage_start,
                        stage_end,
                    },
                )
                .await
                {
                    Ok(()) => {
                        return Ok(LocalClipOutcome {
                            output_path: output_path.to_path_buf(),
                            degraded_to_copy: false,
                            calibrated_subtitle_window: None,
                        });
                    }
                    Err(amf_err) if is_clip_control_error(&amf_err) => return Err(amf_err),
                    Err(amf_err) => {
                        record_hw_encoder_unavailable_if_device_missing("h264_amf", &amf_err);
                    }
                }
            }

            // 若 Windows 上 NVENC/AMF 均不可用（例如 Intel N5095 等核显），自动尝试 Windows 原生 Media Foundation (h264_mf)
            // 先尝试 quality 模式，若老核显驱动不支持 quality 模式则自动尝试 u_vbr 备选，确保不落入默认 200kbps 马赛克
            if clip.precise
                && !is_hdr
                && video_path.is_some()
                && primary_used_hw_encoder
                && caps.has_h264_mf
                && !is_hw_encoder_blacklisted("h264_mf")
            {
                let mut mf_quality_failed_err = if primary_used_mf {
                    Some(first_err.clone())
                } else {
                    append_bili_merge_debug_log(
                        task,
                        format!("local clip discrete hw encoder failed ({first_err}), trying Windows h264_mf"),
                    );
                    let mf_caps = FfmpegCapabilities {
                        has_h264_nvenc: false,
                        has_h264_qsv: false,
                        has_h264_amf: false,
                        ..caps
                    };
                    let (mf_args, _) = build_ffmpeg_local_clip_args(
                        effective_inputs,
                        clip,
                        LocalClipBuildOptions {
                            caps: mf_caps,
                            probe_info: probe_info.as_ref(),
                            hardware_accel: None,
                            force_software_video: false,
                            force_copy_video: false,
                            transcode_audio_for_fast_fallback: false,
                            aligned_copy_start: None,
                        },
                    );
                    match run_single_ffmpeg_clip_attempt(
                        app,
                        store,
                        task,
                        SingleClipAttemptParams {
                            args: mf_args,
                            output_path,
                            clip,
                            stage_label: "精准剪辑 (核显MF)",
                            stage_start,
                            stage_end,
                        },
                    )
                    .await
                    {
                        Ok(()) => {
                            return Ok(LocalClipOutcome {
                                output_path: output_path.to_path_buf(),
                                degraded_to_copy: false,
                                calibrated_subtitle_window: None,
                            });
                        }
                        Err(err) if is_clip_control_error(&err) => return Err(err),
                        Err(err) => {
                            record_hw_encoder_unavailable_if_device_missing("h264_mf", &err);
                            Some(err)
                        }
                    }
                };

                if let Some(mf_err) = mf_quality_failed_err.take() {
                    if !is_hw_encoder_blacklisted("h264_mf") {
                        append_bili_merge_debug_log(
                            task,
                            format!("h264_mf quality mode failed ({mf_err}), retrying h264_mf u_vbr"),
                        );
                        let mf_caps = FfmpegCapabilities {
                            has_h264_nvenc: false,
                            has_h264_qsv: false,
                            has_h264_amf: false,
                            ..caps
                        };
                        let (mut mf_vbr_args, _) = build_ffmpeg_local_clip_args(
                            effective_inputs,
                            clip,
                            LocalClipBuildOptions {
                                caps: mf_caps,
                                probe_info: probe_info.as_ref(),
                                hardware_accel: None,
                                force_software_video: false,
                                force_copy_video: false,
                                transcode_audio_for_fast_fallback: false,
                                aligned_copy_start: None,
                            },
                        );
                        if let Some(pos) = mf_vbr_args.iter().position(|a| a == "-rate_control") {
                            if pos + 3 < mf_vbr_args.len() {
                                mf_vbr_args[pos + 1] = "u_vbr".to_string();
                                mf_vbr_args[pos + 2] = "-b:v".to_string();
                                mf_vbr_args[pos + 3] = "10M".to_string();
                            }
                        }
                        match run_single_ffmpeg_clip_attempt(
                            app,
                            store,
                            task,
                            SingleClipAttemptParams {
                                args: mf_vbr_args,
                                output_path,
                                clip,
                                stage_label: "精准剪辑 (核显MF)",
                                stage_start,
                                stage_end,
                            },
                        )
                        .await
                        {
                            Ok(()) => {
                                return Ok(LocalClipOutcome {
                                    output_path: output_path.to_path_buf(),
                                    degraded_to_copy: false,
                                    calibrated_subtitle_window: None,
                                });
                            }
                            Err(vbr_err) if is_clip_control_error(&vbr_err) => return Err(vbr_err),
                            Err(vbr_err) => {
                                record_hw_encoder_unavailable_if_device_missing("h264_mf", &vbr_err);
                            }
                        }
                    }
                }
            }

            // 若 SDR 硬件编码器失败，自动回退 CPU 软件 libx264（HDR 绝不回退 8-bit libx264，直接走无损保护）
            if clip.precise
                && !is_hdr
                && video_path.is_some()
                && !degraded_to_copy
                && primary_used_hw_encoder
                && caps.has_libx264
            {
                append_bili_merge_debug_log(
                    task,
                    format!("local clip hw encoder failed ({first_err}), falling back to libx264"),
                );
                let (sw_args, _) = build_ffmpeg_local_clip_args(
                    effective_inputs,
                    clip,
                    LocalClipBuildOptions {
                        caps,
                        probe_info: probe_info.as_ref(),
                        hardware_accel: None,
                        force_software_video: true,
                        force_copy_video: false,
                        transcode_audio_for_fast_fallback: false,
                        aligned_copy_start: None,
                    },
                );
                match run_single_ffmpeg_clip_attempt(
                    app,
                    store,
                    task,
                    SingleClipAttemptParams {
                        args: sw_args,
                        output_path,
                        clip,
                        stage_label: "精准剪辑 (CPU)",
                        stage_start,
                        stage_end,
                    },
                )
                .await
                {
                    Ok(()) => {
                        return Ok(LocalClipOutcome {
                            output_path: output_path.to_path_buf(),
                            degraded_to_copy: false,
                            calibrated_subtitle_window: None,
                        });
                    }
                    Err(err) if is_clip_control_error(&err) => return Err(err),
                    Err(_) => {}
                }
            }

            // 容器封装不兼容时：mp4/mov 尝试音频转 AAC，最后回退无损 MKV
            if video_path.is_some() {
                if probed_copy_eff_start.is_none() {
                    probed_copy_eff_start = probe_nearest_keyframe_effective_start_async(
                        video_path,
                        v_probed_start,
                        effective_video_offset,
                        clip.start,
                    )
                    .await;
                }
                let target_ext = output_path
                    .extension()
                    .and_then(|v| v.to_str())
                    .map(|v| v.to_ascii_lowercase())
                    .unwrap_or_default();
                if matches!(target_ext.as_str(), "mp4" | "mov") {
                    let (aac_args, deg) = build_ffmpeg_local_clip_args(
                        effective_inputs,
                        clip,
                        LocalClipBuildOptions {
                            caps,
                            probe_info: probe_info.as_ref(),
                            hardware_accel: None,
                            force_software_video: true,
                            force_copy_video: true,
                            transcode_audio_for_fast_fallback: true,
                            aligned_copy_start: probed_copy_eff_start,
                        },
                    );
                    match run_single_ffmpeg_clip_attempt(
                        app,
                        store,
                        task,
                        SingleClipAttemptParams {
                            args: aac_args,
                            output_path,
                            clip,
                            stage_label: "极速剪辑",
                            stage_start,
                            stage_end,
                        },
                    )
                    .await
                    {
                        Ok(()) => {
                            return Ok(LocalClipOutcome {
                                output_path: output_path.to_path_buf(),
                                degraded_to_copy: deg || clip.precise,
                                calibrated_subtitle_window: calibrated_window_from_eff_start(
                                    probed_copy_eff_start,
                                    clip,
                                ),
                            });
                        }
                        Err(err) if is_clip_control_error(&err) => return Err(err),
                        Err(_) => {}
                    }
                }
                if target_ext != "mkv" {
                    let fallback_mkv = output_path.with_extension("mkv");
                    let mkv_inputs = LocalClipInputs {
                        output_path: &fallback_mkv,
                        ..effective_inputs
                    };
                    let (mkv_args, deg) = build_ffmpeg_local_clip_args(
                        mkv_inputs,
                        clip,
                        LocalClipBuildOptions {
                            caps,
                            probe_info: probe_info.as_ref(),
                            hardware_accel: None,
                            force_software_video: true,
                            force_copy_video: true,
                            transcode_audio_for_fast_fallback: false,
                            aligned_copy_start: probed_copy_eff_start,
                        },
                    );
                    match run_single_ffmpeg_clip_attempt(
                        app,
                        store,
                        task,
                        SingleClipAttemptParams {
                            args: mkv_args,
                            output_path: &fallback_mkv,
                            clip,
                            stage_label: "极速剪辑",
                            stage_start,
                            stage_end,
                        },
                    )
                    .await
                    {
                        Ok(()) => {
                            let _ = tokio_fs::remove_file(output_path).await;
                            return Ok(LocalClipOutcome {
                                output_path: fallback_mkv,
                                degraded_to_copy: deg || clip.precise,
                                calibrated_subtitle_window: calibrated_window_from_eff_start(
                                    probed_copy_eff_start,
                                    clip,
                                ),
                            });
                        }
                        Err(err) if is_clip_control_error(&err) => return Err(err),
                        Err(_) => {}
                    }
                }
            }

            Err(first_err)
        }
    }
}

/// Windows 友好的三步安全文件替换事务：「备份 -> 替换 -> 删备份（失败自动回滚）」。
/// 避免先删原文件后因杀软/文件锁导致 `rename` 失败而永久丢失原文件。
pub(super) async fn replace_file_safely_async(
    new_file: &Path,
    target_file: &Path,
    extra_source_to_remove: Option<&Path>,
) -> Result<(), String> {
    let target_exists = tokio_fs::metadata(target_file).await.is_ok();
    let backup_path = if target_exists {
        let file_name = target_file
            .file_name()
            .map(|n| n.to_string_lossy().to_string())
            .unwrap_or_else(|| "target".to_string());
        let backup = target_file.with_file_name(format!("{file_name}.clip_bak"));
        let _ = tokio_fs::remove_file(&backup).await;
        tokio_fs::rename(target_file, &backup)
            .await
            .map_err(|err| format!("备份原输出文件失败: {err}"))?;
        Some(backup)
    } else {
        None
    };

    if let Err(err) = tokio_fs::rename(new_file, target_file).await {
        if let Some(backup) = backup_path.as_ref() {
            let _ = tokio_fs::rename(backup, target_file).await;
        }
        return Err(format!("替换时间片输出文件失败: {err}"));
    }

    if let Some(backup) = backup_path {
        let _ = tokio_fs::remove_file(backup).await;
    }
    if let Some(old_source) = extra_source_to_remove.filter(|p| *p != target_file) {
        let _ = tokio_fs::remove_file(old_source).await;
    }
    Ok(())
}

/// 在 `yt-dlp` 下载完本地文件后（精简版 FFmpeg 无网络协议时）就地执行本地时间片裁剪并安全替换原文件。
/// 若传入 `desired_output_ext`（例如音频目标格式 `mp3`），则在裁剪阶段一次性完成转码，避免先全量转码再二次有损重编码。
pub(in crate::app) async fn clip_local_single_file_in_place_async(
    app: &AppHandle,
    store: &DownloadStore,
    task: &DownloadTask,
    request: &DownloadRequest,
    hinted_path: Option<&str>,
    desired_output_ext: Option<&str>,
    clip: &ClipConfig,
) -> Result<Option<LocalClipOutcome>, String> {
    let source_path = resolve_downloaded_media_file_async(task, hinted_path).await;
    let Some(source_path) = source_path else {
        return Ok(None);
    };

    let ext = desired_output_ext
        .map(str::trim)
        .filter(|v| !v.is_empty())
        .or_else(|| source_path.extension().and_then(|v| v.to_str()))
        .unwrap_or("mp4");
    let stem = source_path
        .file_stem()
        .and_then(|v| v.to_str())
        .unwrap_or("clip");
    let temp_output = source_path.with_file_name(format!("{stem}.clip_tmp.{ext}"));
    let is_audio_only = request.media_mode == "audio";

    let mut temp_guard = TempFilesGuard::new();
    temp_guard.track(&temp_output);
    temp_guard.track(temp_output.with_extension("mkv"));

    let outcome = run_ffmpeg_local_clip_with_progress(
        app,
        store,
        task,
        request,
        LocalClipInputs {
            video_path: if is_audio_only { None } else { Some(source_path.as_path()) },
            video_offset_secs: 0.0,
            audio_path: if is_audio_only { Some(source_path.as_path()) } else { None },
            audio_offset_secs: 0.0,
            output_path: &temp_output,
        },
        clip,
        (92.0, 99.0),
    )
    .await?;

    let final_target = if outcome.output_path == temp_output {
        if desired_output_ext.is_some() {
            source_path.with_extension(ext)
        } else {
            source_path.clone()
        }
    } else {
        // 若容器回退为 mkv，则同步调整最终文件名后缀
        let final_ext = outcome
            .output_path
            .extension()
            .and_then(|v| v.to_str())
            .unwrap_or(ext);
        source_path.with_extension(final_ext)
    };

    let extra_source = (final_target != source_path).then_some(source_path.as_path());
    replace_file_safely_async(&outcome.output_path, &final_target, extra_source).await?;
    temp_guard.disarm();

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

struct SingleClipAttemptParams<'a> {
    args: Vec<String>,
    output_path: &'a Path,
    clip: &'a ClipConfig,
    stage_label: &'static str,
    stage_start: f64,
    stage_end: f64,
}

async fn run_single_ffmpeg_clip_attempt(
    app: &AppHandle,
    store: &DownloadStore,
    task: &DownloadTask,
    params: SingleClipAttemptParams<'_>,
) -> Result<(), String> {
    let SingleClipAttemptParams {
        args,
        output_path,
        clip,
        stage_label,
        stage_start,
        stage_end,
    } = params;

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
        .kill_on_drop(true)
        .spawn()
        .map_err(|err| format!("启动 ffmpeg 时间片裁剪失败: {err}"))?;

    let stdout = child.stdout.take();
    let stderr = child.stderr.take();
    let shared_child = Arc::new(AsyncMutex::new(child));
    if let Err(err) = replace_running_process(store, &task.id, shared_child.clone()).await {
        let mut guard = shared_child.lock().await;
        let _ = guard.kill().await;
        let _ = guard.wait().await;
        return Err(err);
    }
    store
        .proc_registry
        .suspendable_ffmpeg_tasks
        .lock()
        .await
        .insert(task.id.clone());

    emit_internal_ffmpeg_progress(
        app,
        store,
        task,
        stage_start,
        None,
        None,
        format!("{stage_label} 0.0%"),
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
                    let is_suspended = store
                        .proc_registry
                        .suspended_ffmpeg_pids
                        .lock()
                        .await
                        .contains_key(&task.id);
                    if is_suspended {
                        continue;
                    }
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
    store
        .proc_registry
        .suspendable_ffmpeg_tasks
        .lock()
        .await
        .remove(&task.id);
    store
        .proc_registry
        .suspended_ffmpeg_pids
        .lock()
        .await
        .remove(&task.id);
    let _ = remove_process(store, &task.id).await;
    let _ = clear_progress_emit_state(store, &task.id);

    let stderr_lines = stderr_task.await.unwrap_or_default();

    if let Ok(Some(action)) = take_typed_control_action(store, &task.id).await {
        let _ = tokio_fs::remove_file(output_path).await;
        return Err(match action {
            ControlAction::Paused => ControlAction::Paused.to_error_message().to_string(),
            ControlAction::Cancelled => ControlAction::Cancelled.to_error_message().to_string(),
            ControlAction::Restarting => ControlAction::Restarting.to_error_message().to_string(),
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
            LocalClipInputs {
                video_path: Some(&v),
                video_offset_secs: 25.0,
                audio_path: Some(&a),
                audio_offset_secs: 25.0,
                output_path: &out,
            },
            &clip,
            LocalClipBuildOptions {
                caps: trimmed_caps,
                ..Default::default()
            },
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
            LocalClipInputs {
                video_path: Some(&v),
                video_offset_secs: 29.0,
                audio_path: Some(&a),
                audio_offset_secs: 25.0,
                output_path: &out,
            },
            &clip,
            LocalClipBuildOptions {
                caps: full_caps,
                ..Default::default()
            },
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
            LocalClipInputs {
                video_path: Some(&v),
                video_offset_secs: 25.0,
                audio_path: Some(&a),
                audio_offset_secs: 25.0,
                output_path: &out,
            },
            &clip,
            LocalClipBuildOptions {
                caps: full_caps,
                probe_info: Some(&dovi_probe),
                ..Default::default()
            },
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
            LocalClipInputs {
                video_path: Some(&v),
                video_offset_secs: 25.0,
                audio_path: Some(&a),
                audio_offset_secs: 25.0,
                output_path: &out,
            },
            &clip,
            LocalClipBuildOptions {
                caps: full_caps,
                probe_info: Some(&hdr_flac_probe),
                ..Default::default()
            },
        );
        assert!(hdr_no_hw_degraded);
        assert!(hdr_no_hw_args.contains(&"copy".to_string()));
        assert!(!hdr_no_hw_args.contains(&"libx264".to_string()));

        // HDR10 有 10-bit HEVC 硬编但用户显式关闭硬件加速（disabled）：尊重配置并走无损拷贝
        let hdr_hw_caps = FfmpegCapabilities {
            has_video_decoders: true,
            has_hevc_videotoolbox: true,
            has_hevc_amf: true,
            ..Default::default()
        };
        // HDR10 当 force_software_video=true 时绝不用 8-bit 软编，自动回退无损流拷贝
        let (hdr_sw_fallback_args, hdr_sw_fallback_degraded) = build_ffmpeg_local_clip_args(
            LocalClipInputs {
                video_path: Some(&v),
                video_offset_secs: 25.0,
                audio_path: Some(&a),
                audio_offset_secs: 25.0,
                output_path: &out,
            },
            &clip,
            LocalClipBuildOptions {
                caps: hdr_hw_caps,
                probe_info: Some(&hdr_flac_probe),
                force_software_video: true,
                ..Default::default()
            },
        );
        assert!(hdr_sw_fallback_degraded);
        assert!(hdr_sw_fallback_args.contains(&"copy".to_string()));
        assert!(!hdr_sw_fallback_args.contains(&"hevc_videotoolbox".to_string()));
        assert!(!hdr_sw_fallback_args.contains(&"hevc_amf".to_string()));

        // HDR10 有 10-bit HEVC 硬编时：走 10-bit hevc_videotoolbox + 色彩三元组透传；MP4 下 FLAC 自动转无损 ALAC，MKV 下直通 copy
        let (hdr_args, hdr_degraded) = build_ffmpeg_local_clip_args(
            LocalClipInputs {
                video_path: Some(&v),
                video_offset_secs: 25.0,
                audio_path: Some(&a),
                audio_offset_secs: 25.0,
                output_path: &out,
            },
            &clip,
            LocalClipBuildOptions {
                caps: hdr_hw_caps,
                probe_info: Some(&hdr_flac_probe),
                hardware_accel: Some("videotoolbox"),
                ..Default::default()
            },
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
            LocalClipInputs {
                video_path: Some(&v),
                video_offset_secs: 25.0,
                audio_path: Some(&a),
                audio_offset_secs: 25.0,
                output_path: &out_mkv,
            },
            &clip,
            LocalClipBuildOptions {
                caps: hdr_hw_caps,
                probe_info: Some(&hdr_flac_probe),
                hardware_accel: Some("videotoolbox"),
                ..Default::default()
            },
        );
        assert!(hdr_mkv_args.contains(&"-c:a".to_string()));
        assert!(hdr_mkv_args.contains(&"copy".to_string()));

        // Windows h264_mf 必须显式带 -hw_encoding 1，防止退化到微软 CPU 软编 MFT
        let mf_caps = FfmpegCapabilities {
            has_video_decoders: true,
            has_h264_mf: true,
            ..Default::default()
        };
        let (mf_args, mf_degraded) = build_ffmpeg_local_clip_args(
            LocalClipInputs {
                video_path: Some(&v),
                video_offset_secs: 25.0,
                audio_path: Some(&a),
                audio_offset_secs: 25.0,
                output_path: &out,
            },
            &clip,
            LocalClipBuildOptions {
                caps: mf_caps,
                hardware_accel: Some("auto"),
                ..Default::default()
            },
        );
        assert!(!mf_degraded);
        assert!(mf_args.contains(&"h264_mf".to_string()));
        assert!(mf_args.contains(&"-hw_encoding".to_string()));
        assert!(mf_args.contains(&"1".to_string()));

        // 黑名单仅命中设备/驱动缺失，不误杀超分辨率或单文件参数异常
        assert!(is_hw_encoder_device_missing_error("Cannot load nvcuda.dll"));
        assert!(is_hw_encoder_device_missing_error("No MFT found"));
        assert!(is_hw_encoder_device_missing_error("Error creating a MFX session: -9"));
        assert!(!is_hw_encoder_device_missing_error("Frame size 7680x4320 exceeds maximum"));
        assert!(!is_hw_encoder_device_missing_error("[h264_nvenc] InitializeEncoder failed: invalid param"));
        assert!(!is_hw_encoder_device_missing_error("[h264_qsv] Encoding failed on frame 12"));

        // 极速模式双流分离拷贝：对齐关键帧起点 eff_start=26.0 后，音频 -ss 从 1.000 起切且 -t 扩展为 19.000
        let fast_clip = ClipConfig {
            start: 30.0,
            end: 45.0,
            precise: false,
            subtitle_danmaku_mode: ClipAssetMode::Clip,
        };
        let (fast_aligned_args, fast_degraded) = build_ffmpeg_local_clip_args(
            LocalClipInputs {
                video_path: Some(&v),
                video_offset_secs: 25.0,
                audio_path: Some(&a),
                audio_offset_secs: 25.0,
                output_path: &out,
            },
            &fast_clip,
            LocalClipBuildOptions {
                caps: full_caps,
                aligned_copy_start: Some(26.0),
                ..Default::default()
            },
        );
        assert!(!fast_degraded);
        let ss_values: Vec<&str> = fast_aligned_args
            .windows(2)
            .filter(|w| w[0] == "-ss")
            .map(|w| w[1].as_str())
            .collect();
        assert_eq!(ss_values, vec!["5.000", "1.000"]);
        let t_val = fast_aligned_args
            .windows(2)
            .find(|w| w[0] == "-t")
            .map(|w| w[1].as_str());
        assert_eq!(t_val, Some("19.000"));

        // 控制错误识别
        assert!(is_clip_control_error(ControlAction::Paused.to_error_message()));
        assert!(is_clip_control_error(ControlAction::Cancelled.to_error_message()));
        assert!(is_clip_control_error(ControlAction::Restarting.to_error_message()));
        assert!(!is_clip_control_error("ffmpeg 时间片裁剪失败"));

        // d3d11va / dxva2 同样应命中 GPU 编码器，且 NVENC / QSV 均携带显式 pix_fmt 兼容 10-bit SDR 片源
        let win_gpu_caps = FfmpegCapabilities {
            has_video_decoders: true,
            has_h264_nvenc: true,
            has_h264_qsv: true,
            has_hevc_nvenc: true,
            has_libx264: true,
            ..Default::default()
        };
        let (d3d11_sdr_args, d3d11_sdr_deg) = build_ffmpeg_local_clip_args(
            LocalClipInputs {
                video_path: Some(&v),
                video_offset_secs: 25.0,
                audio_path: Some(&a),
                audio_offset_secs: 25.0,
                output_path: &out,
            },
            &clip,
            LocalClipBuildOptions {
                caps: win_gpu_caps,
                hardware_accel: Some("d3d11va"),
                ..Default::default()
            },
        );
        assert!(!d3d11_sdr_deg);
        assert!(d3d11_sdr_args.contains(&"h264_nvenc".to_string()));
        assert!(d3d11_sdr_args.contains(&"yuv420p".to_string()));

        let (qsv_explicit_args, _) = build_ffmpeg_local_clip_args(
            LocalClipInputs {
                video_path: Some(&v),
                video_offset_secs: 25.0,
                audio_path: Some(&a),
                audio_offset_secs: 25.0,
                output_path: &out,
            },
            &clip,
            LocalClipBuildOptions {
                caps: win_gpu_caps,
                hardware_accel: Some("qsv"),
                ..Default::default()
            },
        );
        assert!(qsv_explicit_args.contains(&"h264_qsv".to_string()));
        assert!(qsv_explicit_args.contains(&"nv12".to_string()));

        let (d3d11_hdr_args, d3d11_hdr_deg) = build_ffmpeg_local_clip_args(
            LocalClipInputs {
                video_path: Some(&v),
                video_offset_secs: 25.0,
                audio_path: Some(&a),
                audio_offset_secs: 25.0,
                output_path: &out,
            },
            &clip,
            LocalClipBuildOptions {
                caps: win_gpu_caps,
                probe_info: Some(&hdr_flac_probe),
                hardware_accel: Some("dxva2"),
                ..Default::default()
            },
        );
        assert!(!d3d11_hdr_deg);
        assert!(d3d11_hdr_args.contains(&"hevc_nvenc".to_string()));

        // 分片并发数解析：None 为自动(6)，Some(0)/Some(1) 为单连接(1)，其余按上限夹紧
        assert_eq!(resolve_clip_range_workers(None, 6), 6);
        assert_eq!(resolve_clip_range_workers(Some(0), 6), 1);
        assert_eq!(resolve_clip_range_workers(Some(1), 6), 1);
        assert_eq!(resolve_clip_range_workers(Some(4), 6), 4);
        assert_eq!(resolve_clip_range_workers(Some(16), 6), 6);

        // WebM 容器在精简版 FFmpeg（无 libvpx-vp9）下不回落 H.264，直接降级无损拷贝
        let out_webm = PathBuf::from("/tmp/out.webm");
        let (webm_args, webm_degraded) = build_ffmpeg_local_clip_args(
            LocalClipInputs {
                video_path: Some(&v),
                video_offset_secs: 25.0,
                audio_path: Some(&a),
                audio_offset_secs: 25.0,
                output_path: &out_webm,
            },
            &clip,
            LocalClipBuildOptions {
                caps: full_caps,
                ..Default::default()
            },
        );
        assert!(webm_degraded);
        assert!(webm_args.contains(&"copy".to_string()));
        assert!(!webm_args.contains(&"libx264".to_string()));
    }

    #[test]
    fn parse_fmp4_sidx_clip_plan_rejects_malformed_size64_version_and_out_of_range() {
        // 1. 畸形 64-bit box size 溢出（u64::MAX - 15）必须安全返回 None，绝不 Panic
        let mut overflow_buf = make_box(b"ftyp", &[0; 12]);
        overflow_buf.extend_from_slice(&1_u32.to_be_bytes());
        overflow_buf.extend_from_slice(b"sidx");
        overflow_buf.extend_from_slice(&(u64::MAX - 15).to_be_bytes());
        overflow_buf.extend_from_slice(&[0; 32]);
        assert!(parse_fmp4_sidx_clip_plan(&overflow_buf, 0.0, 5.0).is_none());

        // 2. 非法 sidx version = 2 必须返回 None
        let ftyp = make_box(b"ftyp", &[0; 12]);
        let mut bad_ver_payload = vec![2_u8, 0, 0, 0];
        bad_ver_payload.extend_from_slice(&[0; 48]);
        let mut bad_ver_buf = ftyp.clone();
        bad_ver_buf.extend_from_slice(&make_box(b"sidx", &bad_ver_payload));
        assert!(parse_fmp4_sidx_clip_plan(&bad_ver_buf, 0.0, 5.0).is_none());

        // 3. 区间完全越界（超出 sidx 覆盖范围）必须返回 None，而不是静默回退到第 0 片
        let mut sidx_payload = Vec::new();
        sidx_payload.extend_from_slice(&0_u32.to_be_bytes());
        sidx_payload.extend_from_slice(&1_u32.to_be_bytes());
        sidx_payload.extend_from_slice(&1000_u32.to_be_bytes());
        sidx_payload.extend_from_slice(&10_000_u32.to_be_bytes()); // earliest_pts = 10s
        sidx_payload.extend_from_slice(&0_u32.to_be_bytes());
        sidx_payload.extend_from_slice(&0_u16.to_be_bytes());
        sidx_payload.extend_from_slice(&1_u16.to_be_bytes());
        sidx_payload.extend_from_slice(&1000_u32.to_be_bytes());
        sidx_payload.extend_from_slice(&5000_u32.to_be_bytes()); // 10s..15s
        sidx_payload.extend_from_slice(&0_u32.to_be_bytes());
        let mut valid_buf = ftyp;
        valid_buf.extend_from_slice(&make_box(b"sidx", &sidx_payload));
        assert!(parse_fmp4_sidx_clip_plan(&valid_buf, 20.0, 25.0).is_none());
        assert!(parse_fmp4_sidx_clip_plan(&valid_buf, 1.0, 5.0).is_none());
        assert!(parse_fmp4_sidx_clip_plan(&valid_buf, 11.0, 14.0).is_some());
    }

    #[test]
    fn temp_files_guard_and_safe_replace_transaction_work() {
        let dir = std::env::temp_dir().join(format!("yb_down_clip_tx_{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).expect("create temp dir");

        let auto_del = dir.join("auto_del.m4s");
        let kept = dir.join("kept.m4s");
        std::fs::write(&auto_del, b"temp").expect("write auto_del");
        std::fs::write(&kept, b"keep").expect("write kept");
        {
            let mut g1 = TempFilesGuard::new();
            g1.track(&auto_del);
            let mut g2 = TempFilesGuard::new();
            g2.track(&kept);
            g2.disarm();
        }
        assert!(!auto_del.exists());
        assert!(kept.exists());

        // 三步安全替换：成功替换 + 清理备份
        let orig = dir.join("video.mp4");
        let new_clip = dir.join("video.clip_tmp.mp4");
        std::fs::write(&orig, b"original").expect("write orig");
        std::fs::write(&new_clip, b"clipped").expect("write new_clip");

        let rt = tokio::runtime::Runtime::new().expect("rt");
        rt.block_on(async {
            replace_file_safely_async(&new_clip, &orig, None)
                .await
                .expect("replace ok");
        });
        assert_eq!(std::fs::read(&orig).expect("read orig"), b"clipped");
        assert!(!new_clip.exists());
        assert!(!dir.join("video.mp4.clip_bak").exists());

        // 三步安全替换：新文件不存在触发失败，原文件自动回滚保留
        let missing_new = dir.join("missing.clip_tmp.mp4");
        rt.block_on(async {
            let res = replace_file_safely_async(&missing_new, &orig, None).await;
            assert!(res.is_err());
        });
        assert_eq!(std::fs::read(&orig).expect("orig preserved"), b"clipped");

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn clip_ready_marker_validates_size_and_range() {
        let dir = std::env::temp_dir().join(format!("yb_down_clip_ready_{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).expect("create temp dir");
        let media = dir.join("stream.m4s");
        std::fs::write(&media, vec![42u8; 2048]).expect("write media");

        let clip = ClipConfig {
            start: 12.5,
            end: 45.25,
            precise: true,
            subtitle_danmaku_mode: ClipAssetMode::Clip,
        };
        let rt = tokio::runtime::Runtime::new().expect("rt");
        rt.block_on(async {
            write_clip_ready_marker_async(&media, 10.0, &clip).await;
            assert!(clip_ready_marker_path(&media).exists());
            let cached = read_clip_ready_marker_async(&media, &clip).await;
            assert!((cached.expect("cached offset") - 10.0).abs() < 1e-6);

            // 起止时间变更时绝不误复用旧分片
            let diff_clip = ClipConfig { end: 50.0, ..clip };
            assert!(read_clip_ready_marker_async(&media, &diff_clip).await.is_none());

            // 文件大小变化（截断/损坏）时绝不误复用
            std::fs::write(&media, vec![42u8; 1024]).expect("truncate media");
            assert!(read_clip_ready_marker_async(&media, &clip).await.is_none());
        });

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn clip_precise_ignores_aligned_copy_start_and_fast_clamps_negative_audio_seek() {
        let v = PathBuf::from("/tmp/v.m4s");
        let a = PathBuf::from("/tmp/a.m4s");
        let out_mp4 = PathBuf::from("/tmp/out.mp4");
        let out_mp3 = PathBuf::from("/tmp/out.mp3");
        let caps = FfmpegCapabilities {
            has_video_decoders: true,
            has_libx264: true,
            ..Default::default()
        };

        // 精准模式应忽略 aligned_copy_start，严格保持精确起止时长
        let precise_clip = ClipConfig {
            start: 30.0,
            end: 45.0,
            precise: true,
            subtitle_danmaku_mode: ClipAssetMode::Clip,
        };
        let (p_args, _) = build_ffmpeg_local_clip_args(
            LocalClipInputs {
                video_path: Some(&v),
                video_offset_secs: 25.0,
                audio_path: Some(&a),
                audio_offset_secs: 25.0,
                output_path: &out_mp4,
            },
            &precise_clip,
            LocalClipBuildOptions {
                caps,
                aligned_copy_start: Some(26.0),
                ..Default::default()
            },
        );
        let p_t = p_args.windows(2).find(|w| w[0] == "-t").map(|w| w[1].as_str());
        assert_eq!(p_t, Some("15.000"));

        // 极速模式若 aligned_copy_start < audio_offset_secs，音频 -ss 安全夹紧为 0.000，绝不出现负数
        let fast_clip = ClipConfig { precise: false, ..precise_clip };
        let (f_args, _) = build_ffmpeg_local_clip_args(
            LocalClipInputs {
                video_path: Some(&v),
                video_offset_secs: 20.0,
                audio_path: Some(&a),
                audio_offset_secs: 28.0,
                output_path: &out_mp4,
            },
            &fast_clip,
            LocalClipBuildOptions {
                caps,
                aligned_copy_start: Some(26.0),
                ..Default::default()
            },
        );
        let f_ss: Vec<&str> = f_args
            .windows(2)
            .filter(|w| w[0] == "-ss")
            .map(|w| w[1].as_str())
            .collect();
        assert_eq!(f_ss, vec!["10.000", "0.000"]);

        // 仅音频 MP3 裁剪应使用 libmp3lame
        let (mp3_args, mp3_deg) = build_ffmpeg_local_clip_args(
            LocalClipInputs {
                video_path: None,
                video_offset_secs: 0.0,
                audio_path: Some(&a),
                audio_offset_secs: 0.0,
                output_path: &out_mp3,
            },
            &fast_clip,
            LocalClipBuildOptions {
                caps,
                ..Default::default()
            },
        );
        assert!(!mp3_deg);
        assert!(mp3_args.contains(&"libmp3lame".to_string()));
    }

    #[test]
    fn clip_json_subtitle_handles_bili_and_youtube_events() {
        let bili_json = r#"{"body":[{"from":5.0,"to":8.0,"content":"early"},{"from":9.0,"to":12.5,"content":"overlap"},{"from":15.0,"to":22.0,"content":"end_overlap"}]}"#;
        let clipped_bili = clip_json_subtitle_content(bili_json, 10.0, 20.0).expect("clipped bili");
        let parsed: JsonValue = serde_json::from_str(&clipped_bili).expect("json");
        let body = parsed["body"].as_array().expect("body");
        assert_eq!(body.len(), 2);
        assert!((body[0]["from"].as_f64().unwrap() - 0.0).abs() < 1e-6);
        assert!((body[0]["to"].as_f64().unwrap() - 2.5).abs() < 1e-6);
        assert!((body[1]["from"].as_f64().unwrap() - 5.0).abs() < 1e-6);
        assert!((body[1]["to"].as_f64().unwrap() - 10.0).abs() < 1e-6);

        let yt_json = r#"{"events":[{"tStartMs":5000,"dDurationMs":2000},{"tStartMs":12000,"dDurationMs":3000},{"tStartMs":25000,"dDurationMs":2000}]}"#;
        let clipped_yt = clip_json_subtitle_content(yt_json, 10.0, 20.0).expect("clipped yt");
        let parsed_yt: JsonValue = serde_json::from_str(&clipped_yt).expect("yt json");
        let events = parsed_yt["events"].as_array().expect("events");
        assert_eq!(events.len(), 1);
        assert_eq!(events[0]["tStartMs"].as_i64(), Some(2000));
        assert_eq!(events[0]["dDurationMs"].as_i64(), Some(3000));
    }
}
