use tauri::{async_runtime, AppHandle, Emitter, State};

use crate::app::constants::MAX_HISTORY_TASKS;
use crate::app::models::{DownloadRequest, DownloadTask, ProgressPayload};
use crate::app::runtime::{
    compute_task_download_elapsed_seconds, compute_task_elapsed_seconds,
    compute_task_video_download_elapsed_seconds, delete_task_record_from_db_async,
    history_db_write_lock, kill_process_by_pid, now_seconds, now_string,
    prepend_task_record_to_db_async, resume_process_by_pid, save_history_async,
    suspend_process_by_pid, update_history_metadata_async, update_history_status_async,
    TASK_SCOPE_HISTORY,
};
use crate::app::state::DownloadStore;
use crate::app::{
    build_collection_download_request, build_collection_tasks, build_download_task,
    build_request_from_task, cancel_direct_download, clear_control_action,
    fetch_bilibili_preview_seed_fast_async, is_bilibili_url, kill_download_process, process_id,
    refresh_youtube_webview_cookie_file_for_request, reset_download_job_state_async,
    resolve_output_dir, set_control_action, spawn_download_job, spawn_download_jobs_batch,
    take_download_stop_guard, timing_debug_log, upsert_active_task_with_source, validate_url,
};

/// 为 B 站下载请求补齐预览阶段缺失的元数据字段。
async fn enrich_bilibili_request_metadata_async(
    request: &mut DownloadRequest,
) -> Result<(), String> {
    if is_bilibili_url(&request.url)
        && request
            .preview
            .as_ref()
            .and_then(|preview| preview.category.as_deref())
            .map(str::trim)
            .unwrap_or_default()
            .is_empty()
    {
        if let Some(seed) = fetch_bilibili_preview_seed_fast_async(request).await? {
            if let Some(preview) = request.preview.as_mut() {
                preview.title = preview.title.clone().or(seed.title);
                preview.collection_title =
                    preview.collection_title.clone().or(seed.collection_title);
                preview.collection_id = preview.collection_id.clone().or(seed.collection_id);
                preview.entry_title = preview.entry_title.clone().or(seed.entry_title);
                preview.av_id = preview.av_id.clone().or(seed.av_id);
                preview.bv_id = preview.bv_id.clone().or(seed.bv_id);
                preview.cid = preview.cid.clone().or(seed.cid);
                preview.uploader = preview.uploader.clone().or(seed.uploader);
                preview.uploader_uid = preview.uploader_uid.clone().or(seed.uploader_uid);
                preview.category = preview.category.clone().or(seed.category);
                preview.published_at = preview.published_at.clone().or(seed.published_at);
                preview.thumbnail = preview.thumbnail.clone().or(seed.thumbnail);
                preview.duration = preview.duration.or(seed.duration);
            } else {
                request.preview = Some(seed);
            }
        }
    }

    // 合集/UP 空间批量下载时，前端已通过预览阶段携带了条目 URL、标题、时长等展示所需字段。
    // 如果这里继续对每个已选条目逐条补齐 B 站种子信息，会导致“确认下载”在真正建任务前
    // 被串行网络请求阻塞很久。下载本身依赖的是条目 URL，不需要在创建任务前同步补齐。
    if request.download_collection {
        return Ok(());
    }

    if let Some(entries) = request.selected_entries.as_mut() {
        for entry in entries.iter_mut() {
            if !is_bilibili_url(&entry.url)
                || entry
                    .category
                    .as_deref()
                    .map(str::trim)
                    .is_some_and(|value| !value.is_empty())
            {
                continue;
            }

            let entry_request = DownloadRequest {
                url: entry.url.clone(),
                output_dir: request.output_dir.clone(),
                extra_args: request.extra_args.clone(),
                cookies_from_browser: request.cookies_from_browser.clone(),
                cookies_file: request.cookies_file.clone(),
                youtube_cookie_mode: request.youtube_cookie_mode.clone(),
                proxy_mode: request.proxy_mode.clone(),
                proxy_address: request.proxy_address.clone(),
                proxy_port: request.proxy_port.clone(),
                proxy_username: request.proxy_username.clone(),
                proxy_password: request.proxy_password.clone(),
                bili_parse_mode: request.bili_parse_mode.clone(),
            bili_cdn_host: request.bili_cdn_host.clone(),
                bili_collection_parse_mode: request.bili_collection_parse_mode.clone(),
                hardware_accel: request.hardware_accel.clone(),
                speed_limit: request.speed_limit.clone(),
                concurrent_fragments: request.concurrent_fragments,
                max_concurrent_downloads: request.max_concurrent_downloads,
                youtube_collection_request_pacing_mode: request
                    .youtube_collection_request_pacing_mode
                    .clone(),
                media_mode: request.media_mode.clone(),
                selected_resolution: request.selected_resolution.clone(),
                selected_container: request.selected_container.clone(),
                selected_thumbnail_format: request.selected_thumbnail_format.clone(),
                selected_subtitles: request.selected_subtitles.clone(),
                subtitle_format: request.subtitle_format.clone(),
                embed_subtitles_mode: request.embed_subtitles_mode.clone(),
                audio_quality: request.audio_quality.clone(),
                codec: request.codec.clone(),
                audio_codec: request.audio_codec.clone(),
                selected_audio_track: request.selected_audio_track.clone(),
                youtube_channel_parse_scope: None,
                bilibili_space_parse_scope: None,
                bilibili_favorite_parse_scope: None,
                debug_request_id: request.debug_request_id.clone(),
                debug_request_source: request.debug_request_source.clone(),
                download_collection: false,
                selected_entries: None,
                preview: None,
                download_danmaku: request.download_danmaku,
                download_thumbnail: request.download_thumbnail,
                download_subtitles: request.download_subtitles,
                clip_enabled: false,
                clip_start: None,
                clip_end: None,
                clip_mode: None,
                clip_subtitle_danmaku_mode: None,
                naming_templates: request.naming_templates.clone(),
            };

            if let Some(seed) = fetch_bilibili_preview_seed_fast_async(&entry_request).await? {
                entry.av_id = entry.av_id.clone().or(seed.av_id);
                entry.bv_id = entry.bv_id.clone().or(seed.bv_id);
                entry.cid = entry.cid.clone().or(seed.cid);
                entry.uploader = entry.uploader.clone().or(seed.uploader);
                entry.uploader_uid = entry.uploader_uid.clone().or(seed.uploader_uid);
                entry.category = entry.category.clone().or(seed.category);
                entry.published_at = entry.published_at.clone().or(seed.published_at);
                entry.thumbnail = entry.thumbnail.clone().or(seed.thumbnail);
                entry.duration = entry.duration.or(seed.duration);
                entry.entry_title = entry.entry_title.clone().or(seed.entry_title);
                entry.title = entry.title.clone().or(seed.title);
                entry.collection_title = entry.collection_title.clone().or(seed.collection_title);
                entry.collection_id = entry.collection_id.clone().or(seed.collection_id);
            }
        }
    }

    Ok(())
}

