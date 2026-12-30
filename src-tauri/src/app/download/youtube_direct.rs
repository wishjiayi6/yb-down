use std::collections::{HashMap, VecDeque};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

use reqwest::header::{HeaderMap, HeaderName, HeaderValue, ACCEPT_ENCODING, COOKIE};
use serde::Deserialize;
use tauri::AppHandle;
use tokio::fs as tokio_fs;

use super::bili_direct::{acquire_merge_permit_or_cancel, finalize_direct_single_stream_async};
use super::ffmpeg_merge::{
    emit_internal_ffmpeg_progress, run_ffmpeg_native_merge_with_fallback, FfmpegMergeOutcome,
};
use super::http_chunked::{
    chunk_progress_file_path, download_http_chunked_stage, probe_http_range_content_length,
    HttpChunkedConfig, DEFAULT_WRITE_BUFFER_SIZE,
};
use super::post_assets::{run_post_download_assets_with_progress, task_output_title_stem};
use super::runner_helpers::{
    append_bili_merge_debug_log, build_ffmpeg_progress_message, emit_download_progress,
};
use super::{append_yt_dlp_cookie_args, build_merge_temp_stem};
use crate::app::models::{DownloadRequest, DownloadTask, ProgressPayload};
use crate::app::preview::{
    is_youtube_url, normalize_audio_codec, normalize_audio_quality, normalize_resolution,
    normalize_video_codec,
};
use crate::app::runtime::{
    append_proxy_args, clear_progress_emit_state, compute_history_task_timing_snapshot,
    compute_task_average_speed, configure_background_command, configure_http_client_builder,
    configure_yt_dlp_command, freeze_history_task_download_elapsed_seconds_with_value,
    freeze_history_task_video_download_elapsed_seconds, normalize_elapsed_seconds_value,
    now_string, register_direct_download_cancellation, remove_direct_download_cancellation,
    remove_process, resolve_yt_dlp_command, split_shell_like, timing_debug_log,
    update_history_metadata, update_history_status, update_max_speed,
    upsert_completed_history_task,
};
use crate::app::state::DownloadStore;

/// YouTube 直链分片下载单片大小（10 MiB），兼顾规避单次超大 Range 限速与低请求开销。
pub(super) const YOUTUBE_DIRECT_DYNAMIC_CHUNK_SIZE: u64 = 10 * 1024 * 1024;
/// 解析 `yt-dlp -J` 的超时时间，避免探测阶段拖慢回退。
const YOUTUBE_DIRECT_PROBE_TIMEOUT: Duration = Duration::from_secs(20);
/// 短期熔断阈值：时间窗口内连续回退达到此次数后，短暂跳过快路径直接走原生 yt-dlp。
const CIRCUIT_BREAKER_FAILURE_THRESHOLD: usize = 3;
const CIRCUIT_BREAKER_WINDOW: Duration = Duration::from_secs(5 * 60);
const CIRCUIT_BREAKER_COOLDOWN: Duration = Duration::from_secs(2 * 60);

/// 进度区间分配（下载 0..90，FFmpeg 合并 90..98，后处理 98..100）。
const YOUTUBE_DIRECT_MERGE_START: f64 = 90.0;
const YOUTUBE_DIRECT_MERGE_END: f64 = 98.0;

/// 短期熔断器，避免网络环境持续异常时每个任务都重复探测再回退。
#[derive(Default)]
pub(super) struct YoutubeDirectCircuitBreaker {
    recent_failures: VecDeque<Instant>,
    open_until: Option<Instant>,
}

impl YoutubeDirectCircuitBreaker {
    pub(super) fn is_open(&mut self, now: Instant) -> bool {
        if let Some(until) = self.open_until {
            if now < until {
                return true;
            }
            self.open_until = None;
            self.recent_failures.clear();
        }
        false
    }

    pub(super) fn record_failure(&mut self, now: Instant) {
        while let Some(&front) = self.recent_failures.front() {
            if now.duration_since(front) > CIRCUIT_BREAKER_WINDOW {
                self.recent_failures.pop_front();
            } else {
                break;
            }
        }
        self.recent_failures.push_back(now);
        if self.recent_failures.len() >= CIRCUIT_BREAKER_FAILURE_THRESHOLD {
            self.open_until = Some(now + CIRCUIT_BREAKER_COOLDOWN);
            self.recent_failures.clear();
        }
    }

    pub(super) fn record_success(&mut self) {
        self.recent_failures.clear();
        self.open_until = None;
    }
}

fn global_circuit_breaker() -> &'static Mutex<YoutubeDirectCircuitBreaker> {
    static BREAKER: OnceLock<Mutex<YoutubeDirectCircuitBreaker>> = OnceLock::new();
    BREAKER.get_or_init(|| Mutex::new(YoutubeDirectCircuitBreaker::default()))
}

fn circuit_breaker_is_open() -> bool {
    global_circuit_breaker()
        .lock()
        .map(|mut b| b.is_open(Instant::now()))
        .unwrap_or(false)
}

fn circuit_breaker_record_failure() {
    if let Ok(mut b) = global_circuit_breaker().lock() {
        b.record_failure(Instant::now());
    }
}

fn circuit_breaker_record_success() {
    if let Ok(mut b) = global_circuit_breaker().lock() {
        b.record_success();
    }
}

/// 精简的 `yt-dlp -J` 响应结构（仅提取直链分片下载所需字段）。
#[derive(Debug, Clone, Deserialize)]
pub(super) struct YtDlpDirectJsonInfo {
    #[serde(default)]
    pub(super) title: Option<String>,
    #[serde(default)]
    pub(super) thumbnail: Option<String>,
    #[serde(default)]
    pub(super) duration: Option<f64>,
    #[serde(default)]
    pub(super) is_live: Option<bool>,
    #[serde(default)]
    pub(super) live_status: Option<String>,
    #[serde(default)]
    pub(super) ext: Option<String>,
    #[serde(default)]
    pub(super) resolution: Option<String>,
    #[serde(default)]
    pub(super) width: Option<f64>,
    #[serde(default)]
    pub(super) height: Option<f64>,
    #[serde(default)]
    pub(super) vcodec: Option<String>,
    #[serde(default)]
    pub(super) acodec: Option<String>,
    #[serde(default)]
    pub(super) abr: Option<f64>,
    #[serde(default)]
    pub(super) asr: Option<f64>,
    #[serde(default)]
    pub(super) requested_formats: Option<Vec<YtDlpDirectJsonFormat>>,
    #[serde(default)]
    pub(super) formats: Option<Vec<YtDlpDirectJsonFormat>>,
    #[serde(default)]
    pub(super) format_id: Option<String>,
    #[serde(default)]
    pub(super) url: Option<String>,
    #[serde(default)]
    pub(super) protocol: Option<String>,
    #[serde(default)]
    pub(super) http_headers: Option<HashMap<String, String>>,
    #[serde(default)]
    pub(super) cookies: Option<String>,
    #[serde(default)]
    pub(super) filesize: Option<u64>,
    #[serde(default)]
    pub(super) filesize_approx: Option<u64>,
    #[serde(default)]
    pub(super) has_drm: Option<bool>,
}

#[derive(Debug, Clone, Deserialize)]
pub(super) struct YtDlpDirectJsonFormat {
    #[serde(default)]
    pub(super) format_id: Option<String>,
    #[serde(default)]
    pub(super) url: Option<String>,
    #[serde(default)]
    pub(super) protocol: Option<String>,
    #[serde(default)]
    pub(super) ext: Option<String>,
    #[serde(default)]
    pub(super) resolution: Option<String>,
    #[serde(default)]
    pub(super) width: Option<f64>,
    #[serde(default)]
    pub(super) height: Option<f64>,
    #[serde(default)]
    pub(super) vcodec: Option<String>,
    #[serde(default)]
    pub(super) acodec: Option<String>,
    #[serde(default)]
    pub(super) abr: Option<f64>,
    #[serde(default)]
    pub(super) asr: Option<f64>,
    #[serde(default)]
    pub(super) http_headers: Option<HashMap<String, String>>,
    #[serde(default)]
    pub(super) cookies: Option<String>,
    #[serde(default)]
    pub(super) filesize: Option<u64>,
    #[serde(default)]
    pub(super) filesize_approx: Option<u64>,
    #[serde(default)]
    pub(super) has_drm: Option<bool>,
}

impl YtDlpDirectJsonInfo {
    /// 判断是否为直播/即将开播状态（直播流禁止走直链分片引擎）。
    pub(super) fn is_live_stream(&self) -> bool {
        if self.is_live == Some(true) {
            return true;
        }
        matches!(
            self.live_status.as_deref().map(str::trim),
            Some("is_live" | "is_upcoming" | "post_live")
        )
    }

