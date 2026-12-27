use std::process::Command;
use std::sync::Arc;
use std::time::Duration;

use tauri::async_runtime;
use tokio::process::Child;
use tokio::sync::Mutex as AsyncMutex;

use super::bili_direct::should_use_bilibili_direct_download;
use super::{INTERNAL_FFMPEG_PROGRESS_PREFIX, INTERNAL_YT_DLP_STREAM_METADATA_PREFIX};
use crate::app::auth::{
    bili_cookie_path, prepare_bilibili_cookies_file_for_yt_dlp,
    prepare_youtube_cookies_file_for_yt_dlp,
};
use crate::app::models::{DownloadRequest, DownloadTask, ProgressPayload};
use crate::app::preview::{
    is_bilibili_url, is_youtube_url, normalize_audio_codec, normalize_audio_quality,
    normalize_resolution, normalize_video_codec,
};
use crate::app::runtime::{
    append_debug_log_line, compute_history_task_elapsed_seconds, should_emit_progress,
    update_history_progress, update_max_speed,
};
use crate::app::state::DownloadStore;

#[derive(Debug, Default, PartialEq, Eq)]
pub(super) struct YtDlpSelectedStreamMetadata {
    pub(super) resolution: Option<String>,
    pub(super) codec: Option<String>,
    pub(super) audio_codec: Option<String>,
    pub(super) audio_quality: Option<String>,
}

pub(super) fn parse_yt_dlp_selected_stream_metadata(line: &str) -> Option<YtDlpSelectedStreamMetadata> {
    let payload = line.strip_prefix(INTERNAL_YT_DLP_STREAM_METADATA_PREFIX)?;
    let mut raw_resolution: Option<&str> = None;
    let mut width: Option<u64> = None;
    let mut height: Option<u64> = None;
    let mut raw_vcodec: Option<&str> = None;
    let mut raw_acodec: Option<&str> = None;
    let mut abr: Option<u64> = None;

    for pair in payload.split('|') {
        let Some((key, value)) = pair.split_once('=') else {
            continue;
        };
        let cleaned = value.trim();
        let valid = !cleaned.is_empty()
            && !cleaned.eq_ignore_ascii_case("na")
            && !cleaned.eq_ignore_ascii_case("none")
            && !cleaned.eq_ignore_ascii_case("unknown");
        if !valid {
            continue;
        }
        match key.trim() {
            "resolution" => raw_resolution = Some(cleaned),
            "width" => {
                width = cleaned
                    .parse::<f64>()
                    .ok()
                    .filter(|value| *value > 0.0)
                    .map(|value| value.round() as u64);
            }
            "height" => {
                height = cleaned
                    .parse::<f64>()
                    .ok()
                    .filter(|value| *value > 0.0)
                    .map(|value| value.round() as u64);
            }
            "vcodec" => raw_vcodec = Some(cleaned),
            "acodec" => raw_acodec = Some(cleaned),
            "abr" => {
                abr = cleaned
                    .parse::<f64>()
                    .ok()
                    .filter(|value| *value > 0.0)
                    .map(|value| value.round() as u64);
            }
            _ => {}
        }
    }

    let resolution = normalize_resolution(raw_resolution, width, height);
    let codec = normalize_video_codec(raw_vcodec);
    let audio_codec = normalize_audio_codec(raw_acodec);
    let audio_quality = normalize_audio_quality(abr, None, raw_acodec);

    if resolution.is_none() && codec.is_none() && audio_codec.is_none() && audio_quality.is_none() {
        return None;
    }

    Some(YtDlpSelectedStreamMetadata {
        resolution,
        codec,
        audio_codec,
        audio_quality,
    })
}
pub(super) const DIRECT_FFMPEG_PROGRESS_END: f64 = 99.8;
pub(super) const YOUTUBE_COOKIE_REFRESH_TIMEOUT: Duration = Duration::from_secs(2);
pub(super) const DOWNLOAD_PROBE_TIMEOUT: Duration = Duration::from_secs(3);
pub(super) const YOUTUBE_NATIVE_MERGE_PROBE_TIMEOUT: Duration = Duration::from_secs(30);