/// 查询指定任务在历史记录中的已耗时秒数。
async fn current_history_elapsed_seconds(state: &DownloadStore, id: &str) -> Option<u64> {
    {
        let active_tasks = state.tasks.active_tasks.lock().await;
        if let Some(task) = active_tasks.iter().find(|item| item.id == id) {
            return Some(compute_task_elapsed_seconds(task));
        }
    }
    let history = state.tasks.history.lock().await;
    history
        .iter()
        .find(|item| item.id == id)
        .map(compute_task_elapsed_seconds)
}

/// 等待指定下载任务完全停止（进程退出且不在活跃任务列表中），超时后返回错误。
async fn wait_for_download_stop(state: &DownloadStore, id: &str) -> Result<(), String> {
    for _ in 0..50 {
        let has_process = {
            let processes = state.proc_registry.processes.lock().await;
            processes.contains_key(id)
        };
        let is_pending = {
            let pending = state.tasks.pending_downloads.lock().await;
            pending.iter().any(|job| job.task.id == id)
        };
        let is_parsing = {
            let parse_jobs = state.tasks.active_parse_jobs.lock().await;
            parse_jobs.contains(id)
        };
        let is_waiting = {
            let waiting_jobs = state.tasks.waiting_download_jobs.lock().await;
            waiting_jobs.contains(id)
        };
        let is_active = {
            let active_jobs = state.tasks.active_download_jobs.lock().await;
            active_jobs.contains(id)
        };
        if !has_process && !is_pending && !is_parsing && !is_waiting && !is_active {
            return Ok(());
        }
        tokio::time::sleep(tokio::time::Duration::from_millis(100)).await;
    }

    Err("下载任务尚未完全停止，请稍后再试".to_string())
}

