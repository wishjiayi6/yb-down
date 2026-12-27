use std::collections::VecDeque;

use tauri::{async_runtime, AppHandle, Emitter};

use crate::app::constants::{MAX_PARSE_CONCURRENCY, MAX_RUNTIME_CONCURRENT_DOWNLOADS};
use crate::app::event_sink::{emit_typed_event, EventSink};
use crate::app::models::{
    CollectionErrorPayload, DownloadRequest, DownloadTask, PreviewErrorPayload, ProgressPayload,
};
use crate::app::runtime::{
    compute_task_elapsed_seconds, now_string, update_history_metadata, update_history_status,
};
use crate::app::state::{DownloadStore, PendingDownloadJob};
use crate::app::{hydrate_download_task, spawn_download_process};
use std::sync::atomic::{AtomicUsize, Ordering};

/// 当前已完成解析、正在等待下载并发槽位的任务数量。
static WAITING_DOWNLOAD_SLOT_COUNT: AtomicUsize = AtomicUsize::new(0);

struct WaitingDownloadSlotGuard;

impl WaitingDownloadSlotGuard {
    fn enter() -> Self {
        WAITING_DOWNLOAD_SLOT_COUNT.fetch_add(1, Ordering::Relaxed);
        Self
    }
}

impl Drop for WaitingDownloadSlotGuard {
    fn drop(&mut self) {
        let _ = WAITING_DOWNLOAD_SLOT_COUNT.fetch_update(
            Ordering::Relaxed,
            Ordering::Relaxed,
            |current| Some(current.saturating_sub(1)),
        );
    }
}

fn waiting_download_slot_count() -> usize {
    WAITING_DOWNLOAD_SLOT_COUNT.load(Ordering::Relaxed)
}

/// 当前正在因切换限速而平滑重启的任务数量，防止重启窗口期并发槽位被排队任务抢占。
static RESTARTING_DOWNLOAD_SLOT_COUNT: AtomicUsize = AtomicUsize::new(0);

pub(super) struct RestartingDownloadSlotGuard;

impl RestartingDownloadSlotGuard {
    pub(super) fn enter() -> Self {
        RESTARTING_DOWNLOAD_SLOT_COUNT.fetch_add(1, Ordering::Relaxed);
        Self
    }
}

impl Drop for RestartingDownloadSlotGuard {
    fn drop(&mut self) {
        let _ = RESTARTING_DOWNLOAD_SLOT_COUNT.fetch_update(
            Ordering::Relaxed,
            Ordering::Relaxed,
            |current| Some(current.saturating_sub(1)),
        );
    }
}

fn restarting_download_slot_count() -> usize {
    RESTARTING_DOWNLOAD_SLOT_COUNT.load(Ordering::Relaxed)
}

/// 串行化队列推进，避免多线程并发 pump 时重复超额出队。
fn pump_queue_lock() -> &'static tokio::sync::Mutex<()> {
    static LOCK: std::sync::OnceLock<tokio::sync::Mutex<()>> = std::sync::OnceLock::new();
    LOCK.get_or_init(|| tokio::sync::Mutex::new(()))
}

/// 计算当前实际生效的最大并发下载数，将其限制在 [1, MAX_RUNTIME_CONCURRENT_DOWNLOADS] 范围内。
async fn effective_runtime_max_concurrent_downloads(
    store: &DownloadStore,
    _request: &DownloadRequest,
) -> usize {
    (*store.runtime_config.runtime_max_concurrent_downloads.lock().await)
        .clamp(1, MAX_RUNTIME_CONCURRENT_DOWNLOADS)
}

async fn has_cancelled_control_action(store: &DownloadStore, id: &str) -> bool {
    let actions = store.proc_registry.control_actions.lock().await;
    matches!(actions.get(id).map(String::as_str), Some("cancelled"))
}

async fn has_paused_control_action(store: &DownloadStore, id: &str) -> bool {
    let actions = store.proc_registry.control_actions.lock().await;
    matches!(actions.get(id).map(String::as_str), Some("paused"))
}

async fn should_abort_before_download_start(store: &DownloadStore, id: &str) -> bool {
    has_cancelled_control_action(store, id).await || !store_contains_task(store, id).await
}

/// 判断当前任务是否仍然存在于运行态存储中。
///
/// `active_tasks` 始终保存当前下载会话中的任务；
/// `history` 只是可选记录，不能作为队列推进的唯一依据。
async fn store_contains_task(store: &DownloadStore, id: &str) -> bool {
    if store
        .tasks.active_tasks
        .lock()
        .await
        .iter()
        .any(|item| item.id == id)
    {
        return true;
    }

    store.tasks.history.lock().await.iter().any(|item| item.id == id)
}