    fn as_single_format(&self) -> YtDlpDirectJsonFormat {
        YtDlpDirectJsonFormat {
            format_id: self.format_id.clone(),
            url: self.url.clone(),
            protocol: self.protocol.clone(),
            ext: self.ext.clone(),
            resolution: self.resolution.clone(),
            width: self.width,
            height: self.height,
            vcodec: self.vcodec.clone(),
            acodec: self.acodec.clone(),
            abr: self.abr,
            asr: self.asr,
            http_headers: self.http_headers.clone(),
            cookies: self.cookies.clone(),
            filesize: self.filesize,
            filesize_approx: self.filesize_approx,
            has_drm: self.has_drm,
        }
    }
}

/// 经过白名单校验后的单条直链流。
#[derive(Debug, Clone)]
pub(super) struct YoutubeDirectStream {
    pub(super) format_id: String,
    pub(super) url: String,
    pub(super) ext: String,
    pub(super) headers: HeaderMap,
    pub(super) estimated_size: Option<u64>,
}

/// YouTube 直链分片下载计划。
#[derive(Debug, Clone)]
pub(super) enum YoutubeDirectPlan {
    Single {
        stream: YoutubeDirectStream,
    },
    Muxed {
        video: YoutubeDirectStream,
        audio: YoutubeDirectStream,
    },
}

/// 脱敏 URL（移除查询参数中的签名、IP、过期时间等敏感信息），避免写入明文日志。
pub(super) fn redact_url_for_log(url: &str) -> String {
    let trimmed = url.trim();
    match trimmed.split_once('?') {
        Some((base, _)) => format!("{base}?<redacted>"),
        None => trimmed.to_string(),
    }
}

/// 清理快路径产生的临时文件和 `.chunks.json` 元数据，确保回退到原生 yt-dlp 时环境干净。
pub(super) fn cleanup_chunked_temp_files(path: &Path) {
    let meta_path = chunk_progress_file_path(path);
    let _ = fs::remove_file(&meta_path);
    let _ = fs::remove_file(path);
}

/// 判断单条格式是否符合直链 HTTP Range 分片快路径白名单。
pub(super) fn is_direct_http_format(
    info: &YtDlpDirectJsonInfo,
    fmt: &YtDlpDirectJsonFormat,
) -> bool {
    if info.is_live_stream() {
        return false;
    }
    if fmt.has_drm == Some(true) {
        return false;
    }
    let protocol = fmt
        .protocol
        .as_deref()
        .map(|s| s.trim().to_ascii_lowercase())
        .unwrap_or_default();
    if !matches!(protocol.as_str(), "https" | "http") {
        return false;
    }
    let Some(url) = fmt.url.as_deref().map(str::trim).filter(|s| !s.is_empty()) else {
        return false;
    };
    if !(url.starts_with("https://") || url.starts_with("http://")) {
        return false;
    }
    // 防御性过滤常见清单后缀（即使 yt-dlp 标了 https）
    let url_lower = url.to_ascii_lowercase();
    let url_path = url_lower.split('?').next().unwrap_or(&url_lower);
    if url_path.ends_with(".m3u8") || url_path.ends_with(".mpd") {
        return false;
    }
    let format_id = fmt
        .format_id
        .as_deref()
        .map(str::trim)
        .unwrap_or_default();
    if format_id.is_empty() {
        return false;
    }
    // 要求有体积元数据（精确 filesize 或 filesize_approx），实际总长度仍会再通过 Range 探测确认
    let has_size_hint = fmt.filesize.filter(|&v| v > 0).is_some()
        || fmt.filesize_approx.filter(|&v| v > 0).is_some();
    has_size_hint
}

/// 将 `yt-dlp -J` 返回的 `http_headers`（及可选 Cookie）转为 `reqwest::header::HeaderMap`。
/// 会强制覆盖 `Accept-Encoding: identity`，确保 HTTP Range 字节偏移与落盘文件严格一致。
pub(super) fn build_youtube_direct_headers(
    format_headers: Option<&HashMap<String, String>>,
    cookie_header: Option<&str>,
) -> HeaderMap {
    let mut headers = HeaderMap::new();
    if let Some(raw_headers) = format_headers {
        for (key, value) in raw_headers {
            let key_trimmed = key.trim();
            if key_trimmed.eq_ignore_ascii_case("accept-encoding")
                || key_trimmed.eq_ignore_ascii_case("host")
                || key_trimmed.eq_ignore_ascii_case("range")
                || key_trimmed.eq_ignore_ascii_case("content-length")
            {
                continue;
            }
            if let (Ok(name), Ok(val)) = (
                HeaderName::from_bytes(key_trimmed.as_bytes()),
                HeaderValue::from_str(value.trim()),
            ) {
                headers.insert(name, val);
            }
        }
    }
    if let Some(cookie) = cookie_header.map(str::trim).filter(|s| !s.is_empty()) {
        if !headers.contains_key(COOKIE) {
            if let Ok(val) = HeaderValue::from_str(cookie) {
                headers.insert(COOKIE, val);
            }
        }
    }
    headers.insert(ACCEPT_ENCODING, HeaderValue::from_static("identity"));
    headers
}

/// 根据单流精确字节数与用户配置推导并发连接数。
pub(super) fn resolve_youtube_direct_connections(total_bytes: u64, requested: Option<u32>) -> u8 {
    if let Some(explicit) = requested {
        return explicit.clamp(1, 16) as u8;
    }
    const MIB: u64 = 1024 * 1024;
    if total_bytes <= 5 * MIB {
        1
    } else if total_bytes <= 20 * MIB {
        2
    } else if total_bytes <= 100 * MIB {
        4
    } else if total_bytes <= 500 * MIB {
        8
    } else {
        16
    }
}

/// 构建供 YouTube 直链快路径使用的 HTTP 客户端（应用代理、短连接超时以便快速回退）。
async fn build_youtube_direct_http_client(
    request: &DownloadRequest,
) -> Result<reqwest::Client, String> {
    let builder = reqwest::Client::builder()
        .http1_only()
        .tcp_nodelay(true)
        .pool_max_idle_per_host(16)
        .pool_idle_timeout(Duration::from_secs(60))
        .connect_timeout(Duration::from_secs(10))
        .read_timeout(Duration::from_secs(20))
        .no_gzip()
        .no_brotli()
        .no_deflate()
        .no_zstd();

    configure_http_client_builder(builder, request)
        .await?
        .build()
        .map_err(|err| format!("创建 YouTube 直链下载客户端失败: {err}"))
}

fn to_direct_stream(
    info: &YtDlpDirectJsonInfo,
    fmt: &YtDlpDirectJsonFormat,
) -> Option<YoutubeDirectStream> {
    if !is_direct_http_format(info, fmt) {
        return None;
    }
    let format_id = fmt.format_id.as_deref()?.trim().to_string();
    let url = fmt.url.as_deref()?.trim().to_string();
    let ext = fmt
        .ext
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("mp4")
        .to_ascii_lowercase();
    let headers = build_youtube_direct_headers(fmt.http_headers.as_ref(), fmt.cookies.as_deref());
    let estimated_size = fmt.filesize.or(fmt.filesize_approx).filter(|&v| v > 0);
    Some(YoutubeDirectStream {
        format_id,
        url,
        ext,
        headers,
        estimated_size,
    })
}

/// 从 `yt-dlp -J` 解析结果构建直链下载计划。
pub(super) fn build_youtube_direct_plan_from_json(
    info: &YtDlpDirectJsonInfo,
) -> Option<YoutubeDirectPlan> {
    if info.is_live_stream() {
        return None;
    }
    if let Some(ref requested) = info.requested_formats {
        if requested.len() == 2 {
            let video = to_direct_stream(info, &requested[0])?;
            let audio = to_direct_stream(info, &requested[1])?;
            return Some(YoutubeDirectPlan::Muxed { video, audio });
        }
        if requested.len() == 1 {
            let stream = to_direct_stream(info, &requested[0])?;
            return Some(YoutubeDirectPlan::Single { stream });
        }
        return None;
    }
    let single = info.as_single_format();
    let stream = to_direct_stream(info, &single)?;
    Some(YoutubeDirectPlan::Single { stream })
}

