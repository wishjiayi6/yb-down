use std::path::PathBuf;

use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Emitter, State};

use crate::app::constants::MAX_RUNTIME_CONCURRENT_DOWNLOADS;
use crate::app::download::canonicalize_speed_limit_value;
use crate::app::models::{DownloadTask, ProgressPayload};
use crate::app::runtime::{
    compute_task_elapsed_seconds, delete_history_records_by_status_from_db_async,
    delete_non_active_history_records_from_db_async, delete_task_record_from_db_async,
    delete_task_records_by_ids_from_db_async, history_db_write_lock, kill_process_by_pid,
    load_task_record_from_db_async, normalize_proxy_mode, save_completed_history_async,
    save_history_async, update_history_metadata_async, update_history_status_async,
    TASK_SCOPE_HISTORY,
};
use crate::app::state::{BiliFailedRetryConfig, DownloadStore, YoutubeFailedRetryConfig};
use crate::app::toolchain_commands::{
    BiliFailedRetryConfigRequest, RuntimeDownloadPreferencesRequest,
    YoutubeFailedRetryConfigRequest,
};
use crate::app::{
    build_request_from_task, cancel_direct_download, clear_control_action,
    delete_completed_history_task_by_id, is_active_task_status, is_bilibili_url, is_youtube_url,
    kill_download_process, matches_task_output_file_name, process_id, pump_download_queue,
    refresh_youtube_webview_cookie_file_for_request, remove_active_task_by_id,
    reset_download_job_state_async, set_control_action,
    should_restart_running_task_for_speed_limit, spawn_download_job, take_download_stop_guard,
    RestartingDownloadSlotGuard, RuntimeDownloadPreferences, INTERNAL_FFMPEG_PROGRESS_PREFIX,
};
mod query;
pub(super) use query::*;

#[tauri::command]
/// 返回当前历史记录列表中的非运行中任务。
pub(super) async fn get_history(
    state: State<'_, DownloadStore>,
) -> Result<Vec<DownloadTask>, String> {
    let tasks = state.tasks.history.lock().await.clone();
    Ok(tasks
        .into_iter()
        .filter(|item| !is_active_task_status(&item.status))
        .collect())
}

#[tauri::command]
/// 返回当前仍在活动列表中的下载任务。
pub(super) async fn get_active_downloads(
    state: State<'_, DownloadStore>,
) -> Result<Vec<DownloadTask>, String> {
    let tasks = state.tasks.active_tasks.lock().await.clone();
    Ok(tasks)
}

#[tauri::command]
/// 按筛选条件和分页参数返回历史记录页面数据。
pub(super) async fn get_history_page(
    state: State<'_, DownloadStore>,
    request: HistoryPageRequest,
) -> Result<HistoryPageResponse, String> {
    // 查询前先尝试刷盘脏记录（限时 2 秒），避免 250ms 防抖窗口内读到过期 SQLite 快照，同时防止阻塞历史页加载。
    let _ = tokio::time::timeout(
        std::time::Duration::from_secs(2),
        crate::app::runtime::flush_dirty_history_records(state.inner()),
    )
    .await;
    if let Some(response) = load_history_page_from_sqlite(&request).await? {
        return Ok(response);
    }

    let tasks = state
        .tasks.history
        .lock()
        .await
        .clone()
        .into_iter()
        .filter(|item| !is_active_task_status(&item.status))
        .collect::<Vec<_>>();
    let cleanup_counts = compute_history_cleanup_counts(&tasks);
    let mut filtered = filter_history_items(&tasks, &request);
    let day_summaries = compute_history_day_summaries(&filtered);
    sort_history_items(&mut filtered, &request);

    let page_size = request.page_size.unwrap_or(20).clamp(1, 100);
    let total = filtered.len();
    let total_pages = total.max(1).div_ceil(page_size);
    let page = request.page.unwrap_or(1).clamp(1, total_pages);
    let start = (page - 1) * page_size;
    let items = filtered
        .into_iter()
        .skip(start)
        .take(page_size)
        .collect::<Vec<_>>();
    Ok(HistoryPageResponse {
        items,
        total,
        page,
        page_size,
        day_summaries,
        cleanup_counts,
    })
}

#[tauri::command]
/// 返回已完成任务历史列表。
pub(super) async fn get_completed_history(
    state: State<'_, DownloadStore>,
) -> Result<Vec<DownloadTask>, String> {
    let items = state.tasks.completed_history.lock().await.clone();
    Ok(items)
}

/// 获取当前运行时下载偏好设置（限速和最大并发数）。
#[tauri::command]
/// 返回当前运行时下载偏好设置。
pub(super) async fn get_runtime_download_preferences(
    state: State<'_, DownloadStore>,
) -> Result<RuntimeDownloadPreferences, String> {
    let speed_limit = state
        .runtime_config.runtime_speed_limit
        .lock()
        .await
        .clone()
        .and_then(|value| canonicalize_speed_limit_value(&value))
        .unwrap_or_else(|| "unlimited".to_string());

    Ok(RuntimeDownloadPreferences {
        speed_limit,
        max_concurrent_downloads: *state.runtime_config.runtime_max_concurrent_downloads.lock().await as u32,
        write_history_enabled: *state.runtime_config.runtime_write_history_enabled.lock().await,
    })
}

static SPEED_LIMIT_RESTART_LOCK: std::sync::OnceLock<tokio::sync::Mutex<()>> =
    std::sync::OnceLock::new();

fn speed_limit_restart_lock() -> &'static tokio::sync::Mutex<()> {
    SPEED_LIMIT_RESTART_LOCK.get_or_init(|| tokio::sync::Mutex::new(()))
}