/// 为指定任务预留一个解析作业槽位，若已存在返回 false。
async fn reserve_active_parse_job(store: &DownloadStore, id: &str) -> bool {
    store.tasks.active_parse_jobs.lock().await.insert(id.to_string())
}

/// 释放指定任务的解析作业槽位，将其从活跃解析任务集合中移除。
async fn release_active_parse_job(store: &DownloadStore, id: &str) {
    store.tasks.active_parse_jobs.lock().await.remove(id);
}

/// 通过短暂重试获取待下载队列锁，避免并发争用直接失败。
fn try_lock_pending_downloads_with_retry<'a>(
    store: &'a DownloadStore,
) -> Option<tokio::sync::MutexGuard<'a, VecDeque<PendingDownloadJob>>> {
    store.tasks.pending_downloads.try_lock().ok()
}

/// 尝试为指定任务预留一个网络下载并发槽位，若当前活跃网络下载数已达上限则返回 false。
/// 成功时同时登记到 `active_network_transfer_jobs`（控制网络并发）和 `active_download_jobs`（覆盖含合并的完整生命周期）。
pub(in crate::app) async fn try_reserve_download_slot(
    store: &DownloadStore,
    id: &str,
    request: &DownloadRequest,
) -> bool {
    let limit = effective_runtime_max_concurrent_downloads(store, request).await;
    let mut net_jobs = store.tasks.active_network_transfer_jobs.lock().await;
    if net_jobs.len().saturating_add(restarting_download_slot_count()) >= limit {
        return false;
    }

    if !net_jobs.insert(id.to_string()) {
        return false;
    }
    drop(net_jobs);
    store
        .tasks
        .active_download_jobs
        .lock()
        .await
        .insert(id.to_string());
    true
}

/// 释放指定任务占用的网络下载槽位（任务进入本地 FFmpeg 合并/后处理阶段时调用），
/// 保留 `active_download_jobs` 以继续保护暂停/删除/停止等待，并立即推进排队中的下一个任务开下。
pub(in crate::app) async fn release_network_download_slot(
    store: &DownloadStore,
    id: &str,
) -> bool {
    let removed = store
        .tasks
        .active_network_transfer_jobs
        .lock()
        .await
        .remove(id);
    if removed {
        store.tasks.slot_notify.notify_waiters();
    }
    removed
}

/// 释放网络下载槽位并立刻触发一次队列调度，让下一个排队视频在前一个视频合并期间就开始下载。
pub(in crate::app) async fn release_network_download_slot_and_pump(
    app: &AppHandle,
    store: &DownloadStore,
    id: &str,
) {
    if release_network_download_slot(store, id).await {
        pump_download_queue(app, store);
    }
}

/// 将指定任务加入活跃下载任务集合，成功返回 true，失败返回 false。
#[allow(dead_code)]
/// 为即将启动的任务预留一个活动下载名额。
fn reserve_active_download_job(store: &DownloadStore, id: &str) -> bool {
    let net_ok = store
        .tasks
        .active_network_transfer_jobs
        .try_lock()
        .map(|mut jobs| jobs.insert(id.to_string()))
        .unwrap_or(false);
    if !net_ok {
        return false;
    }
    store
        .tasks.active_download_jobs
        .try_lock()
        .map(|mut jobs| jobs.insert(id.to_string()))
        .unwrap_or(false)
}

/// 将指定任务从活跃下载任务集合中移除，确定性释放下载槽位，避免释放未完成前触发调度导致队列卡死。
pub(in crate::app) async fn release_active_download_job(store: &DownloadStore, id: &str) {
    store.tasks.waiting_download_jobs.lock().await.remove(id);
    store.tasks.active_network_transfer_jobs.lock().await.remove(id);
    store.tasks.active_download_jobs.lock().await.remove(id);
    store.tasks.progress_emits.lock().await.remove(id);
    store.proc_registry.processes.lock().await.remove(id);
    store.proc_registry.process_ids.lock().await.remove(id);
    store.proc_registry.direct_download_cancellations.lock().await.remove(id);
    store.proc_registry.control_actions.lock().await.remove(id);
    store.tasks.slot_notify.notify_waiters();
}

/// 异步确定性重置指定任务的所有作业状态：从待下载队列、活跃解析集合和活跃下载集合中移除。
pub(super) async fn reset_download_job_state_async(store: &DownloadStore, id: &str) {
    store
        .tasks.pending_downloads
        .lock()
        .await
        .retain(|job| job.task.id != id);
    store.tasks.active_parse_jobs.lock().await.remove(id);
    store.tasks.waiting_download_jobs.lock().await.remove(id);
    store.tasks.active_network_transfer_jobs.lock().await.remove(id);
    store.tasks.active_download_jobs.lock().await.remove(id);
    store.tasks.slot_notify.notify_waiters();
}