/// 在 `yt-dlp -J` 的格式列表中精确匹配指定 `format_id` 与扩展名（用于 403 刷新直链）。
pub(super) fn find_matching_direct_stream_in_json(
    info: &YtDlpDirectJsonInfo,
    target_format_id: &str,
    target_ext: &str,
) -> Option<YoutubeDirectStream> {
    if info.is_live_stream() {
        return None;
    }
    let match_fmt = |fmt: &YtDlpDirectJsonFormat| -> bool {
        let id_ok = fmt
            .format_id
            .as_deref()
            .map(str::trim)
            .is_some_and(|id| id == target_format_id);
        let ext_ok = fmt
            .ext
            .as_deref()
            .map(str::trim)
            .is_some_and(|ext| ext.eq_ignore_ascii_case(target_ext));
        id_ok && ext_ok
    };
    if let Some(ref requested) = info.requested_formats {
        if let Some(fmt) = requested.iter().find(|f| match_fmt(f)) {
            return to_direct_stream(info, fmt);
        }
    }
    if let Some(ref formats) = info.formats {
        if let Some(fmt) = formats.iter().find(|f| match_fmt(f)) {
            return to_direct_stream(info, fmt);
        }
    }
    let single = info.as_single_format();
    if match_fmt(&single) {
        return to_direct_stream(info, &single);
    }
    None
}

/// 检查输出目录中是否已存在当前任务的 YouTube 直链分片临时文件（用于判断暂停续传是否应继续走直链引擎）。
pub(super) fn has_existing_youtube_direct_temp_files(task: &DownloadTask) -> bool {
    let dir = Path::new(&task.output_dir);
    let Ok(entries) = fs::read_dir(dir) else {
        return false;
    };
    let prefix = format!("{}.ytdirect.", build_merge_temp_stem(task));
    entries.flatten().any(|entry| {
        entry
            .file_name()
            .to_str()
            .is_some_and(|name| name.starts_with(&prefix))
    })
}

/// 判断该任务是否具备进入 YouTube 直链快路径的静态条件。
pub(super) fn should_attempt_youtube_direct_fast_path(
    request: &DownloadRequest,
    task: &DownloadTask,
    is_collection_entry_task: bool,
    resume_like_task: bool,
) -> bool {
    if !is_youtube_url(&request.url) {
        return false;
    }
    if request.download_collection || is_collection_entry_task {
        return false;
    }
    // 续传任务仅在磁盘上存在本引擎生成的 .ytdirect.* 分片临时文件时继续走直链断点续传；
    // 否则说明之前由原生 yt-dlp 下载暂停，交回原生 yt-dlp 续传 .part 文件。
    if resume_like_task && !has_existing_youtube_direct_temp_files(task) {
        return false;
    }
    // 音频提取转码模式交由原有管线处理，避免额外转码状态复杂度
    if request.media_mode == "audio" {
        return false;
    }
    // 用户显式传了自定义 -f / --format 时交回原生 yt-dlp
    if let Some(extra) = request.extra_args.as_deref() {
        let tokens = split_shell_like(extra);
        if tokens.iter().any(|arg| {
            matches!(arg.as_str(), "-f" | "--format")
                || arg.starts_with("--format=")
                || (arg.starts_with("-f") && arg.len() > 2 && !arg.starts_with("--"))
        }) {
            return false;
        }
    }
    // 显式指定单连接时快路径无明显收益，直接走原生 yt-dlp
    if request.concurrent_fragments == Some(1) {
        return false;
    }
    if circuit_breaker_is_open() {
        return false;
    }
    true
}

/// 调用 `yt-dlp -J --no-playlist` 获取当前视频的直链元数据 JSON。
async fn fetch_youtube_direct_json(
    request: &DownloadRequest,
    format_selector: &str,
) -> Result<YtDlpDirectJsonInfo, String> {
    let mut command = Command::new(resolve_yt_dlp_command());
    configure_background_command(&mut command);
    configure_yt_dlp_command(&mut command);
    command
        .arg("-J")
        .arg("--no-playlist")
        .arg("--no-warnings")
        .arg("-f")
        .arg(format_selector);
    append_proxy_args(&mut command, request, "--proxy");
    append_yt_dlp_cookie_args(&mut command, request).await;
    command
        .arg(&request.url)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());

    let output = tokio::time::timeout(
        YOUTUBE_DIRECT_PROBE_TIMEOUT,
        tokio::process::Command::from(command)
            .kill_on_drop(true)
            .output(),
    )
    .await
    .map_err(|_| "yt-dlp -J 探测超时".to_string())?
    .map_err(|err| format!("启动 yt-dlp -J 失败: {err}"))?;

    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        let first_line = stderr.lines().next().unwrap_or("未知错误");
        return Err(format!("yt-dlp -J 返回失败: {first_line}"));
    }
    serde_json::from_slice::<YtDlpDirectJsonInfo>(&output.stdout)
        .map_err(|err| format!("解析 yt-dlp -J JSON 失败: {err}"))
}

fn is_pause_error(err: &str) -> bool {
    err == "任务已暂停"
}

fn is_control_error(err: &str) -> bool {
    err == "任务已暂停" || err == "任务已取消"
}

/// 暂停时保留 `.ytdirect.*` 与 `.chunks.json` 供后续续传；取消或回退报错时立即清理，避免遗留大体积垃圾文件。
pub(super) fn should_cleanup_temp_files_on_error(err: &str) -> bool {
    !is_pause_error(err)
}

fn is_403_error(err: &str) -> bool {
    err.contains("403")
}

/// 下载单条 YouTube 直链流：支持 Range 探测与遇 403 时按同 `format_id` 刷新直链一次续传。
#[allow(clippy::too_many_arguments)]
async fn download_youtube_direct_stream_with_refresh(
    app: &AppHandle,
    store: &DownloadStore,
    task: &DownloadTask,
    request: &DownloadRequest,
    client: &reqwest::Client,
    format_selector: &str,
    stage_label: &str,
    base_downloaded_bytes: u64,
    progress_offset: f64,
    progress_span: f64,
    initial_stream: YoutubeDirectStream,
    output_path: &Path,
    cancellation_token: &tokio_util::sync::CancellationToken,
) -> Result<(u64, Option<String>), String> {
    let mut current_stream = initial_stream;
    let mut refreshed_once = false;

    loop {
        let (probed_total, probe_status_text, probe_status_code) = tokio::select! {
            _ = cancellation_token.cancelled() => {
                let _ = remove_process(store, &task.id).await;
                let action = crate::app::runtime::take_control_action(store, &task.id).await?;
                if matches!(action.as_deref(), Some("paused")) {
                    return Err("任务已暂停".to_string());
                }
                return Err("任务已取消".to_string());
            }
            res = probe_http_range_content_length(client, &current_stream.url, &current_stream.headers) => res,
        };

        if probe_status_code == Some(reqwest::StatusCode::FORBIDDEN) && !refreshed_once {
            refreshed_once = true;
            timing_debug_log(
                "youtube_direct:refresh_on_probe_403",
                &format!("id={} format_id={}", task.id, current_stream.format_id),
            );
            let info = fetch_youtube_direct_json(request, format_selector).await?;
            let refreshed = find_matching_direct_stream_in_json(
                &info,
                &current_stream.format_id,
                &current_stream.ext,
            )
            .ok_or_else(|| "刷新直链后未找到匹配的 format_id".to_string())?;
            current_stream = refreshed;
            continue;
        }

        let Some(total_bytes) = probed_total.filter(|&v| v > 0) else {
            return Err(format!(
                "YouTube 直链不支持 Range 或未返回精确长度（status={probe_status_text}）"
            ));
        };

        let connections =
            resolve_youtube_direct_connections(total_bytes, request.concurrent_fragments);
        let config = HttpChunkedConfig {
            headers: current_stream.headers.clone(),
            chunk_size: YOUTUBE_DIRECT_DYNAMIC_CHUNK_SIZE,
            write_buffer_size: DEFAULT_WRITE_BUFFER_SIZE,
            max_chunk_attempts: 2,
            slow_failover: None,
            log_url: redact_url_for_log(&current_stream.url),
            progress_label: "分片下载",
            resume_progress_label: "分片续传",
        };

        match download_http_chunked_stage(
            app,
            store,
            task,
            request,
            client,
            stage_label,
            base_downloaded_bytes,
            progress_offset,
            progress_span,
            &current_stream.url,
            output_path,
            cancellation_token,
            total_bytes,
            connections,
            &config,
        )
        .await
        {
            Ok(peak_speed) => return Ok((total_bytes, peak_speed)),
            Err(err) if is_control_error(&err) => return Err(err),
            Err(err) if is_403_error(&err) && !refreshed_once => {
                refreshed_once = true;
                timing_debug_log(
                    "youtube_direct:refresh_on_chunk_403",
                    &format!("id={} format_id={}", task.id, current_stream.format_id),
                );
                let info = fetch_youtube_direct_json(request, format_selector).await?;
                let refreshed = find_matching_direct_stream_in_json(
                    &info,
                    &current_stream.format_id,
                    &current_stream.ext,
                )
                .ok_or_else(|| "刷新直链后未找到匹配的 format_id".to_string())?;
                current_stream = refreshed;
                continue;
            }
            Err(err) => return Err(err),
        }
    }
}