/// 在任务彻底停止后异步删除其历史记录和输出文件。
fn schedule_delete_after_download_stop(store: DownloadStore, id: String) {
    async_runtime::spawn(async move {
        let _ = wait_for_download_stop(&store, &id).await;
        let _ = clear_control_action(&store, &id).await;
        let _ = super::command_registry::history::delete_task_history_and_files_by_id(&store, &id)
            .await;
    });
}

/// 取消指定下载任务：设置控制动作为 cancelled，移除待下载队列中的任务，
/// 终止正在运行的下载进程，并更新历史记录状态为 cancelled。
#[tauri::command]
/// 取消下载。
pub(super) async fn cancel_download(
    state: State<'_, DownloadStore>,
    id: String,
) -> Result<(), String> {
    set_control_action(state.inner(), &id, "cancelled").await?;

    {
        let mut pending = state.tasks.pending_downloads.lock().await;
        let pending_len = pending.len();
        pending.retain(|job| job.task.id != id);
        if pending.len() != pending_len {
            let _ = clear_control_action(state.inner(), &id).await;
            let elapsed_seconds = current_history_elapsed_seconds(state.inner(), &id).await;
            update_history_status_async(
                state.inner(),
                &id,
                "cancelled",
                Some("任务已取消".to_string()),
                None,
                elapsed_seconds,
                Some(now_string()),
            )
            .await?;
            return Ok(());
        }
    }

    if let Some(stop_guard) = take_download_stop_guard(state.inner(), &id).await? {
        let mut stop_guard = stop_guard.lock().await;
        let _ = kill_download_process(&mut stop_guard).await;
    }

    let child = {
        let processes = state.proc_registry.processes.lock().await;
        processes.get(&id).cloned()
    };

    if child.is_none() {
        let cancelled_direct_download = cancel_direct_download(state.inner(), &id).await?;
        let active = {
            let active_jobs = state.tasks.active_download_jobs.lock().await;
            active_jobs.contains(&id)
        };
        let queued_or_parsing = {
            let active_tasks = state.tasks.active_tasks.lock().await;
            active_tasks.iter().any(|item| item.id == id)
        };
        if cancelled_direct_download || active || queued_or_parsing {
            return Ok(());
        }
    }

    let child = child.ok_or_else(|| "未找到正在运行的任务".to_string())?;
    let pid = process_id(state.inner(), &id)
        .await?
        .or_else(|| child.try_lock().ok().and_then(|guard| guard.id()))
        .ok_or_else(|| "未找到正在运行的任务 PID".to_string())?;
    if let Some(suspended_pid) = state
        .proc_registry
        .suspended_ffmpeg_pids
        .lock()
        .await
        .remove(&id)
    {
        let _ = resume_process_by_pid(suspended_pid).await;
    }
    kill_process_by_pid(pid)
        .await
        .map_err(|err| format!("取消任务失败: {err}"))
}