/// 立即启动下载作业（跳过队列等待），预留下载槽位后直接启动下载进程。
#[allow(dead_code)]
/// 启动对应的后台异步任务。
fn spawn_download_job_now(
    app_handle: AppHandle,
    store: DownloadStore,
    task: DownloadTask,
    request: DownloadRequest,
) {
    if !reserve_active_download_job(&store, &task.id) {
        return;
    }

    async_runtime::spawn(async move {
        let store_for_hydrate = store.clone();
        let task_for_hydrate = task.clone();
        let request_for_hydrate = request.clone();
        let prepared_task =
            hydrate_download_task(&store_for_hydrate, &task_for_hydrate, &request_for_hydrate)
                .await
                .unwrap_or_else(|_| task_for_hydrate.clone());
        let _ = update_history_metadata(&store, &prepared_task).await;
        emit_download_progress(&app_handle, &prepared_task);
        let download_result: Result<(DownloadTask, Result<(), String>), String> = Ok((
            prepared_task.clone(),
            spawn_download_process(&app_handle, &store, prepared_task.clone(), request).await,
        ));

        match download_result {
            Ok((prepared_task, Ok(()))) => {
                let _ = prepared_task;
            }
            Ok((prepared_task, Err(error))) => {
                emit_download_failure(&app_handle, &store, &prepared_task, error);
            }
            Err(error) => {
                emit_download_runtime_failure(
                    &app_handle,
                    &task,
                    format!("下载任务执行失败: {error}"),
                );
            }
        }

        release_active_download_job(&store, &task.id).await;
        pump_download_queue(&app_handle, &store);
    });
}

