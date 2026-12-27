use std::path::PathBuf;
use std::sync::atomic::AtomicBool;
use std::sync::Arc;

use tauri::AppHandle;
use tokio::fs as tokio_fs;
use tokio::sync::Mutex as AsyncMutex;

use super::native_merge::{
    parse_native_merge_temp_component, persist_runtime_native_merge_launch_config_async,
    runtime_native_merge_observation_to_plan, NativeMergeStreamKind, RuntimeNativeMergeObservation,
    YtDlpNativeMergePaths,
};
use super::post_assets::output_path_matches;
use super::runner_helpers::{
    emit_download_progress, parse_yt_dlp_selected_stream_metadata, sync_runtime_task_metrics,
};
use super::speed_limit::parse_progress_total_bytes;
use crate::app::models::{DownloadTask, ProgressPayload};
use crate::app::runtime::{
    compute_history_task_download_elapsed_seconds, compute_history_task_elapsed_seconds,
    compute_history_task_video_download_elapsed_seconds, format_average_speed,
    freeze_history_task_download_elapsed_seconds,
    freeze_history_task_video_download_elapsed_seconds, is_benign_download_log_message,
    normalize_elapsed_seconds_value, parse_output_path, parse_progress, parse_title,
    should_emit_progress, timing_debug_log, update_history_last_error, update_history_metadata,
    update_history_progress, update_history_title, update_max_speed,
};
use crate::app::state::DownloadStore;