/// 暂停指定下载任务：设置控制动作为 paused，移除待下载队列中的任务，
/// 终止正在运行的下载进程，并更新历史记录状态为 paused。
#[tauri::command]
/// 暂停指定下载任务并更新其状态。
pub(super) async fn pause_download(
    app: AppHandle,
    state: State<'_, DownloadStore>,
    id: String,
) -> Result<(), String> {
    timing_debug_log("commands:pause:start", &format!("id={}", id));
    let current_status = {
        let active_tasks = state.tasks.active_tasks.lock().await;
        active_tasks
            .iter()
            .find(|item| item.id == id)
            .map(|item| item.status.clone())
    };
    let current_status = match current_status {
        Some(status) => Some(status),
        None => {
            let history = state.tasks.history.lock().await;
            history
                .iter()
                .find(|item| item.id == id)
                .map(|item| item.status.clone())
        }
    };
    if matches!(
        current_status.as_deref(),
        Some("finished" | "failed" | "cancelled")
    ) {
        return Ok(());
    }
    set_control_action(state.inner(), &id, "paused").await?;
    let paused_elapsed_seconds = current_history_elapsed_seconds(state.inner(), &id).await;
    timing_debug_log(
        "commands:pause:elapsed_snapshot",
        &format!(
            "id={} paused_elapsed_seconds={}",
            id,
            paused_elapsed_seconds
                .map(|value| value.to_string())
                .unwrap_or_else(|| "-".to_string())
        ),
    );
    update_history_status_async(
        state.inner(),
        &id,
        "paused",
        Some("任务已暂停".to_string()),
        None,
        paused_elapsed_seconds,
        None,
    )
    .await?;

    if let Some(paused_task) = {
        let active_tasks = state.tasks.active_tasks.lock().await;
        active_tasks.iter().find(|item| item.id == id).cloned()
    } {
        timing_debug_log(
            "commands:pause:emit_payload",
            &format!(
                "id={} status={} started_at={} elapsed_seconds={} computed_elapsed_seconds={} progress={} message={}",
                paused_task.id,
                paused_task.status,
                paused_task
                    .started_at
                    .map(|value| value.to_string())
                    .unwrap_or_else(|| "-".to_string()),
                paused_task.elapsed_seconds,
                compute_task_elapsed_seconds(&paused_task),
                paused_task.progress,
                paused_task.last_message.as_deref().unwrap_or("-"),
            ),
        );
        let _ = app.emit(
            "download://progress",
            ProgressPayload {
                id: paused_task.id.clone(),
                url: Some(paused_task.url.clone()),
                output_dir: Some(paused_task.output_dir.clone()),
                title: paused_task.title.clone(),
                thumbnail: paused_task.thumbnail.clone(),
                resolution: paused_task.resolution.clone(),
                container: paused_task.container.clone(),
                audio_quality: paused_task.audio_quality.clone(),
                codec: paused_task.codec.clone(),
                audio_codec: paused_task.audio_codec.clone(),
                duration: paused_task.duration,
                total_bytes: paused_task.total_bytes,
                downloaded_bytes: None,
                video_total_bytes: paused_task.video_total_bytes,
                progress: Some(paused_task.progress),
                speed: None,
                max_speed: paused_task.max_speed.clone(),
                average_speed: paused_task.average_speed.clone(),
                eta: None,
                message: Some("任务已暂停".to_string()),
                status: Some("paused".to_string()),
                elapsed_seconds: Some(compute_task_elapsed_seconds(&paused_task)),
                download_elapsed_seconds: paused_task.download_elapsed_seconds,
                video_download_elapsed_seconds: paused_task.video_download_elapsed_seconds,
                finished_at: None,
            },
        );
    }

    {
        let mut pending = state.tasks.pending_downloads.lock().await;
        let pending_len = pending.len();
        pending.retain(|job| job.task.id != id);
        if pending.len() != pending_len {
            return Ok(());
        }
    }

    if let Some(stop_guard) = take_download_stop_guard(state.inner(), &id).await? {
        let mut stop_guard = stop_guard.lock().await;
        let _ = kill_download_process(&mut stop_guard).await;
    }

    let child = {
        let processes = state.proc_registry.processes.lock().await;
        processes.get(&id).cloned()
    };

    if child.is_none() {
        let cancelled_direct_download = cancel_direct_download(state.inner(), &id).await?;
        let active = {
            let active_jobs = state.tasks.active_download_jobs.lock().await;
            active_jobs.contains(&id)
        };
        let queued_or_parsing = {
            let active_tasks = state.tasks.active_tasks.lock().await;
            active_tasks.iter().any(|item| item.id == id)
        };
        if cancelled_direct_download || active || queued_or_parsing {
            return Ok(());
        }
    }

    let child = child.ok_or_else(|| "未找到正在运行的任务".to_string())?;
    let pid = process_id(state.inner(), &id)
        .await?
        .or_else(|| child.try_lock().ok().and_then(|guard| guard.id()))
        .ok_or_else(|| "未找到正在运行的任务 PID".to_string())?;

    // 本地 FFmpeg 剪辑进程支持系统级挂起（Windows NtSuspendProcess / macOS SIGSTOP），
    // 暂停后点击继续可无缝续压，无需从 0% 重新转码。
    let is_suspendable_ffmpeg = state
        .proc_registry
        .suspendable_ffmpeg_tasks
        .lock()
        .await
        .contains(&id);
    if is_suspendable_ffmpeg {
        state
            .proc_registry
            .suspended_ffmpeg_pids
            .lock()
            .await
            .insert(id.clone(), pid);
        if suspend_process_by_pid(pid).await.is_ok() {
            return Ok(());
        }
        state
            .proc_registry
            .suspended_ffmpeg_pids
            .lock()
            .await
            .remove(&id);
    }

    kill_process_by_pid(pid)
        .await
        .map_err(|err| format!("暂停任务失败: {err}"))?;
    Ok(())
}