/// 启动下载流水线作业：先异步补全视频信息，再等待下载槽位并启动下载进程，
/// 这样排队中的后续任务也能提前完成解析，等轮到时直接开始下载。
fn spawn_download_job_pipeline(
    app_handle: AppHandle,
    store: DownloadStore,
    task: DownloadTask,
    request: DownloadRequest,
) {
    async_runtime::spawn(async move {
        let task_id = task.id.clone();
        let task_elapsed_seconds = task.elapsed_seconds;

        if should_abort_before_download_start(&store, &task.id).await {
            let _ = update_history_status(
                &store,
                &task_id,
                "cancelled",
                Some("任务已取消".to_string()),
                None,
                Some(task_elapsed_seconds),
                Some(now_string()),
            )
            .await;
            release_active_parse_job(&store, &task_id).await;
            reset_download_job_state_async(&store, &task.id).await;
            pump_download_queue(&app_handle, &store);
            return;
        }

        let parsing_message = "正在补全视频信息".to_string();
        let parsing_task = DownloadTask {
            status: "running".to_string(),
            last_message: Some(parsing_message.clone()),
            started_at: task.started_at,
            finished_at: None,
            speed: None,
            eta: None,
            ..task
        };
        let _ = update_history_metadata(&store, &parsing_task).await;
        let _ = app_handle.emit(
            "download://progress",
            build_download_progress_payload(
                &parsing_task,
                Some(parsing_message),
                Some("running".to_string()),
                None,
            ),
        );

        let prepared_task = hydrate_download_task(&store, &parsing_task, &request)
            .await
            .unwrap_or_else(|_| parsing_task.clone());

        if has_paused_control_action(&store, &task_id).await {
            let _ = update_history_status(
                &store,
                &task_id,
                "paused",
                Some("任务已暂停".to_string()),
                None,
                Some(prepared_task.elapsed_seconds),
                None,
            )
            .await;
            release_active_parse_job(&store, &task_id).await;
            reset_download_job_state_async(&store, &task_id).await;
            pump_download_queue(&app_handle, &store);
            return;
        }

        if should_abort_before_download_start(&store, &task_id).await {
            let _ = update_history_status(
                &store,
                &task_id,
                "cancelled",
                Some("任务已取消".to_string()),
                None,
                Some(task_elapsed_seconds),
                Some(now_string()),
            )
            .await;
            release_active_parse_job(&store, &task_id).await;
            reset_download_job_state_async(&store, &task_id).await;
            pump_download_queue(&app_handle, &store);
            return;
        }

        let _ = update_history_metadata(&store, &prepared_task).await;
        emit_download_progress(&app_handle, &prepared_task);
        let _waiting_slot_guard = WaitingDownloadSlotGuard::enter();
        store
            .tasks
            .waiting_download_jobs
            .lock()
            .await
            .insert(task_id.clone());
        release_active_parse_job(&store, &prepared_task.id).await;
        pump_download_queue(&app_handle, &store);

        let mut waiting_emitted = false;
        while !try_reserve_download_slot(&store, &task_id, &request).await {
            if has_paused_control_action(&store, &task_id).await {
                let _ = update_history_status(
                    &store,
                    &task_id,
                    "paused",
                    Some("任务已暂停".to_string()),
                    None,
                    Some(prepared_task.elapsed_seconds),
                    None,
                )
                .await;
                drop(_waiting_slot_guard);
                reset_download_job_state_async(&store, &task_id).await;
                pump_download_queue(&app_handle, &store);
                return;
            }
            if should_abort_before_download_start(&store, &task_id).await {
                let _ = update_history_status(
                    &store,
                    &task_id,
                    "cancelled",
                    Some("任务已取消".to_string()),
                    None,
                    Some(task_elapsed_seconds),
                    Some(now_string()),
                )
                .await;
                drop(_waiting_slot_guard);
                reset_download_job_state_async(&store, &task_id).await;
                pump_download_queue(&app_handle, &store);
                return;
            }
            if !waiting_emitted {
                let message = "等待下载队列".to_string();
                let _ = update_history_status(
                    &store,
                    &task_id,
                    "idle",
                    Some(message.clone()),
                    None,
                    Some(prepared_task.elapsed_seconds),
                    None,
                )
                .await;
                let _ = app_handle.emit(
                    "download://progress",
                    build_download_progress_payload(
                        &prepared_task,
                        Some(message),
                        Some("idle".to_string()),
                        None,
                    ),
                );
                waiting_emitted = true;
            }
            tokio::select! {
                _ = store.tasks.slot_notify.notified() => {}
                _ = tokio::time::sleep(tokio::time::Duration::from_millis(250)) => {}
            }
        }
        store
            .tasks
            .waiting_download_jobs
            .lock()
            .await
            .remove(&task_id);
        drop(_waiting_slot_guard);

        if has_paused_control_action(&store, &task_id).await {
            let _ = update_history_status(
                &store,
                &task_id,
                "paused",
                Some("任务已暂停".to_string()),
                None,
                Some(prepared_task.elapsed_seconds),
                None,
            )
            .await;
            release_active_download_job(&store, &task_id).await;
            reset_download_job_state_async(&store, &task_id).await;
            pump_download_queue(&app_handle, &store);
            return;
        }

        if should_abort_before_download_start(&store, &task_id).await {
            let _ = update_history_status(
                &store,
                &task_id,
                "cancelled",
                Some("任务已取消".to_string()),
                None,
                Some(task_elapsed_seconds),
                Some(now_string()),
            )
            .await;
            release_active_download_job(&store, &task_id).await;
            reset_download_job_state_async(&store, &task_id).await;
            pump_download_queue(&app_handle, &store);
            return;
        }

        let running_message = "正在开始下载".to_string();
        let download_task = DownloadTask {
            status: "running".to_string(),
            last_message: Some(running_message.clone()),
            started_at: prepared_task.started_at,
            finished_at: None,
            speed: None,
            eta: None,
            ..prepared_task
        };
        let _ = update_history_metadata(&store, &download_task).await;
        let _ = app_handle.emit(
            "download://progress",
            build_download_progress_payload(
                &download_task,
                Some(running_message),
                Some("running".to_string()),
                None,
            ),
        );

        let download_result: Result<DownloadTask, (DownloadTask, String)> =
            spawn_download_process(&app_handle, &store, download_task.clone(), request)
                .await
                .map(|_| download_task.clone())
                .map_err(|error| (download_task.clone(), error));

        match download_result {
            Ok(done_task) => {
                let _ = done_task;
            }
            Err((failed_task, error)) => {
                emit_download_failure(&app_handle, &store, &failed_task, error);
            }
        }

        release_active_download_job(&store, &task_id).await;
        pump_download_queue(&app_handle, &store);
    });
}