pub(super) fn sync_runtime_task_metrics(
    store: &DownloadStore,
    id: &str,
    max_speed: Option<String>,
    average_speed: Option<String>,
    elapsed_seconds: Option<u64>,
    download_elapsed_seconds: Option<u64>,
    video_download_elapsed_seconds: Option<u64>,
) {
    let apply = |item: &mut DownloadTask| {
        item.max_speed = max_speed.clone().or(item.max_speed.clone());
        item.average_speed = average_speed.clone().or(item.average_speed.clone());
        if let Some(elapsed) = elapsed_seconds {
            item.elapsed_seconds = elapsed;
        }
        if let Some(download_elapsed) = download_elapsed_seconds {
            item.download_elapsed_seconds = Some(download_elapsed);
        }
        if let Some(video_download_elapsed) = video_download_elapsed_seconds {
            item.video_download_elapsed_seconds = Some(video_download_elapsed);
        }
    };

    let id_owned = id.to_string();
    if let Ok(mut active_tasks) = store.tasks.active_tasks.try_lock() {
        if let Some(item) = active_tasks.iter_mut().find(|item| item.id == id) {
            apply(item);
        }
    } else {
        let store_for_retry = store.clone();
        let id_for_retry = id_owned.clone();
        let max_speed_for_retry = max_speed.clone();
        let average_speed_for_retry = average_speed.clone();
        async_runtime::spawn(async move {
            let mut active_tasks = store_for_retry.tasks.active_tasks.lock().await;
            if let Some(item) = active_tasks.iter_mut().find(|item| item.id == id_for_retry) {
                item.max_speed = max_speed_for_retry.or(item.max_speed.clone());
                item.average_speed = average_speed_for_retry.or(item.average_speed.clone());
                if let Some(elapsed) = elapsed_seconds {
                    item.elapsed_seconds = elapsed;
                }
                if let Some(download_elapsed) = download_elapsed_seconds {
                    item.download_elapsed_seconds = Some(download_elapsed);
                }
                if let Some(video_download_elapsed) = video_download_elapsed_seconds {
                    item.video_download_elapsed_seconds = Some(video_download_elapsed);
                }
            }
        });
    }
    if let Ok(mut history) = store.tasks.history.try_lock() {
        if let Some(item) = history.iter_mut().find(|item| item.id == id) {
            apply(item);
        }
    } else {
        let store_for_retry = store.clone();
        let id_for_retry = id_owned;
        async_runtime::spawn(async move {
            let mut history = store_for_retry.tasks.history.lock().await;
            if let Some(item) = history.iter_mut().find(|item| item.id == id_for_retry) {
                item.max_speed = max_speed.or(item.max_speed.clone());
                item.average_speed = average_speed.or(item.average_speed.clone());
                if let Some(elapsed) = elapsed_seconds {
                    item.elapsed_seconds = elapsed;
                }
                if let Some(download_elapsed) = download_elapsed_seconds {
                    item.download_elapsed_seconds = Some(download_elapsed);
                }
                if let Some(video_download_elapsed) = video_download_elapsed_seconds {
                    item.video_download_elapsed_seconds = Some(video_download_elapsed);
                }
            }
        });
    }
}

/// 判断调整限速后是否需要重启当前运行中的任务（B 站/YouTube 直链分片引擎均在循环内动态读取限速）。
pub(in crate::app) fn should_restart_running_task_for_speed_limit(request: &DownloadRequest) -> bool {
    !should_use_bilibili_direct_download(request)
        && !crate::app::preview::is_youtube_url(&request.url)
}

/// 把浏览器 Cookie 或 cookies.txt 参数追加到 yt-dlp 命令中，并返回最终使用的 Cookie 文件路径。
/// B 站链接只使用 B 站 Cookie（优先已登录的 bili_cookie_path），避免被后续 YouTube cookies_file 覆盖。
pub(super) async fn append_yt_dlp_cookie_args(
    command: &mut Command,
    request: &DownloadRequest,
) -> Vec<String> {
    let mut used_cookie_paths = Vec::new();

    if is_bilibili_url(&request.url) {
        let cookie_path = bili_cookie_path();
        if cookie_path.exists() {
            let cookie_path_str = cookie_path.to_string_lossy().to_string();
            if let Ok(prepared) = prepare_bilibili_cookies_file_for_yt_dlp(&cookie_path_str).await {
                if !prepared.trim().is_empty() {
                    command.args(["--cookies", &prepared]);
                    used_cookie_paths.push(prepared);
                    return used_cookie_paths;
                }
            }
        }
        if let Some(cookies_file) = request.cookies_file.as_deref().map(str::trim) {
            if !cookies_file.is_empty() {
                if let Ok(prepared) = prepare_bilibili_cookies_file_for_yt_dlp(cookies_file).await {
                    if !prepared.trim().is_empty() {
                        command.args(["--cookies", &prepared]);
                        used_cookie_paths.push(prepared);
                    }
                }
            }
        }
        return used_cookie_paths;
    }

    if let Some(cookies_file) = request.cookies_file.as_deref().map(str::trim) {
        if !cookies_file.is_empty() {
            if let Ok(prepared) = prepare_youtube_cookies_file_for_yt_dlp(cookies_file).await {
                if !prepared.trim().is_empty() {
                    command.args(["--cookies", &prepared]);
                    used_cookie_paths.push(prepared);
                }
            }
        }
    }

    used_cookie_paths
}