/// 解析 yt-dlp 输出行，并把标题、路径、进度和错误同步到历史记录与前端事件。
pub(super) async fn handle_yt_dlp_line(
    app: &AppHandle,
    store: &DownloadStore,
    task: &DownloadTask,
    line: String,
    from_stderr: bool,
    output_path: Option<&Arc<AsyncMutex<Option<String>>>>,
    local_peak_speed: Option<&Arc<AsyncMutex<Option<String>>>>,
    local_video_download_elapsed_seconds: Option<&Arc<AsyncMutex<Option<u64>>>>,
    native_merge_paths: Option<&YtDlpNativeMergePaths>,
    runtime_native_merge_observation: Option<&Arc<AsyncMutex<RuntimeNativeMergeObservation>>>,
    process_started_at: Option<&Arc<AsyncMutex<Option<std::time::Instant>>>>,
    _ffmpeg_progress_stop: Option<&Arc<AsyncMutex<Option<Arc<AtomicBool>>>>>,
) {
    let trimmed = line.trim();
    if trimmed.is_empty() {
        return;
    }

    if !from_stderr {
        if let Some(stream_meta) = parse_yt_dlp_selected_stream_metadata(trimmed) {
            let mut next_task = {
                store
                    .tasks.active_tasks
                    .try_lock()
                    .ok()
                    .and_then(|tasks| tasks.iter().find(|item| item.id == task.id).cloned())
                    .unwrap_or_else(|| task.clone())
            };
            if next_task.media_mode != "audio" {
                if let Some(resolution) = stream_meta.resolution {
                    next_task.resolution = Some(resolution);
                }
                if let Some(codec) = stream_meta.codec {
                    next_task.codec = Some(codec);
                }
            }
            if next_task.media_mode != "video" {
                if let Some(audio_quality) = stream_meta.audio_quality {
                    next_task.audio_quality = Some(audio_quality);
                }
                if let Some(audio_codec) = stream_meta.audio_codec {
                    next_task.audio_codec = Some(audio_codec);
                }
            }
            let _ = update_history_metadata(store, &next_task).await;
            let _ = emit_download_progress(
                app,
                store,
                ProgressPayload {
                    id: next_task.id.clone(),
                    url: Some(next_task.url.clone()),
                    output_dir: Some(next_task.output_dir.clone()),
                    title: next_task.title.clone(),
                    thumbnail: next_task.thumbnail.clone(),
                    resolution: next_task.resolution.clone(),
                    container: next_task.container.clone(),
                    audio_quality: next_task.audio_quality.clone(),
                    codec: next_task.codec.clone(),
                    audio_codec: next_task.audio_codec.clone(),
                    duration: next_task.duration,
                    total_bytes: next_task.total_bytes,
                    downloaded_bytes: next_task.downloaded_bytes,
                    video_total_bytes: next_task.video_total_bytes,
                    progress: None,
                    speed: None,
                    max_speed: next_task.max_speed.clone(),
                    average_speed: next_task.average_speed.clone(),
                    eta: None,
                    message: None,
                    status: None,
                    elapsed_seconds: None,
                    download_elapsed_seconds: next_task.download_elapsed_seconds,
                    video_download_elapsed_seconds: next_task.video_download_elapsed_seconds,
                    finished_at: None,
                },
                "yt_dlp:selected_stream",
            );
            return;
        }
    }

    let process_started_elapsed_before = process_started_at
        .and_then(|shared_started_at| shared_started_at.try_lock().ok())
        .and_then(|guard| {
            guard
                .as_ref()
                .map(|started_at| started_at.elapsed().as_secs())
        });
    timing_debug_log(
        "download:yt_dlp_line:received",
        &format!(
            "id={} from_stderr={} task_started_at={} task_elapsed_seconds={} computed_task_elapsed_seconds={} process_started_elapsed_before={} line={}",
            task.id,
            from_stderr,
            task.started_at
                .map(|value| value.to_string())
                .unwrap_or_else(|| "-".to_string()),
            task.elapsed_seconds,
            compute_history_task_elapsed_seconds(store, &task.id, task),
            process_started_elapsed_before
                .map(|value| value.to_string())
                .unwrap_or_else(|| "-".to_string()),
            trimmed,
        ),
    );

    if from_stderr && should_capture_stderr_failure_line(trimmed) {
        let _ = update_history_last_error(store, &task.id, Some(trimmed.to_string()));
    }

    if let (Some(shared_path), Some(path)) = (output_path, parse_output_path(trimmed)) {
        if let Ok(mut current_path) = shared_path.try_lock() {
            *current_path = Some(path.clone());
        }
        if trimmed.starts_with("FILE: ") {
            return;
        }
        if let Some((format_id, ext, kind)) = parse_native_merge_temp_component(task, &path) {
            timing_debug_log(
                "download:native_merge:runtime_observed_path",
                &format!(
                    "id={} format_id={} ext={} kind={} path={}",
                    task.id,
                    format_id,
                    ext,
                    match kind {
                        NativeMergeStreamKind::Video => "video",
                        NativeMergeStreamKind::Audio => "audio",
                    },
                    path,
                ),
            );
            if let Some(shared_observation) = runtime_native_merge_observation {
                let complete_plan = {
                    let mut guard = shared_observation.lock().await;
                    match kind {
                        NativeMergeStreamKind::Video => {
                            guard.video_format_id = Some(format_id);
                            guard.video_ext = Some(ext);
                        }
                        NativeMergeStreamKind::Audio => {
                            guard.audio_format_id = Some(format_id);
                            guard.audio_ext = Some(ext);
                        }
                    }
                    runtime_native_merge_observation_to_plan(&guard)
                };
                if let Some(plan) = complete_plan.as_ref() {
                    persist_runtime_native_merge_launch_config_async(store, task, plan, &path)
                        .await;
                }
            }
        }
        if let Some(paths) = native_merge_paths {
            if output_path_matches(task, &paths.audio_path, &path) {
                let pre_run_elapsed_seconds = normalize_elapsed_seconds_value(task.elapsed_seconds);
                let video_download_elapsed_seconds =
                    if let Some(shared_started_at) = process_started_at {
                        if let Ok(started_at_guard) = shared_started_at.try_lock() {
                            started_at_guard
                                .as_ref()
                                .map(|started_at| {
                                    pre_run_elapsed_seconds
                                        .saturating_add(started_at.elapsed().as_secs())
                                })
                                .unwrap_or_else(|| {
                                    compute_history_task_elapsed_seconds(store, &task.id, task)
                                })
                        } else {
                            compute_history_task_elapsed_seconds(store, &task.id, task)
                        }
                    } else {
                        compute_history_task_elapsed_seconds(store, &task.id, task)
                    };
                let _ = freeze_history_task_video_download_elapsed_seconds(
                    store,
                    &task.id,
                    task,
                    video_download_elapsed_seconds,
                );
                if let Some(shared_video_elapsed) = local_video_download_elapsed_seconds {
                    if let Ok(mut guard) = shared_video_elapsed.try_lock() {
                        let next_value = match *guard {
                            Some(current) => current.max(video_download_elapsed_seconds),
                            None => video_download_elapsed_seconds,
                        };
                        *guard = Some(next_value);
                    }
                }
            }
        }
    }

    let mut elapsed_seconds = task.elapsed_seconds;

    let stage_message = if from_stderr && trimmed.contains("ERROR") {
        Some(trimmed.to_string())
    } else if let Some(friendly) = translate_yt_dlp_stage_message(trimmed) {
        Some(friendly)
    } else if trimmed.starts_with("WARNING:") || trimmed.starts_with("[debug]") {
        None
    } else {
        Some(trimmed.to_string())
    };

    let mut payload = ProgressPayload {
        id: task.id.clone(),
        url: Some(task.url.clone()),
        output_dir: Some(task.output_dir.clone()),
        title: None,
        thumbnail: None,
        resolution: None,
        container: None,
        audio_quality: None,
        codec: None,
        audio_codec: None,
        duration: None,
        total_bytes: None,
        downloaded_bytes: None,
        video_total_bytes: None,
        progress: None,
        speed: None,
        max_speed: task.max_speed.clone(),
        average_speed: task.average_speed.clone(),
        eta: None,
        message: stage_message,
        status: Some("running".to_string()),
        elapsed_seconds: Some(elapsed_seconds),
        download_elapsed_seconds: Some(compute_history_task_download_elapsed_seconds(
            store, &task.id, task,
        )),
        video_download_elapsed_seconds: Some(compute_history_task_video_download_elapsed_seconds(
            store, &task.id, task,
        )),
        finished_at: None,
    };
    let is_audio_post_process_line = task.media_mode == "audio"
        && (trimmed.starts_with("[ExtractAudio]")
            || trimmed.starts_with("Deleting original file "));
    if is_audio_post_process_line {
        if let Some(shared_started_at) = process_started_at {
            if let Ok(mut started_at_guard) = shared_started_at.try_lock() {
                if started_at_guard.is_none() {
                    *started_at_guard = Some(std::time::Instant::now());
                } else if let Some(started_at) = started_at_guard.as_ref() {
                    elapsed_seconds = task
                        .elapsed_seconds
                        .saturating_add(started_at.elapsed().as_secs());
                }
            }
        }
        payload.elapsed_seconds = Some(elapsed_seconds);
    }

    if let Some(title) = parse_title(trimmed) {
        let has_existing_title = task
            .title
            .as_deref()
            .map(str::trim)
            .is_some_and(|value| !value.is_empty());
        if !has_existing_title {
            payload.title = Some(title.clone());
            let _ = update_history_title(store, &task.id, title).await;
        }
    }

    let parsed_progress = parse_progress(trimmed);
    let should_stat_output_file = parsed_progress.is_some()
        || (!from_stderr && trimmed.starts_with("[download]"));
    let file_based_downloaded_bytes = if should_stat_output_file {
        let file_progress_path = output_path
            .and_then(|shared_path| shared_path.try_lock().ok().and_then(|path| path.clone()))
            .map(|path| {
                let candidate = PathBuf::from(&path);
                if candidate.is_absolute() {
                    candidate
                } else {
                    PathBuf::from(&task.output_dir).join(candidate)
                }
            });
        match file_progress_path.as_ref() {
            Some(resolved) => tokio_fs::metadata(resolved)
                .await
                .ok()
                .map(|metadata| metadata.len()),
            None => None,
        }
    } else {
        None
    };
    let inferred_total_bytes = if should_stat_output_file {
        task.total_bytes
            .or_else(|| parse_progress_total_bytes(trimmed))
    } else {
        task.total_bytes
    };
    let file_based_progress = file_based_downloaded_bytes
        .zip(inferred_total_bytes)
        .and_then(|(downloaded, total)| {
            if total == 0 {
                None
            } else {
                Some((downloaded as f64 / total as f64).clamp(0.0, 1.0) * 100.0)
            }
        });

    if let Some((progress, speed, eta)) = parsed_progress {
        let mut process_started_at_was_none = false;
        if let Some(shared_started_at) = process_started_at {
            if let Ok(mut started_at_guard) = shared_started_at.try_lock() {
                if started_at_guard.is_none() {
                    process_started_at_was_none = true;
                    *started_at_guard = Some(std::time::Instant::now());
                    elapsed_seconds = task.elapsed_seconds;
                } else if let Some(started_at) = started_at_guard.as_ref() {
                    elapsed_seconds = task
                        .elapsed_seconds
                        .saturating_add(started_at.elapsed().as_secs());
                }
            }
        }
        payload.elapsed_seconds = Some(elapsed_seconds);
        let progress = file_based_progress
            .map(|value| value.max(progress))
            .unwrap_or(progress);
        let progress = if task.media_mode == "audio" && is_audio_post_process_line {
            progress.min(99.0)
        } else {
            progress
        };
        let should_emit =
            should_emit_progress(store, &task.id, progress, speed.as_deref(), eta.as_deref())
                .unwrap_or(true);
        if !should_emit {
            return;
        }
        let progress_based_downloaded_bytes = file_based_downloaded_bytes.or_else(|| {
            inferred_total_bytes
                .or(task.video_total_bytes)
                .map(|total| ((total as f64) * (progress.clamp(0.0, 100.0) / 100.0)).round() as u64)
        });
        payload.progress = Some(progress);
        payload.downloaded_bytes = progress_based_downloaded_bytes;
        payload.total_bytes = inferred_total_bytes.or(task.video_total_bytes);
        payload.speed = speed.clone();
        payload.max_speed = update_max_speed(task.max_speed.as_deref(), speed.as_deref());
        if let Some(shared_peak_speed) = local_peak_speed {
            if let Ok(mut current_peak_speed) = shared_peak_speed.try_lock() {
                *current_peak_speed =
                    update_max_speed(current_peak_speed.as_deref(), speed.as_deref());
                payload.max_speed =
                    update_max_speed(payload.max_speed.as_deref(), current_peak_speed.as_deref());
            }
        }
        payload.average_speed = progress_based_downloaded_bytes.and_then(|downloaded_bytes| {
            let avg_elapsed_seconds = if elapsed_seconds > 0 {
                elapsed_seconds
            } else {
                match task.media_mode.as_str() {
                    "audio" => compute_history_task_download_elapsed_seconds(store, &task.id, task),
                    "video" => {
                        compute_history_task_video_download_elapsed_seconds(store, &task.id, task)
                    }
                    _ => compute_history_task_video_download_elapsed_seconds(store, &task.id, task),
                }
            };
            format_average_speed(downloaded_bytes, avg_elapsed_seconds)
        });
        let computed_download_elapsed_seconds =
            compute_history_task_download_elapsed_seconds(store, &task.id, task);
        let computed_video_download_elapsed_seconds =
            compute_history_task_video_download_elapsed_seconds(store, &task.id, task);
        timing_debug_log(
            "download:yt_dlp_line:parsed_progress",
            &format!(
                "id={} process_started_at_was_none={} parsed_progress={:.3} file_based_progress={} payload_downloaded_bytes={} inferred_total_bytes={} speed={} eta={} elapsed_seconds={} computed_download_elapsed_seconds={} computed_video_download_elapsed_seconds={}",
                task.id,
                process_started_at_was_none,
                progress,
                file_based_progress
                    .map(|value| format!("{value:.3}"))
                    .unwrap_or_else(|| "-".to_string()),
                progress_based_downloaded_bytes
                    .map(|value| value.to_string())
                    .unwrap_or_else(|| "-".to_string()),
                inferred_total_bytes
                    .map(|value| value.to_string())
                    .unwrap_or_else(|| "-".to_string()),
                speed.as_deref().unwrap_or("-"),
                eta.as_deref().unwrap_or("-"),
                elapsed_seconds,
                computed_download_elapsed_seconds,
                computed_video_download_elapsed_seconds,
            ),
        );
        sync_runtime_task_metrics(
            store,
            &task.id,
            payload.max_speed.clone(),
            payload.average_speed.clone(),
            Some(elapsed_seconds),
            None,
            None,
        );
        payload.eta = eta.clone();
        let _ = update_history_progress(
            store,
            &task.id,
            progress,
            progress_based_downloaded_bytes,
            None,
            speed,
            eta,
            Some(trimmed.to_string()),
            Some(elapsed_seconds),
        );
    } else if let Some(progress) = file_based_progress {
        let mut process_started_at_was_none = false;
        if let Some(shared_started_at) = process_started_at {
            if let Ok(mut started_at_guard) = shared_started_at.try_lock() {
                if started_at_guard.is_none() {
                    process_started_at_was_none = true;
                    *started_at_guard = Some(std::time::Instant::now());
                    elapsed_seconds = task.elapsed_seconds;
                } else if let Some(started_at) = started_at_guard.as_ref() {
                    elapsed_seconds = task
                        .elapsed_seconds
                        .saturating_add(started_at.elapsed().as_secs());
                }
            }
        }
        payload.elapsed_seconds = Some(elapsed_seconds);
        let progress = if task.media_mode == "audio" && is_audio_post_process_line {
            progress.min(99.0)
        } else {
            progress
        };
        let should_emit =
            should_emit_progress(store, &task.id, progress, None, None).unwrap_or(true);
        if !should_emit {
            return;
        }
        payload.progress = Some(progress);
        payload.downloaded_bytes = file_based_downloaded_bytes;
        payload.total_bytes = inferred_total_bytes.or(task.video_total_bytes);
        payload.average_speed = file_based_downloaded_bytes.and_then(|downloaded_bytes| {
            let avg_elapsed_seconds = if elapsed_seconds > 0 {
                elapsed_seconds
            } else {
                match task.media_mode.as_str() {
                    "audio" => compute_history_task_download_elapsed_seconds(store, &task.id, task),
                    "video" => {
                        compute_history_task_video_download_elapsed_seconds(store, &task.id, task)
                    }
                    _ => compute_history_task_video_download_elapsed_seconds(store, &task.id, task),
                }
            };
            format_average_speed(downloaded_bytes, avg_elapsed_seconds)
        });
        let computed_download_elapsed_seconds =
            compute_history_task_download_elapsed_seconds(store, &task.id, task);
        let computed_video_download_elapsed_seconds =
            compute_history_task_video_download_elapsed_seconds(store, &task.id, task);
        timing_debug_log(
            "download:yt_dlp_line:file_progress_only",
            &format!(
                "id={} process_started_at_was_none={} file_based_progress={:.3} file_based_downloaded_bytes={} inferred_total_bytes={} elapsed_seconds={} computed_download_elapsed_seconds={} computed_video_download_elapsed_seconds={} line={}",
                task.id,
                process_started_at_was_none,
                progress,
                file_based_downloaded_bytes
                    .map(|value| value.to_string())
                    .unwrap_or_else(|| "-".to_string()),
                inferred_total_bytes
                    .map(|value| value.to_string())
                    .unwrap_or_else(|| "-".to_string()),
                elapsed_seconds,
                computed_download_elapsed_seconds,
                computed_video_download_elapsed_seconds,
                trimmed,
            ),
        );
        sync_runtime_task_metrics(
            store,
            &task.id,
            payload.max_speed.clone(),
            payload.average_speed.clone(),
            Some(elapsed_seconds),
            None,
            None,
        );
        let _ = update_history_progress(
            store,
            &task.id,
            progress,
            file_based_downloaded_bytes,
            None,
            None,
            None,
            Some(trimmed.to_string()),
            Some(elapsed_seconds),
        );
    } else if from_stderr && trimmed.contains("ERROR") {
        // 仅记录最后一次错误文本，不在子进程退出/自动重试判定前过早将任务标为终态 failed。
        let _ = update_history_last_error(store, &task.id, Some(trimmed.to_string()));
        return;
    }

    if is_audio_post_process_line {
        let progress = payload.progress.unwrap_or(99.0).min(99.6).max(99.0);
        let message = if trimmed.starts_with("[ExtractAudio]") {
            "音频转换中".to_string()
        } else {
            "音频收尾中".to_string()
        };
        let frozen_download_elapsed =
            freeze_history_task_download_elapsed_seconds(store, &task.id, task);
        payload.progress = Some(progress);
        payload.speed = None;
        payload.eta = None;
        payload.message = Some(message.clone());
        payload.download_elapsed_seconds = Some(frozen_download_elapsed);
        let _ = update_history_progress(
            store,
            &task.id,
            progress,
            None,
            None,
            None,
            None,
            Some(message),
            Some(elapsed_seconds),
        );
    }

    timing_debug_log(
        "download:yt_dlp_line:emit_payload",
        &format!(
            "id={} status={} payload_elapsed_seconds={} payload_download_elapsed_seconds={} payload_video_download_elapsed_seconds={} payload_downloaded_bytes={} payload_progress={} payload_speed={} payload_eta={} payload_message={}",
            payload.id,
            payload.status.as_deref().unwrap_or("-"),
            payload
                .elapsed_seconds
                .map(|value| value.to_string())
                .unwrap_or_else(|| "-".to_string()),
            payload
                .download_elapsed_seconds
                .map(|value| value.to_string())
                .unwrap_or_else(|| "-".to_string()),
            payload
                .video_download_elapsed_seconds
                .map(|value| value.to_string())
                .unwrap_or_else(|| "-".to_string()),
            payload
                .downloaded_bytes
                .map(|value| value.to_string())
                .unwrap_or_else(|| "-".to_string()),
            payload
                .progress
                .map(|value| format!("{value:.3}"))
                .unwrap_or_else(|| "-".to_string()),
            payload.speed.as_deref().unwrap_or("-"),
            payload.eta.as_deref().unwrap_or("-"),
            payload.message.as_deref().unwrap_or("-"),
        ),
    );

    let _ = emit_download_progress(app, store, payload, "yt_dlp:line");
}