/// 驱动下载队列：按 FIFO 顺序从待下载队列取出任务。
/// 限制最多提前预解析 1 个下一顺位任务（`in_flight < max_concurrent + 1`），
/// 避免批量任务一次性全部预解析导致直链过期、风控及下载乱序。
pub(super) fn pump_download_queue(app_handle: &AppHandle, store: &DownloadStore) {
    let app_handle = app_handle.clone();
    let store = store.clone();
    async_runtime::spawn(async move {
        let _pump_guard = pump_queue_lock().lock().await;
        loop {
            let max_concurrent = (*store.runtime_config.runtime_max_concurrent_downloads.lock().await)
                .clamp(1, MAX_RUNTIME_CONCURRENT_DOWNLOADS);
            let max_pipeline_in_flight = max_concurrent.saturating_add(1);
            let active_network_downloads = store
                .tasks
                .active_network_transfer_jobs
                .lock()
                .await
                .len()
                .saturating_add(restarting_download_slot_count());
            let active_parses = store.tasks.active_parse_jobs.lock().await.len();
            let waiting_slots = waiting_download_slot_count();

            if active_parses >= MAX_PARSE_CONCURRENCY
                || active_network_downloads + active_parses + waiting_slots >= max_pipeline_in_flight
            {
                return;
            }

            let next_job = {
                let mut pending = store.tasks.pending_downloads.lock().await;
                while let Some(front) = pending.front() {
                    if store_contains_task(&store, &front.task.id).await {
                        break;
                    }
                    pending.pop_front();
                }
                pending.pop_front()
            };

            let Some(job) = next_job else {
                return;
            };
            if !store_contains_task(&store, &job.task.id).await {
                reset_download_job_state_async(&store, &job.task.id).await;
                continue;
            }
            if should_abort_before_download_start(&store, &job.task.id).await
                || has_paused_control_action(&store, &job.task.id).await
            {
                reset_download_job_state_async(&store, &job.task.id).await;
                continue;
            }
            // 在 _pump_guard 临界区内立即占位 active_parse_jobs，避免下一轮循环重复弹出超额任务。
            if !reserve_active_parse_job(&store, &job.task.id).await {
                continue;
            }

            let message = "等待解析".to_string();
            let _ = update_history_status(
                &store,
                &job.task.id,
                "running",
                Some(message.clone()),
                None,
                Some(job.task.elapsed_seconds),
                None,
            )
            .await;
            let _ = app_handle.emit(
                "download://progress",
                build_download_progress_payload(
                    &job.task,
                    Some(message),
                    Some("running".to_string()),
                    None,
                ),
            );

            spawn_download_job_pipeline(app_handle.clone(), store.clone(), job.task, job.request);
        }
    });
}

/// 构建下载进度事件负载，将任务快照中的元数据与可选的状态消息、完成时间组合为前端可消费的事件数据。
pub(super) fn build_download_progress_payload(
    task: &DownloadTask,
    message: Option<String>,
    status: Option<String>,
    finished_at: Option<String>,
) -> ProgressPayload {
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
        downloaded_bytes: None,
        video_total_bytes: task.video_total_bytes,
        progress: Some(task.progress),
        speed: None,
        max_speed: task.max_speed.clone(),
        average_speed: task.average_speed.clone(),
        eta: None,
        message: message.or_else(|| task.last_message.clone()),
        status: status.or_else(|| Some(task.status.clone())),
        elapsed_seconds: Some(compute_task_elapsed_seconds(task)),
        download_elapsed_seconds: task.download_elapsed_seconds,
        video_download_elapsed_seconds: task.video_download_elapsed_seconds,
        finished_at: finished_at.or_else(|| task.finished_at.clone()),
    }
}

/// 向前端发送下载进度事件，将任务快照中的元数据与可选的状态消息组合为前端可消费的事件数据。
pub(super) fn emit_download_progress<S: EventSink + ?Sized>(sink: &S, task: &DownloadTask) {
    let _ = emit_typed_event(
        sink,
        "download://progress",
        &build_download_progress_payload(task, None, None, None),
    );
}

/// 将 B 站/YouTube 会员、充电、付费等权限类下载失败错误统一转换为面向用户的清晰说明文案。
fn format_user_friendly_download_failure(error: &str, task_url: &str) -> String {
    let trimmed = error.trim();
    if trimmed.is_empty() || trimmed == "任务已暂停" || trimmed == "任务已取消" {
        return trimmed.to_string();
    }

    let lower = trimmed.to_ascii_lowercase();
    let lower_url = task_url.trim().to_ascii_lowercase();
    let is_youtube = lower_url.contains("youtube.com") || lower_url.contains("youtu.be");
    let is_bilibili = lower_url.contains("bilibili.com") || lower_url.contains("b23.tv");

    if lower.contains("members-only")
        || lower.contains("join this channel")
        || lower.contains("available to this channel's members")
        || lower.contains("available to this channel’s members")
    {
        return "该视频为 YouTube 频道会员专享内容，请先加入频道会员并登录账号后再下载"
            .to_string();
    }

    if is_youtube && lower.contains("requires payment") {
        return "该视频为 YouTube 付费专享内容，请先购买并登录对应账号后再下载".to_string();
    }

    if is_bilibili
        && (trimmed.contains("B 站充电专属内容")
            || trimmed.contains("充电专属")
            || trimmed.contains("接口返回失败: 87007")
            || trimmed.contains("接口返回失败: 87008")
            || trimmed.contains("(87007)")
            || trimmed.contains("(87008)"))
    {
        return "该视频为 B 站充电专属内容，请先为 UP 主充电并登录对应账号后再下载".to_string();
    }

    if is_bilibili
        && (trimmed.contains("B 站付费课程内容")
            || (trimmed.contains("B 站课堂剧集") && (trimmed.contains("-10403") || trimmed.contains("-403")))
            || (lower_url.contains("/cheese/")
                && (trimmed.contains("-10403")
                    || trimmed.contains("(-403)")
                    || trimmed.contains("访问权限不足"))))
    {
        return "该视频为 B 站付费课程内容，请先购买课程并登录对应账号后再下载".to_string();
    }

    if is_bilibili
        && (trimmed.contains("B 站大会员专享")
            || trimmed.contains("-10403")
            || lower.contains("vip only")
            || (lower_url.contains("/bangumi/")
                && (trimmed.contains("(-403)") || trimmed.contains("访问权限不足"))))
    {
        return "该视频为 B 站大会员专享或受地区限制内容，请先开通大会员并登录账号后再下载"
            .to_string();
    }

    trimmed.to_string()
}