/// 规范化下载限速文本，统一为空或 `unlimited` 时的内部表示。
pub(super) fn normalize_audio_extract_format(value: Option<&str>) -> &'static str {
    match value
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(|value| value.to_ascii_lowercase())
        .as_deref()
    {
        Some("aac") => "aac",
        Some("alac") => "alac",
        Some("flac") => "flac",
        Some("m4a") | Some("mp4") | Some("mov") => "m4a",
        Some("mp3") => "mp3",
        Some("ogg") => "ogg",
        Some("opus") | Some("webm") => "opus",
        Some("vorbis") => "vorbis",
        Some("wav") => "wav",
        _ => "mp3",
    }
}

pub(super) fn should_apply_audio_quality_postprocess(
    audio_format: &str,
    selected_audio_codec: Option<&str>,
) -> bool {
    match audio_format {
        // m4a 通常对应 AAC 源流，已在 format selector 里按音质筛过，
        // 这里再传 --audio-quality 会把轻量抽取放大成整段重编码。
        "m4a" => !matches!(selected_audio_codec.map(str::trim), Some("AAC")),
        _ => true,
    }
}

pub(super) fn should_download_audio_without_extract(
    audio_format: &str,
    selected_audio_codec: Option<&str>,
) -> bool {
    matches!(
        (audio_format, selected_audio_codec.map(str::trim)),
        ("m4a", Some("AAC")) | ("opus", Some("Opus"))
    )
}

/// 判断当前合集/番剧单集是否需要放宽格式条件后重试（同时覆盖 YouTube 与 B 站合集/番剧）。
pub(super) fn should_retry_collection_with_relaxed_format(
    task: &DownloadTask,
    request: &DownloadRequest,
    stderr_text: &str,
) -> bool {
    (is_youtube_url(&request.url) || is_bilibili_url(&request.url))
        && task
            .collection_title
            .as_deref()
            .map(str::trim)
            .is_some_and(|value| !value.is_empty())
        && stderr_text.contains("Requested format is not available")
        && (request.selected_resolution.is_some()
            || request.selected_container.is_some()
            || request.audio_quality.is_some()
            || request.codec.is_some()
            || request.audio_codec.is_some()
            || request.selected_audio_track.is_some())
}

pub(super) fn should_retry_with_relaxed_codec_filters(request: &DownloadRequest, stderr_text: &str) -> bool {
    stderr_text.contains("Requested format is not available")
        && (request.codec.is_some() || request.audio_codec.is_some())
}

pub(super) fn build_relaxed_codec_retry_request(request: &DownloadRequest) -> DownloadRequest {
    let mut retry_request = request.clone();
    retry_request.codec = None;
    retry_request.audio_codec = None;
    retry_request
}

/// 构建用于放宽格式条件重试的 YouTube 合集下载请求。
pub(super) fn build_relaxed_youtube_collection_retry_request(request: &DownloadRequest) -> DownloadRequest {
    let mut retry_request = request.clone();
    retry_request.selected_resolution = None;
    retry_request.selected_container = None;
    retry_request.audio_quality = None;
    retry_request.codec = None;
    retry_request.audio_codec = None;
    retry_request.selected_audio_track = None;
    retry_request
}

/// 用新的子进程句柄和 PID 替换任务当前记录的运行进程信息。
pub(super) async fn replace_running_process(
    store: &DownloadStore,
    task_id: &str,
    child: Arc<AsyncMutex<Child>>,
) -> Result<(), String> {
    let pid = child
        .lock()
        .await
        .id()
        .ok_or_else(|| "无法读取下载进程 PID".to_string())?;
    {
        let mut processes = store.proc_registry.processes.lock().await;
        processes.insert(task_id.to_string(), child);
    }
    {
        let mut process_ids = store.proc_registry.process_ids.lock().await;
        process_ids.insert(task_id.to_string(), pid);
    }
    Ok(())
}