/// 更新运行时下载偏好设置（限速和最大并发数），仅在限速实际变更时对需要的运行中任务平滑重启。
#[tauri::command]
/// 更新对应的数据或状态。
pub(super) async fn set_runtime_download_preferences(
    app: AppHandle,
    state: State<'_, DownloadStore>,
    request: RuntimeDownloadPreferencesRequest,
) -> Result<(), String> {
    let canonical_speed_limit = canonicalize_speed_limit_value(&request.speed_limit)
        .unwrap_or_else(|| "unlimited".to_string());
    let normalized_speed_limit = match canonical_speed_limit.as_str() {
        "unlimited" => None,
        value => Some(value.to_string()),
    };

    let speed_limit_changed = {
        let mut current_limit = state.runtime_config.runtime_speed_limit.lock().await;
        let previous = current_limit
            .as_deref()
            .unwrap_or("unlimited")
            .to_string();
        let changed = previous != canonical_speed_limit;
        *current_limit = Some(canonical_speed_limit);
        changed
    };
    let clamped_max_concurrent = (request.max_concurrent_downloads as usize)
        .clamp(1, MAX_RUNTIME_CONCURRENT_DOWNLOADS);
    *state.runtime_config.runtime_max_concurrent_downloads.lock().await = clamped_max_concurrent;
    *state.runtime_config.runtime_write_history_enabled.lock().await = request.write_history_enabled;

    {
        let mut pending = state.tasks.pending_downloads.lock().await;
        for job in pending.iter_mut() {
            job.task.speed_limit = normalized_speed_limit.clone();
            job.task.max_concurrent_downloads = Some(clamped_max_concurrent as u32);
            job.request.speed_limit = normalized_speed_limit.clone();
            job.request.max_concurrent_downloads = Some(clamped_max_concurrent as u32);
        }
    }
    {
        let mut active_tasks = state.tasks.active_tasks.lock().await;
        for item in active_tasks.iter_mut() {
            if item.status == "finished" || item.status == "cancelled" || item.status == "failed" {
                continue;
            }
            item.speed_limit = normalized_speed_limit.clone();
            item.max_concurrent_downloads = Some(clamped_max_concurrent as u32);
        }
    }
    let mut history_mutated = false;
    {
        let mut history = state.tasks.history.lock().await;
        for item in history.iter_mut() {
            if item.status == "finished"
                || item.status == "cancelled"
                || item.status == "failed"
            {
                continue;
            }

            item.speed_limit = normalized_speed_limit.clone();
            item.max_concurrent_downloads = Some(clamped_max_concurrent as u32);
            history_mutated = true;
        }
    }
    if history_mutated {
        save_history_async(&state.tasks.history).await?;
    }

    state.tasks.slot_notify.notify_waiters();
    pump_download_queue(&app, state.inner());

    if !speed_limit_changed {
        return Ok(());
    }

    let _restart_guard = speed_limit_restart_lock().lock().await;
    let active_process_ids = state
        .proc_registry.processes
        .lock()
        .await
        .keys()
        .cloned()
        .collect::<std::collections::HashSet<_>>();
    let active_parse_ids = state.tasks.active_parse_jobs.lock().await.clone();
    let active_direct_ids = state
        .proc_registry
        .direct_download_cancellations
        .lock()
        .await
        .keys()
        .cloned()
        .collect::<std::collections::HashSet<_>>();
    let tasks_to_restart = {
        let active_tasks = state.tasks.active_tasks.lock().await;
        let mut restart_candidates = Vec::<DownloadTask>::new();
        for item in active_tasks.iter() {
            if item.status != "running" {
                continue;
            }
            let is_merging_ffmpeg = item
                .last_message
                .as_deref()
                .unwrap_or_default()
                .starts_with(INTERNAL_FFMPEG_PROGRESS_PREFIX);
            if active_process_ids.contains(&item.id)
                && !active_parse_ids.contains(&item.id)
                && !active_direct_ids.contains(&item.id)
                && !is_merging_ffmpeg
            {
                let request = build_request_from_task(item);
                if should_restart_running_task_for_speed_limit(&request) {
                    restart_candidates.push(item.clone());
                }
            }
        }
        restart_candidates
    };

    if !tasks_to_restart.is_empty() {
        let mut join_handles = Vec::with_capacity(tasks_to_restart.len());
        for task in tasks_to_restart {
            let app_clone = app.clone();
            let store_clone = state.inner().clone();
            join_handles.push(tokio::spawn(async move {
                restart_running_task_with_new_speed_limit(&app_clone, &store_clone, task).await
            }));
        }
        let mut first_error = None;
        for handle in join_handles {
            match handle.await {
                Ok(Ok(())) => {}
                Ok(Err(err)) => {
                    if first_error.is_none() {
                        first_error = Some(err);
                    }
                }
                Err(err) => {
                    if first_error.is_none() {
                        first_error = Some(format!("切换限速重启任务失败: {err}"));
                    }
                }
            }
        }
        if let Some(err) = first_error {
            return Err(err);
        }
    }

    Ok(())
}

#[derive(Debug, Deserialize, Clone)]
#[serde(rename_all = "camelCase")]
pub(super) struct RuntimeConcurrentFragmentsRequest {
    #[serde(default)]
    pub(super) bili_direct_concurrent_fragments: Option<u32>,
    #[serde(default)]
    pub(super) yt_dlp_concurrent_fragments: Option<u32>,
}

fn resolve_auto_yt_dlp_fragments_for_bytes(total_bytes: Option<u64>) -> u32 {
    const MIB: u64 = 1024 * 1024;
    let Some(bytes) = total_bytes.filter(|&v| v > 0) else {
        return 4;
    };
    if bytes <= 20 * MIB {
        0
    } else if bytes <= 100 * MIB {
        4
    } else {
        8
    }
}

fn resolve_updated_task_concurrent_fragments(
    url: &str,
    bili_parse_mode: Option<&str>,
    total_bytes: Option<u64>,
    request: &RuntimeConcurrentFragmentsRequest,
) -> Option<u32> {
    let is_bili_cheese = url.trim().to_ascii_lowercase().contains("bilibili.com/cheese/play/");
    let is_bili_direct =
        is_bilibili_url(url) && (!matches!(bili_parse_mode, Some("yt-dlp")) || is_bili_cheese);
    if is_bili_direct {
        request
            .bili_direct_concurrent_fragments
            .map(|value| if value <= 1 { 0 } else { value.min(16) })
    } else {
        match request.yt_dlp_concurrent_fragments {
            Some(value) => Some(if value <= 1 { 0 } else { value.min(16) }),
            None => Some(resolve_auto_yt_dlp_fragments_for_bytes(total_bytes)),
        }
    }
}