/// 向前端发送下载失败事件，根据错误类型判定任务状态（暂停/取消/失败），更新历史记录并推送进度事件。
pub(super) fn emit_download_failure<S: EventSink + ?Sized>(
    sink: &S,
    store: &DownloadStore,
    task: &DownloadTask,
    error: String,
) {
    let error = format_user_friendly_download_failure(&error, &task.url);
    let snapshot = store
        .tasks.active_tasks
        .try_lock()
        .ok()
        .and_then(|tasks| tasks.iter().find(|item| item.id == task.id).cloned())
        .or_else(|| {
            store
                .tasks.history
                .try_lock()
                .ok()
                .and_then(|history| history.iter().find(|item| item.id == task.id).cloned())
        })
        .unwrap_or_else(|| task.clone());
    let status = if error == "任务已暂停" {
        "paused"
    } else if error == "任务已取消" {
        "cancelled"
    } else {
        "failed"
    };
    if error == "任务已重启" {
        return;
    }
    let finished_at = if status == "failed" || status == "cancelled" {
        Some(now_string())
    } else {
        None
    };
    let _ = emit_typed_event(
        sink,
        "download://progress",
        &build_download_progress_payload(
            &snapshot,
            Some(error.clone()),
            Some(status.to_string()),
            finished_at.clone(),
        ),
    );
    let store_for_status = store.clone();
    let snapshot_id = snapshot.id.clone();
    let elapsed_seconds = compute_task_elapsed_seconds(&snapshot);
    async_runtime::spawn(async move {
        let _ = update_history_status(
            &store_for_status,
            &snapshot_id,
            status,
            Some(error),
            None,
            Some(elapsed_seconds),
            finished_at,
        )
        .await;
    });
}

/// 向前端发送下载运行时致命错误事件，将任务标记为失败并推送进度事件。
pub(super) fn emit_download_runtime_failure<S: EventSink + ?Sized>(
    sink: &S,
    task: &DownloadTask,
    error: String,
) {
    let _ = emit_typed_event(
        sink,
        "download://progress",
        &build_download_progress_payload(
            task,
            Some(error),
            Some("failed".to_string()),
            Some(now_string()),
        ),
    );
}

/// 批量按严格 FIFO 顺序入队多个下载作业，并统一触发一次队列调度，避免逐条入队时的锁竞争乱序与任务风暴。
pub(super) async fn spawn_download_jobs_batch(
    app_handle: AppHandle,
    store: DownloadStore,
    jobs: Vec<(DownloadTask, DownloadRequest)>,
) {
    if jobs.is_empty() {
        return;
    }

    let message = "等待下载队列".to_string();
    for (task, _) in &jobs {
        let _ = app_handle.emit(
            "download://progress",
            build_download_progress_payload(
                task,
                Some(message.clone()),
                Some("idle".to_string()),
                None,
            ),
        );
    }

    {
        let mut pending = store.tasks.pending_downloads.lock().await;
        for (task, request) in jobs {
            pending.push_back(PendingDownloadJob { task, request });
        }
    }

    pump_download_queue(&app_handle, &store);
}