/// 仅消费 paused/cancelled 控制指令并转换为对应错误，避免吞掉 restarting 或返回 Ok(()) 导致任务卡在 running。
pub(super) async fn check_pause_or_cancel_before_process_start(
    store: &DownloadStore,
    task_id: &str,
) -> Result<(), String> {
    let mut actions = store.proc_registry.control_actions.lock().await;
    match actions.get(task_id).map(String::as_str) {
        Some("paused") => {
            actions.remove(task_id);
            Err("任务已暂停".to_string())
        }
        Some("cancelled") => {
            actions.remove(task_id);
            Err("任务已取消".to_string())
        }
        _ => Ok(()),
    }
}

/// 向前端发送直链下载阶段的进度事件。
pub(in crate::app) fn emit_download_progress<S: crate::app::event_sink::EventSink + ?Sized>(
    app: &S,
    store: &DownloadStore,
    payload: ProgressPayload,
    _source: &str,
) -> bool {
    let next_status = payload.status.as_deref().unwrap_or_default();
    if next_status == "running" {
        let pending_action = store
            .proc_registry.control_actions
            .try_lock()
            .ok()
            .and_then(|actions| actions.get(&payload.id).cloned());
        let active_status = store.tasks.active_tasks.try_lock().ok().and_then(|tasks| {
            tasks
                .iter()
                .find(|item| item.id == payload.id)
                .map(|item| item.status.clone())
        });
        if matches!(pending_action.as_deref(), Some("paused" | "cancelled"))
            || matches!(active_status.as_deref(), Some("paused" | "cancelled"))
        {
            return false;
        }
    }
    crate::app::event_sink::emit_typed_event(app, "download://progress", &payload).is_ok()
}

pub(super) fn emit_direct_stage_progress<S: crate::app::event_sink::EventSink + ?Sized>(
    app: &S,
    store: &DownloadStore,
    task: &DownloadTask,
    progress: f64,
    downloaded_bytes: Option<u64>,
    speed: Option<String>,
    average_speed: Option<String>,
    eta: Option<String>,
    message: &str,
    elapsed_seconds_override: Option<u64>,
) {
    let should_emit =
        should_emit_progress(store, &task.id, progress, speed.as_deref(), eta.as_deref())
            .unwrap_or(true);
    if !should_emit {
        return;
    }

    let effective_elapsed_seconds = elapsed_seconds_override
        .unwrap_or_else(|| compute_history_task_elapsed_seconds(store, &task.id, task));
    let _ = update_history_progress(
        store,
        &task.id,
        progress,
        downloaded_bytes,
        None,
        speed.clone(),
        eta.clone(),
        Some(message.to_string()),
        Some(effective_elapsed_seconds),
    );
    let max_speed = update_max_speed(task.max_speed.as_deref(), speed.as_deref());
    sync_runtime_task_metrics(
        store,
        &task.id,
        max_speed.clone(),
        average_speed.clone(),
        Some(effective_elapsed_seconds),
        None,
        None,
    );
    let apply_active_snapshot = |item: &mut DownloadTask| {
        item.progress = progress;
        item.downloaded_bytes = downloaded_bytes;
        item.speed = speed.clone();
        item.max_speed = max_speed.clone().or(item.max_speed.clone());
        item.average_speed = average_speed.clone().or(item.average_speed.clone());
        item.eta = eta.clone();
        item.last_message = Some(message.to_string());
        item.elapsed_seconds = effective_elapsed_seconds;
    };
    if let Ok(mut active_tasks) = store.tasks.active_tasks.try_lock() {
        if let Some(item) = active_tasks.iter_mut().find(|item| item.id == task.id) {
            apply_active_snapshot(item);
        }
    } else {
        let store_for_retry = store.clone();
        let task_id = task.id.clone();
        let speed_for_retry = speed.clone();
        let average_speed_for_retry = average_speed.clone();
        let eta_for_retry = eta.clone();
        let message_for_retry = message.to_string();
        let max_speed_for_retry = max_speed.clone();
        async_runtime::spawn(async move {
            let mut active_tasks = store_for_retry.tasks.active_tasks.lock().await;
            if let Some(item) = active_tasks.iter_mut().find(|item| item.id == task_id) {
                item.progress = progress;
                item.downloaded_bytes = downloaded_bytes;
                item.speed = speed_for_retry;
                item.max_speed = max_speed_for_retry.or(item.max_speed.clone());
                item.average_speed = average_speed_for_retry.or(item.average_speed.clone());
                item.eta = eta_for_retry;
                item.last_message = Some(message_for_retry);
                item.elapsed_seconds = effective_elapsed_seconds;
            }
        });
    }
    append_bili_merge_debug_log(
        task,
        format!(
            "emit_direct_stage_progress payload progress={progress:.3} downloaded_bytes={} speed={:?} average_speed={:?} eta={:?} elapsed={} message={}",
            downloaded_bytes
                .map(|value| value.to_string())
                .unwrap_or_else(|| "-".to_string()),
            speed,
            average_speed,
            eta,
            effective_elapsed_seconds,
            message
        ),
    );
    let payload = ProgressPayload {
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
        downloaded_bytes,
        video_total_bytes: task.video_total_bytes,
        progress: Some(progress),
        speed,
        max_speed,
        average_speed,
        eta,
        message: Some(message.to_string()),
        status: Some("running".to_string()),
        elapsed_seconds: Some(effective_elapsed_seconds),
        download_elapsed_seconds: None,
        video_download_elapsed_seconds: None,
        finished_at: None,
    };
    let _ = emit_download_progress(app, store, payload, "direct_stage_progress");
}