fn round_positive_f64_to_u64(value: Option<f64>) -> Option<u64> {
    value
        .filter(|v| v.is_finite() && *v > 0.0)
        .map(|v| v.round() as u64)
}

/// 计算多阶段直链下载的累计墙钟秒数，保证阶段切换（视频轨 → 音频轨 → 合并）单调递增不回退。
pub(super) fn advance_direct_stage_elapsed(
    pre_run_elapsed_seconds: u64,
    process_wall_seconds: u64,
    previous_stage_elapsed: Option<u64>,
) -> u64 {
    pre_run_elapsed_seconds
        .saturating_add(process_wall_seconds)
        .max(previous_stage_elapsed.unwrap_or(0))
        .max(1)
}

/// 将 `yt-dlp -J` 实际选中的音视频流编码、分辨率、音质与预估体积同步到任务元数据，
/// 与原生 `yt-dlp` 的 `__YBDOWN_SELECTED_STREAM__` 行为保持完全一致。
pub(super) fn apply_youtube_direct_selected_metadata(
    task: &mut DownloadTask,
    info: &YtDlpDirectJsonInfo,
    plan: &YoutubeDirectPlan,
    request: &DownloadRequest,
) {
    if task.title.as_deref().map(str::trim).unwrap_or_default().is_empty() {
        if let Some(title) = info.title.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
            task.title = Some(title.to_string());
        }
    }
    if task.thumbnail.is_none() {
        if let Some(thumb) = info.thumbnail.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
            task.thumbnail = Some(thumb.to_string());
        }
    }
    if task.duration.is_none() {
        task.duration = round_positive_f64_to_u64(info.duration);
    }

    let apply_video_fmt = |task: &mut DownloadTask, fmt: &YtDlpDirectJsonFormat| {
        if let Some(res) = normalize_resolution(
            fmt.resolution.as_deref(),
            round_positive_f64_to_u64(fmt.width),
            round_positive_f64_to_u64(fmt.height),
        ) {
            task.resolution = Some(res);
        }
        if let Some(vcodec) = normalize_video_codec(fmt.vcodec.as_deref()) {
            task.codec = Some(vcodec);
        }
    };
    let apply_audio_fmt = |task: &mut DownloadTask, fmt: &YtDlpDirectJsonFormat| {
        if let Some(acodec) = normalize_audio_codec(fmt.acodec.as_deref()) {
            task.audio_codec = Some(acodec);
        }
        if let Some(quality) = normalize_audio_quality(
            round_positive_f64_to_u64(fmt.abr),
            round_positive_f64_to_u64(fmt.asr),
            fmt.acodec.as_deref(),
        ) {
            task.audio_quality = Some(quality);
        }
    };

    if let Some(ref requested) = info.requested_formats {
        if requested.len() == 2 {
            apply_video_fmt(task, &requested[0]);
            apply_audio_fmt(task, &requested[1]);
        } else if requested.len() == 1 {
            apply_video_fmt(task, &requested[0]);
            apply_audio_fmt(task, &requested[0]);
        }
    } else {
        let single = info.as_single_format();
        apply_video_fmt(task, &single);
        apply_audio_fmt(task, &single);
    }

    match plan {
        YoutubeDirectPlan::Single { stream } => {
            let final_ext = request
                .selected_container
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .unwrap_or(&stream.ext)
                .to_ascii_lowercase();
            task.container = Some(final_ext);
            if let Some(est) = stream.estimated_size {
                task.total_bytes = task.total_bytes.or(Some(est));
                task.video_total_bytes = task.video_total_bytes.or(Some(est));
            }
        }
        YoutubeDirectPlan::Muxed { video, audio } => {
            let final_ext = request
                .selected_container
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .unwrap_or("mp4")
                .to_ascii_lowercase();
            task.container = Some(final_ext);
            if let Some(v_est) = video.estimated_size {
                task.video_total_bytes = Some(v_est);
                if let Some(a_est) = audio.estimated_size {
                    task.total_bytes = Some(v_est.saturating_add(a_est));
                }
            }
        }
    }
}