/// 同步更新排队中、暂停中与失败待重试任务的分片数配置（不中断当前正在下载的流）。
#[tauri::command]
pub(super) async fn set_runtime_concurrent_fragments(
    state: State<'_, DownloadStore>,
    request: RuntimeConcurrentFragmentsRequest,
) -> Result<(), String> {
    {
        let mut pending = state.tasks.pending_downloads.lock().await;
        for job in pending.iter_mut() {
            let next_fragments = resolve_updated_task_concurrent_fragments(
                &job.task.url,
                job.task.bili_parse_mode.as_deref(),
                job.task.total_bytes,
                &request,
            );
            job.task.concurrent_fragments = next_fragments;
            job.request.concurrent_fragments = next_fragments;
        }
    }
    {
        let mut active_tasks = state.tasks.active_tasks.lock().await;
        for item in active_tasks.iter_mut() {
            if item.status == "finished" {
                continue;
            }
            item.concurrent_fragments = resolve_updated_task_concurrent_fragments(
                &item.url,
                item.bili_parse_mode.as_deref(),
                item.total_bytes,
                &request,
            );
        }
    }
    let mut history_mutated = false;
    {
        let mut history = state.tasks.history.lock().await;
        for item in history.iter_mut() {
            if item.status == "finished" {
                continue;
            }
            let next_fragments = resolve_updated_task_concurrent_fragments(
                &item.url,
                item.bili_parse_mode.as_deref(),
                item.total_bytes,
                &request,
            );
            if item.concurrent_fragments != next_fragments {
                item.concurrent_fragments = next_fragments;
                history_mutated = true;
            }
        }
    }
    if history_mutated {
        save_history_async(&state.tasks.history).await?;
    }

    Ok(())
}

#[derive(Debug, Deserialize, Clone)]
#[serde(rename_all = "camelCase")]
pub(super) struct RuntimeNetworkSettingsRequest {
    #[serde(default)]
    pub(super) proxy_mode: Option<String>,
    #[serde(default)]
    pub(super) proxy_address: Option<String>,
    #[serde(default)]
    pub(super) proxy_port: Option<String>,
    #[serde(default)]
    pub(super) proxy_username: Option<String>,
    #[serde(default)]
    pub(super) proxy_password: Option<String>,
    #[serde(default)]
    pub(super) bili_cdn_host: Option<String>,
}

fn normalize_optional_network_field(value: Option<&str>) -> Option<String> {
    value
        .map(str::trim)
        .filter(|v| !v.is_empty())
        .map(ToString::to_string)
}

