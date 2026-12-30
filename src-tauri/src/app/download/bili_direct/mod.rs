use std::error::Error;
use std::fs;
use std::path::PathBuf;

use tauri::AppHandle;
use tokio::fs as tokio_fs;

use crate::app::download::clip::{
    clip_ready_marker_path, resolve_clip_config, run_ffmpeg_local_clip_with_progress,
    try_download_bili_fmp4_clip_range_async, write_clip_ready_marker_async, ClipRangeContext,
    ClipRangeProgress, LocalClipInputs, TempFilesGuard,
};
use crate::app::download::ffmpeg_merge::format_download_speed_bytes;
use crate::app::download::post_assets::run_post_download_assets_with_progress;
use crate::app::download::retry_policy::{
    failed_retry_backoff_seconds, wait_failed_retry_backoff_or_control,
};
use crate::app::download::runner_helpers::{append_bili_merge_debug_log, emit_download_progress};
use crate::app::models::{DownloadRequest, DownloadTask, ProgressPayload};
use crate::app::preview::{resolve_bilibili_direct_download_plan_async, BiliDirectDownloadPlan};
use crate::app::runtime::{
    clear_progress_emit_state, compute_history_task_timing_snapshot, compute_task_average_speed,
    freeze_history_task_download_elapsed_seconds_with_value,
    freeze_history_task_video_download_elapsed_seconds, normalize_elapsed_seconds_value,
    now_string, register_direct_download_cancellation, remove_direct_download_cancellation,
    remove_process, update_history_last_error, update_history_metadata, update_history_status,
    update_max_speed, upsert_completed_history_task, ControlAction,
};
use crate::app::state::DownloadStore;

mod cdn_health;
mod format_select;
mod http_single;
mod http_chunked;
mod finalize;
#[cfg(test)]
use cdn_health::*;
use format_select::*;
pub(super) use format_select::{
    build_precise_bilibili_yt_dlp_selector_async, should_use_bilibili_direct_download,
};
use http_chunked::*;
use finalize::*;
pub(super) use finalize::{
    finalize_direct_single_stream_async, finalize_direct_single_stream_with_progress_async,
};
/// B 站直连单连接/分片写盘缓冲大小（512 KB），避免每 16 KB 网络包都触发一次 spawn_blocking 系统调用。
const BILI_DIRECT_WRITE_BUFFER_SIZE: usize = 512 * 1024;
/// B 站直连动态切片队列的单片大小（8 MiB），兼顾长视频消除长尾拖慢与较低的 HTTP Range 请求开销。
const BILI_DIRECT_DYNAMIC_CHUNK_SIZE: u64 = 8 * 1024 * 1024;

/// 根据单流真实体积（字节）自动推导 B 站直连并发连接数。
fn resolve_auto_bili_direct_connections(total_bytes: u64) -> u8 {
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

struct DirectDownloadFiles {
    final_path: PathBuf,
    video_path: Option<PathBuf>,
    audio_path: Option<PathBuf>,
}

struct DirectTransferProgressSpans {
    video_offset: f64,
    video_span: f64,
    audio_offset: f64,
    audio_span: f64,
}

fn is_bili_merge_invalid_input_error(message: &str) -> bool {
    let lower = message.to_ascii_lowercase();
    message.contains("音视频合并失败")
        && (lower.contains("invalid data found when processing input")
            || lower.contains("moov atom not found")
            || lower.contains("error reading header")
            || lower.contains("error while decoding"))
}

fn classify_bili_failed_retry_error(message: &str) -> Option<&'static str> {
    let lower = message.to_ascii_lowercase();
    if message.contains("分片") && message.contains("读取失败") {
        return Some("chunk-read-failed");
    }
    if message.contains("读取 B 站直连资源失败")
        && (lower.contains("error decoding response body")
            || lower.contains("connection reset")
            || lower.contains("unexpected eof")
            || lower.contains("timed out"))
    {
        return Some("chunk-read-failed");
    }
    if (message.contains("分片") && message.contains("请求失败"))
        || (message.contains("请求 B 站直连资源失败")
            && (lower.contains("error sending request for url")
                || lower.contains("timed out")
                || lower.contains("connection reset")
                || lower.contains("connect error")))
    {
        return Some("chunk-request-failed");
    }
    if message.contains("分片") && message.contains("响应异常") {
        return Some("chunk-response-status");
    }
    if message.contains("B 站直连资源响应异常") {
        return Some("direct-response-status");
    }
    if is_bili_merge_invalid_input_error(message) {
        return Some("merge-invalid-input");
    }
    if lower.contains("database is locked") || lower.contains("sqlite_busy") {
        return Some("task-db-locked");
    }
    None
}

fn bili_failed_retry_type_label(error_type: &str) -> &'static str {
    match error_type {
        "chunk-read-failed" => "分片读取失败",
        "chunk-request-failed" => "分片请求失败",
        "chunk-response-status" => "分片响应异常",
        "direct-response-status" => "直连资源响应异常",
        "merge-invalid-input" => "音视频合并输入无效",
        "task-db-locked" => "任务数据库被锁定",
        _ => "未知错误",
    }
}

/// 将字节数格式化为适合日志展示的文本。
fn format_bili_direct_debug_bytes(bytes: u64) -> String {
    format!("{} ({})", bytes, format_download_speed_bytes(bytes))
}

/// 将传输速度格式化为适合日志展示的文本。
fn format_bili_direct_debug_speed(bytes_per_second: u64) -> String {
    format!("{}/s", format_download_speed_bytes(bytes_per_second))
}

/// 截断并整理 B 站直链地址，便于写入调试日志。
fn summarize_bili_direct_url(url: &str) -> String {
    let mut summary = url.chars().take(160).collect::<String>();
    if url.chars().count() > 160 {
        summary.push_str("...");
    }
    summary
}