fn resuming_task_ids() -> &'static std::sync::Mutex<std::collections::HashSet<String>> {
    static IDS: std::sync::OnceLock<std::sync::Mutex<std::collections::HashSet<String>>> =
        std::sync::OnceLock::new();
    IDS.get_or_init(|| std::sync::Mutex::new(std::collections::HashSet::new()))
}

struct ResumeTaskGuard {
    id: String,
}

impl ResumeTaskGuard {
    fn try_enter(id: &str) -> Option<Self> {
        let mut guard = resuming_task_ids().lock().ok()?;
        if guard.insert(id.to_string()) {
            Some(Self { id: id.to_string() })
        } else {
            None
        }
    }
}

impl Drop for ResumeTaskGuard {
    fn drop(&mut self) {
        if let Ok(mut guard) = resuming_task_ids().lock() {
            guard.remove(&self.id);
        }
    }
}

/// 恢复指定下载任务：先等待当前任务完全停止，然后将其状态重置为 pending，
/// 清除控制动作，并重新加入待下载队列。
#[tauri::command]
pub(super) async fn resume_download(
    app: AppHandle,
    state: State<'_, DownloadStore>,
    id: String,
) -> Result<DownloadTask, String> {
    let Some(_resume_guard) = ResumeTaskGuard::try_enter(&id) else {
        return Err("任务正在恢复中，请稍候".to_string());
    };
    let task_from_active = {
        let active_tasks = state.tasks.active_tasks.lock().await;
        active_tasks.iter().find(|item| item.id == id).cloned()
    };
    let task_from_history = {
        let history = state.tasks.history.lock().await;
        history.iter().find(|item| item.id == id).cloned()
    };
    let task = match (task_from_active.clone(), task_from_history.clone()) {
        (Some(mut active), Some(history)) => {
            if active.launch_config.is_none() && history.launch_config.is_some() {
                active.launch_config = history.launch_config.clone();
            }
            active
        }
        (Some(active), None) => active,
        (None, Some(history)) => history,
        (None, None) => return Err("未找到任务记录".to_string()),
    };

    if task.status != "paused" && task.status != "failed" && task.status != "cancelled" {
        return Err("只有已暂停、已失败或已取消的任务才能继续下载".to_string());
    }

    // 若该任务是处于系统级挂起状态的 FFmpeg 剪辑进程，直接解冻恢复无缝续压
    let suspended_pid = state
        .proc_registry
        .suspended_ffmpeg_pids
        .lock()
        .await
        .remove(&id);
    if let Some(pid) = suspended_pid {
        clear_control_action(state.inner(), &id).await?;
        if resume_process_by_pid(pid).await.is_ok() {
            let resumed_elapsed_seconds = current_history_elapsed_seconds(state.inner(), &id)
                .await
                .unwrap_or(task.elapsed_seconds);
            let resumed_started_at = Some(now_seconds());
            update_history_status_async(
                state.inner(),
                &id,
                "running",
                Some("正在继续剪辑...".to_string()),
                None,
                Some(resumed_elapsed_seconds),
                None,
            )
            .await?;
            // 恢复挂起的 FFmpeg 时重新打上 started_at，确保耗时从暂停值继续累计
            {
                let mut history = state.tasks.history.lock().await;
                if let Some(item) = history.iter_mut().find(|item| item.id == id) {
                    item.started_at = resumed_started_at;
                    item.elapsed_seconds = resumed_elapsed_seconds;
                }
            }
            {
                let mut active = state.tasks.active_tasks.lock().await;
                if let Some(item) = active.iter_mut().find(|item| item.id == id) {
                    item.started_at = resumed_started_at;
                    item.elapsed_seconds = resumed_elapsed_seconds;
                }
            }
            let resumed_task = DownloadTask {
                status: "running".to_string(),
                last_message: Some("正在继续剪辑...".to_string()),
                started_at: resumed_started_at,
                elapsed_seconds: resumed_elapsed_seconds,
                finished_at: None,
                ..task.clone()
            };
            let _ = app.emit(
                "download://progress",
                ProgressPayload {
                    id: resumed_task.id.clone(),
                    url: Some(resumed_task.url.clone()),
                    output_dir: Some(resumed_task.output_dir.clone()),
                    title: resumed_task.title.clone(),
                    thumbnail: resumed_task.thumbnail.clone(),
                    resolution: resumed_task.resolution.clone(),
                    container: resumed_task.container.clone(),
                    audio_quality: resumed_task.audio_quality.clone(),
                    codec: resumed_task.codec.clone(),
                    audio_codec: resumed_task.audio_codec.clone(),
                    duration: resumed_task.duration,
                    total_bytes: resumed_task.total_bytes,
                    downloaded_bytes: resumed_task.downloaded_bytes,
                    video_total_bytes: resumed_task.video_total_bytes,
                    progress: Some(resumed_task.progress),
                    speed: None,
                    max_speed: resumed_task.max_speed.clone(),
                    average_speed: resumed_task.average_speed.clone(),
                    eta: None,
                    message: Some("正在继续剪辑...".to_string()),
                    status: Some("running".to_string()),
                    elapsed_seconds: Some(resumed_elapsed_seconds),
                    download_elapsed_seconds: resumed_task.download_elapsed_seconds,
                    video_download_elapsed_seconds: resumed_task.video_download_elapsed_seconds,
                    finished_at: None,
                },
            );
            return Ok(resumed_task);
        }
    }

    timing_debug_log(
        "commands:resume:source_task",
        &format!(
            "id={} status={} from_active={} from_history={} launch_config={} started_at={} elapsed_seconds={} computed_elapsed={} download_elapsed={} video_download_elapsed={} progress={} message={}",
            task.id,
            task.status,
            task_from_active.is_some(),
            task_from_history.is_some(),
            task.launch_config.is_some(),
            task.started_at
                .map(|value| value.to_string())
                .unwrap_or_else(|| "-".to_string()),
            task.elapsed_seconds,
            compute_task_elapsed_seconds(&task),
            task.download_elapsed_seconds
                .map(|value| value.to_string())
                .unwrap_or_else(|| "-".to_string()),
            task.video_download_elapsed_seconds
                .map(|value| value.to_string())
                .unwrap_or_else(|| "-".to_string()),
            task.progress,
            task.last_message.as_deref().unwrap_or("-"),
        ),
    );
    wait_for_download_stop(state.inner(), &id).await?;
    clear_control_action(state.inner(), &id).await?;
    reset_download_job_state_async(state.inner(), &id).await;
    let resumed_elapsed_seconds = current_history_elapsed_seconds(state.inner(), &id)
        .await
        .unwrap_or(task.elapsed_seconds);
    let resumed_started_at: Option<u64> = None;
    timing_debug_log(
        "commands:resume:after_stop",
        &format!(
            "id={} resumed_elapsed_seconds={} resumed_started_at={}",
            id,
            resumed_elapsed_seconds,
            resumed_started_at
                .map(|value| value.to_string())
                .unwrap_or_else(|| "-".to_string())
        ),
    );

    let resumed_task = DownloadTask {
        status: "running".to_string(),
        last_message: Some("正在断点续传".to_string()),
        started_at: resumed_started_at,
        finished_at: None,
        speed: None,
        max_speed: task.max_speed.clone(),
        average_speed: task.average_speed.clone(),
        eta: None,
        elapsed_seconds: resumed_elapsed_seconds,
        download_elapsed_seconds: None,
        video_download_elapsed_seconds: None,
        launch_config: task.launch_config.clone(),
        ..task.clone()
    };
    {
        let mut history = state.tasks.history.lock().await;
        if let Some(item) = history.iter_mut().find(|item| item.id == id) {
            item.started_at = None;
            item.download_elapsed_seconds = None;
            item.video_download_elapsed_seconds = None;
        }
    }
    {
        let mut active = state.tasks.active_tasks.lock().await;
        if let Some(item) = active.iter_mut().find(|item| item.id == id) {
            item.started_at = None;
            item.download_elapsed_seconds = None;
            item.video_download_elapsed_seconds = None;
        }
    }
    timing_debug_log(
        "commands:resume:resumed_task",
        &format!(
            "id={} status={} launch_config={} started_at={} elapsed_seconds={} computed_elapsed={} download_elapsed={} video_download_elapsed={} progress={} message={}",
            resumed_task.id,
            resumed_task.status,
            resumed_task.launch_config.is_some(),
            resumed_task
                .started_at
                .map(|value| value.to_string())
                .unwrap_or_else(|| "-".to_string()),
            resumed_task.elapsed_seconds,
            compute_task_elapsed_seconds(&resumed_task),
            resumed_task
                .download_elapsed_seconds
                .map(|value| value.to_string())
                .unwrap_or_else(|| "-".to_string()),
            resumed_task
                .video_download_elapsed_seconds
                .map(|value| value.to_string())
                .unwrap_or_else(|| "-".to_string()),
            resumed_task.progress,
            resumed_task.last_message.as_deref().unwrap_or("-"),
        ),
    );
    update_history_metadata_async(state.inner(), &resumed_task).await?;
    update_history_status_async(
        state.inner(),
        &resumed_task.id,
        "running",
        Some("正在断点续传".to_string()),
        None,
        Some(resumed_task.elapsed_seconds),
        None,
    )
    .await?;
    let _ = app.emit(
        "download://progress",
        ProgressPayload {
            id: resumed_task.id.clone(),
            url: Some(resumed_task.url.clone()),
            output_dir: Some(resumed_task.output_dir.clone()),
            title: resumed_task.title.clone(),
            thumbnail: resumed_task.thumbnail.clone(),
            resolution: resumed_task.resolution.clone(),
            container: resumed_task.container.clone(),
            audio_quality: resumed_task.audio_quality.clone(),
            codec: resumed_task.codec.clone(),
            audio_codec: resumed_task.audio_codec.clone(),
            duration: resumed_task.duration,
            total_bytes: resumed_task.total_bytes,
            downloaded_bytes: None,
            video_total_bytes: resumed_task.video_total_bytes,
            progress: Some(resumed_task.progress),
            speed: None,
            max_speed: resumed_task.max_speed.clone(),
            average_speed: resumed_task.average_speed.clone(),
            eta: None,
            message: Some("正在断点续传".to_string()),
            status: Some("running".to_string()),
            elapsed_seconds: Some(compute_task_elapsed_seconds(&resumed_task)),
            download_elapsed_seconds: None,
            video_download_elapsed_seconds: None,
            finished_at: None,
        },
    );
    timing_debug_log(
        "commands:resume:emit_payload",
        &format!(
            "id={} payload_elapsed_seconds={} payload_download_elapsed_seconds={} payload_video_download_elapsed_seconds={} payload_progress={} message=正在断点续传",
            resumed_task.id,
            compute_task_elapsed_seconds(&resumed_task),
            compute_task_download_elapsed_seconds(&resumed_task),
            compute_task_video_download_elapsed_seconds(&resumed_task),
            resumed_task.progress,
        ),
    );
    let mut request = build_request_from_task(&resumed_task);
    refresh_youtube_webview_cookie_file_for_request(&app, &mut request).await;
    spawn_download_job(
        app.clone(),
        state.inner().clone(),
        resumed_task.clone(),
        request,
    );

    Ok(resumed_task)
}