/// 判断一条 stderr 输出是否应记录为任务失败相关日志。
pub(super) fn should_capture_stderr_failure_line(line: &str) -> bool {
    let trimmed = line.trim();
    if trimmed.is_empty() || is_benign_download_log_message(trimmed) {
        return false;
    }

    if parse_progress(trimmed).is_some() {
        return false;
    }

    !trimmed.starts_with("[download] Destination: ")
        && !trimmed.starts_with("[ExtractAudio] Destination: ")
        && !trimmed.starts_with("FILE: ")
}

/// 将 yt-dlp 下载准备与收尾阶段的原始英文日志映射为直观简短的中文状态文案。
pub(super) fn translate_yt_dlp_stage_message(line: &str) -> Option<String> {
    let trimmed = line.trim();
    if trimmed.is_empty() || parse_progress(trimmed).is_some() {
        return None;
    }
    let lower = trimmed.to_ascii_lowercase();

    if lower.contains("[pot:") || lower.contains("po token") || lower.contains("po_token") {
        return Some("正在获取 PO Token".to_string());
    }
    if lower.contains("solving js")
        || lower.contains("js challenge")
        || lower.contains("n challenge")
        || lower.contains("downloading player")
    {
        return Some("正在解析播放签名".to_string());
    }
    if lower.contains("extracting url:") {
        return Some("正在解析视频链接".to_string());
    }
    if lower.contains("downloading webpage") {
        return Some("正在获取视频网页数据".to_string());
    }
    if lower.contains("player api json")
        || lower.contains("downloading api json")
        || lower.contains("client config")
        || lower.contains("downloading tv")
        || lower.contains("downloading android")
        || lower.contains("downloading ios")
        || lower.contains("downloading mweb")
        || lower.contains("downloading web")
    {
        return Some("正在获取播放接口数据".to_string());
    }
    if lower.contains("downloading m3u8") || lower.contains("downloading mpd") {
        return Some("正在获取媒体流清单".to_string());
    }
    if lower.contains("downloading video info")
        || lower.contains("downloading playinfo")
        || lower.contains("downloading playurl")
    {
        return Some("正在获取视频流地址".to_string());
    }
    if trimmed.starts_with("[info]") && lower.contains("format(s):") {
        if let Some((_, formats)) = trimmed.split_once("format(s):") {
            let fmt = formats.trim();
            if !fmt.is_empty() && fmt.len() <= 24 {
                return Some(format!("已匹配音视频流 ({fmt})"));
            }
        }
        return Some("已匹配音视频流，准备下载".to_string());
    }
    if trimmed.starts_with("[info]")
        && (lower.contains("thumbnail") || lower.contains("writing video thumbnail"))
    {
        return Some("正在下载视频封面".to_string());
    }
    if trimmed.starts_with("[info]") && lower.contains("subtitle") {
        return Some("正在下载视频字幕".to_string());
    }
    if trimmed.starts_with("[download] Destination:") {
        return Some("已建立连接，准备写入数据".to_string());
    }
    if trimmed.starts_with("[download] Resuming download") {
        return Some("正在断点续传".to_string());
    }
    if trimmed.starts_with("[download]") && lower.contains("has already been downloaded") {
        return Some("分段文件已存在，校验中".to_string());
    }
    if trimmed.starts_with("[Merger]") || lower.contains("merging formats into") {
        return Some("正在合并音视频".to_string());
    }
    if trimmed.starts_with("[Fixup") {
        return Some("正在修复媒体封装".to_string());
    }
    if lower.contains("sleeping ") {
        return Some("请求间隔等待中".to_string());
    }
    if lower.contains("retrying (") || lower.contains("got error:") {
        return Some("连接波动，正在重试".to_string());
    }

    None
}