/// 尝试使用 Rust `http_chunked` 多连接分片引擎下载 YouTube 直链。
///
/// 返回值语义：
/// - `Ok(true)`：快路径已完整完成下载（含 FFmpeg 合并与任务完成落库），调用方直接返回 `Ok(())`；
/// - `Ok(false)`：快路径不适用或遇到可回退错误（已清理临时文件并记录熔断），调用方无感回退原生 `yt-dlp`；
/// - `Err("任务已暂停" | "任务已取消")`：用户主动暂停/取消，调用方立即终止。
pub(super) async fn try_download_youtube_direct_fast_path(
    app: &AppHandle,
    store: &DownloadStore,
    task: &mut DownloadTask,
    request: &DownloadRequest,
    format_selector: &str,
) -> Result<bool, String> {
    let info = match fetch_youtube_direct_json(request, format_selector).await {
        Ok(info) => info,
        Err(err) => {
            timing_debug_log(
                "youtube_direct:probe_fallback",
                &format!("id={} error={err}", task.id),
            );
            circuit_breaker_record_failure();
            return Ok(false);
        }
    };

    let Some(plan) = build_youtube_direct_plan_from_json(&info) else {
        timing_debug_log(
            "youtube_direct:ineligible",
            &format!("id={} reason=non_direct_or_live", task.id),
        );
        return Ok(false);
    };

    let client = match build_youtube_direct_http_client(request).await {
        Ok(client) => client,
        Err(err) => {
            timing_debug_log(
                "youtube_direct:client_fallback",
                &format!("id={} error={err}", task.id),
            );
            circuit_breaker_record_failure();
            return Ok(false);
        }
    };

    let cancellation_token = register_direct_download_cancellation(store, &task.id).await?;
    store
        .tasks
        .active_network_transfer_jobs
        .lock()
        .await
        .insert(task.id.clone());

    apply_youtube_direct_selected_metadata(task, &info, &plan, request);
    task.status = "running".to_string();
    task.started_at = None;
    task.finished_at = None;
    task.speed = None;
    task.eta = None;
    task.last_error_message = None;
    let _ = update_history_metadata(store, task).await;

    let process_started_at = Instant::now();
    let pre_run_elapsed_seconds = normalize_elapsed_seconds_value(task.elapsed_seconds);
    let mut local_video_download_elapsed_seconds = None::<u64>;
    let mut local_download_elapsed_seconds = None::<u64>;
    let mut local_max_speed = task.max_speed.clone();

    let stem = build_merge_temp_stem(task);
    let title_stem = task_output_title_stem(task).unwrap_or_else(|| stem.clone());
    let output_dir = PathBuf::from(&task.output_dir);
    let clip_config = super::clip::resolve_clip_config(request);
    let mut calibrated_clip_window = None::<(f64, f64)>;

    let result = match plan {
        YoutubeDirectPlan::Single { stream } => {
            let temp_path = output_dir.join(format!("{stem}.ytdirect.{}", stream.ext));
            let final_ext = request
                .selected_container
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .unwrap_or(&stream.ext)
                .to_ascii_lowercase();
            let final_path = output_dir.join(format!("{title_stem}.{final_ext}"));

            if let Some(clip) = clip_config {
                let mut offset_secs = 0.0_f64;
                let mut single_temp_guard = super::clip::TempFilesGuard::new();
                single_temp_guard.track(&temp_path);
                single_temp_guard.track(chunk_progress_file_path(&temp_path));
                single_temp_guard.track(super::clip::clip_ready_marker_path(&temp_path));
                let range_res = super::clip::try_download_http_fmp4_clip_range_async(
                    super::clip::ClipRangeContext {
                        store,
                        request,
                        task_id: &task.id,
                        cancellation_token: &cancellation_token,
                        progress: Some(super::clip::ClipRangeProgress {
                            app,
                            task,
                            stage_label: if request.media_mode == "audio" {
                                "正在下载音频"
                            } else {
                                "正在下载视频"
                            },
                            stage_start: 0.0,
                            stage_span: 100.0,
                            base_downloaded_bytes: 0,
                        }),
                    },
                    &client,
                    &stream.url,
                    &stream.headers,
                    &temp_path,
                    &clip,
                )
                .await;
                let downloaded_ok = match range_res {
                    Ok(Some(offset)) => {
                        offset_secs = offset;
                        let sz = tokio_fs::metadata(&temp_path).await.ok().map(|m| m.len()).unwrap_or(0);
                        Ok((sz, None::<String>))
                    }
                    Err(err) if cancellation_token.is_cancelled() || is_control_error(&err) => {
                        Err(err)
                    }
                    Ok(None) | Err(_) => {
                        let fallback_res = download_youtube_direct_stream_with_refresh(
                            app,
                            store,
                            task,
                            request,
                            &client,
                            format_selector,
                            "直链并发",
                            0,
                            0.0,
                            YOUTUBE_DIRECT_MERGE_START,
                            stream,
                            &temp_path,
                            &cancellation_token,
                        )
                        .await;
                        if fallback_res.is_ok() {
                            super::clip::write_clip_ready_marker_async(&temp_path, 0.0, &clip).await;
                        }
                        fallback_res
                    }
                };
                match downloaded_ok {
                    Ok((total_bytes, peak_speed)) => {
                        local_max_speed = update_max_speed(local_max_speed.as_deref(), peak_speed.as_deref());
                        task.max_speed = local_max_speed.clone();
                        task.total_bytes = Some(total_bytes);
                        task.video_total_bytes = Some(total_bytes);
                        task.downloaded_bytes = Some(total_bytes);
                        let download_elapsed = advance_direct_stage_elapsed(
                            pre_run_elapsed_seconds,
                            process_started_at.elapsed().as_secs(),
                            None,
                        );
                        local_video_download_elapsed_seconds = Some(download_elapsed);
                        local_download_elapsed_seconds = Some(download_elapsed);
                        task.elapsed_seconds = download_elapsed;
                        task.video_download_elapsed_seconds = Some(download_elapsed);
                        task.download_elapsed_seconds = Some(download_elapsed);
                        let _ = freeze_history_task_download_elapsed_seconds_with_value(
                            store,
                            &task.id,
                            task,
                            download_elapsed,
                        );
                        crate::app::release_network_download_slot_and_pump(app, store, &task.id).await;
                        let _merge_permit = acquire_merge_permit_or_cancel(
                            app,
                            store,
                            task,
                            &cancellation_token,
                        )
                        .await;
                        match _merge_permit {
                            Ok(_permit) => {
                                let _ = clear_progress_emit_state(store, &task.id);
                                let is_audio_only = request.media_mode == "audio";
                                let clip_res = super::clip::run_ffmpeg_local_clip_with_progress(
                                    app,
                                    store,
                                    task,
                                    request,
                                    super::clip::LocalClipInputs {
                                        video_path: if is_audio_only {
                                            None
                                        } else {
                                            Some(temp_path.as_path())
                                        },
                                        video_offset_secs: if is_audio_only { 0.0 } else { offset_secs },
                                        audio_path: if is_audio_only {
                                            Some(temp_path.as_path())
                                        } else {
                                            None
                                        },
                                        audio_offset_secs: if is_audio_only { offset_secs } else { 0.0 },
                                        output_path: &final_path,
                                    },
                                    &clip,
                                    (0.0, 100.0),
                                )
                                .await;
                                match clip_res {
                                    Ok(outcome) => {
                                        calibrated_clip_window = outcome.calibrated_subtitle_window;
                                        Ok(outcome.output_path)
                                    }
                                    Err(err) => {
                                        if !should_cleanup_temp_files_on_error(&err) {
                                            single_temp_guard.disarm();
                                        }
                                        Err(err)
                                    }
                                }
                            }
                            Err(err) => {
                                if !should_cleanup_temp_files_on_error(&err) {
                                    single_temp_guard.disarm();
                                }
                                Err(err)
                            }
                        }
                    }
                    Err(err) => {
                        if !should_cleanup_temp_files_on_error(&err) {
                            single_temp_guard.disarm();
                        }
                        Err(err)
                    }
                }
            } else {
            match download_youtube_direct_stream_with_refresh(
                app,
                store,
                task,
                request,
                &client,
                format_selector,
                "直链并发",
                0,
                0.0,
                YOUTUBE_DIRECT_MERGE_START,
                stream,
                &temp_path,
                &cancellation_token,
            )
            .await
            {
                Ok((total_bytes, peak_speed)) => {
                    local_max_speed = update_max_speed(local_max_speed.as_deref(), peak_speed.as_deref());
                    task.max_speed = local_max_speed.clone();
                    task.total_bytes = Some(total_bytes);
                    task.video_total_bytes = Some(total_bytes);
                    task.downloaded_bytes = Some(total_bytes);

                    let download_elapsed = advance_direct_stage_elapsed(
                        pre_run_elapsed_seconds,
                        process_started_at.elapsed().as_secs(),
                        None,
                    );
                    local_video_download_elapsed_seconds = Some(download_elapsed);
                    local_download_elapsed_seconds = Some(download_elapsed);
                    task.elapsed_seconds = download_elapsed;
                    task.video_download_elapsed_seconds = Some(download_elapsed);
                    task.download_elapsed_seconds = Some(download_elapsed);
                    task.average_speed = compute_task_average_speed(task);
                    let _ = freeze_history_task_video_download_elapsed_seconds(
                        store,
                        &task.id,
                        task,
                        download_elapsed,
                    );
                    let _ = freeze_history_task_download_elapsed_seconds_with_value(
                        store,
                        &task.id,
                        task,
                        download_elapsed,
                    );
                    let _ = update_history_metadata(store, task).await;
                    crate::app::release_network_download_slot_and_pump(app, store, &task.id).await;

                    if let Err(err) = finalize_direct_single_stream_async(&temp_path, &final_path).await {
                        cleanup_chunked_temp_files(&temp_path);
                        Err(err)
                    } else {
                        Ok(final_path)
                    }
                }
                Err(err) => {
                    if should_cleanup_temp_files_on_error(&err) {
                        cleanup_chunked_temp_files(&temp_path);
                    }
                    Err(err)
                }
            }
            }
        }
        YoutubeDirectPlan::Muxed { video, audio } => {
            let video_path = output_dir.join(format!("{stem}.ytdirect.video.{}", video.ext));
            let audio_path = output_dir.join(format!("{stem}.ytdirect.audio.{}", audio.ext));
            let final_ext = request
                .selected_container
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .unwrap_or("mp4")
                .to_ascii_lowercase();
            let final_path = output_dir.join(format!("{title_stem}.{final_ext}"));
            let merged_temp_path = output_dir.join(format!("{stem}.ytdirect.merged.{final_ext}"));

            let v_est = video.estimated_size.unwrap_or(1);
            let a_est = audio.estimated_size.unwrap_or(1);
            let sum_est = v_est.saturating_add(a_est).max(1) as f64;
            let video_span = (YOUTUBE_DIRECT_MERGE_START * (v_est as f64 / sum_est)).clamp(15.0, 82.0);
            let audio_span = YOUTUBE_DIRECT_MERGE_START - video_span;

            let mut video_offset_secs = 0.0_f64;
            let mut audio_offset_secs = 0.0_f64;

            let video_res = if let Some(clip) = clip_config {
                match super::clip::try_download_http_fmp4_clip_range_async(
                    super::clip::ClipRangeContext {
                        store,
                        request,
                        task_id: &task.id,
                        cancellation_token: &cancellation_token,
                        progress: Some(super::clip::ClipRangeProgress {
                            app,
                            task,
                            stage_label: "正在下载视频",
                            stage_start: 0.0,
                            stage_span: 100.0,
                            base_downloaded_bytes: 0,
                        }),
                    },
                    &client,
                    &video.url,
                    &video.headers,
                    &video_path,
                    &clip,
                )
                .await
                {
                    Ok(Some(offset)) => {
                        video_offset_secs = offset;
                        let sz = tokio_fs::metadata(&video_path).await.ok().map(|m| m.len()).unwrap_or(0);
                        Ok((sz, None::<String>))
                    }
                    Err(err) if cancellation_token.is_cancelled() || is_control_error(&err) => {
                        Err(err)
                    }
                    Ok(None) | Err(_) => {
                        let fallback_res = download_youtube_direct_stream_with_refresh(
                            app,
                            store,
                            task,
                            request,
                            &client,
                            format_selector,
                            "直链并发",
                            0,
                            0.0,
                            100.0,
                            video,
                            &video_path,
                            &cancellation_token,
                        )
                        .await;
                        if fallback_res.is_ok() {
                            super::clip::write_clip_ready_marker_async(&video_path, 0.0, &clip).await;
                        }
                        fallback_res
                    }
                }
            } else {
                download_youtube_direct_stream_with_refresh(
                    app,
                    store,
                    task,
                    request,
                    &client,
                    format_selector,
                    "直链并发",
                    0,
                    0.0,
                    video_span,
                    video,
                    &video_path,
                    &cancellation_token,
                )
                .await
            };

            let (video_bytes, video_peak) = match video_res {
                Ok(res) => res,
                Err(err) => {
                    if should_cleanup_temp_files_on_error(&err) {
                        cleanup_chunked_temp_files(&video_path);
                        cleanup_chunked_temp_files(&audio_path);
                    }
                    let _ = remove_direct_download_cancellation(store, &task.id).await;
                    if is_control_error(&err) {
                        store
                            .tasks
                            .active_network_transfer_jobs
                            .lock()
                            .await
                            .remove(&task.id);
                        return Err(err);
                    }
                    append_bili_merge_debug_log(
                        task,
                        format!("[youtube_direct] fallback_after_video_error={err}"),
                    );
                    circuit_breaker_record_failure();
                    return Ok(false);
                }
            };
            local_max_speed = update_max_speed(local_max_speed.as_deref(), video_peak.as_deref());
            task.max_speed = local_max_speed.clone();
            task.video_total_bytes = Some(video_bytes);

            // 关键：把视频轨真实耗时写回 task.elapsed_seconds，防止后续几秒的音频轨从 0 重新计时覆盖总下载耗时
            let video_elapsed = advance_direct_stage_elapsed(
                pre_run_elapsed_seconds,
                process_started_at.elapsed().as_secs(),
                None,
            );
            local_video_download_elapsed_seconds = Some(video_elapsed);
            task.elapsed_seconds = video_elapsed;
            task.video_download_elapsed_seconds = Some(video_elapsed);
            let _ = freeze_history_task_video_download_elapsed_seconds(
                store,
                &task.id,
                task,
                video_elapsed,
            );

            let audio_res = if let Some(clip) = clip_config {
                let _ = clear_progress_emit_state(store, &task.id);
                match super::clip::try_download_http_fmp4_clip_range_async(
                    super::clip::ClipRangeContext {
                        store,
                        request,
                        task_id: &task.id,
                        cancellation_token: &cancellation_token,
                        progress: Some(super::clip::ClipRangeProgress {
                            app,
                            task,
                            stage_label: "正在下载音频",
                            stage_start: 0.0,
                            stage_span: 100.0,
                            base_downloaded_bytes: video_bytes,
                        }),
                    },
                    &client,
                    &audio.url,
                    &audio.headers,
                    &audio_path,
                    &clip,
                )
                .await
                {
                    Ok(Some(offset)) => {
                        audio_offset_secs = offset;
                        let sz = tokio_fs::metadata(&audio_path).await.ok().map(|m| m.len()).unwrap_or(0);
                        Ok((sz, None::<String>))
                    }
                    Err(err) if cancellation_token.is_cancelled() || is_control_error(&err) => {
                        Err(err)
                    }
                    Ok(None) | Err(_) => {
                        let fallback_res = download_youtube_direct_stream_with_refresh(
                            app,
                            store,
                            task,
                            request,
                            &client,
                            format_selector,
                            "直链并发",
                            video_bytes,
                            0.0,
                            100.0,
                            audio,
                            &audio_path,
                            &cancellation_token,
                        )
                        .await;
                        if fallback_res.is_ok() {
                            super::clip::write_clip_ready_marker_async(&audio_path, 0.0, &clip).await;
                        }
                        fallback_res
                    }
                }
            } else {
                download_youtube_direct_stream_with_refresh(
                    app,
                    store,
                    task,
                    request,
                    &client,
                    format_selector,
                    "直链并发",
                    video_bytes,
                    video_span,
                    audio_span,
                    audio,
                    &audio_path,
                    &cancellation_token,
                )
                .await
            };

            let (audio_bytes, audio_peak) = match audio_res {
                Ok(res) => res,
                Err(err) => {
                    if should_cleanup_temp_files_on_error(&err) {
                        cleanup_chunked_temp_files(&video_path);
                        cleanup_chunked_temp_files(&audio_path);
                    }
                    let _ = remove_direct_download_cancellation(store, &task.id).await;
                    if is_control_error(&err) {
                        store
                            .tasks
                            .active_network_transfer_jobs
                            .lock()
                            .await
                            .remove(&task.id);
                        return Err(err);
                    }
                    append_bili_merge_debug_log(
                        task,
                        format!("[youtube_direct] fallback_after_audio_error={err}"),
                    );
                    circuit_breaker_record_failure();
                    return Ok(false);
                }
            };
            local_max_speed = update_max_speed(local_max_speed.as_deref(), audio_peak.as_deref());
            task.max_speed = local_max_speed.clone();
            let total_bytes = video_bytes.saturating_add(audio_bytes);
            task.total_bytes = Some(total_bytes);
            task.downloaded_bytes = Some(total_bytes);

            let download_elapsed = advance_direct_stage_elapsed(
                pre_run_elapsed_seconds,
                process_started_at.elapsed().as_secs(),
                local_video_download_elapsed_seconds,
            );
            local_download_elapsed_seconds = Some(download_elapsed);
            task.elapsed_seconds = download_elapsed;
            task.download_elapsed_seconds = Some(download_elapsed);
            task.average_speed = compute_task_average_speed(task);
            let _ = freeze_history_task_download_elapsed_seconds_with_value(
                store,
                &task.id,
                task,
                download_elapsed,
            );
            let _ = update_history_metadata(store, task).await;
            crate::app::release_network_download_slot_and_pump(app, store, &task.id).await;

            let _merge_permit = match acquire_merge_permit_or_cancel(
                app,
                store,
                task,
                &cancellation_token,
            )
            .await
            {
                Ok(permit) => permit,
                Err(err) => {
                    if should_cleanup_temp_files_on_error(&err) {
                        cleanup_chunked_temp_files(&video_path);
                        cleanup_chunked_temp_files(&audio_path);
                    }
                    let _ = remove_direct_download_cancellation(store, &task.id).await;
                    return Err(err);
                }
            };

            if let Some(clip) = clip_config {
                let mut muxed_temp_guard = super::clip::TempFilesGuard::new();
                muxed_temp_guard.track(&video_path);
                muxed_temp_guard.track(chunk_progress_file_path(&video_path));
                muxed_temp_guard.track(super::clip::clip_ready_marker_path(&video_path));
                muxed_temp_guard.track(&audio_path);
                muxed_temp_guard.track(chunk_progress_file_path(&audio_path));
                muxed_temp_guard.track(super::clip::clip_ready_marker_path(&audio_path));
                let _ = clear_progress_emit_state(store, &task.id);
                let clip_res = super::clip::run_ffmpeg_local_clip_with_progress(
                    app,
                    store,
                    task,
                    request,
                    super::clip::LocalClipInputs {
                        video_path: Some(&video_path),
                        video_offset_secs,
                        audio_path: Some(&audio_path),
                        audio_offset_secs,
                        output_path: &final_path,
                    },
                    &clip,
                    (0.0, 100.0),
                )
                .await;
                match clip_res {
                    Ok(outcome) => {
                        calibrated_clip_window = outcome.calibrated_subtitle_window;
                        Ok(outcome.output_path)
                    }
                    Err(err) => {
                        if !should_cleanup_temp_files_on_error(&err) {
                            muxed_temp_guard.disarm();
                        }
                        Err(err)
                    }
                }
            } else {
            let _ = clear_progress_emit_state(store, &task.id);
            emit_internal_ffmpeg_progress(
                app,
                store,
                task,
                YOUTUBE_DIRECT_MERGE_START,
                None,
                None,
                build_ffmpeg_progress_message("FFmpeg 合并 0.0%", 0.0),
                Some(download_elapsed),
            );

            let merge_outcome = run_ffmpeg_native_merge_with_fallback(
                app,
                store,
                task,
                &video_path,
                &audio_path,
                &merged_temp_path,
                "FFmpeg 合并 0.0%",
                YOUTUBE_DIRECT_MERGE_START,
                YOUTUBE_DIRECT_MERGE_END,
                Some(total_bytes),
                Some(download_elapsed),
            )
            .await;

            match merge_outcome {
                Ok(FfmpegMergeOutcome::Completed { output_path: actual_merged }) => {
                    let actual_final = if actual_merged == merged_temp_path {
                        final_path
                    } else if let Some(ext) = actual_merged.extension() {
                        final_path.with_extension(ext)
                    } else {
                        final_path
                    };
                    if let Err(err) =
                        finalize_direct_single_stream_async(&actual_merged, &actual_final).await
                    {
                        cleanup_chunked_temp_files(&actual_merged);
                        if actual_merged != merged_temp_path {
                            cleanup_chunked_temp_files(&merged_temp_path);
                        }
                        cleanup_chunked_temp_files(&video_path);
                        cleanup_chunked_temp_files(&audio_path);
                        Err(err)
                    } else {
                        let _ = tokio_fs::remove_file(&video_path).await;
                        let _ = tokio_fs::remove_file(&audio_path).await;
                        Ok(actual_final)
                    }
                }
                Ok(FfmpegMergeOutcome::Restarting) => {
                    let _ = remove_direct_download_cancellation(store, &task.id).await;
                    return Ok(true);
                }
                Err(err) => {
                    if should_cleanup_temp_files_on_error(&err) {
                        cleanup_chunked_temp_files(&video_path);
                        cleanup_chunked_temp_files(&audio_path);
                        cleanup_chunked_temp_files(&merged_temp_path);
                    }
                    Err(err)
                }
            }
            }
        }
    };

    let actual_final_path = match result {
        Ok(path) => {
            let _ = remove_direct_download_cancellation(store, &task.id).await;
            path
        }
        Err(err) if is_control_error(&err) => {
            let _ = remove_direct_download_cancellation(store, &task.id).await;
            store
                .tasks
                .active_network_transfer_jobs
                .lock()
                .await
                .remove(&task.id);
            store.tasks.slot_notify.notify_waiters();
            return Err(err);
        }
        Err(err) => {
            let _ = remove_direct_download_cancellation(store, &task.id).await;
            append_bili_merge_debug_log(task, format!("[youtube_direct] fallback_error={err}"));
            timing_debug_log(
                "youtube_direct:fallback",
                &format!("id={} error={err}", task.id),
            );
            circuit_breaker_record_failure();
            // 回退到 yt-dlp 下载时确保任务仍占用网络并发槽位，避免并发数超限。
            store
                .tasks
                .active_network_transfer_jobs
                .lock()
                .await
                .insert(task.id.clone());
            return Ok(false);
        }
    };

    store
        .tasks
        .active_network_transfer_jobs
        .lock()
        .await
        .remove(&task.id);
    store.tasks.slot_notify.notify_waiters();

    circuit_breaker_record_success();

    let post_elapsed_base = advance_direct_stage_elapsed(
        pre_run_elapsed_seconds,
        process_started_at.elapsed().as_secs(),
        local_download_elapsed_seconds,
    );
    let warnings = run_post_download_assets_with_progress(
        app,
        store,
        task,
        request,
        true,
        Some(post_elapsed_base),
        "youtube_direct:post_process",
        calibrated_clip_window,
    )
    .await;
    let completion_message = if warnings.is_empty() {
        "下载完成".to_string()
    } else {
        format!("下载完成，但部分附加资源处理失败: {}", warnings.join("；"))
    };

    let finished_at = now_string();
    let final_size = tokio_fs::metadata(&actual_final_path)
        .await
        .ok()
        .map(|m| m.len())
        .or(task.total_bytes);
    let actual_container = actual_final_path
        .extension()
        .and_then(|v| v.to_str())
        .map(|v| v.trim().to_ascii_lowercase())
        .filter(|v| !v.is_empty())
        .or_else(|| task.container.clone());

    // 在将 task.status 改为 finished 之前采集快照，并用本地墙钟计时下限兜底，
    // 确保纯下载耗时（download_elapsed_seconds）与平均速度绝不回退或虚高。
    let wall_total_elapsed = advance_direct_stage_elapsed(
        pre_run_elapsed_seconds,
        process_started_at.elapsed().as_secs(),
        local_download_elapsed_seconds,
    );
    let timing = compute_history_task_timing_snapshot(store, &task.id, task);
    let completed_download_elapsed = timing
        .download_elapsed_seconds
        .max(local_download_elapsed_seconds.unwrap_or(0))
        .max(1);
    let completed_video_elapsed = timing
        .video_download_elapsed_seconds
        .max(local_video_download_elapsed_seconds.unwrap_or(0));
    let completed_elapsed = timing
        .elapsed_seconds
        .max(wall_total_elapsed)
        .max(completed_download_elapsed);

    let store_max_speed = store
        .tasks
        .active_tasks
        .try_lock()
        .ok()
        .and_then(|tasks| {
            tasks
                .iter()
                .find(|item| item.id == task.id)
                .and_then(|item| item.max_speed.clone())
        })
        .or_else(|| {
            store.tasks.history.try_lock().ok().and_then(|history| {
                history
                    .iter()
                    .find(|item| item.id == task.id)
                    .and_then(|item| item.max_speed.clone())
            })
        });
    task.max_speed = update_max_speed(local_max_speed.as_deref(), store_max_speed.as_deref())
        .or_else(|| task.max_speed.clone());
    task.status = "finished".to_string();
    task.progress = 100.0;
    task.speed = None;
    task.eta = None;
    task.finished_at = Some(finished_at.clone());
    task.container = actual_container;
    task.total_bytes = final_size;
    task.downloaded_bytes = final_size;
    task.last_message = Some(completion_message.clone());
    task.elapsed_seconds = completed_elapsed;
    task.download_elapsed_seconds = Some(completed_download_elapsed);
    task.video_download_elapsed_seconds =
        (completed_video_elapsed > 0).then_some(completed_video_elapsed);
    task.average_speed = compute_task_average_speed(task);

    let _ = update_history_metadata(store, task).await;
    let _ = update_history_status(
        store,
        &task.id,
        "finished",
        Some(completion_message.clone()),
        Some(100.0),
        Some(completed_elapsed),
        Some(finished_at.clone()),
    )
    .await;
    let _ = upsert_completed_history_task(store, task).await;
    let _ = remove_process(store, &task.id).await;
    let _ = emit_download_progress(
        app,
        store,
        ProgressPayload {
            id: task.id.clone(),
            url: Some(task.url.clone()),
            output_dir: Some(task.output_dir.clone()),
            title: task.title.clone(),
            thumbnail: task.thumbnail.clone(),
            resolution: task.resolution.clone(),
            container: task.container.clone(),
            audio_quality: task.audio_quality.clone(),
            codec: task.codec.clone(),
            audio_codec: task.audio_codec.clone(),
            duration: task.duration,
            total_bytes: task.total_bytes,
            downloaded_bytes: task.downloaded_bytes,
            video_total_bytes: task.video_total_bytes,
            progress: Some(100.0),
            speed: None,
            max_speed: task.max_speed.clone(),
            average_speed: task.average_speed.clone(),
            eta: None,
            message: Some(completion_message),
            status: Some("finished".to_string()),
            elapsed_seconds: Some(task.elapsed_seconds),
            download_elapsed_seconds: task.download_elapsed_seconds,
            video_download_elapsed_seconds: task.video_download_elapsed_seconds,
            finished_at: Some(finished_at),
        },
        "youtube_direct:finished",
    );

    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_direct_format(id: &str, protocol: &str, ext: &str, url: &str) -> YtDlpDirectJsonFormat {
        YtDlpDirectJsonFormat {
            format_id: Some(id.to_string()),
            url: Some(url.to_string()),
            protocol: Some(protocol.to_string()),
            ext: Some(ext.to_string()),
            resolution: Some("3840x2160".to_string()),
            width: Some(3840.0),
            height: Some(2160.0),
            vcodec: Some("vp09.00.50.08".to_string()),
            acodec: Some("none".to_string()),
            abr: None,
            asr: None,
            http_headers: None,
            cookies: None,
            filesize: Some(50 * 1024 * 1024),
            filesize_approx: None,
            has_drm: Some(false),
        }
    }

    fn sample_info() -> YtDlpDirectJsonInfo {
        YtDlpDirectJsonInfo {
            title: Some("Sample 4K Video".to_string()),
            thumbnail: Some("https://i.ytimg.com/vi/test/maxresdefault.jpg".to_string()),
            duration: Some(1804.0),
            is_live: Some(false),
            live_status: Some("not_live".to_string()),
            ext: Some("mp4".to_string()),
            resolution: None,
            width: None,
            height: None,
            vcodec: None,
            acodec: None,
            abr: None,
            asr: None,
            requested_formats: None,
            formats: None,
            format_id: None,
            url: None,
            protocol: None,
            http_headers: None,
            cookies: None,
            filesize: None,
            filesize_approx: None,
            has_drm: None,
        }
    }

    #[test]
    fn is_direct_http_format_accepts_only_valid_non_live_http_streams() {
        let info = sample_info();
        let valid = sample_direct_format(
            "137",
            "https",
            "mp4",
            "https://rr1---sn.googlevideo.com/videoplayback?sig=secret",
        );
        assert!(is_direct_http_format(&info, &valid));

        // 拒绝 HLS / DASH / SABR
        for proto in ["m3u8", "m3u8_native", "http_dash_segments", "sabr", "rtmp"] {
            let f = sample_direct_format("137", proto, "mp4", "https://example.com/stream");
            assert!(!is_direct_http_format(&info, &f), "should reject {proto}");
        }

        // 拒绝清单后缀
        let m3u8 = sample_direct_format("137", "https", "mp4", "https://example.com/index.m3u8?a=1");
        assert!(!is_direct_http_format(&info, &m3u8));

        // 拒绝 DRM
        let mut drm = valid.clone();
        drm.has_drm = Some(true);
        assert!(!is_direct_http_format(&info, &drm));

        // 拒绝无体积信息
        let mut no_size = valid.clone();
        no_size.filesize = None;
        no_size.filesize_approx = None;
        assert!(!is_direct_http_format(&info, &no_size));

        // 拒绝直播
        let mut live_info = info.clone();
        live_info.is_live = Some(true);
        assert!(!is_direct_http_format(&live_info, &valid));
    }

    #[test]
    fn build_youtube_direct_headers_preserves_headers_and_forces_identity_encoding() {
        let mut raw = HashMap::new();
        raw.insert("User-Agent".to_string(), "Mozilla/5.0 Test".to_string());
        raw.insert("Accept-Encoding".to_string(), "gzip, deflate, br".to_string());
        raw.insert("Referer".to_string(), "https://www.youtube.com/".to_string());
        raw.insert("Range".to_string(), "bytes=0-1".to_string());

        let headers = build_youtube_direct_headers(Some(&raw), Some("SID=abc123"));
        assert_eq!(headers.get("user-agent").unwrap(), "Mozilla/5.0 Test");
        assert_eq!(headers.get("referer").unwrap(), "https://www.youtube.com/");
        assert_eq!(headers.get(ACCEPT_ENCODING).unwrap(), "identity");
        assert_eq!(headers.get(COOKIE).unwrap(), "SID=abc123");
        assert!(headers.get("range").is_none());
    }

    #[test]
    fn redact_url_for_log_strips_query_secrets() {
        assert_eq!(
            redact_url_for_log("https://rr1.googlevideo.com/videoplayback?expire=123&sig=abc"),
            "https://rr1.googlevideo.com/videoplayback?<redacted>"
        );
        assert_eq!(
            redact_url_for_log("https://example.com/file.mp4"),
            "https://example.com/file.mp4"
        );
    }

    #[test]
    fn resolve_youtube_direct_connections_handles_auto_and_explicit() {
        assert_eq!(resolve_youtube_direct_connections(3 * 1024 * 1024, None), 1);
        assert_eq!(resolve_youtube_direct_connections(15 * 1024 * 1024, None), 2);
        assert_eq!(resolve_youtube_direct_connections(80 * 1024 * 1024, None), 4);
        assert_eq!(resolve_youtube_direct_connections(300 * 1024 * 1024, None), 8);
        assert_eq!(resolve_youtube_direct_connections(800 * 1024 * 1024, None), 16);
        assert_eq!(resolve_youtube_direct_connections(1024, Some(6)), 6);
        assert_eq!(resolve_youtube_direct_connections(1024, Some(99)), 16);
    }

    #[test]
    fn find_matching_direct_stream_matches_exact_format_id_and_ext() {
        let mut info = sample_info();
        info.formats = Some(vec![
            sample_direct_format("137", "https", "mp4", "https://example.com/137.mp4"),
            sample_direct_format("248", "https", "webm", "https://example.com/248.webm"),
        ]);
        let found = find_matching_direct_stream_in_json(&info, "137", "mp4").unwrap();
        assert_eq!(found.format_id, "137");
        assert_eq!(found.url, "https://example.com/137.mp4");
        assert!(find_matching_direct_stream_in_json(&info, "137", "webm").is_none());
        assert!(find_matching_direct_stream_in_json(&info, "999", "mp4").is_none());
    }

    #[test]
    fn circuit_breaker_opens_after_threshold_and_resets_after_cooldown() {
        let mut breaker = YoutubeDirectCircuitBreaker::default();
        let t0 = Instant::now();
        assert!(!breaker.is_open(t0));
        breaker.record_failure(t0);
        breaker.record_failure(t0 + Duration::from_secs(10));
        assert!(!breaker.is_open(t0 + Duration::from_secs(10)));
        breaker.record_failure(t0 + Duration::from_secs(20));
        assert!(breaker.is_open(t0 + Duration::from_secs(21)));
        assert!(!breaker.is_open(t0 + Duration::from_secs(20) + CIRCUIT_BREAKER_COOLDOWN + Duration::from_secs(1)));
    }

    #[test]
    fn cleanup_chunked_temp_files_removes_data_and_metadata() {
        let dir = std::env::temp_dir().join(format!(
            "yb_yt_direct_cleanup_{}",
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let _ = fs::create_dir_all(&dir);
        let data = dir.join("video.ytdirect.video.mp4");
        let meta = chunk_progress_file_path(&data);
        fs::write(&data, b"partial").unwrap();
        fs::write(&meta, b"{}").unwrap();
        cleanup_chunked_temp_files(&data);
        assert!(!data.exists());
        assert!(!meta.exists());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn advance_direct_stage_elapsed_accumulates_video_and_audio_monotonically() {
        // 复现 2.65 GB 视频耗时 75s + 音频耗时 2s 的真实场景：
        // 音频结束时总下载耗时必须是 77s（平均速度 ~35 MB/s），绝不能被重置为 2s（1.33 GB/s）
        let video_elapsed = advance_direct_stage_elapsed(0, 75, None);
        assert_eq!(video_elapsed, 75);
        let total_download_elapsed = advance_direct_stage_elapsed(0, 77, Some(video_elapsed));
        assert_eq!(total_download_elapsed, 77);

        // 即使墙钟抖动小于上一阶段值，也必须保持单调不回退
        let non_regressing = advance_direct_stage_elapsed(0, 74, Some(video_elapsed));
        assert_eq!(non_regressing, 75);
        assert_eq!(advance_direct_stage_elapsed(0, 0, None), 1);
    }

    #[test]
    fn apply_youtube_direct_selected_metadata_updates_real_4k_codecs_and_audio_bitrate() {
        let mut info = sample_info();
        let video_fmt = sample_direct_format(
            "313",
            "https",
            "webm",
            "https://rr1.googlevideo.com/videoplayback?id=v",
        );
        let mut audio_fmt = sample_direct_format(
            "140",
            "https",
            "m4a",
            "https://rr1.googlevideo.com/videoplayback?id=a",
        );
        audio_fmt.resolution = Some("audio only".to_string());
        audio_fmt.width = None;
        audio_fmt.height = None;
        audio_fmt.vcodec = Some("none".to_string());
        audio_fmt.acodec = Some("mp4a.40.2".to_string());
        audio_fmt.abr = Some(129.4);
        audio_fmt.filesize = Some(29 * 1024 * 1024);
        info.requested_formats = Some(vec![video_fmt, audio_fmt]);

        let plan = build_youtube_direct_plan_from_json(&info).expect("valid muxed plan");
        let mut task = DownloadTask::default();
        task.codec = Some("H.264".to_string()); // 用户初始偏好 H.264，但 4K 实际回退到了 VP9
        let mut req = DownloadRequest::default();
        req.selected_container = Some("mp4".to_string());

        apply_youtube_direct_selected_metadata(&mut task, &info, &plan, &req);
        assert_eq!(task.resolution.as_deref(), Some("3840x2160"));
        assert_eq!(task.codec.as_deref(), Some("VP9"));
        assert_eq!(task.audio_codec.as_deref(), Some("AAC"));
        assert_eq!(task.audio_quality.as_deref(), Some("129K"));
        assert_eq!(task.container.as_deref(), Some("mp4"));
        assert_eq!(task.duration, Some(1804));
        assert_eq!(task.total_bytes, Some(79 * 1024 * 1024));
    }

    #[test]
    fn resume_fast_path_detection_and_pause_vs_cancel_cleanup_rules() {
        assert!(!should_cleanup_temp_files_on_error("任务已暂停"));
        assert!(should_cleanup_temp_files_on_error("任务已取消"));
        assert!(should_cleanup_temp_files_on_error("分片下载失败: 403"));

        let dir = std::env::temp_dir().join(format!(
            "yb_yt_direct_resume_test_{}",
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir_all(&dir).unwrap();

        let mut task = DownloadTask::default();
        task.id = "task-resume-123".to_string();
        task.output_dir = dir.to_string_lossy().to_string();
        let mut req = DownloadRequest::default();
        req.url = "https://www.youtube.com/watch?v=dQw4w9WgXcQ".to_string();

        // 无 .ytdirect.* 临时文件时，续传应交回原生 yt-dlp
        assert!(!has_existing_youtube_direct_temp_files(&task));
        assert!(!should_attempt_youtube_direct_fast_path(&req, &task, false, true));
        // 新任务正常进入快路径
        assert!(should_attempt_youtube_direct_fast_path(&req, &task, false, false));

        // 存在 .ytdirect.* 临时文件时，续传应继续走直链分片断点续传
        let temp_file = dir.join(format!("{}.ytdirect.video.mp4", build_merge_temp_stem(&task)));
        fs::write(&temp_file, b"partial").unwrap();
        assert!(has_existing_youtube_direct_temp_files(&task));
        assert!(should_attempt_youtube_direct_fast_path(&req, &task, false, true));

        let _ = fs::remove_dir_all(&dir);
    }
}