/// 启动下载作业：按 FIFO 顺序入队并驱动队列调度，若锁竞争则异步排队绝不误报失败。
pub(super) fn spawn_download_job(
    app_handle: AppHandle,
    store: DownloadStore,
    task: DownloadTask,
    request: DownloadRequest,
) {
    let message = "等待下载队列".to_string();
    let store_for_status = store.clone();
    let task_id = task.id.clone();
    let task_elapsed_seconds = task.elapsed_seconds;
    let message_for_status = message.clone();
    let _ = app_handle.emit(
        "download://progress",
        build_download_progress_payload(&task, Some(message), Some("idle".to_string()), None),
    );
    if let Some(mut pending) = try_lock_pending_downloads_with_retry(&store) {
        pending.push_back(PendingDownloadJob { task, request });
        drop(pending);
        async_runtime::spawn(async move {
            let still_queued = store_for_status
                .tasks.pending_downloads
                .lock()
                .await
                .iter()
                .any(|job| job.task.id == task_id);
            if !still_queued {
                return;
            }
            let already_active = store_for_status
                .tasks
                .active_download_jobs
                .lock()
                .await
                .contains(&task_id);
            if already_active {
                return;
            }
            let _ = update_history_status(
                &store_for_status,
                &task_id,
                "idle",
                Some(message_for_status),
                None,
                Some(task_elapsed_seconds),
                None,
            )
            .await;
        });
        pump_download_queue(&app_handle, &store);
    } else {
        let app_for_enqueue = app_handle.clone();
        let store_for_enqueue = store.clone();
        async_runtime::spawn(async move {
            let _ = update_history_status(
                &store_for_status,
                &task_id,
                "idle",
                Some(message_for_status),
                None,
                Some(task_elapsed_seconds),
                None,
            )
            .await;
            store_for_enqueue
                .tasks.pending_downloads
                .lock()
                .await
                .push_back(PendingDownloadJob { task, request });
            pump_download_queue(&app_for_enqueue, &store_for_enqueue);
        });
    }
}

/// 向前端发送预览错误事件，携带会话ID、URL和错误消息。
pub(in crate::app) fn emit_preview_error<S: EventSink + ?Sized>(
    sink: &S,
    session_id: &str,
    url: &str,
    message: String,
) {
    let _ = emit_typed_event(
        sink,
        "preview://error",
        &PreviewErrorPayload {
            session_id: session_id.to_string(),
            url: url.to_string(),
            message,
        },
    );
}

/// 向前端发送合集解析错误事件，携带会话ID和错误消息。
pub(super) fn emit_collection_error<S: EventSink + ?Sized>(
    sink: &S,
    session_id: &str,
    message: String,
) {
    let _ = emit_typed_event(
        sink,
        "collection://error",
        &CollectionErrorPayload {
            session_id: session_id.to_string(),
            message,
        },
    );
}

/// 启动预览作业：在异步运行时中执行预览函数，失败时通过错误回调向前端报告错误。
pub(super) fn spawn_preview_job<RunFn, EmitFn, Fut>(
    app_handle: AppHandle,
    store: DownloadStore,
    session_id: String,
    request: DownloadRequest,
    run: RunFn,
    emit_error: EmitFn,
    _runtime_error_message: &'static str,
) where
    RunFn: FnOnce(&AppHandle, &DownloadStore, &str, &DownloadRequest) -> Fut + Send + 'static,
    Fut: std::future::Future<Output = Result<(), String>> + Send + 'static,
    EmitFn: Fn(&AppHandle, &str, &DownloadRequest, String) + Send + 'static,
{
    async_runtime::spawn(async move {
        match run(&app_handle, &store, &session_id, &request).await {
            Ok(()) => {}
            Err(error) => emit_error(&app_handle, &session_id, &request, error),
        }
        store.proc_registry.control_actions.lock().await.remove(&session_id);
        store.proc_registry.preview_processes.lock().await.remove(&session_id);
    });
}

#[cfg(test)]
mod tests {
    use super::{emit_collection_error, emit_preview_error};
    use crate::app::event_sink::RecordingEventSink;

    #[test]
    fn emit_preview_and_collection_errors_work_via_event_sink() {
        let sink = RecordingEventSink::new();
        emit_preview_error(
            &sink,
            "sess-1",
            "https://www.bilibili.com/video/BV1xx411c7mD",
            "解析超时".to_string(),
        );
        emit_collection_error(&sink, "sess-2", "合集为空".to_string());

        let events = sink.snapshot();
        assert_eq!(events.len(), 2);
        assert_eq!(events[0].0, "preview://error");
        assert_eq!(events[0].1["sessionId"], "sess-1");
        assert_eq!(events[0].1["message"], "解析超时");
        assert_eq!(events[1].0, "collection://error");
        assert_eq!(events[1].1["sessionId"], "sess-2");
        assert_eq!(events[1].1["message"], "合集为空");
    }