/// 生成内部使用的 FFmpeg 合并进度消息文本。
pub(super) fn build_ffmpeg_progress_message(label: &str, percent: f64) -> String {
    let cleaned_label = label
        .rsplit_once(' ')
        .map(|(prefix, _)| prefix)
        .unwrap_or(label);
    format!(
        "{INTERNAL_FFMPEG_PROGRESS_PREFIX}{cleaned_label} {:.1}%",
        percent.clamp(0.0, 100.0)
    )
}

/// 向 B 站原生合并调试日志文件追加一条记录。
pub(in crate::app) fn append_bili_merge_debug_log(task: &DownloadTask, line: impl AsRef<str>) {
    append_debug_log_line("bili-direct", &format!("[{}] {}", task.id, line.as_ref()));
}

pub(super) fn append_yt_dlp_bili_debug_log(task: &DownloadTask, line: impl AsRef<str>) {
    append_debug_log_line("bili-yt-dlp", &format!("[{}] {}", task.id, line.as_ref()));
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::event_sink::EventSink;
    use std::sync::Mutex;

    struct MockEventSink {
        emitted: Mutex<Vec<(String, serde_json::Value)>>,
    }

    impl MockEventSink {
        fn new() -> Self {
            Self {
                emitted: Mutex::new(Vec::new()),
            }
        }
    }

    impl EventSink for MockEventSink {
        fn emit_json(&self, event: &str, payload: serde_json::Value) -> Result<(), String> {
            self.emitted
                .lock()
                .expect("lock emitted")
                .push((event.to_string(), payload));
            Ok(())
        }
    }

    fn sample_progress_payload(id: &str, status: &str) -> ProgressPayload {
        ProgressPayload {
            id: id.to_string(),
            url: None,
            output_dir: None,
            progress: Some(50.0),
            speed: Some("5 MiB/s".to_string()),
            average_speed: None,
            max_speed: None,
            eta: Some("00:10".to_string()),
            message: Some("downloading".to_string()),
            status: Some(status.to_string()),
            title: None,
            thumbnail: None,
            total_bytes: None,
            video_total_bytes: None,
            downloaded_bytes: None,
            duration: None,
            resolution: None,
            container: None,
            audio_quality: None,
            codec: None,
            audio_codec: None,
            elapsed_seconds: None,
            download_elapsed_seconds: None,
            video_download_elapsed_seconds: None,
            finished_at: None,
        }
    }

    #[test]
    fn emit_download_progress_suppresses_running_when_task_is_paused() {
        let sink = MockEventSink::new();
        let store = DownloadStore::default();
        store
            .proc_registry
            .control_actions
            .blocking_lock()
            .insert("task-paused".to_string(), "paused".to_string());

        let emitted = emit_download_progress(
            &sink,
            &store,
            sample_progress_payload("task-paused", "running"),
            "test",
        );
        assert!(!emitted);
        assert!(sink.emitted.lock().expect("lock emitted").is_empty());
    }

    #[test]
    fn emit_download_progress_emits_for_active_running_task() {
        let sink = MockEventSink::new();
        let store = DownloadStore::default();

        let emitted = emit_download_progress(
            &sink,
            &store,
            sample_progress_payload("task-active", "running"),
            "test",
        );
        assert!(emitted);
        let events = sink.emitted.lock().expect("lock emitted");
        assert_eq!(events.len(), 1);
        assert_eq!(events[0].0, "download://progress");
        assert_eq!(events[0].1["id"], "task-active");
    }

    #[test]
    fn audio_extract_and_relaxed_retry_helpers() {
        assert_eq!(normalize_audio_extract_format(None), "mp3");
        assert_eq!(normalize_audio_extract_format(Some("MP4")), "m4a");
        assert_eq!(normalize_audio_extract_format(Some("webm")), "opus");
        assert_eq!(normalize_audio_extract_format(Some("flac")), "flac");

        assert!(!should_apply_audio_quality_postprocess("m4a", Some("AAC")));
        assert!(should_apply_audio_quality_postprocess("mp3", Some("AAC")));
        assert!(should_download_audio_without_extract("m4a", Some("AAC")));
        assert!(should_download_audio_without_extract("opus", Some("Opus")));
        assert!(!should_download_audio_without_extract("mp3", Some("AAC")));

        let req = DownloadRequest {
            url: "https://www.youtube.com/watch?v=abc".to_string(),
            codec: Some("av1".to_string()),
            audio_codec: Some("opus".to_string()),
            selected_resolution: Some("1080p".to_string()),
            ..Default::default()
        };
        assert!(should_retry_with_relaxed_codec_filters(
            &req,
            "ERROR: Requested format is not available"
        ));
        let relaxed = build_relaxed_codec_retry_request(&req);
        assert!(relaxed.codec.is_none());
        assert!(relaxed.audio_codec.is_none());
        assert_eq!(relaxed.selected_resolution.as_deref(), Some("1080p"));

        let relaxed_col = build_relaxed_youtube_collection_retry_request(&req);
        assert!(relaxed_col.selected_resolution.is_none());
        assert!(relaxed_col.codec.is_none());
    }

    #[test]
    fn check_pause_or_cancel_preserves_restarting_and_consumes_pause_cancel() {
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .expect("rt");
        rt.block_on(async {
            let store = DownloadStore::default();
            {
                let mut actions = store.proc_registry.control_actions.lock().await;
                actions.insert("t-restart".to_string(), "restarting".to_string());
                actions.insert("t-pause".to_string(), "paused".to_string());
                actions.insert("t-cancel".to_string(), "cancelled".to_string());
            }

            assert!(check_pause_or_cancel_before_process_start(&store, "t-restart")
                .await
                .is_ok());
            assert_eq!(
                store
                    .proc_registry
                    .control_actions
                    .lock()
                    .await
                    .get("t-restart")
                    .map(String::as_str),
                Some("restarting")
            );
            assert_eq!(
                check_pause_or_cancel_before_process_start(&store, "t-pause")
                    .await
                    .unwrap_err(),
                "任务已暂停"
            );
            assert_eq!(
                check_pause_or_cancel_before_process_start(&store, "t-cancel")
                    .await
                    .unwrap_err(),
                "任务已取消"
            );
            assert!(!store
                .proc_registry
                .control_actions
                .lock()
                .await
                .contains_key("t-pause"));
        });
    }

    #[test]
    fn build_ffmpeg_progress_message_clamps_percent() {
        assert_eq!(
            build_ffmpeg_progress_message("FFmpeg 合并 0.0%", 50.0),
            format!("{INTERNAL_FFMPEG_PROGRESS_PREFIX}FFmpeg 合并 50.0%")
        );
        assert_eq!(
            build_ffmpeg_progress_message("FFmpeg 合并 0.0%", 150.0),
            format!("{INTERNAL_FFMPEG_PROGRESS_PREFIX}FFmpeg 合并 100.0%")
        );
        assert_eq!(
            build_ffmpeg_progress_message("FFmpeg 合并 0.0%", -20.0),
            format!("{INTERNAL_FFMPEG_PROGRESS_PREFIX}FFmpeg 合并 0.0%")
        );
    }
}