/// 格式化 B 站直连请求失败的 reqwest 错误细节，便于区分超时、连接失败和状态码异常。
fn format_bili_direct_request_error(err: &reqwest::Error) -> String {
    let url = err
        .url()
        .map(|value| summarize_bili_direct_url(value.as_str()))
        .unwrap_or_else(|| "-".to_string());
    let status = err
        .status()
        .map(|value| value.to_string())
        .unwrap_or_else(|| "-".to_string());
    let source = err
        .source()
        .map(|value| value.to_string())
        .unwrap_or_else(|| "-".to_string());
    format!(
        "is_connect={} is_timeout={} is_request={} is_body={} is_decode={} is_status={} status={} url={} source={}",
        err.is_connect(),
        err.is_timeout(),
        err.is_request(),
        err.is_body(),
        err.is_decode(),
        err.is_status(),
        status,
        url,
        source
    )
}

/// 执行整套 B 站直链下载流程，并在结束后补齐封面、字幕和弹幕。
pub(super) async fn spawn_bilibili_direct_download_process(
    app: &AppHandle,
    store: &DownloadStore,
    task: DownloadTask,
    request: DownloadRequest,
    plan: BiliDirectDownloadPlan,
) -> Result<(), String> {
    let mut active_plan = plan;
    let mut refreshed_playurl_on_403 = false;
    let mut retried_count = 0_u32;

    loop {
        match spawn_bilibili_direct_download_process_inner(
            app,
            store,
            task.clone(),
            request.clone(),
            active_plan.clone(),
        )
        .await
        {
            Ok(()) => return Ok(()),
            Err(error) => {
                // 若所有候选 CDN 均返回 403（如批量排队导致签名过期），先自动重新拉取一次新鲜 playurl。
                if !refreshed_playurl_on_403 && error.to_ascii_lowercase().contains("403 forbidden")
                {
                    refreshed_playurl_on_403 = true;
                    if let Ok(Some(fresh_plan)) =
                        resolve_bilibili_direct_download_plan_async(&request, &task).await
                    {
                        append_bili_merge_debug_log(
                            &task,
                            "[direct] all_candidates_403 refreshed_playurl=true retrying".to_string(),
                        );
                        active_plan = fresh_plan;
                        let _ = remove_process(store, &task.id).await;
                        let _ = clear_progress_emit_state(store, &task.id);
                        continue;
                    }
                }

                // 仅当 FFmpeg 明确报告输入流损坏时清理临时流与分片进度文件，
                // 防止无论自动重试还是后续手动重试都复用坏文件陷入死循环；
                // 磁盘满/权限不足等环境错误保留临时文件以免浪费已下载流量。
                if is_bili_merge_invalid_input_error(&error) {
                    let files = build_direct_download_files(&task, &active_plan);
                    for path in [files.video_path.as_ref(), files.audio_path.as_ref()]
                        .into_iter()
                        .flatten()
                    {
                        let _ = tokio_fs::remove_file(path).await;
                        let _ = tokio_fs::remove_file(chunk_progress_file_path(path)).await;
                    }
                }

                let config = store.runtime_config.bili_failed_retry_config.lock().await.clone();
                let Some(error_type) = classify_bili_failed_retry_error(&error) else {
                    return Err(error);
                };
                if !config.enabled
                    || !config.error_types.iter().any(|item| item == error_type)
                    || retried_count >= config.retry_count
                {
                    return Err(error);
                }

                retried_count = retried_count.saturating_add(1);
                let backoff_secs = failed_retry_backoff_seconds(false, retried_count);
                let retry_message = format!(
                    "命中 B站失败重试条件（{}），{} 秒后重试 ({}/{})",
                    bili_failed_retry_type_label(error_type),
                    backoff_secs,
                    retried_count,
                    config.retry_count
                );
                let _ = update_history_last_error(store, &task.id, Some(error.clone()));
                let _ = update_history_status(
                    store,
                    &task.id,
                    "running",
                    Some(retry_message.clone()),
                    None,
                    None,
                    None,
                )
                .await;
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
                        progress: None,
                        speed: None,
                        max_speed: task.max_speed.clone(),
                        average_speed: task.average_speed.clone(),
                        eta: None,
                        message: Some(retry_message),
                        status: Some("running".to_string()),
                        elapsed_seconds: None,
                        download_elapsed_seconds: task.download_elapsed_seconds,
                        video_download_elapsed_seconds: task.video_download_elapsed_seconds,
                        finished_at: None,
                    },
                    "bili_direct:retry",
                );
                let _ = remove_process(store, &task.id).await;
                let _ = clear_progress_emit_state(store, &task.id);
                wait_failed_retry_backoff_or_control(store, &task.id, backoff_secs).await?;
                if error.to_ascii_lowercase().contains("403 forbidden") {
                    if let Ok(Some(fresh_plan)) =
                        resolve_bilibili_direct_download_plan_async(&request, &task).await
                    {
                        active_plan = fresh_plan;
                    }
                }
            }
        }
    }
}

/// 在进入本地 FFmpeg 合并/转码前获取合并并发许可（上限 `MAX_CONCURRENT_MERGES = 3`）；
/// 若当前合并槽位已满，则向前端推送「等待合并队列」提示，并持续响应暂停/取消信号。
pub(super) async fn acquire_merge_permit_or_cancel(
    app: &AppHandle,
    store: &DownloadStore,
    task: &DownloadTask,
    cancellation_token: &tokio_util::sync::CancellationToken,
) -> Result<tokio::sync::OwnedSemaphorePermit, String> {
    if let Ok(permit) = store.tasks.merge_semaphore.clone().try_acquire_owned() {
        return Ok(permit);
    }

    let wait_message = "等待合并队列".to_string();
    let timing = compute_history_task_timing_snapshot(store, &task.id, task);
    let elapsed = timing.elapsed_seconds;
    let download_elapsed = timing.download_elapsed_seconds;
    let video_download_elapsed = timing.video_download_elapsed_seconds;
    let _ = crate::app::runtime::update_history_progress(
        store,
        &task.id,
        98.0,
        task.total_bytes,
        None,
        None,
        None,
        Some(wait_message.clone()),
        Some(elapsed),
    );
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
            downloaded_bytes: task.total_bytes,
            video_total_bytes: task.video_total_bytes,
            progress: Some(98.0),
            speed: None,
            max_speed: task.max_speed.clone(),
            average_speed: task.average_speed.clone(),
            eta: None,
            message: Some(wait_message),
            status: Some("running".to_string()),
            elapsed_seconds: Some(elapsed),
            download_elapsed_seconds: (download_elapsed > 0).then_some(download_elapsed),
            video_download_elapsed_seconds: (video_download_elapsed > 0)
                .then_some(video_download_elapsed),
            finished_at: None,
        },
        "bili_direct:merge_queue",
    );

    tokio::select! {
        _ = cancellation_token.cancelled() => {
            let action = crate::app::runtime::take_control_action(store, &task.id).await?;
            if matches!(action.as_deref(), Some("paused")) {
                return Err("任务已暂停".to_string());
            }
            return Err("任务已取消".to_string());
        }
        permit = store.tasks.merge_semaphore.clone().acquire_owned() => {
            permit.map_err(|_| "合并调度器不可用".to_string())
        }
    }
}