#[cfg(test)]
mod tests {
    use super::translate_yt_dlp_stage_message;

    #[test]
    fn translate_yt_dlp_stage_message_maps_common_startup_lines() {
        assert_eq!(
            translate_yt_dlp_stage_message("[youtube] abc: Downloading webpage").as_deref(),
            Some("正在获取视频网页数据")
        );
        assert_eq!(
            translate_yt_dlp_stage_message(
                "[youtube] abc: Downloading android sdkless player API JSON"
            )
            .as_deref(),
            Some("正在获取播放接口数据")
        );
        assert_eq!(
            translate_yt_dlp_stage_message("[pot:bgutil:http] Fetching web PO Token").as_deref(),
            Some("正在获取 PO Token")
        );
        assert_eq!(
            translate_yt_dlp_stage_message("[info] abc: Downloading 1 format(s): 399+251")
                .as_deref(),
            Some("已匹配音视频流 (399+251)")
        );
        assert_eq!(
            translate_yt_dlp_stage_message("[download] Destination: video.mp4").as_deref(),
            Some("已建立连接，准备写入数据")
        );
        assert_eq!(
            translate_yt_dlp_stage_message("Extracting URL: https://www.youtube.com/watch?v=abc")
                .as_deref(),
            Some("正在解析视频链接")
        );
        assert_eq!(
            translate_yt_dlp_stage_message("[youtube] Solving JS challenges").as_deref(),
            Some("正在解析播放签名")
        );
        assert_eq!(
            translate_yt_dlp_stage_message("[Merger] Merging formats into \"out.mp4\"").as_deref(),
            Some("正在合并音视频")
        );
        assert_eq!(
            translate_yt_dlp_stage_message("[FixupM4a] Correcting container").as_deref(),
            Some("正在修复媒体封装")
        );
        assert_eq!(
            translate_yt_dlp_stage_message("[download] Resuming download at byte 1024").as_deref(),
            Some("正在断点续传")
        );
        assert_eq!(
            translate_yt_dlp_stage_message("[download] Sleeping 2.0 seconds").as_deref(),
            Some("请求间隔等待中")
        );
        assert_eq!(
            translate_yt_dlp_stage_message("[info] abc: Downloading 1 format(s): 399+251+very-long-format-name")
                .as_deref(),
            Some("已匹配音视频流，准备下载")
        );
    }

    #[test]
    fn should_capture_stderr_failure_line_filters_benign_and_progress_lines() {
        use super::should_capture_stderr_failure_line;
        assert!(!should_capture_stderr_failure_line(""));
        assert!(!should_capture_stderr_failure_line("[download] Destination: video.mp4"));
        assert!(!should_capture_stderr_failure_line("FILE: /tmp/video.mp4"));
        assert!(!should_capture_stderr_failure_line("[download]  42.5% of 10.00MiB at 2.00MiB/s ETA 00:03"));
        assert!(should_capture_stderr_failure_line("ERROR: HTTP Error 403: Forbidden"));
    }
}