/// 启动单个视频下载任务：验证URL有效性，解析输出目录，
/// 构建下载任务快照，加入历史记录并启动下载作业。
#[tauri::command]
/// 启动下载。
pub(super) async fn start_download(
    app: AppHandle,
    state: State<'_, DownloadStore>,
    mut request: DownloadRequest,
) -> Result<DownloadTask, String> {
    validate_url(&request.url)?;
    enrich_bilibili_request_metadata_async(&mut request).await?;

    let output_dir = resolve_output_dir(&request)?;
    let task = build_download_task(&request, &output_dir);
    let write_history_enabled = *state.runtime_config.runtime_write_history_enabled.lock().await;
    upsert_active_task_with_source(state.inner(), &task, "start_download").await;
    let removed_ids = if write_history_enabled {
        let mut history = state.tasks.history.lock().await;
        history.insert(0, task.clone());
        if history.len() > MAX_HISTORY_TASKS {
            history
                .drain(MAX_HISTORY_TASKS..)
                .map(|item| item.id)
                .collect::<Vec<_>>()
        } else {
            Vec::new()
        }
    } else {
        Vec::new()
    };
    if write_history_enabled {
        let _write_guard = history_db_write_lock().lock().await;
        let _ = prepend_task_record_to_db_async(TASK_SCOPE_HISTORY, &task).await;
        for id in removed_ids {
            let _ = delete_task_record_from_db_async(TASK_SCOPE_HISTORY, &id).await;
        }
    }
    spawn_download_job(app.clone(), state.inner().clone(), task.clone(), request);

    Ok(task)
}