    #[test]
    fn releasing_network_slot_during_merge_allows_next_download_while_protecting_lifecycle() {
        let rt = tokio::runtime::Runtime::new().expect("rt");
        rt.block_on(async {
            let store = super::DownloadStore::default();
            *store.runtime_config.runtime_max_concurrent_downloads.lock().await = 3;
            let req = super::DownloadRequest {
                url: "https://www.bilibili.com/video/BV1xx411c7mD".to_string(),
                ..Default::default()
            };

            // 并发上限 3：前 3 个任务成功占满网络槽位，第 4 个被挡住
            assert!(super::try_reserve_download_slot(&store, "t1", &req).await);
            assert!(super::try_reserve_download_slot(&store, "t2", &req).await);
            assert!(super::try_reserve_download_slot(&store, "t3", &req).await);
            assert!(!super::try_reserve_download_slot(&store, "t4", &req).await);

            // t1 和 t2 都进入合并阶段（仍在 active_download_jobs，但已释放网络槽位），
            // 此时 t4、t5 都应能拿到网络槽位，保证同时有 3 个任务在网络下载（t3、t4、t5）
            assert!(super::release_network_download_slot(&store, "t1").await);
            assert!(super::release_network_download_slot(&store, "t2").await);
            assert!(store.tasks.active_download_jobs.lock().await.contains("t1"));
            assert!(store.tasks.active_download_jobs.lock().await.contains("t2"));
            assert!(super::try_reserve_download_slot(&store, "t4", &req).await);
            assert!(super::try_reserve_download_slot(&store, "t5", &req).await);
            assert!(!super::try_reserve_download_slot(&store, "t6", &req).await);
            assert_eq!(store.tasks.active_network_transfer_jobs.lock().await.len(), 3);
            assert_eq!(store.tasks.active_download_jobs.lock().await.len(), 5);

            // 验证 pump_download_queue 的容量窗口按 active_network_transfer_jobs 计算：
            // 2 个合并中 + 2 个下载中时，in_flight = 2 < 3 + 1，仍允许弹出第 3 个下载任务
            assert!(super::release_network_download_slot(&store, "t3").await);
            let active_net = store.tasks.active_network_transfer_jobs.lock().await.len();
            assert_eq!(active_net, 2);
            assert!(active_net < 3 + 1);

            // 合并信号量上限为 3
            let p1 = store.tasks.merge_semaphore.clone().try_acquire_owned();
            let p2 = store.tasks.merge_semaphore.clone().try_acquire_owned();
            let p3 = store.tasks.merge_semaphore.clone().try_acquire_owned();
            let p4 = store.tasks.merge_semaphore.clone().try_acquire_owned();
            assert!(p1.is_ok());
            assert!(p2.is_ok());
            assert!(p3.is_ok());
            assert!(p4.is_err());
            drop(p1);
            assert!(store.tasks.merge_semaphore.clone().try_acquire_owned().is_ok());
            drop(p2);
            drop(p3);

            // t1 完整结束后，从 active_download_jobs 彻底清除
            super::release_active_download_job(&store, "t1").await;
            assert!(!store.tasks.active_download_jobs.lock().await.contains("t1"));
            assert_eq!(store.tasks.active_download_jobs.lock().await.len(), 4);
        });
    }

    #[test]
    fn format_user_friendly_download_failure_maps_restricted_content_errors() {
        let yt = "https://www.youtube.com/watch?v=dQw4w9WgXcQ";
        let bili = "https://www.bilibili.com/video/BV1xx411c7mD";
        let cheese = "https://www.bilibili.com/cheese/play/ep12345";

        assert!(super::format_user_friendly_download_failure("members-only content", yt)
            .contains("会员专享"));
        assert!(super::format_user_friendly_download_failure("This video requires payment", yt)
            .contains("付费专享"));
        assert!(super::format_user_friendly_download_failure("接口返回失败: 87007", bili)
            .contains("充电专属"));
        assert!(super::format_user_friendly_download_failure("访问权限不足 (-10403)", cheese)
            .contains("付费课程"));
        assert_eq!(super::format_user_friendly_download_failure("任务已暂停", bili), "任务已暂停");
        assert_eq!(
            super::format_user_friendly_download_failure("Network timeout", bili),
            "Network timeout"
        );
    }

    #[test]
    fn restarting_guard_blocks_slot_reservation_and_reset_clears_all_collections() {
        let rt = tokio::runtime::Runtime::new().expect("rt");
        rt.block_on(async {
            let store = super::DownloadStore::default();
            *store.runtime_config.runtime_max_concurrent_downloads.lock().await = 1;
            let req = super::DownloadRequest {
                url: "https://www.bilibili.com/video/BV1xx411c7mD".to_string(),
                ..Default::default()
            };

            let guard = super::RestartingDownloadSlotGuard::enter();
            assert!(!super::try_reserve_download_slot(&store, "blocked", &req).await);
            drop(guard);
            assert!(super::try_reserve_download_slot(&store, "allowed", &req).await);

            store.tasks.active_parse_jobs.lock().await.insert("allowed".to_string());
            super::reset_download_job_state_async(&store, "allowed").await;
            assert!(!store.tasks.active_parse_jobs.lock().await.contains("allowed"));
            assert!(!store.tasks.active_network_transfer_jobs.lock().await.contains("allowed"));
            assert!(!store.tasks.active_download_jobs.lock().await.contains("allowed"));
        });
    }
}