/// 执行整套 B 站直链下载流程。
async fn spawn_bilibili_direct_download_process_inner(
    app: &AppHandle,
    store: &DownloadStore,
    task: DownloadTask,
    request: DownloadRequest,
    plan: BiliDirectDownloadPlan,
) -> Result<(), String> {
    let task = apply_bilibili_direct_plan_metadata(app, store, &task, &plan).await?;
    let transfer_spans = resolve_direct_transfer_progress_spans(&plan);
    let mut task = DownloadTask {
        status: "running".to_string(),
        started_at: None,
        finished_at: None,
        speed: None,
        max_speed: task.max_speed.clone(),
        average_speed: task.average_speed.clone(),
        eta: None,
        last_error_message: None,
        ..task
    };
    update_history_metadata(store, &task).await?;
    let files = build_direct_download_files(&task, &plan);
    let cookie_header = plan.cookie_header.as_deref();
    let cancellation_token = register_direct_download_cancellation(store, &task.id).await?;
    store
        .tasks
        .active_network_transfer_jobs
        .lock()
        .await
        .insert(task.id.clone());
    let _ = update_history_status(
        store,
        &task.id,
        "running",
        task.last_message.clone(),
        Some(task.progress),
        Some(task.elapsed_seconds),
        None,
    )
    .await;
    append_bili_merge_debug_log(
        &task,
        match request.concurrent_fragments {
            None => "downloader=bili-direct concurrent_fragments=auto actual_splits=auto".to_string(),
            Some(value) => format!(
                "downloader=bili-direct concurrent_fragments={} actual_splits={}",
                value,
                value.max(1)
            ),
        },
    );
    append_bili_merge_debug_log(
        &task,
        format!(
            "plan url={} collection_title={:?} media_mode={} selected_resolution={:?} task_resolution={:?} selected_container={:?} codec={:?} audio_codec={:?} audio_quality={:?} video_stream={{resolution:{:?}, codec:{:?}, container:{:?}, total_bytes:{:?}}} audio_stream={{quality:{:?}, codec:{:?}, container:{:?}, total_bytes:{:?}}} output_container={}",
            request.url,
            task.collection_title,
            request.media_mode,
            request.selected_resolution,
            task.resolution,
            request.selected_container,
            request.codec,
            request.audio_codec,
            request.audio_quality,
            plan.video_stream.as_ref().and_then(|stream| stream.resolution.clone()),
            plan.video_stream.as_ref().and_then(|stream| stream.codec.clone()),
            plan.video_stream.as_ref().map(|stream| stream.container.clone()),
            plan.video_stream.as_ref().and_then(|stream| stream.total_bytes),
            plan.audio_stream.as_ref().and_then(|stream| stream.audio_quality.clone()),
            plan.audio_stream.as_ref().and_then(|stream| stream.codec.clone()),
            plan.audio_stream.as_ref().map(|stream| stream.container.clone()),
            plan.audio_stream.as_ref().and_then(|stream| stream.total_bytes),
            plan.output_container
        ),
    );
    let process_started_at = std::time::Instant::now();
    let pre_run_elapsed_seconds = normalize_elapsed_seconds_value(task.elapsed_seconds);
    let mut local_video_download_elapsed_seconds = None::<u64>;
    let mut local_download_elapsed_seconds = None::<u64>;
    let mut local_max_speed = None::<String>;
    let mut actual_final_path = files.final_path.clone();
    let mut calibrated_clip_window = None::<(f64, f64)>;
    let mut restarting = false;

    let result: Result<(), String> = async {
        if let Some(clip) = resolve_clip_config(&request) {
            let need_video = request.media_mode != "audio" && plan.video_stream.is_some();
            let need_audio = request.media_mode != "video" && plan.audio_stream.is_some();
            if !need_video && !need_audio {
                return Err("未找到可用的 B 站直链流".to_string());
            }

            let mut video_offset_secs = 0.0_f64;
            let mut audio_offset_secs = 0.0_f64;
            let mut clipped_video_path = None::<PathBuf>;
            let mut clipped_audio_path = None::<PathBuf>;
            // RAII 临时文件守卫：无论哪个阶段报错或被暂停/取消早退，离域时 100% 清理 .m4s 与分片元数据
            let mut temp_guard = TempFilesGuard::new();

            if need_video {
                let video_stream = plan.video_stream.as_ref().unwrap();
                let v_path = files
                    .video_path
                    .clone()
                    .ok_or_else(|| "缺少视频流目标路径".to_string())?;
                temp_guard.track(&v_path);
                temp_guard.track(chunk_progress_file_path(&v_path));
                temp_guard.track(clip_ready_marker_path(&v_path));
                let mut candidates = vec![video_stream.url.as_str()];
                candidates.extend(video_stream.backup_urls.iter().map(String::as_str));

                let mut range_offset = None::<f64>;
                for url in &candidates {
                    match try_download_bili_fmp4_clip_range_async(
                        ClipRangeContext {
                            store,
                            request: &request,
                            task_id: &task.id,
                            cancellation_token: &cancellation_token,
                            progress: Some(ClipRangeProgress {
                                app,
                                task: &task,
                                stage_label: "正在下载视频",
                                stage_start: 0.0,
                                stage_span: 100.0,
                                base_downloaded_bytes: 0,
                            }),
                        },
                        &request,
                        url,
                        cookie_header,
                        &v_path,
                        &clip,
                    )
                    .await
                    {
                        Ok(Some(offset)) => {
                            range_offset = Some(offset);
                            break;
                        }
                        Ok(None) => break,
                        Err(err) => {
                            if cancellation_token.is_cancelled() {
                                return Err(err);
                            }
                            append_bili_merge_debug_log(
                                &task,
                                format!("bili sidx video clip range failed, trying next candidate: {err}"),
                            );
                        }
                    }
                }

                if let Some(offset) = range_offset {
                    video_offset_secs = offset;
                } else {
                    // 无 sidx 索引或 Range 失败时回退到原有直连下载到本地，再由本地 FFmpeg 裁剪
                    if let Err(err) = run_bilibili_direct_stage(
                        app,
                        store,
                        &task,
                        &request,
                        "正在下载视频",
                        0,
                        0.0,
                        100.0,
                        &video_stream.url,
                        &video_stream.backup_urls,
                        &v_path,
                        cookie_header,
                        &cancellation_token,
                        video_stream.total_bytes,
                    )
                    .await
                    {
                        if err == ControlAction::Paused.to_error_message() {
                            temp_guard.disarm();
                        }
                        return Err(err);
                    }
                    write_clip_ready_marker_async(&v_path, 0.0, &clip).await;
                    video_offset_secs = 0.0;
                }
                clipped_video_path = Some(v_path);
            }

            if need_audio {
                if need_video {
                    let _ = clear_progress_emit_state(store, &task.id);
                }
                let audio_stream = plan.audio_stream.as_ref().unwrap();
                let a_path = files
                    .audio_path
                    .clone()
                    .ok_or_else(|| "缺少音频流目标路径".to_string())?;
                temp_guard.track(&a_path);
                temp_guard.track(chunk_progress_file_path(&a_path));
                temp_guard.track(clip_ready_marker_path(&a_path));
                let mut candidates = vec![audio_stream.url.as_str()];
                candidates.extend(audio_stream.backup_urls.iter().map(String::as_str));

                let mut range_offset = None::<f64>;
                let video_downloaded_bytes = clipped_video_path
                    .as_deref()
                    .and_then(|p| fs::metadata(p).ok().map(|m| m.len()))
                    .unwrap_or(0);
                for url in &candidates {
                    match try_download_bili_fmp4_clip_range_async(
                        ClipRangeContext {
                            store,
                            request: &request,
                            task_id: &task.id,
                            cancellation_token: &cancellation_token,
                            progress: Some(ClipRangeProgress {
                                app,
                                task: &task,
                                stage_label: "正在下载音频",
                                stage_start: 0.0,
                                stage_span: 100.0,
                                base_downloaded_bytes: video_downloaded_bytes,
                            }),
                        },
                        &request,
                        url,
                        cookie_header,
                        &a_path,
                        &clip,
                    )
                    .await
                    {
                        Ok(Some(offset)) => {
                            range_offset = Some(offset);
                            break;
                        }
                        Ok(None) => break,
                        Err(err) => {
                            if cancellation_token.is_cancelled() {
                                return Err(err);
                            }
                            append_bili_merge_debug_log(
                                &task,
                                format!("bili sidx audio clip range failed, trying next candidate: {err}"),
                            );
                        }
                    }
                }

                if let Some(offset) = range_offset {
                    audio_offset_secs = offset;
                } else {
                    if let Err(err) = run_bilibili_direct_stage(
                        app,
                        store,
                        &task,
                        &request,
                        "正在下载音频",
                        0,
                        0.0,
                        100.0,
                        &audio_stream.url,
                        &audio_stream.backup_urls,
                        &a_path,
                        cookie_header,
                        &cancellation_token,
                        audio_stream.total_bytes,
                    )
                    .await
                    {
                        if err == ControlAction::Paused.to_error_message() {
                            temp_guard.disarm();
                        }
                        return Err(err);
                    }
                    write_clip_ready_marker_async(&a_path, 0.0, &clip).await;
                    audio_offset_secs = 0.0;
                }
                clipped_audio_path = Some(a_path);
            }

            let elapsed_secs = pre_run_elapsed_seconds
                .saturating_add(process_started_at.elapsed().as_secs())
                .max(1);
            local_download_elapsed_seconds = Some(elapsed_secs);
            let _ = freeze_history_task_download_elapsed_seconds_with_value(
                store,
                &task.id,
                &task,
                elapsed_secs,
            );
            crate::app::release_network_download_slot_and_pump(app, store, &task.id).await;
            let _merge_permit = match acquire_merge_permit_or_cancel(
                app,
                store,
                &task,
                &cancellation_token,
            )
            .await
            {
                Ok(permit) => permit,
                Err(err) => {
                    if err == ControlAction::Paused.to_error_message() {
                        temp_guard.disarm();
                    }
                    return Err(err);
                }
            };

            let _ = clear_progress_emit_state(store, &task.id);
            let outcome = match run_ffmpeg_local_clip_with_progress(
                app,
                store,
                &task,
                &request,
                LocalClipInputs {
                    video_path: clipped_video_path.as_deref(),
                    video_offset_secs,
                    audio_path: clipped_audio_path.as_deref(),
                    audio_offset_secs,
                    output_path: &files.final_path,
                },
                &clip,
                (0.0, 100.0),
            )
            .await
            {
                Ok(outcome) => outcome,
                Err(err) => {
                    if err == ControlAction::Paused.to_error_message() {
                        temp_guard.disarm();
                    }
                    return Err(err);
                }
            };

            actual_final_path = outcome.output_path;
            calibrated_clip_window = outcome.calibrated_subtitle_window;
            return Ok(());
        }

        match (&plan.video_stream, &plan.audio_stream) {
        (Some(video_stream), Some(audio_stream))
            if request.media_mode != "audio" && request.media_mode != "video" =>
        {
            // 始终按顺序先下视频流再下音频流（单阶段内部仍按 concurrent_fragments 开启多连接分片），
            // 避免音视频双流并行互相覆盖进度条/速度并导致连接数翻倍触发 B 站限流
            local_max_speed = update_max_speed(
                local_max_speed.as_deref(),
                run_bilibili_direct_stage(
                    app,
                    store,
                    &task,
                    &request,
                    "正在下载视频",
                    0,
                    transfer_spans.video_offset,
                    transfer_spans.video_span,
                    &video_stream.url,
                    &video_stream.backup_urls,
                    files
                        .video_path
                        .as_deref()
                        .ok_or_else(|| "缺少视频流目标路径".to_string())?,
                    cookie_header,
                    &cancellation_token,
                    video_stream.total_bytes,
                )
                .await?
                .as_deref(),
            );
            let video_download_elapsed_seconds = pre_run_elapsed_seconds
                .saturating_add(process_started_at.elapsed().as_secs());
            local_video_download_elapsed_seconds = Some(video_download_elapsed_seconds);
            task.elapsed_seconds = video_download_elapsed_seconds;
            if video_download_elapsed_seconds > 0 {
                let _ = freeze_history_task_video_download_elapsed_seconds(
                    store,
                    &task.id,
                    &task,
                    video_download_elapsed_seconds,
                );
            }
            let actual_video_bytes = files
                .video_path
                .as_deref()
                .and_then(|path| fs::metadata(path).ok().map(|meta| meta.len()))
                .filter(|value| *value > 0)
                .or_else(|| {
                    plan.video_stream
                        .as_ref()
                        .and_then(|stream| stream.total_bytes)
                })
                .unwrap_or(0);
            local_max_speed = update_max_speed(
                local_max_speed.as_deref(),
                run_bilibili_direct_stage(
                    app,
                    store,
                    &task,
                    &request,
                    "正在下载音频",
                    actual_video_bytes,
                    transfer_spans.audio_offset,
                    transfer_spans.audio_span,
                    &audio_stream.url,
                    &audio_stream.backup_urls,
                    files
                        .audio_path
                        .as_deref()
                        .ok_or_else(|| "缺少音频流目标路径".to_string())?,
                    cookie_header,
                    &cancellation_token,
                    audio_stream.total_bytes,
                )
                .await?
                .as_deref(),
            );
            let download_elapsed_seconds = pre_run_elapsed_seconds
                .saturating_add(process_started_at.elapsed().as_secs())
                .max(1);
            local_download_elapsed_seconds = Some(download_elapsed_seconds);
            if download_elapsed_seconds > 0 {
                let _ = freeze_history_task_download_elapsed_seconds_with_value(
                    store,
                    &task.id,
                    &task,
                    download_elapsed_seconds,
                );
            }
            // 音视频流已全部拉取完成：提前释放网络下载槽位，让队列中的下一个视频在合并期间立刻开始下载
            crate::app::release_network_download_slot_and_pump(app, store, &task.id).await;
            let _merge_permit =
                acquire_merge_permit_or_cancel(app, store, &task, &cancellation_token).await?;
            match merge_bilibili_direct_streams(app, store, &task, &request, &files).await {
                Ok(Some(merged_final_path)) => {
                    actual_final_path = merged_final_path;
                    Ok(())
                }
                Ok(None) => {
                    restarting = true;
                    Ok(())
                }
                Err(err) => Err(err),
            }
        }
        (Some(video_stream), _) => {
            local_max_speed = update_max_speed(
                local_max_speed.as_deref(),
                run_bilibili_direct_stage(
                    app,
                    store,
                    &task,
                    &request,
                    "正在下载视频",
                    0,
                    0.0,
                    98.0,
                    &video_stream.url,
                    &video_stream.backup_urls,
                    files
                        .video_path
                        .as_deref()
                        .ok_or_else(|| "缺少视频目标路径".to_string())?,
                    cookie_header,
                    &cancellation_token,
                    video_stream.total_bytes,
                )
                .await?
                .as_deref(),
            );
            let video_download_elapsed_seconds = pre_run_elapsed_seconds
                .saturating_add(process_started_at.elapsed().as_secs());
            local_video_download_elapsed_seconds = Some(video_download_elapsed_seconds);
            if video_download_elapsed_seconds > 0 {
                let _ = freeze_history_task_video_download_elapsed_seconds(
                    store,
                    &task.id,
                    &task,
                    video_download_elapsed_seconds,
                );
            }
            local_download_elapsed_seconds = Some(video_download_elapsed_seconds);
            if video_download_elapsed_seconds > 0 {
                let _ = freeze_history_task_download_elapsed_seconds_with_value(
                    store,
                    &task.id,
                    &task,
                    video_download_elapsed_seconds,
                );
            }
            crate::app::release_network_download_slot_and_pump(app, store, &task.id).await;
            let _merge_permit =
                acquire_merge_permit_or_cancel(app, store, &task, &cancellation_token).await?;
            finalize_direct_single_stream_with_progress_async(
                files
                    .video_path
                    .as_deref()
                    .ok_or_else(|| "缺少视频目标路径".to_string())?,
                &files.final_path,
                Some((app, store, &task)),
            )
            .await
        }
        (None, Some(audio_stream)) => {
            local_max_speed = update_max_speed(
                local_max_speed.as_deref(),
                run_bilibili_direct_stage(
                    app,
                    store,
                    &task,
                    &request,
                    "正在下载音频",
                    0,
                    0.0,
                    98.0,
                    &audio_stream.url,
                    &audio_stream.backup_urls,
                    files
                        .audio_path
                        .as_deref()
                        .ok_or_else(|| "缺少音频目标路径".to_string())?,
                    cookie_header,
                    &cancellation_token,
                    audio_stream.total_bytes,
                )
                .await?
                .as_deref(),
            );
            let download_elapsed_seconds = pre_run_elapsed_seconds
                .saturating_add(process_started_at.elapsed().as_secs())
                .max(1);
            local_download_elapsed_seconds = Some(download_elapsed_seconds);
            let _ = freeze_history_task_video_download_elapsed_seconds(store, &task.id, &task, 0);
            let _ = freeze_history_task_download_elapsed_seconds_with_value(
                store,
                &task.id,
                &task,
                download_elapsed_seconds,
            );
            crate::app::release_network_download_slot_and_pump(app, store, &task.id).await;
            let _merge_permit =
                acquire_merge_permit_or_cancel(app, store, &task, &cancellation_token).await?;
            finalize_direct_single_stream_with_progress_async(
                files
                    .audio_path
                    .as_deref()
                    .ok_or_else(|| "缺少音频目标路径".to_string())?,
                &files.final_path,
                Some((app, store, &task)),
            )
            .await
        }
        (None, None) => Err("未找到可用的 B 站直链流".to_string()),
        }
    }
    .await;

    let _ = remove_direct_download_cancellation(store, &task.id).await;
    if let Err(error) = result {
        return Err(error);
    }
    if restarting {
        return Ok(());
    }

    remove_process(store, &task.id).await?;
    let _ = clear_progress_emit_state(store, &task.id);
    append_bili_merge_debug_log(&task, "post-merge processing stage start");
    let processing_elapsed_seconds =
        pre_run_elapsed_seconds.saturating_add(process_started_at.elapsed().as_secs());
    let warnings = run_post_download_assets_with_progress(
        app,
        store,
        &task,
        &request,
        false,
        Some(processing_elapsed_seconds),
        "bili_direct:post_process",
        calibrated_clip_window,
    )
    .await;
    let actual_container = actual_final_path
        .extension()
        .and_then(|value| value.to_str())
        .map(|value| value.trim().to_ascii_lowercase())
        .filter(|value| !value.is_empty())
        .or_else(|| task.container.clone());
    let container_changed = actual_container != task.container;
    if container_changed {
        task.container = actual_container.clone();
    }
    let actual_total_bytes = tokio_fs::metadata(&actual_final_path)
        .await
        .ok()
        .map(|metadata| metadata.len())
        .or(task.total_bytes);
    let completion_message = if warnings.is_empty() {
        "下载完成".to_string()
    } else {
        format!("下载完成，但部分附加资源处理失败: {}", warnings.join("；"))
    };
    append_bili_merge_debug_log(
        &task,
        format!(
            "post-process end warnings={} completion_message={}",
            warnings.len(),
            completion_message
        ),
    );
    let finished_at = now_string();
    if actual_total_bytes != task.total_bytes || container_changed {
        let mut next_task = task.clone();
        next_task.total_bytes = actual_total_bytes;
        next_task.container = actual_container.clone();
        update_history_metadata(store, &next_task).await?;
    }
    let completed_timing_snapshot = compute_history_task_timing_snapshot(store, &task.id, &task);
    let completed_download_elapsed_seconds = completed_timing_snapshot
        .download_elapsed_seconds
        .max(local_download_elapsed_seconds.unwrap_or(0));
    let completed_video_download_elapsed_seconds = completed_timing_snapshot
        .video_download_elapsed_seconds
        .max(local_video_download_elapsed_seconds.unwrap_or(0));
    let completed_elapsed_seconds = completed_timing_snapshot
        .elapsed_seconds
        .max(completed_download_elapsed_seconds);
    let active_task_snapshot = {
        store
            .tasks.active_tasks
            .try_lock()
            .ok()
            .and_then(|tasks| tasks.iter().find(|item| item.id == task.id).cloned())
    };
    let mut completed_task_for_history = active_task_snapshot.clone().unwrap_or_else(|| {
        store
            .tasks.history
            .try_lock()
            .ok()
            .and_then(|history| history.iter().find(|item| item.id == task.id).cloned())
            .unwrap_or_else(|| task.clone())
    });
    completed_task_for_history.total_bytes = actual_total_bytes;
    completed_task_for_history.container = actual_container.clone();
    completed_task_for_history.elapsed_seconds = completed_elapsed_seconds;
    completed_task_for_history.download_elapsed_seconds =
        (completed_download_elapsed_seconds > 0).then_some(completed_download_elapsed_seconds);
    completed_task_for_history.video_download_elapsed_seconds =
        (completed_video_download_elapsed_seconds > 0)
            .then_some(completed_video_download_elapsed_seconds);
    completed_task_for_history.status = "finished".to_string();
    completed_task_for_history.speed = None;
    completed_task_for_history.eta = None;
    completed_task_for_history.finished_at = Some(finished_at.clone());
    completed_task_for_history.last_message = Some(completion_message.clone());
    completed_task_for_history.max_speed = update_max_speed(
        completed_task_for_history.max_speed.as_deref(),
        local_max_speed.as_deref().or(task.max_speed.as_deref()),
    )
    .or(completed_task_for_history.max_speed.clone());
    completed_task_for_history.average_speed =
        compute_task_average_speed(&completed_task_for_history);
    update_history_metadata(store, &completed_task_for_history).await?;
    update_history_status(
        store,
        &task.id,
        "finished",
        Some(completion_message.clone()),
        Some(100.0),
        Some(completed_elapsed_seconds),
        Some(finished_at.clone()),
    )
    .await?;
    let completed_task_snapshot = {
        let history = store.tasks.history.lock().await;
        history.iter().find(|item| item.id == task.id).cloned()
    };
    let completed_task_for_completed_list = completed_task_snapshot
        .as_ref()
        .unwrap_or(&completed_task_for_history);
    upsert_completed_history_task(store, completed_task_for_completed_list).await?;
    let finished_payload = ProgressPayload {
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
        total_bytes: actual_total_bytes,
        downloaded_bytes: actual_total_bytes,
        video_total_bytes: task.video_total_bytes,
        progress: Some(100.0),
        speed: None,
        max_speed: completed_task_snapshot
            .as_ref()
            .and_then(|item| item.max_speed.clone())
            .or_else(|| completed_task_for_history.max_speed.clone())
            .or_else(|| task.max_speed.clone()),
        average_speed: completed_task_snapshot
            .as_ref()
            .and_then(|item| item.average_speed.clone())
            .or_else(|| completed_task_for_history.average_speed.clone()),
        eta: None,
        message: Some(completion_message),
        status: Some("finished".to_string()),
        elapsed_seconds: Some(completed_elapsed_seconds),
        download_elapsed_seconds: (completed_download_elapsed_seconds > 0)
            .then_some(completed_download_elapsed_seconds),
        video_download_elapsed_seconds: (completed_video_download_elapsed_seconds > 0)
            .then_some(completed_video_download_elapsed_seconds),
        finished_at: Some(finished_at),
    };
    append_bili_merge_debug_log(
        &task,
        format!(
            "emit finished progress={} elapsed_seconds={} download_elapsed_seconds={} video_download_elapsed_seconds={}",
            finished_payload.progress.unwrap_or(0.0),
            finished_payload.elapsed_seconds.unwrap_or(0),
            finished_payload.download_elapsed_seconds.unwrap_or(0),
            finished_payload.video_download_elapsed_seconds.unwrap_or(0)
        ),
    );
    let _ = emit_download_progress(app, store, finished_payload, "bili_direct:finished");
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn arrange_bili_stage_candidate_urls_moves_cooling_host_to_back() {
        let bad = "https://upos-sz-badtest.bilivideo.com/a.m4s";
        let good = "https://upos-sz-mirrorcos.bilivideo.com/a.m4s";
        record_bili_cdn_host_success(bad);
        record_bili_cdn_host_failure(bad, false);
        assert!(!is_bili_cdn_host_cooling(bad));
        record_bili_cdn_host_failure(bad, false);
        assert!(is_bili_cdn_host_cooling(bad));
        let arranged = arrange_bili_stage_candidate_urls(bad, &[good.to_string()]);
        assert_eq!(arranged, vec![good.to_string(), bad.to_string()]);
        record_bili_cdn_host_success(bad);
        assert!(!is_bili_cdn_host_cooling(bad));
    }

    #[test]
    fn chunk_progress_ranges_cover_file_and_round_trip() {
        let ranges = build_initial_chunk_ranges(1001, 4);
        assert_eq!(ranges.len(), 4);
        assert_eq!(ranges[0].start, 0);
        assert_eq!(ranges[3].end, 1000);
        let covered: u64 = ranges.iter().map(ChunkRangeState::total_len).sum();
        assert_eq!(covered, 1001);

        let temp_path = std::env::temp_dir().join("yb_down_chunk_progress_test.chunks.json");
        let mut updated = ranges.clone();
        updated[0].downloaded = updated[0].total_len();
        updated[1].downloaded = 123;
        let state = ChunkProgressFile {
            total_bytes: 1001,
            chunks: updated,
        };
        save_chunk_progress_file(&temp_path, &state);
        let loaded = load_chunk_progress_file(&temp_path, 1001).expect("should load saved state");
        assert_eq!(loaded, state);
        assert!(loaded.chunks[0].is_complete());
        assert!(!loaded.chunks[1].is_complete());
        assert!(load_chunk_progress_file(&temp_path, 2000).is_none());
        let _ = fs::remove_file(&temp_path);
    }

    #[test]
    fn dynamic_chunk_ranges_slice_large_files_in_8mib_steps() {
        let total = 300 * 1024 * 1024 + 12345;
        let ranges = build_initial_chunk_ranges(total, 8);
        assert_eq!(ranges.len(), 38);
        assert_eq!(ranges.first().unwrap().start, 0);
        assert_eq!(ranges.last().unwrap().end, total - 1);
        for pair in ranges.windows(2) {
            assert_eq!(pair[0].end + 1, pair[1].start);
        }
        let covered: u64 = ranges.iter().map(ChunkRangeState::total_len).sum();
        assert_eq!(covered, total);

        assert_eq!(resolve_auto_bili_direct_connections(4 * 1024 * 1024), 1);
        assert_eq!(resolve_auto_bili_direct_connections(10 * 1024 * 1024), 2);
        assert_eq!(resolve_auto_bili_direct_connections(60 * 1024 * 1024), 4);
        assert_eq!(resolve_auto_bili_direct_connections(300 * 1024 * 1024), 8);
        assert_eq!(resolve_auto_bili_direct_connections(800 * 1024 * 1024), 16);
    }

    #[test]
    fn classify_bili_probe_failover_error_triggers_on_transport_and_5xx_429() {
        let transport_err =
            classify_bili_probe_failover_error(None, "send_err:timed out").unwrap();
        assert!(should_failover_bili_cdn_error(&transport_err));

        for status in [
            reqwest::StatusCode::BAD_REQUEST,
            reqwest::StatusCode::FORBIDDEN,
            reqwest::StatusCode::NOT_FOUND,
            reqwest::StatusCode::GONE,
            reqwest::StatusCode::TOO_MANY_REQUESTS,
            reqwest::StatusCode::BAD_GATEWAY,
            reqwest::StatusCode::SERVICE_UNAVAILABLE,
        ] {
            let err =
                classify_bili_probe_failover_error(Some(status), &status.to_string()).unwrap();
            assert!(should_failover_bili_cdn_error(&err));
        }

        assert!(classify_bili_probe_failover_error(
            Some(reqwest::StatusCode::PARTIAL_CONTENT),
            "206 Partial Content"
        )
        .is_none());
        assert!(classify_bili_probe_failover_error(Some(reqwest::StatusCode::OK), "200 OK").is_none());
    }

    #[test]
    fn rewritten_preferred_cdn_candidate_detection_handles_reordering_and_non_rewritten() {
        let rewritten =
            "https://upos-sz-mirrorcos.bilivideo.com/upgcxcode/video.m4s?e=123".to_string();
        let origin =
            "https://upos-sz-mirror08c.bilivideo.com/upgcxcode/video.m4s?e=123".to_string();
        // 即使冷却重排把改写链接挪到末尾，仍能准确识别
        let reordered = vec![origin.clone(), rewritten.clone()];
        assert!(is_rewritten_preferred_bili_cdn_candidate(
            &rewritten,
            &reordered,
            Some("upos-sz-mirrorcos.bilivideo.com")
        ));
        assert!(!is_rewritten_preferred_bili_cdn_candidate(
            &origin,
            &reordered,
            Some("upos-sz-mirrorcos.bilivideo.com")
        ));

        // 未发生改写的特殊存储桶链接（仅原生节点）不应误判为改写链接
        let mall = "https://upos-sz-mirror08c.bilivideo.com/mallxcodeboss/video.m4s".to_string();
        assert!(!is_rewritten_preferred_bili_cdn_candidate(
            &mall,
            std::slice::from_ref(&mall),
            Some("upos-sz-mirrorcos.bilivideo.com")
        ));

        // 原生链接本身就在目标 Host 上且无其他同 path/query 候选时，不应视为改写链接
        assert!(!is_rewritten_preferred_bili_cdn_candidate(
            &rewritten,
            std::slice::from_ref(&rewritten),
            Some("upos-sz-mirrorcos.bilivideo.com")
        ));
    }

    #[test]
    fn merge_invalid_input_error_detection_excludes_environment_errors() {
        assert!(is_bili_merge_invalid_input_error(
            "音视频合并失败: [h264] error while decoding MB 0 0 | [in#1] error reading header"
        ));
        assert!(is_bili_merge_invalid_input_error(
            "音视频合并失败: moov atom not found"
        ));
        assert!(!is_bili_merge_invalid_input_error(
            "音视频合并失败: No space left on device"
        ));
        assert!(!is_bili_merge_invalid_input_error(
            "音视频合并失败: Permission denied"
        ));
    }

    #[test]
    fn cdn_health_cooldown_threshold_recovery_and_failover_classification() {
        let test_url = "https://upos-unit-test-cooldown.bilivideo.com/upgcxcode/demo.m4s";
        record_bili_cdn_host_success(test_url);
        assert!(!is_bili_cdn_host_cooling(test_url));

        // 1st failure does NOT trigger cooldown (threshold = 2)
        record_bili_cdn_host_failure(test_url, false);
        assert!(!is_bili_cdn_host_cooling(test_url));

        // 2nd consecutive failure triggers cooldown
        record_bili_cdn_host_failure(test_url, false);
        assert!(is_bili_cdn_host_cooling(test_url));

        // Success clears cooldown immediately
        record_bili_cdn_host_success(test_url);
        assert!(!is_bili_cdn_host_cooling(test_url));

        // Failover error classification
        assert!(should_failover_bili_cdn_error("B 站直连资源响应异常: 403 Forbidden"));
        assert!(should_failover_bili_cdn_error("B 站直连资源响应异常: 502 Bad Gateway"));
        assert!(should_failover_bili_cdn_error("当前 CDN 节点限速过慢（120 KB/s），自动切换备用节点"));
        assert!(should_failover_bili_cdn_error("分片 1 读取失败: connection reset"));
        assert!(!should_failover_bili_cdn_error("任务已暂停"));
        assert!(!should_failover_bili_cdn_error("任务已取消"));
        assert!(!should_failover_bili_cdn_error("写入文件失败: No space left on device"));
    }

    #[test]
    fn slow_threshold_scales_down_with_active_download_concurrency() {
        let rt = tokio::runtime::Runtime::new().expect("rt");
        rt.block_on(async {
            let store = DownloadStore::default();
            // 仅在 active_download_jobs（合并阶段）而不占网络槽位的任务，不应拉低慢速阈值
            {
                let mut active = store.tasks.active_download_jobs.lock().await;
                active.insert("merging-1".to_string());
                active.insert("merging-2".to_string());
            }
            assert_eq!(
                resolve_bili_cdn_slow_threshold_bytes_per_sec(&store).await,
                400 * 1024
            );
            {
                let mut jobs = store.tasks.active_network_transfer_jobs.lock().await;
                jobs.insert("j1".to_string());
                jobs.insert("j2".to_string());
            }
            assert_eq!(
                resolve_bili_cdn_slow_threshold_bytes_per_sec(&store).await,
                300 * 1024
            );
            {
                let mut jobs = store.tasks.active_network_transfer_jobs.lock().await;
                jobs.insert("j3".to_string());
                jobs.insert("j4".to_string());
            }
            assert_eq!(
                resolve_bili_cdn_slow_threshold_bytes_per_sec(&store).await,
                200 * 1024
            );
            {
                let mut jobs = store.tasks.active_network_transfer_jobs.lock().await;
                jobs.insert("j5".to_string());
            }
            assert_eq!(
                resolve_bili_cdn_slow_threshold_bytes_per_sec(&store).await,
                150 * 1024
            );
        });
    }

    #[test]
    fn load_chunk_progress_file_rejects_corrupted_or_mismatched_metadata() {
        let path = std::env::temp_dir().join(format!(
            "yb_down_chunk_corrupt_{}.chunks.json",
            uuid::Uuid::new_v4()
        ));
        let valid = ChunkProgressFile {
            total_bytes: 1000,
            chunks: vec![
                ChunkRangeState { start: 0, end: 499, downloaded: 500 },
                ChunkRangeState { start: 500, end: 999, downloaded: 200 },
            ],
        };
        save_chunk_progress_file(&path, &valid);
        assert_eq!(load_chunk_progress_file(&path, 1000), Some(valid));
        assert_eq!(load_chunk_progress_file(&path, 2000), None);

        // downloaded > total_len must be rejected
        let overflow = ChunkProgressFile {
            total_bytes: 1000,
            chunks: vec![ChunkRangeState { start: 0, end: 499, downloaded: 501 }],
        };
        save_chunk_progress_file(&path, &overflow);
        assert_eq!(load_chunk_progress_file(&path, 1000), None);

        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn classify_bili_failed_retry_error_excludes_pause_and_cancel() {
        assert_eq!(
            classify_bili_failed_retry_error("分片 0 读取失败: connection reset"),
            Some("chunk-read-failed")
        );
        assert_eq!(
            classify_bili_failed_retry_error("分片 2 请求失败: error sending request for url"),
            Some("chunk-request-failed")
        );
        assert_eq!(
            classify_bili_failed_retry_error("分片 1 响应异常: 403 Forbidden"),
            Some("chunk-response-status")
        );
        assert_eq!(
            classify_bili_failed_retry_error("B 站直连资源响应异常: 503 Service Unavailable"),
            Some("direct-response-status")
        );
        assert_eq!(classify_bili_failed_retry_error("任务已暂停"), None);
        assert_eq!(classify_bili_failed_retry_error("任务已取消"), None);
    }
}