/// 启动合集/播放列表下载任务：验证URL有效性，解析输出目录，
/// 批量构建合集内各视频的下载任务，加入历史记录并逐项启动下载作业。
#[tauri::command]
/// 启动下载合集。
pub(super) async fn start_download_collection(
    app: AppHandle,
    state: State<'_, DownloadStore>,
    mut request: DownloadRequest,
) -> Result<Vec<DownloadTask>, String> {
    validate_url(&request.url)?;
    enrich_bilibili_request_metadata_async(&mut request).await?;

    let output_dir = resolve_output_dir(&request)?;
    let tasks = build_collection_tasks(&request, &output_dir).await?;
    if tasks.is_empty() {
        return Err("请先勾选要下载的视频".to_string());
    }
    let write_history_enabled = *state.runtime_config.runtime_write_history_enabled.lock().await;
    for task in tasks.iter().rev() {
        upsert_active_task_with_source(state.inner(), task, "start_download_collection").await;
    }
    if write_history_enabled {
        {
            let mut history = state.tasks.history.lock().await;
            for task in tasks.iter().rev() {
                history.insert(0, task.clone());
            }
            history.truncate(MAX_HISTORY_TASKS);
        }
        let history = state.tasks.history.clone();
        async_runtime::spawn(async move {
            let _ = save_history_async(&history).await;
        });
    }

    let batch_jobs = tasks
        .iter()
        .cloned()
        .map(|task| {
            let request_for_thread = build_collection_download_request(&request, &task);
            (task, request_for_thread)
        })
        .collect::<Vec<_>>();
    spawn_download_jobs_batch(app.clone(), state.inner().clone(), batch_jobs).await;

    Ok(tasks)
}