/// 同步更新排队中、暂停中及失败待重试任务的代理与 B 站 CDN 配置。
#[tauri::command]
pub(super) async fn set_runtime_network_settings(
    state: State<'_, DownloadStore>,
    request: RuntimeNetworkSettingsRequest,
) -> Result<(), String> {
    let proxy_mode = normalize_proxy_mode(request.proxy_mode.as_deref()).map(ToString::to_string);
    let proxy_address = normalize_optional_network_field(request.proxy_address.as_deref());
    let proxy_port = normalize_optional_network_field(request.proxy_port.as_deref());
    let proxy_username = normalize_optional_network_field(request.proxy_username.as_deref());
    let proxy_password = request
        .proxy_password
        .filter(|value| !value.is_empty());
    let bili_cdn_host = normalize_optional_network_field(request.bili_cdn_host.as_deref());

    {
        let mut pending = state.tasks.pending_downloads.lock().await;
        for job in pending.iter_mut() {
            job.task.proxy_mode = proxy_mode.clone();
            job.task.proxy_address = proxy_address.clone();
            job.task.proxy_port = proxy_port.clone();
            job.task.proxy_username = proxy_username.clone();
            job.task.proxy_password = proxy_password.clone();
            job.task.bili_cdn_host = bili_cdn_host.clone();

            job.request.proxy_mode = proxy_mode.clone();
            job.request.proxy_address = proxy_address.clone();
            job.request.proxy_port = proxy_port.clone();
            job.request.proxy_username = proxy_username.clone();
            job.request.proxy_password = proxy_password.clone();
            job.request.bili_cdn_host = bili_cdn_host.clone();
        }
    }
    {
        let mut active_tasks = state.tasks.active_tasks.lock().await;
        for item in active_tasks.iter_mut() {
            if item.status == "finished" {
                continue;
            }
            item.proxy_mode = proxy_mode.clone();
            item.proxy_address = proxy_address.clone();
            item.proxy_port = proxy_port.clone();
            item.proxy_username = proxy_username.clone();
            item.proxy_password = proxy_password.clone();
            item.bili_cdn_host = bili_cdn_host.clone();
        }
    }
    let mut history_mutated = false;
    {
        let mut history = state.tasks.history.lock().await;
        for item in history.iter_mut() {
            if item.status == "finished" {
                continue;
            }
            let changed = item.proxy_mode != proxy_mode
                || item.proxy_address != proxy_address
                || item.proxy_port != proxy_port
                || item.proxy_username != proxy_username
                || item.proxy_password != proxy_password
                || item.bili_cdn_host != bili_cdn_host;
            if changed {
                item.proxy_mode = proxy_mode.clone();
                item.proxy_address = proxy_address.clone();
                item.proxy_port = proxy_port.clone();
                item.proxy_username = proxy_username.clone();
                item.proxy_password = proxy_password.clone();
                item.bili_cdn_host = bili_cdn_host.clone();
                history_mutated = true;
            }
        }
    }
    if history_mutated {
        save_history_async(&state.tasks.history).await?;
    }

    Ok(())
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct RuntimeYoutubeCollectionPacingRequest {
    mode: Option<String>,
}

/// 同步更新排队中、暂停中及失败待重试的 YouTube 任务请求流节流档位。
#[tauri::command]
pub(super) async fn set_runtime_youtube_collection_pacing_mode(
    state: State<'_, DownloadStore>,
    request: RuntimeYoutubeCollectionPacingRequest,
) -> Result<(), String> {
    let pacing_mode = match request.mode.as_deref().map(str::trim) {
        Some("balanced") => "balanced".to_string(),
        Some("burst") => "burst".to_string(),
        _ => "steady".to_string(),
    };
    let next_value = Some(pacing_mode);

    {
        let mut pending = state.tasks.pending_downloads.lock().await;
        for job in pending.iter_mut() {
            if !is_youtube_url(&job.task.url) {
                continue;
            }
            job.task.youtube_collection_request_pacing_mode = next_value.clone();
            job.request.youtube_collection_request_pacing_mode = next_value.clone();
        }
    }
    {
        let mut active_tasks = state.tasks.active_tasks.lock().await;
        for item in active_tasks.iter_mut() {
            if item.status == "finished" || !is_youtube_url(&item.url) {
                continue;
            }
            item.youtube_collection_request_pacing_mode = next_value.clone();
        }
    }
    let mut history_mutated = false;
    {
        let mut history = state.tasks.history.lock().await;
        for item in history.iter_mut() {
            if item.status == "finished" || !is_youtube_url(&item.url) {
                continue;
            }
            if item.youtube_collection_request_pacing_mode != next_value {
                item.youtube_collection_request_pacing_mode = next_value.clone();
                history_mutated = true;
            }
        }
    }
    if history_mutated {
        save_history_async(&state.tasks.history).await?;
    }

    Ok(())
}

#[tauri::command]
pub(super) async fn set_bili_failed_retry_config(
    state: State<'_, DownloadStore>,
    request: BiliFailedRetryConfigRequest,
) -> Result<(), String> {
    let valid_types = [
        "chunk-read-failed",
        "chunk-request-failed",
        "chunk-response-status",
        "direct-response-status",
        "merge-invalid-input",
        "task-db-locked",
    ];
    let mut normalized_error_types = request
        .error_types
        .into_iter()
        .map(|value| value.trim().to_string())
        .filter(|value| valid_types.iter().any(|item| item == value))
        .collect::<Vec<_>>();
    normalized_error_types.sort();
    normalized_error_types.dedup();
    if normalized_error_types.is_empty() {
        normalized_error_types = valid_types.iter().map(|value| value.to_string()).collect();
    }

    *state.runtime_config.bili_failed_retry_config.lock().await = BiliFailedRetryConfig {
        enabled: request.enabled,
        error_types: normalized_error_types,
        retry_count: request.retry_count.clamp(1, 5),
    };
    Ok(())
}

#[tauri::command]
pub(super) async fn set_youtube_failed_retry_config(
    state: State<'_, DownloadStore>,
    request: YoutubeFailedRetryConfigRequest,
) -> Result<(), String> {
    let valid_types = ["http-429", "http-403"];
    let mut normalized_error_types = request
        .error_types
        .into_iter()
        .map(|value| value.trim().to_string())
        .filter(|value| valid_types.iter().any(|item| item == value))
        .collect::<Vec<_>>();
    normalized_error_types.sort();
    normalized_error_types.dedup();
    if normalized_error_types.is_empty() {
        normalized_error_types = valid_types.iter().map(|value| value.to_string()).collect();
    }

    *state.runtime_config.youtube_failed_retry_config.lock().await = YoutubeFailedRetryConfig {
        enabled: request.enabled,
        error_types: normalized_error_types,
        retry_count: request.retry_count.clamp(1, 5),
    };
    Ok(())
}

/// 等待指定下载任务完全停止（进程退出且不在活跃任务列表中），超时后返回错误。
async fn wait_for_download_stop_for_runtime_update(
    state: &DownloadStore,
    id: &str,
) -> Result<(), String> {
    for _ in 0..50 {
        let has_process = {
            let processes = state.proc_registry.processes.lock().await;
            processes.contains_key(id)
        };
        let is_active = {
            let active_jobs = state.tasks.active_download_jobs.lock().await;
            active_jobs.contains(id)
        };
        if !has_process && !is_active {
            return Ok(());
        }
        tokio::time::sleep(tokio::time::Duration::from_millis(100)).await;
    }

    Err("下载任务尚未完全停止，请稍后再试".to_string())
}

/// 暂停正在运行的任务，应用新的限速设置后重新启动下载。
async fn restart_running_task_with_new_speed_limit(
    app: &AppHandle,
    state: &DownloadStore,
    task: DownloadTask,
) -> Result<(), String> {
    let _restarting_slot_guard = RestartingDownloadSlotGuard::enter();
    let id = task.id.clone();
    set_control_action(state, &id, "restarting").await?;

    let stop_result: Result<(), String> = async {
        if let Some(stop_guard) = take_download_stop_guard(state, &id).await? {
            let mut stop_guard = stop_guard.lock().await;
            let _ = kill_download_process(&mut stop_guard).await;
        }

        let child = {
            let processes = state.proc_registry.processes.lock().await;
            processes.get(&id).cloned()
        };

        if let Some(child) = child {
            let pid = process_id(state, &id)
                .await?
                .or_else(|| child.try_lock().ok().and_then(|guard| guard.id()))
                .ok_or_else(|| "未找到正在运行的任务 PID".to_string())?;
            kill_process_by_pid(pid)
                .await
                .map_err(|err| format!("应用新的限速设置失败: {err}"))?;
            wait_for_download_stop_for_runtime_update(state, &id).await?;
        } else {
            let cancelled_direct_download = cancel_direct_download(state, &id).await?;
            let active = {
                let active_jobs = state.tasks.active_download_jobs.lock().await;
                active_jobs.contains(&id)
            };
            if cancelled_direct_download || active {
                wait_for_download_stop_for_runtime_update(state, &id).await?;
            }
        }
        Ok(())
    }
    .await;

    if let Err(err) = stop_result {
        let _ = clear_control_action(state, &id).await;
        return Err(err);
    }

    clear_control_action(state, &id).await?;
    reset_download_job_state_async(state, &id).await;

    // 停止完成后重新读取最新任务快照（吸收等待期间最新的限速/并发/分片变更与最终耗时），避免旧快照覆盖新配置或导致耗时回退。
    let latest_task = {
        let active_tasks = state.tasks.active_tasks.lock().await;
        active_tasks.iter().find(|item| item.id == id).cloned()
    }
    .or_else(|| {
        state
            .tasks
            .history
            .try_lock()
            .ok()
            .and_then(|history| history.iter().find(|item| item.id == id).cloned())
    })
    .unwrap_or_else(|| task.clone());

    let resumed_elapsed_seconds = compute_task_elapsed_seconds(&latest_task);

    let resumed_task = DownloadTask {
        status: "running".to_string(),
        last_message: Some("正在应用新的限速设置".to_string()),
        started_at: None,
        finished_at: None,
        speed: None,
        max_speed: latest_task.max_speed.clone(),
        average_speed: latest_task.average_speed.clone(),
        eta: None,
        elapsed_seconds: resumed_elapsed_seconds,
        download_elapsed_seconds: None,
        video_download_elapsed_seconds: None,
        launch_config: latest_task.launch_config.clone().or(task.launch_config.clone()),
        ..latest_task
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
    update_history_metadata_async(state, &resumed_task).await?;
    update_history_status_async(
        state,
        &resumed_task.id,
        "running",
        Some("正在应用新的限速设置".to_string()),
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
            message: Some("正在应用新的限速设置".to_string()),
            status: Some("running".to_string()),
            elapsed_seconds: Some(resumed_task.elapsed_seconds),
            download_elapsed_seconds: None,
            video_download_elapsed_seconds: None,
            finished_at: None,
        },
    );

    let mut request = build_request_from_task(&resumed_task);
    refresh_youtube_webview_cookie_file_for_request(app, &mut request).await;
    drop(_restarting_slot_guard);
    spawn_download_job(app.clone(), state.clone(), resumed_task, request);
    Ok(())
}

/// 删除指定任务的历史记录，运行中的任务不允许删除。
#[tauri::command]
/// 删除对应的数据记录或文件。
pub(super) async fn delete_history_task(
    state: State<'_, DownloadStore>,
    id: String,
) -> Result<(), String> {
    {
        let active_jobs = state.tasks.active_download_jobs.lock().await;
        if active_jobs.contains(&id) {
            return Err("任务仍在运行中，不能删除历史记录".to_string());
        }
    }
    {
        let parse_jobs = state.tasks.active_parse_jobs.lock().await;
        if parse_jobs.contains(&id) {
            return Err("任务仍在解析中，不能删除历史记录".to_string());
        }
    }
    let _write_guard = history_db_write_lock().lock().await;
    {
        let mut history = state.tasks.history.lock().await;
        history.retain(|item| item.id != id);
    }
    state.tasks.history_dirty_ids.lock().await.remove(&id);
    remove_active_task_by_id(state.inner(), &id).await;
    reset_download_job_state_async(state.inner(), &id).await;
    delete_task_record_from_db_async(TASK_SCOPE_HISTORY, &id).await?;
    Ok(())
}

/// 删除指定任务的本地输出文件和历史记录，运行中的任务不允许删除。
#[tauri::command]
/// 删除对应的数据记录或文件。
pub(super) async fn delete_history_task_and_files(
    state: State<'_, DownloadStore>,
    id: String,
) -> Result<u64, String> {
    let is_parsing = {
        let parse_jobs = state.tasks.active_parse_jobs.lock().await;
        parse_jobs.contains(&id)
    };
    if is_parsing {
        return Err("任务正在解析中，不能删除本地文件和历史记录".to_string());
    }
    let is_active_job = {
        let active_jobs = state.tasks.active_download_jobs.lock().await;
        active_jobs.contains(&id)
    };
    if is_active_job {
        let is_paused = {
            let active_tasks = state.tasks.active_tasks.lock().await;
            active_tasks
                .iter()
                .find(|item| item.id == id)
                .is_some_and(|item| item.status == "paused")
        };
        if is_paused {
            let _ = tokio::time::timeout(
                std::time::Duration::from_secs(3),
                wait_for_download_stop_for_runtime_update(state.inner(), &id),
            )
            .await;
        }
        let still_active = {
            let active_jobs = state.tasks.active_download_jobs.lock().await;
            active_jobs.contains(&id)
        };
        if still_active {
            return Err("任务仍在运行中，不能删除本地文件和历史记录".to_string());
        }
    }

    let target_task = {
        let history = state.tasks.history.lock().await;
        history.iter().find(|item| item.id == id).cloned()
    };
    let target_task = match target_task {
        Some(task) => Some(task),
        None => {
            let active_tasks = state.tasks.active_tasks.lock().await;
            active_tasks.iter().find(|item| item.id == id).cloned()
        }
    };
    let target_task = match target_task {
        Some(task) => task,
        None => load_task_record_from_db_async(TASK_SCOPE_HISTORY, &id)
            .await?
            .ok_or_else(|| "未找到对应的历史记录".to_string())?,
    };

    let deleted_files = delete_task_output_files(&target_task).await?;

    let _write_guard = history_db_write_lock().lock().await;
    {
        let mut history = state.tasks.history.lock().await;
        history.retain(|item| item.id != id);
    }
    state.tasks.history_dirty_ids.lock().await.remove(&id);
    remove_active_task_by_id(state.inner(), &id).await;
    reset_download_job_state_async(state.inner(), &id).await;
    delete_task_record_from_db_async(TASK_SCOPE_HISTORY, &id).await?;

    Ok(deleted_files)
}

#[tauri::command]
/// 删除对应的数据记录或文件。
pub(super) async fn delete_task_files(task: DownloadTask) -> Result<u64, String> {
    if task.id.trim().is_empty() {
        return Err("任务 ID 为空，已拒绝删除文件".to_string());
    }
    delete_task_output_files(&task).await
}

/// 清空「已完成下载」列表记录（保留「历史」页面中的记录），返回删除数量。
#[tauri::command]
pub(super) async fn delete_completed_history(
    app: AppHandle,
    state: State<'_, DownloadStore>,
) -> Result<u64, String> {
    let removed_count = {
        let mut history = state.tasks.completed_history.lock().await;
        let count = history.len();
        emit_batch_delete_progress(&app, "completed-clear", 0, 0, count);
        history.clear();
        count
    };
    save_completed_history_async(&state.tasks.completed_history).await?;
    emit_batch_delete_progress(
        &app,
        "completed-clear",
        removed_count,
        removed_count,
        removed_count,
    );
    Ok(removed_count as u64)
}

#[tauri::command]
/// 从「已完成下载」列表中移除单条记录（保留「历史」页面中的记录）。
pub(super) async fn delete_completed_task(
    state: State<'_, DownloadStore>,
    id: String,
) -> Result<(), String> {
    delete_completed_history_task_by_id(state.inner(), &id).await?;
    Ok(())
}

#[tauri::command]
/// 删除「已完成下载」中指定任务的本地文件并从已完成列表移除（保留「历史」页面中的记录）。
pub(super) async fn delete_completed_task_and_files(
    state: State<'_, DownloadStore>,
    id: String,
) -> Result<u64, String> {
    let target_task = {
        let history = state.tasks.completed_history.lock().await;
        history.iter().find(|item| item.id == id).cloned()
    }
    .ok_or_else(|| "未找到对应的已完成记录".to_string())?;

    let deleted_files = delete_task_output_files(&target_task).await?;
    delete_completed_history_task_by_id(state.inner(), &id).await?;
    Ok(deleted_files)
}

#[derive(Debug, Serialize, Clone)]
#[serde(rename_all = "camelCase")]
struct BatchDeleteProgressPayload {
    scope: &'static str,
    deleted: usize,
    processed: usize,
    total: usize,
}

fn emit_batch_delete_progress(
    app: &AppHandle,
    scope: &'static str,
    deleted: usize,
    processed: usize,
    total: usize,
) {
    let _ = app.emit(
        "task-delete://progress",
        BatchDeleteProgressPayload {
            scope,
            deleted,
            processed,
            total,
        },
    );
}

/// 删除「已完成下载」中所有任务的本地输出文件并清空已完成列表（保留「历史」页面中的记录），返回删除的文件数量。
/// 采用逐条尽力删除策略：单条文件被占用时跳过该条并继续处理其余任务，避免整批中断陷入半残态。
#[tauri::command]
pub(super) async fn delete_completed_files_and_history(
    app: AppHandle,
    state: State<'_, DownloadStore>,
) -> Result<u64, String> {
    let completed_tasks = { state.tasks.completed_history.lock().await.clone() };
    let total = completed_tasks.len();
    emit_batch_delete_progress(&app, "completed", 0, 0, total);

    let mut deleted_files = 0u64;
    let mut deleted_ids = std::collections::HashSet::<String>::new();
    let mut failed_errors = Vec::<String>::new();
    for (index, task) in completed_tasks.iter().enumerate() {
        match delete_task_output_files(task).await {
            Ok(count) => {
                deleted_files += count;
                deleted_ids.insert(task.id.clone());
            }
            Err(err) => {
                failed_errors.push(err);
            }
        }
        emit_batch_delete_progress(&app, "completed", deleted_ids.len(), index + 1, total);
    }

    if !deleted_ids.is_empty() {
        {
            let mut history = state.tasks.completed_history.lock().await;
            history.retain(|item| !deleted_ids.contains(&item.id));
        }
        save_completed_history_async(&state.tasks.completed_history).await?;
    }

    if !failed_errors.is_empty() {
        return Err(if deleted_ids.is_empty() {
            failed_errors[0].clone()
        } else {
            format!(
                "已清理 {} 项，另有 {} 项本地文件删除失败: {}",
                deleted_ids.len(),
                failed_errors.len(),
                failed_errors[0]
            )
        });
    }

    Ok(deleted_files)
}

#[tauri::command]
/// 删除所有失败/已取消任务的本地文件与记录（同时合并 `history` 与 `active_tasks`，支持逐条容错）。
pub(super) async fn delete_failed_files_and_history(
    app: AppHandle,
    state: State<'_, DownloadStore>,
) -> Result<u64, String> {
    let failed_tasks = {
        let mut by_id = std::collections::HashMap::<String, DownloadTask>::new();
        {
            let history = state.tasks.history.lock().await;
            for item in history.iter() {
                if item.status == "failed" || item.status == "cancelled" {
                    by_id.insert(item.id.clone(), item.clone());
                }
            }
        }
        {
            let active_tasks = state.tasks.active_tasks.lock().await;
            for item in active_tasks.iter() {
                if item.status == "failed" || item.status == "cancelled" {
                    by_id.entry(item.id.clone()).or_insert_with(|| item.clone());
                }
            }
        }
        by_id.into_values().collect::<Vec<_>>()
    };
    let total = failed_tasks.len();
    emit_batch_delete_progress(&app, "failed", 0, 0, total);

    let mut deleted_files = 0u64;
    let mut deleted_ids = std::collections::HashSet::<String>::new();
    let mut failed_errors = Vec::<String>::new();
    for (index, task) in failed_tasks.iter().enumerate() {
        match delete_task_output_files(task).await {
            Ok(count) => {
                deleted_files += count;
                deleted_ids.insert(task.id.clone());
            }
            Err(err) => {
                failed_errors.push(err);
            }
        }
        emit_batch_delete_progress(&app, "failed", deleted_ids.len(), index + 1, total);
    }

    if !deleted_ids.is_empty() {
        {
            let mut history = state.tasks.history.lock().await;
            history.retain(|item| !deleted_ids.contains(&item.id));
        }
        {
            let mut dirty_ids = state.tasks.history_dirty_ids.lock().await;
            for id in &deleted_ids {
                dirty_ids.remove(id);
            }
        }
        for id in &deleted_ids {
            remove_active_task_by_id(state.inner(), id).await;
            reset_download_job_state_async(state.inner(), id).await;
        }
        save_history_async(&state.tasks.history).await?;
    }

    if !failed_errors.is_empty() {
        return Err(if deleted_ids.is_empty() {
            failed_errors[0].clone()
        } else {
            format!(
                "已清理 {} 项，另有 {} 项本地文件删除失败: {}",
                deleted_ids.len(),
                failed_errors.len(),
                failed_errors[0]
            )
        });
    }

    Ok(deleted_files)
}

/// 删除指定任务的输出目录中与之关联的所有文件。
async fn delete_task_output_files(task: &DownloadTask) -> Result<u64, String> {
    let output_dir = PathBuf::from(&task.output_dir);
    let mut entries = match tokio::fs::read_dir(&output_dir).await {
        Ok(entries) => entries,
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => return Ok(0),
        Err(err) => {
            return Err(format!(
                "读取输出目录失败 [{}]: {err}",
                output_dir.to_string_lossy()
            ))
        }
    };

    let mut deleted_files = 0u64;
    while let Some(entry) = entries
        .next_entry()
        .await
        .map_err(|err| format!("读取输出目录条目失败: {err}"))?
    {
        let file_type = match entry.file_type().await {
            Ok(file_type) => file_type,
            Err(_) => continue,
        };
        if !file_type.is_file() {
            continue;
        }

        let file_name = entry.file_name();
        let file_name = file_name.to_string_lossy().to_string();
        if !matches_task_output_file_name(task, &file_name) {
            continue;
        }

        match tokio::fs::remove_file(entry.path()).await {
            Ok(_) => deleted_files += 1,
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => {}
            Err(err) => {
                return Err(format!(
                    "删除文件失败 [{}]: {err}",
                    entry.path().to_string_lossy()
                ))
            }
        }
    }

    Ok(deleted_files)
}

/// 删除对应的数据记录或文件。
pub(crate) async fn delete_task_history_and_files_by_id(
    state: &DownloadStore,
    id: &str,
) -> Result<u64, String> {
    let target_task = {
        let history = state.tasks.history.lock().await;
        history.iter().find(|item| item.id == id).cloned()
    };
    let target_task = match target_task {
        Some(task) => Some(task),
        None => {
            let active_tasks = state.tasks.active_tasks.lock().await;
            active_tasks.iter().find(|item| item.id == id).cloned()
        }
    };
    let target_task = match target_task {
        Some(task) => task,
        None => load_task_record_from_db_async(TASK_SCOPE_HISTORY, &id)
            .await?
            .ok_or_else(|| "未找到对应的历史记录".to_string())?,
    };

    let deleted_files = delete_task_output_files(&target_task).await?;

    let _write_guard = history_db_write_lock().lock().await;
    {
        let mut history = state.tasks.history.lock().await;
        history.retain(|item| item.id != id);
    }
    state.tasks.history_dirty_ids.lock().await.remove(id);
    remove_active_task_by_id(state, id).await;
    reset_download_job_state_async(state, id).await;
    delete_task_record_from_db_async(TASK_SCOPE_HISTORY, id).await?;

    Ok(deleted_files)
}

/// 按策略批量清理历史记录（单次事务操作内存与 SQLite，不影响正在运行或已暂停的任务）。
#[tauri::command]
pub(super) async fn cleanup_history_records(
    state: State<'_, DownloadStore>,
    strategy: String,
    ids: Option<Vec<String>>,
) -> Result<u64, String> {
    let active_job_ids = { state.tasks.active_download_jobs.lock().await.clone() };
    let active_parse_ids = { state.tasks.active_parse_jobs.lock().await.clone() };
    let _write_guard = history_db_write_lock().lock().await;
    match strategy.as_str() {
        "filteredRecords" => {
            let target_ids = ids
                .unwrap_or_default()
                .into_iter()
                .filter(|id| !active_job_ids.contains(id) && !active_parse_ids.contains(id))
                .collect::<Vec<_>>();
            if target_ids.is_empty() {
                return Ok(0);
            }
            let id_set: std::collections::HashSet<&str> =
                target_ids.iter().map(String::as_str).collect();
            let mut removed_ids = std::collections::HashSet::new();
            {
                let mut history = state.tasks.history.lock().await;
                history.retain(|item| {
                    let should_remove =
                        id_set.contains(item.id.as_str()) && !is_active_task_status(&item.status);
                    if should_remove {
                        removed_ids.insert(item.id.clone());
                    }
                    !should_remove
                });
            }
            {
                let mut dirty_ids = state.tasks.history_dirty_ids.lock().await;
                for id in &target_ids {
                    if removed_ids.contains(id) {
                        dirty_ids.remove(id);
                    }
                }
            }
            let removed =
                delete_task_records_by_ids_from_db_async(TASK_SCOPE_HISTORY, &target_ids).await?;
            Ok(removed)
        }
        "completedRecords" => {
            let mut removed_ids = std::collections::HashSet::new();
            {
                let mut history = state.tasks.history.lock().await;
                history.retain(|item| {
                    if item.status == "finished" {
                        removed_ids.insert(item.id.clone());
                        false
                    } else {
                        true
                    }
                });
            }
            if !removed_ids.is_empty() {
                let mut dirty_ids = state.tasks.history_dirty_ids.lock().await;
                dirty_ids.retain(|id| !removed_ids.contains(id));
            }
            delete_history_records_by_status_from_db_async(&["finished"]).await
        }
        "failedRecords" => {
            let mut removed_ids = std::collections::HashSet::new();
            {
                let mut history = state.tasks.history.lock().await;
                history.retain(|item| {
                    if item.status == "failed" || item.status == "cancelled" {
                        removed_ids.insert(item.id.clone());
                        false
                    } else {
                        true
                    }
                });
            }
            if !removed_ids.is_empty() {
                let mut dirty_ids = state.tasks.history_dirty_ids.lock().await;
                dirty_ids.retain(|id| !removed_ids.contains(id));
            }
            delete_history_records_by_status_from_db_async(&["failed", "cancelled"]).await
        }
        "allRecords" => {
            let mut removed_ids = std::collections::HashSet::new();
            {
                let mut history = state.tasks.history.lock().await;
                history.retain(|item| {
                    if is_active_task_status(&item.status) {
                        true
                    } else {
                        removed_ids.insert(item.id.clone());
                        false
                    }
                });
            }
            if !removed_ids.is_empty() {
                let mut dirty_ids = state.tasks.history_dirty_ids.lock().await;
                dirty_ids.retain(|id| !removed_ids.contains(id));
            }
            delete_non_active_history_records_from_db_async().await
        }
        other => Err(format!("不支持的历史清理策略: {other}")),
    }
}

/// 清空所有非活跃的下载历史记录（保留运行中与已暂停的当前会话任务）。
#[tauri::command]
/// 清理历史记录。
pub(super) async fn clear_history(state: State<'_, DownloadStore>) -> Result<(), String> {
    {
        let active_jobs = state.tasks.active_download_jobs.lock().await;
        if !active_jobs.is_empty() {
            return Err("仍有任务正在运行，无法清空历史".to_string());
        }
    }
    let _write_guard = history_db_write_lock().lock().await;
    let mut removed_ids = std::collections::HashSet::new();
    {
        let mut history = state.tasks.history.lock().await;
        history.retain(|item| {
            if is_active_task_status(&item.status) {
                true
            } else {
                removed_ids.insert(item.id.clone());
                false
            }
        });
    }
    if !removed_ids.is_empty() {
        let mut dirty_ids = state.tasks.history_dirty_ids.lock().await;
        dirty_ids.retain(|id| !removed_ids.contains(id));
    }
    delete_non_active_history_records_from_db_async().await?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn escape_sqlite_like_pattern_escapes_wildcards_and_backslash() {
        assert_eq!(escape_sqlite_like_pattern("100%_a\\b"), "100\\%\\_a\\\\b");
        assert_eq!(escape_sqlite_like_pattern("普通标题"), "普通标题");
    }

    #[test]
    fn sqlite_local_finished_at_matches_same_local_date_in_evening() {
        let conn = rusqlite::Connection::open_in_memory().expect("open memory db");
        conn.execute(
            "CREATE TABLE task_records (scope TEXT, id TEXT, sort_order INTEGER, task_json TEXT)",
            [],
        )
        .expect("create table");
        conn.execute(
            "INSERT INTO task_records VALUES ('history', 't1', 0, '{\"status\":\"finished\",\"finishedAt\":\"2026/12/11 22:30:00\"}')",
            [],
        )
        .expect("insert row");
        let sql = format!(
            "SELECT strftime('%Y-%m-%d', ({} / 1000), 'unixepoch', 'localtime') FROM task_records WHERE id = 't1'",
            history_timestamp_sql_expr()
        );
        let date: String = conn
            .query_row(&sql, [], |row| row.get(0))
            .expect("query local date");
        assert_eq!(date, "2026-12-11");
    }

    #[test]
    fn resolve_updated_task_concurrent_fragments_handles_bili_direct_and_yt_dlp_modes() {
        let auto_req = RuntimeConcurrentFragmentsRequest {
            bili_direct_concurrent_fragments: None,
            yt_dlp_concurrent_fragments: None,
        };
        assert_eq!(
            resolve_updated_task_concurrent_fragments(
                "https://www.bilibili.com/video/BV1xx",
                Some("official"),
                Some(50 * 1024 * 1024),
                &auto_req
            ),
            None
        );
        assert_eq!(
            resolve_updated_task_concurrent_fragments(
                "https://www.youtube.com/watch?v=abc",
                None,
                Some(10 * 1024 * 1024),
                &auto_req
            ),
            Some(0)
        );
        assert_eq!(
            resolve_updated_task_concurrent_fragments(
                "https://www.youtube.com/watch?v=abc",
                None,
                Some(50 * 1024 * 1024),
                &auto_req
            ),
            Some(4)
        );
        assert_eq!(
            resolve_updated_task_concurrent_fragments(
                "https://www.youtube.com/watch?v=abc",
                None,
                Some(200 * 1024 * 1024),
                &auto_req
            ),
            Some(8)
        );

        let manual_req = RuntimeConcurrentFragmentsRequest {
            bili_direct_concurrent_fragments: Some(32),
            yt_dlp_concurrent_fragments: Some(1),
        };
        assert_eq!(
            resolve_updated_task_concurrent_fragments(
                "https://www.bilibili.com/video/BV1xx",
                Some("official"),
                None,
                &manual_req
            ),
            Some(16)
        );
        assert_eq!(
            resolve_updated_task_concurrent_fragments(
                "https://www.youtube.com/watch?v=abc",
                None,
                None,
                &manual_req
            ),
            Some(0)
        );
        // Bilibili cheese always uses Bilibili direct even when bili_parse_mode is yt-dlp
        assert_eq!(
            resolve_updated_task_concurrent_fragments(
                "https://www.bilibili.com/cheese/play/ep12345",
                Some("yt-dlp"),
                None,
                &manual_req
            ),
            Some(16)
        );
    }

    #[test]
    fn speed_limit_restart_behavior_distinguishes_bili_direct_from_yt_dlp() {
        use crate::app::models::DownloadRequest;
        let bili_direct_req = DownloadRequest {
            url: "https://www.bilibili.com/video/BV1xx411c7mD".to_string(),
            bili_parse_mode: Some("official".to_string()),
            ..Default::default()
        };
        let bili_yt_dlp_req = DownloadRequest {
            url: "https://www.bilibili.com/video/BV1xx411c7mD".to_string(),
            bili_parse_mode: Some("yt-dlp".to_string()),
            ..Default::default()
        };
        let yt_req = DownloadRequest {
            url: "https://www.youtube.com/watch?v=abc".to_string(),
            ..Default::default()
        };
        let other_req = DownloadRequest {
            url: "https://example.com/video/123".to_string(),
            ..Default::default()
        };

        assert!(!should_restart_running_task_for_speed_limit(&bili_direct_req));
        assert!(should_restart_running_task_for_speed_limit(&bili_yt_dlp_req));
        assert!(!should_restart_running_task_for_speed_limit(&yt_req));
        assert!(should_restart_running_task_for_speed_limit(&other_req));
    }
}