#[tauri::command]
/// 取消下载anddelete。
pub(super) async fn cancel_download_and_delete(
    state: State<'_, DownloadStore>,
    id: String,
) -> Result<u64, String> {
    set_control_action(state.inner(), &id, "cancelled").await?;

    let removed_from_pending = {
        let mut pending = state.tasks.pending_downloads.lock().await;
        let before = pending.len();
        pending.retain(|job| job.task.id != id);
        pending.len() != before
    };

    if let Some(stop_guard) = take_download_stop_guard(state.inner(), &id).await? {
        let mut stop_guard = stop_guard.lock().await;
        let _ = kill_download_process(&mut stop_guard).await;
    }

    let child = {
        let processes = state.proc_registry.processes.lock().await;
        processes.get(&id).cloned()
    };
    let has_child = child.is_some();

    if let Some(child) = child {
        let pid = process_id(state.inner(), &id)
            .await?
            .or_else(|| child.try_lock().ok().and_then(|guard| guard.id()))
            .ok_or_else(|| "未找到正在运行的任务 PID".to_string())?;
        if let Some(suspended_pid) = state
            .proc_registry
            .suspended_ffmpeg_pids
            .lock()
            .await
            .remove(&id)
        {
            let _ = resume_process_by_pid(suspended_pid).await;
        }
        kill_process_by_pid(pid)
            .await
            .map_err(|err| format!("取消任务失败: {err}"))?;
    } else {
        let _ = cancel_direct_download(state.inner(), &id).await?;
    }

    let is_active_job = {
        let active_jobs = state.tasks.active_download_jobs.lock().await;
        active_jobs.contains(&id)
    };
    if removed_from_pending && !has_child && !is_active_job {
        let _ = clear_control_action(state.inner(), &id).await;
        return super::command_registry::history::delete_task_history_and_files_by_id(
            state.inner(),
            &id,
        )
        .await;
    }

    match tokio::time::timeout(
        std::time::Duration::from_secs(5),
        wait_for_download_stop(state.inner(), &id),
    )
    .await
    {
        Ok(Ok(())) => {
            let _ = clear_control_action(state.inner(), &id).await;
            super::command_registry::history::delete_task_history_and_files_by_id(
                state.inner(),
                &id,
            )
            .await
        }
        Ok(Err(_)) | Err(_) => {
            let store = state.inner().clone();
            schedule_delete_after_download_stop(store, id);
            Ok(0)
        }
    }
}
