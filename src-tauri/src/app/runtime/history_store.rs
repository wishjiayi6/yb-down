use std::collections::HashSet;
#[cfg(target_os = "windows")]
use std::process::Command;
use std::sync::Arc;
use std::time::Instant;

use tauri::async_runtime;
use tokio::process::Child;
use tokio::sync::Mutex as AsyncMutex;

#[cfg(target_os = "windows")]
use super::output_parse::configure_background_command;
use super::task_timing::{
    compute_task_average_speed, is_active_task_status, normalize_max_speed,
    remove_active_task_by_id, should_recompute_average_speed, update_active_task_progress_fields,
    update_history_task_progress_fields, upsert_active_task,
};
use super::{
    compute_task_elapsed_seconds, delete_task_record_from_db_async, history_db_write_lock,
    is_benign_download_log_message, is_history_store_loaded, load_legacy_task_records_async,
    load_task_records_from_db_async, mark_legacy_task_records_migrated_async,
    normalize_elapsed_seconds_value, now_string, prepend_task_record_to_db_async,
    save_task_records_to_db_async, timing_debug_log, try_lock_with_retry,
    upsert_task_records_to_db_async, TASK_SCOPE_COMPLETED, TASK_SCOPE_HISTORY,
};
use crate::app::models::{DownloadNamingTemplates, DownloadRequest, DownloadTask, PreviewSeed};
use crate::app::preview::extract_resolution_value;
use crate::app::state::{DownloadStore, ProgressEmitState};

pub(in crate::app) async fn load_history_async() -> Vec<DownloadTask> {
    let mut history = load_task_records_from_db_async(TASK_SCOPE_HISTORY)
        .await
        .unwrap_or_default();
    if history.is_empty() {
        history = load_legacy_task_records_async(TASK_SCOPE_HISTORY).await;
        if !history.is_empty()
            && save_task_records_to_db_async(TASK_SCOPE_HISTORY, &history)
                .await
                .is_ok()
        {
            mark_legacy_task_records_migrated_async(TASK_SCOPE_HISTORY).await;
        }
    }
    let mut mutated = false;

    for item in &mut history {
        let normalized_elapsed_seconds = normalize_elapsed_seconds_value(item.elapsed_seconds);
        if normalized_elapsed_seconds != item.elapsed_seconds {
            item.elapsed_seconds = normalized_elapsed_seconds;
            mutated = true;
        }

        let normalized_message = item
            .last_message
            .as_deref()
            .map(str::trim)
            .unwrap_or_default();
        let was_interrupted_before_transfer = item.progress <= 0.0
            && matches!(
                normalized_message,
                "等待下载队列" | "正在开始下载" | "正在补全视频信息" | "等待解析"
            );

        if item.status == "idle" || (item.status == "running" && was_interrupted_before_transfer) {
            item.status = "paused".to_string();
            item.speed = None;
            item.eta = None;
            item.started_at = None;
            item.last_message = Some(match normalized_message {
                "等待下载队列" => "上次任务在下载队列中断，请恢复继续下载。".to_string(),
                "正在补全视频信息" => {
                    "上次任务在补全视频信息时中断，请恢复继续下载。".to_string()
                }
                "正在开始下载" | "等待解析" => {
                    "上次任务在启动阶段中断，请恢复继续下载。".to_string()
                }
                _ => "上次任务未完成，请恢复继续下载。".to_string(),
            });
            mutated = true;
            continue;
        }

        if item.status == "running" {
            item.status = "failed".to_string();
            item.speed = None;
            item.eta = None;
            item.started_at = None;
            item.finished_at = Some(now_string());
            item.last_message = Some(if normalized_message.is_empty() {
                "Previous task was interrupted. Resume to continue downloading.".to_string()
            } else {
                format!("Previous task was interrupted: {normalized_message}")
            });
            mutated = true;
        }

        if should_recompute_average_speed(item.average_speed.as_deref()) {
            if let Some(average_speed) = compute_task_average_speed(item) {
                item.average_speed = Some(average_speed);
                mutated = true;
            }
        }
    }

    if mutated {
        let _ = save_task_records_to_db_async(TASK_SCOPE_HISTORY, &history).await;
    }

    history
}

/// 加载本地保存的已完成任务历史。
pub(in crate::app) async fn load_completed_history_async() -> Vec<DownloadTask> {
    let mut history = load_task_records_from_db_async(TASK_SCOPE_COMPLETED)
        .await
        .unwrap_or_default();
    if history.is_empty() {
        history = load_legacy_task_records_async(TASK_SCOPE_COMPLETED).await;
        if !history.is_empty()
            && save_task_records_to_db_async(TASK_SCOPE_COMPLETED, &history)
                .await
                .is_ok()
        {
            mark_legacy_task_records_migrated_async(TASK_SCOPE_COMPLETED).await;
        }
    }
    history.retain(|item| item.status == "finished");

    let mut mutated = false;
    for item in &mut history {
        if (item.progress - 100.0).abs() > f64::EPSILON {
            item.progress = 100.0;
            mutated = true;
        }

        let normalized_elapsed_seconds = normalize_elapsed_seconds_value(item.elapsed_seconds);
        if normalized_elapsed_seconds != item.elapsed_seconds {
            item.elapsed_seconds = normalized_elapsed_seconds;
            mutated = true;
        }

        if should_recompute_average_speed(item.average_speed.as_deref()) {
            if let Some(average_speed) = compute_task_average_speed(item) {
                item.average_speed = Some(average_speed);
                mutated = true;
            }
        }
    }

    if mutated {
        let _ = save_task_records_to_db_async(TASK_SCOPE_COMPLETED, &history).await;
    }

    history
}

/// 异步将下载历史记录保存到本地文件。
///
/// - `history`: 由异步互斥锁保护的下载任务列表的 `Arc` 引用。
///
/// 获取互斥锁后将历史记录序列化为格式化的 JSON 字符串，
/// 写入应用数据目录下的 `history.json` 文件。
/// 序列化失败或写入失败时返回包含中文错误信息的错误。
pub(in crate::app) async fn save_history_async(
    history: &Arc<AsyncMutex<Vec<DownloadTask>>>,
) -> Result<(), String> {
    // 启动阶段尚未完成历史加载时禁止全量覆盖写盘，防止空内存清空 SQLite。
    if !is_history_store_loaded() {
        return Ok(());
    }
    let _write_guard = history_db_write_lock().lock().await;
    let snapshot = {
        let history = history.lock().await;
        history.clone()
    };
    save_task_records_to_db_async(TASK_SCOPE_HISTORY, &snapshot).await
}

/// 保存对应的数据或状态。
pub(in crate::app) async fn save_completed_history_async(
    history: &Arc<AsyncMutex<Vec<DownloadTask>>>,
) -> Result<(), String> {
    if !is_history_store_loaded() {
        return Ok(());
    }
    let _write_guard = history_db_write_lock().lock().await;
    let snapshot = {
        let history = history.lock().await;
        history.clone()
    };
    save_task_records_to_db_async(TASK_SCOPE_COMPLETED, &snapshot).await
}

/// 调度一次异步的历史记录保存操作。
///
/// - `store`: 下载存储引用，包含历史记录和保存调度状态。
///
/// 如果当前没有待执行的保存任务，则延迟短时间后再统一落盘，
/// 将多个近邻更新合并成一次历史文件写入。
pub(in crate::app) async fn flush_dirty_history_records(store: &DownloadStore) -> Result<(), String> {
    if store.tasks.history_dirty_ids.lock().await.is_empty() {
        return Ok(());
    }
    let _write_guard = history_db_write_lock().lock().await;
    let dirty_ids = {
        let mut dirty_ids = store.tasks.history_dirty_ids.lock().await;
        if dirty_ids.is_empty() {
            return Ok(());
        }
        dirty_ids.drain().collect::<HashSet<_>>()
    };

    let snapshot = {
        let history = store.tasks.history.lock().await;
        history
            .iter()
            .enumerate()
            .filter(|(_, task)| dirty_ids.contains(&task.id))
            .map(|(index, task)| (index as i64, task.clone()))
            .collect::<Vec<_>>()
    };

    if snapshot.is_empty() {
        return Ok(());
    }

    if let Err(err) = upsert_task_records_to_db_async(TASK_SCOPE_HISTORY, &snapshot).await {
        let mut pending_dirty = store.tasks.history_dirty_ids.lock().await;
        pending_dirty.extend(dirty_ids);
        return Err(err);
    }
    Ok(())
}

/// 判断当前是否存在特定状态。
pub(super) async fn has_pending_dirty_history(store: &DownloadStore) -> bool {
    !store.tasks.history_dirty_ids.lock().await.is_empty()
}

/// 启动对应的后台异步任务（失败时使用有界指数退避，防止持久性 SQLite 错误造成 100% CPU 死循环）。
pub(super) fn spawn_history_save_task(store: DownloadStore) {
    let history_save_scheduled = store.tasks.history_save_scheduled.clone();
    async_runtime::spawn(async move {
        tokio::time::sleep(std::time::Duration::from_millis(250)).await;
        let mut consecutive_failures = 0u32;
        const MAX_CONSECUTIVE_FAILURES: u32 = 5;
        loop {
            match flush_dirty_history_records(&store).await {
                Ok(()) => {
                    consecutive_failures = 0;
                }
                Err(err) => {
                    consecutive_failures = consecutive_failures.saturating_add(1);
                    eprintln!(
                        "[history_store] flush failed ({consecutive_failures}/{MAX_CONSECUTIVE_FAILURES}): {err}"
                    );
                    if consecutive_failures >= MAX_CONSECUTIVE_FAILURES {
                        break;
                    }
                    let backoff_ms = 500u64.saturating_mul(1u64 << (consecutive_failures - 1)).min(8_000);
                    tokio::time::sleep(std::time::Duration::from_millis(backoff_ms)).await;
                }
            }
            if !has_pending_dirty_history(&store).await {
                break;
            }
        }
        history_save_scheduled.store(false, std::sync::atomic::Ordering::Release);
        if consecutive_failures < MAX_CONSECUTIVE_FAILURES
            && has_pending_dirty_history(&store).await
            && !history_save_scheduled.swap(true, std::sync::atomic::Ordering::AcqRel)
        {
            spawn_history_save_task(store);
        }
    });
}

/// 调度对应的后台保存或执行任务。
pub(super) fn schedule_history_save(store: &DownloadStore, id: &str) {
    if let Ok(mut dirty_ids) = store.tasks.history_dirty_ids.try_lock() {
        dirty_ids.insert(id.to_string());
    } else {
        let store_for_retry = store.clone();
        let id = id.to_string();
        async_runtime::spawn(async move {
            store_for_retry.tasks.history_dirty_ids.lock().await.insert(id);
            if !store_for_retry
                .tasks.history_save_scheduled
                .swap(true, std::sync::atomic::Ordering::AcqRel)
            {
                spawn_history_save_task(store_for_retry);
            }
        });
        return;
    }

    if store
        .tasks.history_save_scheduled
        .swap(true, std::sync::atomic::Ordering::AcqRel)
    {
        return;
    }

    spawn_history_save_task(store.clone());
}

/// 写入或更新对应的数据记录。
pub(in crate::app) async fn upsert_completed_history_task(
    store: &DownloadStore,
    task: &DownloadTask,
) -> Result<(), String> {
    if task.status != "finished" {
        return Ok(());
    }

    let mut next_task = task.clone();
    next_task.progress = 100.0;
    if should_recompute_average_speed(next_task.average_speed.as_deref()) {
        next_task.average_speed = compute_task_average_speed(&next_task);
    }
    let _write_guard = history_db_write_lock().lock().await;
    let (inserted_at_front, sort_order) = {
        let mut history = store.tasks.completed_history.lock().await;
        if let Some(index) = history.iter().position(|item| item.id == next_task.id) {
            history[index] = next_task.clone();
            (false, index as i64)
        } else {
            history.insert(0, next_task.clone());
            (true, 0)
        }
    };

    if inserted_at_front {
        prepend_task_record_to_db_async(TASK_SCOPE_COMPLETED, &next_task).await?;
    } else {
        upsert_task_records_to_db_async(TASK_SCOPE_COMPLETED, &[(sort_order, next_task.clone())]).await?;
    }
    super::record_download_stat_event_async(&next_task).await;
    Ok(())
}

/// 删除对应的数据记录或文件。
pub(in crate::app) async fn delete_completed_history_task_by_id(
    store: &DownloadStore,
    id: &str,
) -> Result<(), String> {
    let _write_guard = history_db_write_lock().lock().await;
    {
        let mut history = store.tasks.completed_history.lock().await;
        history.retain(|item| item.id != id);
    }
    delete_task_record_from_db_async(TASK_SCOPE_COMPLETED, id).await
}

/// 判断当前任务状态是否需要立即刷写历史记录。
pub(super) fn should_flush_history_immediately(status: &str) -> bool {
    matches!(
        status,
        "finished" | "failed" | "cancelled" | "paused" | "idle"
    )
}

/// 从下载存储中移除指定任务 ID 的进程相关信息。
///
/// - `store`: 下载存储引用，包含进程映射和进度状态等。
/// - `id`: 要移除的任务 ID 字符串。
///
/// 依次执行以下操作：
/// 1. 从 `store.proc_registry.processes` 中移除该 ID 的进程句柄。
/// 2. 从 `store.proc_registry.process_ids` 中移除该 ID 的进程 ID。
/// 3. 调用 `clear_progress_emit_state` 清除该任务的进度发射状态。
///
/// 每一步都通过 `try_lock_with_retry` 获取互斥锁，锁繁忙时返回错误。
pub(in crate::app) async fn remove_process(store: &DownloadStore, id: &str) -> Result<(), String> {
    let mut processes = try_lock_with_retry(&store.proc_registry.processes, "进程状态忙，请稍后重试").await?;
    processes.remove(id);
    drop(processes);
    let mut process_ids = try_lock_with_retry(&store.proc_registry.process_ids, "进程状态忙，请稍后重试").await?;
    process_ids.remove(id);
    drop(process_ids);
    clear_progress_emit_state(store, id)?;
    Ok(())
}

/// 读取指定任务 ID 对应的操作系统进程 ID。
///
/// - `store`: 下载存储引用，包含进程 ID 映射。
/// - `id`: 任务 ID 字符串。
///
/// 通过 `try_lock_with_retry` 获取 `store.proc_registry.process_ids` 的互斥锁，
/// 查找并返回该任务对应的进程 ID（`u32`）。
/// 如果任务不存在则返回 `Ok(None)`，锁繁忙时返回错误。
pub(in crate::app) async fn process_id(store: &DownloadStore, id: &str) -> Result<Option<u32>, String> {
    let process_ids = try_lock_with_retry(&store.proc_registry.process_ids, "进程状态忙，请稍后重试").await?;
    Ok(process_ids.get(id).copied())
}

/// 为活跃的下载子进程注册停止守卫（用于后续强制终止）。
///
/// - `store`: 下载存储引用。
/// - `id`: 任务 ID 字符串。
/// - `child`: 由异步互斥锁保护的子进程的 `Arc` 引用。
///
/// 将子进程句柄存入 `store.proc_registry.download_stop_guards` 映射中，
/// 以便后续通过 `take_download_stop_guard` 取出并终止进程。
/// 标记为 `#[allow(dead_code)]`，当前代码中可能未使用。
#[allow(dead_code)]
/// 登记下载stopguard。
pub(in crate::app) async fn register_download_stop_guard(
    store: &DownloadStore,
    id: &str,
    child: Arc<AsyncMutex<Child>>,
) -> Result<(), String> {
    let mut guards = store.proc_registry.download_stop_guards.lock().await;
    guards.insert(id.to_string(), child);
    Ok(())
}

/// 取出并移除指定任务的下载停止守卫（子进程句柄）。
///
/// - `store`: 下载存储引用。
/// - `id`: 任务 ID 字符串。
///
/// 从 `store.proc_registry.download_stop_guards` 中取出并移除该任务的子进程句柄，
/// 返回 `Some(Arc<AsyncMutex<Child>>)` 表示找到了该任务的子进程，
/// 或 `None` 表示该任务没有注册的停止守卫。
pub(in crate::app) async fn take_download_stop_guard(
    store: &DownloadStore,
    id: &str,
) -> Result<Option<Arc<AsyncMutex<Child>>>, String> {
    let mut guards = store.proc_registry.download_stop_guards.lock().await;
    Ok(guards.remove(id))
}

/// 判断是否应该向前端发送进度更新事件。
///
/// - `store`: 下载存储引用，包含进度发射状态映射。
/// - `id`: 任务 ID 字符串。
/// - `progress`: 当前进度百分比（0.0 ~ 100.0）。
/// - `speed`: 可选的当前下载速度字符串。
/// - `eta`: 可选的预计剩余时间字符串。
///
/// 判断规则（满足任一即发射）：
/// - 进度达到 100%（完成）。
/// - 进度变化超过等于 0.5%。
/// - 速度字符串发生变化。
/// - ETA 字符串发生变化。
/// - 距离上次发射已超过 400 毫秒。
///
/// 首次记录该任务的进度时始终发射。
/// 如果决定发射，同时更新缓存中的进度、速度、ETA 和发射时间。
pub(in crate::app) fn should_emit_progress(
    store: &DownloadStore,
    id: &str,
    progress: f64,
    speed: Option<&str>,
    eta: Option<&str>,
) -> Result<bool, String> {
    let Ok(mut progress_emits) = store.tasks.progress_emits.try_lock() else {
        return Ok(false);
    };
    let now = Instant::now();

    match progress_emits.get_mut(id) {
        None => {
            progress_emits.insert(
                id.to_string(),
                ProgressEmitState {
                    last_progress: progress,
                    last_speed: speed.map(ToString::to_string),
                    last_eta: eta.map(ToString::to_string),
                    last_emitted_at: now,
                },
            );
            Ok(true)
        }
        Some(state) => {
            let interval_ms = now.duration_since(state.last_emitted_at).as_millis();
            let progress_triggered = progress >= 100.0;
            let time_triggered = interval_ms >= 300;
            let should_emit = progress_triggered || time_triggered;
            if should_emit {
                state.last_progress = progress;
                state.last_speed = speed.map(ToString::to_string);
                state.last_eta = eta.map(ToString::to_string);
                state.last_emitted_at = now;
            }

            Ok(should_emit)
        }
    }
}

/// 清除指定任务的进度发射状态缓存。
///
/// - `store`: 下载存储引用。
/// - `id`: 任务 ID 字符串。
///
/// 从 `store.tasks.progress_emits` 映射中移除该任务的进度状态记录，
/// 通常在任务结束或被移除时调用。锁繁忙时返回错误。
pub(in crate::app) fn clear_progress_emit_state(store: &DownloadStore, id: &str) -> Result<(), String> {
    if let Ok(mut progress_emits) = store.tasks.progress_emits.try_lock() {
        progress_emits.remove(id);
    }
    Ok(())
}

/// 尝试终止下载子进程及其子进程树。
///
/// - `child`: 需要终止的子进程的可变引用。
///
/// 全平台优先通过 `kill_process_by_pid(pid)` 清理进程树（Windows 使用 `taskkill /T`，
/// macOS / Linux 使用 `pkill -P` + `kill`），避免 `yt-dlp` / `ffmpeg` / `deno` 等子进程残留；
/// 若子进程无 PID 或进程树终止失败，则回退调用 `child.kill()`。
///
/// 返回 `Ok(())` 表示成功终止，或包含错误信息的 `Err`。
pub(in crate::app) async fn kill_download_process(child: &mut Child) -> Result<(), String> {
    if let Some(pid) = child.id() {
        if kill_process_by_pid(pid).await.is_ok() {
            return Ok(());
        }
    }

    child.kill().await.map_err(|err| err.to_string())
}

/// 通过进程 ID（PID）终止指定进程及其子进程树。
///
/// - `pid`: 目标进程的操作系统进程 ID。
///
/// 在 Windows 平台上：依次尝试以下两种 `taskkill` 命令：
/// 1. `taskkill /PID <pid> /T`（优雅终止进程树）
/// 2. `taskkill /PID <pid> /T /F`（强制终止进程树）
/// 任一命令成功即返回 `Ok(())`，全部失败则返回包含中文错误信息的 `Err`。
/// 命令通过 `configure_background_command` 配置为后台执行（不弹窗口）。
///
/// 在非 Windows 平台上：使用 `kill -TERM <pid>` 发送终止信号，
/// 成功返回 `Ok(())`，失败返回包含中文错误信息的 `Err`。
pub(in crate::app) async fn kill_process_by_pid(pid: u32) -> Result<(), String> {
    #[cfg(target_os = "windows")]
    {
        let mut command = Command::new("taskkill");
        configure_background_command(&mut command);
        let status = tokio::process::Command::from(command)
            .args(["/PID", &pid.to_string(), "/T", "/F"])
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .status()
            .await
            .map_err(|err| err.to_string())?;

        // 退出码 128 表示目标进程已提前退出（not found），视为终止成功，避免误报暂停/删除失败。
        if status.success() || status.code() == Some(128) {
            return Ok(());
        }

        return Err(format!("结束进程失败: {pid}"));
    }

    #[cfg(not(target_os = "windows"))]
    {
        let pid_str = pid.to_string();
        // 先向子进程与主进程发送 SIGTERM，避免 yt-dlp/ffmpeg 等子进程残留。
        let _ = tokio::process::Command::new("pkill")
            .args(["-TERM", "-P", &pid_str])
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .status()
            .await;
        let term_status = tokio::process::Command::new("kill")
            .args(["-TERM", &pid_str])
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .status()
            .await
            .map_err(|err| err.to_string())?;

        tokio::time::sleep(std::time::Duration::from_millis(200)).await;

        let still_alive = tokio::process::Command::new("kill")
            .args(["-0", &pid_str])
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .status()
            .await
            .map(|status| status.success())
            .unwrap_or(false);

        if !still_alive {
            return Ok(());
        }

        let _ = tokio::process::Command::new("pkill")
            .args(["-KILL", "-P", &pid_str])
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .status()
            .await;
        let kill_status = tokio::process::Command::new("kill")
            .args(["-KILL", &pid_str])
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .status()
            .await
            .map_err(|err| err.to_string())?;

        if kill_status.success() || term_status.success() {
            return Ok(());
        }
        Err(format!("结束进程失败: {pid}"))
    }
}

#[cfg(target_os = "windows")]
fn call_nt_suspend_or_resume_process(pid: u32, fn_name: &[u8]) -> Result<(), String> {
    use windows_sys::Win32::Foundation::{CloseHandle, HANDLE};
    use windows_sys::Win32::System::LibraryLoader::{GetModuleHandleA, GetProcAddress};
    use windows_sys::Win32::System::Threading::{OpenProcess, PROCESS_SUSPEND_RESUME};

    type NtProcessFn = unsafe extern "system" fn(HANDLE) -> i32;

    unsafe {
        let ntdll = GetModuleHandleA(b"ntdll.dll\0".as_ptr());
        if ntdll.is_null() {
            return Err("无法加载 ntdll.dll".to_string());
        }
        let proc = GetProcAddress(ntdll, fn_name.as_ptr());
        let Some(proc_fn) = proc else {
            return Err("无法定位 ntdll 进程挂起/恢复接口".to_string());
        };
        let target_fn: NtProcessFn = std::mem::transmute(proc_fn);
        let handle = OpenProcess(PROCESS_SUSPEND_RESUME, 0, pid);
        if handle.is_null() {
            return Err(format!("打开目标进程失败 (pid={pid})"));
        }
        let status = target_fn(handle);
        CloseHandle(handle);
        if status == 0 {
            Ok(())
        } else {
            Err(format!("系统调用返回非零状态: 0x{:08x}", status as u32))
        }
    }
}

/// 跨平台挂起指定 PID 的进程（Windows 使用 `NtSuspendProcess`，macOS/Linux 使用 `kill -STOP`）。
pub(in crate::app) async fn suspend_process_by_pid(pid: u32) -> Result<(), String> {
    #[cfg(target_os = "windows")]
    {
        call_nt_suspend_or_resume_process(pid, b"NtSuspendProcess\0")
    }

    #[cfg(not(target_os = "windows"))]
    {
        let status = tokio::process::Command::new("kill")
            .args(["-STOP", &pid.to_string()])
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .status()
            .await
            .map_err(|err| err.to_string())?;
        if status.success() {
            Ok(())
        } else {
            Err(format!("挂起进程失败: {pid}"))
        }
    }
}

/// 跨平台恢复已挂起进程的运行（Windows 使用 `NtResumeProcess`，macOS/Linux 使用 `kill -CONT`）。
pub(in crate::app) async fn resume_process_by_pid(pid: u32) -> Result<(), String> {
    #[cfg(target_os = "windows")]
    {
        call_nt_suspend_or_resume_process(pid, b"NtResumeProcess\0")
    }

    #[cfg(not(target_os = "windows"))]
    {
        let status = tokio::process::Command::new("kill")
            .args(["-CONT", &pid.to_string()])
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .status()
            .await
            .map_err(|err| err.to_string())?;
        if status.success() {
            Ok(())
        } else {
            Err(format!("恢复进程失败: {pid}"))
        }
    }
}

/// 强类型任务控制动作，替代裸字符串匹配，由编译器穷尽校验防止 `"pause"` / `"paused"` 等拼写错位。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(in crate::app) enum ControlAction {
    Paused,
    Cancelled,
    Restarting,
}

impl ControlAction {
    pub(in crate::app) fn parse(raw: &str) -> Option<Self> {
        match raw.trim() {
            "paused" => Some(Self::Paused),
            "cancelled" => Some(Self::Cancelled),
            "restarting" => Some(Self::Restarting),
            _ => None,
        }
    }

    pub(in crate::app) fn to_error_message(self) -> &'static str {
        match self {
            Self::Paused => "任务已暂停",
            Self::Cancelled => "任务已取消",
            Self::Restarting => "任务正在重启",
        }
    }
}

/// 为指定任务设置控制动作（如 `"paused"`、`"cancelled"`、`"restarting"`）。
///
/// - `store`: 下载存储引用。
/// - `id`: 任务 ID 字符串。
/// - `action`: 控制动作名称字符串，如 `"paused"`、`"cancelled"`、`"restarting"`。
///
/// 将动作存入 `store.proc_registry.control_actions` 映射中，供下载循环在合适时机读取并执行。
pub(in crate::app) async fn set_control_action(
    store: &DownloadStore,
    id: &str,
    action: &str,
) -> Result<(), String> {
    let mut control_actions = store.proc_registry.control_actions.lock().await;
    control_actions.insert(id.to_string(), action.to_string());
    Ok(())
}

/// 取出并移除指定任务的控制动作。
///
/// - `store`: 下载存储引用。
/// - `id`: 任务 ID 字符串。
///
/// 从 `store.proc_registry.control_actions` 中取出该任务的控制动作并从映射中移除。
/// 返回 `Some(action)` 表示有待执行的动作，`None` 表示无待执行动作。
/// 该操作是消费性的——取出后动作即被移除，不会重复执行。
pub(in crate::app) async fn take_control_action(
    store: &DownloadStore,
    id: &str,
) -> Result<Option<String>, String> {
    let mut control_actions = store.proc_registry.control_actions.lock().await;
    Ok(control_actions.remove(id))
}

/// 取出并解析为强类型 [`ControlAction`]，供调用方做穷尽 `match`。
pub(in crate::app) async fn take_typed_control_action(
    store: &DownloadStore,
    id: &str,
) -> Result<Option<ControlAction>, String> {
    let raw = take_control_action(store, id).await?;
    Ok(raw.as_deref().and_then(ControlAction::parse))
}

/// 清除指定任务的缓存控制动作。
///
/// - `store`: 下载存储引用。
/// - `id`: 任务 ID 字符串。
///
/// 从 `store.proc_registry.control_actions` 映射中移除该任务的控制动作，
/// 通常在任务结束或需要丢弃待执行动作时调用。
pub(in crate::app) async fn clear_control_action(store: &DownloadStore, id: &str) -> Result<(), String> {
    let mut control_actions = store.proc_registry.control_actions.lock().await;
    control_actions.remove(id);
    Ok(())
}

/// 为进行中的直接下载（非 yt-dlp 进程下载）注册取消令牌。
///
/// - `store`: 下载存储引用。
/// - `id`: 任务 ID 字符串。
///
/// 创建一个新的 `CancellationToken` 实例，将其克隆后存入
/// `store.proc_registry.direct_download_cancellations` 映射中，
/// 同时返回原始令牌供调用方在下载循环中监听取消信号。
pub(in crate::app) async fn register_direct_download_cancellation(
    store: &DownloadStore,
    id: &str,
) -> Result<tokio_util::sync::CancellationToken, String> {
    let token = tokio_util::sync::CancellationToken::new();
    let mut cancellations = store.proc_registry.direct_download_cancellations.lock().await;
    cancellations.insert(id.to_string(), token.clone());
    Ok(token)
}

/// 取消进行中的直接下载任务。
///
/// - `store`: 下载存储引用。
/// - `id`: 任务 ID 字符串。
///
/// 从 `store.proc_registry.direct_download_cancellations` 中查找该任务的取消令牌，
/// 如果找到则调用 `token.cancel()` 触发取消信号并返回 `Ok(true)`，
/// 表示成功发出了取消请求。
/// 如果未找到对应的取消令牌则返回 `Ok(false)`。
pub(in crate::app) async fn cancel_direct_download(
    store: &DownloadStore,
    id: &str,
) -> Result<bool, String> {
    let cancellations = store.proc_registry.direct_download_cancellations.lock().await;
    if let Some(token) = cancellations.get(id) {
        token.cancel();
        return Ok(true);
    }
    Ok(false)
}

/// 移除指定任务的直接下载取消令牌。
///
/// - `store`: 下载存储引用。
/// - `id`: 任务 ID 字符串。
///
/// 从 `store.proc_registry.direct_download_cancellations` 映射中移除该任务的取消令牌，
/// 通常在直接下载完成或失败后调用，以释放资源。
pub(in crate::app) async fn remove_direct_download_cancellation(
    store: &DownloadStore,
    id: &str,
) -> Result<(), String> {
    let mut cancellations = store.proc_registry.direct_download_cancellations.lock().await;
    cancellations.remove(id);
    Ok(())
}

/// 根据下载任务的快照重建 `DownloadRequest` 对象。
///
/// - `task`: 下载任务引用，包含 URL、输出目录、代理配置、编解码偏好等所有信息。
///
/// 将 `DownloadTask` 中的各字段映射为 `DownloadRequest` 的对应字段，
/// 用于从历史记录中恢复下载请求以支持重新下载或续传。
/// 注意：
/// - `download_collection` 固定设为 `false`（单任务恢复不需要集合下载标记）。
/// - `selected_entries` 固定设为 `None`。
/// - `selected_thumbnail_format` 固定设为 `None`。
/// - `selected_resolution` 从 `task.resolution` 中提取数值部分。
/// - `preview` 字段使用任务的元数据构建 `PreviewSeed`，供前端预览显示。
pub(in crate::app) fn build_request_from_task(task: &DownloadTask) -> DownloadRequest {
    DownloadRequest {
        url: task.url.clone(),
        output_dir: Some(task.output_dir.clone()),
        extra_args: task.extra_args.clone(),
        cookies_from_browser: task.cookies_from_browser.clone(),
        cookies_file: task.cookies_file.clone(),
        youtube_cookie_mode: task.youtube_cookie_mode.clone(),
        proxy_mode: task.proxy_mode.clone(),
        proxy_address: task.proxy_address.clone(),
        proxy_port: task.proxy_port.clone(),
        proxy_username: task.proxy_username.clone(),
        proxy_password: task.proxy_password.clone(),
        bili_parse_mode: task.bili_parse_mode.clone(),
        bili_cdn_host: task.bili_cdn_host.clone(),
        bili_collection_parse_mode: task.bili_collection_parse_mode.clone(),
        hardware_accel: task.hardware_accel.clone(),
        speed_limit: task.speed_limit.clone(),
        concurrent_fragments: task.concurrent_fragments,
        max_concurrent_downloads: task.max_concurrent_downloads,
        youtube_collection_request_pacing_mode: task.youtube_collection_request_pacing_mode.clone(),
        media_mode: task.media_mode.clone(),
        selected_resolution: task
            .resolution
            .as_deref()
            .and_then(extract_resolution_value),
        selected_container: task.container.clone(),
        selected_thumbnail_format: None,
        selected_subtitles: task.selected_subtitles.clone(),
        subtitle_format: task.subtitle_format.clone(),
        embed_subtitles_mode: task.embed_subtitles_mode.clone(),
        audio_quality: task.audio_quality.clone(),
        codec: task.codec.clone(),
        audio_codec: task.audio_codec.clone(),
        selected_audio_track: task.selected_audio_track.clone(),
        youtube_channel_parse_scope: None,
        bilibili_space_parse_scope: None,
        bilibili_favorite_parse_scope: None,
        debug_request_id: None,
        debug_request_source: None,
        download_collection: false,
        selected_entries: None,
        preview: Some(PreviewSeed {
            title: task.title.clone(),
            collection_title: task.collection_title.clone(),
            collection_id: task.collection_id.clone(),
            entry_title: task.entry_title.clone(),
            av_id: task.av_id.clone(),
            bv_id: task.bv_id.clone(),
            cid: task.cid.clone(),
            uploader: task.uploader.clone(),
            uploader_uid: task.uploader_uid.clone(),
            category: task.category.clone(),
            published_at: task.published_at.clone(),
            thumbnail: task.thumbnail.clone(),
            thumbnail_format: None,
            resolution: task.resolution.clone(),
            container: task.container.clone(),
            audio_quality: task.audio_quality.clone(),
            codec: task.codec.clone(),
            audio_codec: task.audio_codec.clone(),
            duration: task.duration,
            total_bytes: task.total_bytes,
            video_total_bytes: task.video_total_bytes,
            view_count: None,
            hero_metrics: None,
        }),
        download_danmaku: task.download_danmaku,
        download_thumbnail: task.download_thumbnail,
        download_subtitles: task.download_subtitles,
        clip_enabled: task.clip_enabled,
        clip_start: task.clip_start,
        clip_end: task.clip_end,
        clip_mode: task.clip_mode.clone(),
        clip_subtitle_danmaku_mode: task.clip_subtitle_danmaku_mode.clone(),
        naming_templates: DownloadNamingTemplates::default(),
    }
}

/// 更新历史记录中指定任务的标题。
///
/// - `store`: 下载存储引用。
/// - `id`: 任务 ID 字符串。
/// - `title`: 新的标题字符串。
///
/// 在 `store.tasks.history` 中查找指定 ID 的任务，更新其 `title` 字段，
/// 然后释放锁并调度一次异步历史记录保存。
/// 如果锁繁忙或任务未找到则不修改，锁繁忙时返回错误。
pub(in crate::app) async fn update_history_title(
    store: &DownloadStore,
    id: &str,
    title: String,
) -> Result<(), String> {
    let mut history = store.tasks.history.lock().await;
    if let Some(item) = history.iter_mut().find(|item| item.id == id) {
        item.title = Some(title.clone());
    }
    drop(history);
    let mut active_tasks = store.tasks.active_tasks.lock().await;
    if let Some(item) = active_tasks.iter_mut().find(|item| item.id == id) {
        item.title = Some(title);
    }
    drop(active_tasks);
    schedule_history_save(store, id);
    Ok(())
}

/// 更新历史记录中指定任务的完整元数据快照。
///
/// - `store`: 下载存储引用。
/// - `task`: 包含最新元数据的下载任务引用。
///
/// 在 `store.tasks.history` 中查找与 `task.id` 匹配的记录，逐一更新以下字段：
/// - 下载参数：`extra_args`、`cookies_from_browser`、`cookies_file`
/// - 代理配置：`proxy_mode`、`proxy_address`、`proxy_port`、`proxy_username`、`proxy_password`
/// - 硬件加速和速度限制：`hardware_accel`、`speed_limit`
/// - 并发配置：`concurrent_fragments`、`max_concurrent_downloads`
/// - 媒体配置：`media_mode`、`selected_subtitles`、`subtitle_format`
/// - 下载选项：`download_danmaku`、`download_thumbnail`、`download_subtitles`
/// - 预览信息：`title`、`thumbnail`、`resolution`、`container`、`audio_quality`、`codec`、`audio_codec`
/// - 时长和大小：`duration`、`total_bytes`
/// - 状态信息：`last_message`、`last_error_message`、`started_at`、`elapsed_seconds`
///
/// 更新完成后释放锁并调度异步历史记录保存。
pub(in crate::app) async fn update_history_metadata(
    store: &DownloadStore,
    task: &DownloadTask,
) -> Result<(), String> {
    let mut merged_task_for_active = task.clone();
    let mut history = store.tasks.history.lock().await;
    if let Some(item) = history.iter_mut().find(|item| item.id == task.id) {
        if merged_task_for_active.launch_config.is_none() {
            merged_task_for_active.launch_config = item.launch_config.clone();
        }
        item.extra_args = task.extra_args.clone();
        item.cookies_from_browser = task.cookies_from_browser.clone();
        item.cookies_file = task.cookies_file.clone();
        item.proxy_mode = task.proxy_mode.clone();
        item.proxy_address = task.proxy_address.clone();
        item.proxy_port = task.proxy_port.clone();
        item.proxy_username = task.proxy_username.clone();
        item.proxy_password = task.proxy_password.clone();
        item.hardware_accel = task.hardware_accel.clone();
        item.speed_limit = task.speed_limit.clone();
        item.concurrent_fragments = task.concurrent_fragments;
        item.max_concurrent_downloads = task.max_concurrent_downloads;
        item.media_mode = task.media_mode.clone();
        item.selected_subtitles = task.selected_subtitles.clone();
        item.subtitle_format = task.subtitle_format.clone();
        item.embed_subtitles_mode = task.embed_subtitles_mode.clone();
        item.selected_audio_track = task.selected_audio_track.clone();
        item.download_danmaku = task.download_danmaku;
        item.download_thumbnail = task.download_thumbnail;
        item.download_subtitles = task.download_subtitles;
        item.clip_enabled = task.clip_enabled;
        item.clip_start = task.clip_start;
        item.clip_end = task.clip_end;
        item.clip_mode = task.clip_mode.clone();
        item.clip_subtitle_danmaku_mode = task.clip_subtitle_danmaku_mode.clone();
        item.file_name = task.file_name.clone();
        item.naming_resolved = task.naming_resolved.clone();
        item.title = task.title.clone();
        item.thumbnail = task.thumbnail.clone();
        item.resolution = task.resolution.clone();
        item.container = task.container.clone();
        item.audio_quality = task.audio_quality.clone();
        item.codec = task.codec.clone();
        item.audio_codec = task.audio_codec.clone();
        item.duration = task.duration;
        item.total_bytes = task.total_bytes;
        item.video_total_bytes = task.video_total_bytes;
        if task.downloaded_bytes.is_some() {
            item.downloaded_bytes = task.downloaded_bytes;
        }
        item.max_speed = normalize_max_speed(item.max_speed.clone(), task.max_speed.clone());
        item.average_speed = task.average_speed.clone().or(item.average_speed.clone());
        item.last_message = task.last_message.clone();
        item.last_error_message = task.last_error_message.clone();
        if task.started_at.is_some() {
            item.started_at = task.started_at;
        }
        if task.elapsed_seconds > 0 {
            item.elapsed_seconds = task.elapsed_seconds;
        }
        if task.download_elapsed_seconds.is_some() {
            item.download_elapsed_seconds = task.download_elapsed_seconds;
        }
        if task.video_download_elapsed_seconds.is_some() {
            item.video_download_elapsed_seconds = task.video_download_elapsed_seconds;
        }
        if task.launch_config.is_some() {
            item.launch_config = task.launch_config.clone();
        }
    }
    drop(history);
    if is_active_task_status(&merged_task_for_active.status) {
        upsert_active_task(store, &merged_task_for_active).await;
    }
    schedule_history_save(store, &task.id);
    Ok(())
}

/// 更新历史记录中指定任务的进度字段。
///
/// - `store`: 下载存储引用。
/// - `id`: 任务 ID 字符串。
/// - `progress`: 当前下载进度百分比。
/// - `speed`: 可选的当前下载速度字符串。
/// - `eta`: 可选的预计剩余时间字符串。
/// - `message`: 可选的最新消息字符串。
/// - `elapsed_seconds`: 可选的已耗时秒数，如果提供则更新。
///
/// 在 `store.tasks.history` 中查找指定 ID 的任务并更新其进度相关字段。
/// 注意：此函数不会触发历史记录保存（不同于其他 update 函数），
/// 以避免频繁 IO 写入影响性能。
pub(in crate::app) fn update_history_progress(
    store: &DownloadStore,
    id: &str,
    progress: f64,
    downloaded_bytes: Option<u64>,
    timing_downloaded_bytes: Option<u64>,
    speed: Option<String>,
    eta: Option<String>,
    message: Option<String>,
    elapsed_seconds: Option<u64>,
) -> Result<(), String> {
    timing_debug_log(
        "runtime:update_history_progress:input",
        &format!(
            "id={} progress={:.3} downloaded_bytes={} timing_downloaded_bytes={} elapsed_seconds={} speed={} eta={} message={}",
            id,
            progress,
            downloaded_bytes.map(|value| value.to_string()).unwrap_or_else(|| "-".to_string()),
            timing_downloaded_bytes
                .map(|value| value.to_string())
                .unwrap_or_else(|| "-".to_string()),
            elapsed_seconds
                .map(|value| value.to_string())
                .unwrap_or_else(|| "-".to_string()),
            speed.as_deref().unwrap_or("-"),
            eta.as_deref().unwrap_or("-"),
            message.as_deref().unwrap_or("-"),
        ),
    );
    let store_for_retry = store.clone();
    let id_for_retry = id.to_string();
    let speed_for_retry = speed.clone();
    let eta_for_retry = eta.clone();
    let message_for_retry = message.clone();
    let elapsed_seconds_for_retry = elapsed_seconds;
    let history_speed_for_retry = speed.clone();
    let history_eta_for_retry = eta.clone();
    let history_message_for_retry = message.clone();

    let Ok(mut active_tasks) = store.tasks.active_tasks.try_lock() else {
        async_runtime::spawn(async move {
            let mut history = store_for_retry.tasks.history.lock().await;
            let skip_stale_update = history
                .iter()
                .find(|item| item.id == id_for_retry)
                .is_some_and(|item| {
                    matches!(
                        item.status.as_str(),
                        "paused" | "failed" | "cancelled" | "finished"
                    )
                });
            if skip_stale_update {
                return;
            }
            update_history_task_progress_fields(
                &mut history,
                &id_for_retry,
                progress,
                downloaded_bytes,
                timing_downloaded_bytes,
                history_speed_for_retry,
                history_eta_for_retry,
                history_message_for_retry,
                elapsed_seconds_for_retry,
            );
            drop(history);
            let mut active_tasks = store_for_retry.tasks.active_tasks.lock().await;
            update_active_task_progress_fields(
                &mut active_tasks,
                &id_for_retry,
                progress,
                downloaded_bytes,
                timing_downloaded_bytes,
                speed_for_retry,
                eta_for_retry,
                message_for_retry,
                elapsed_seconds_for_retry,
            );
        });
        return Ok(());
    };
    if let Ok(mut history) = store.tasks.history.try_lock() {
        update_history_task_progress_fields(
            &mut history,
            id,
            progress,
            downloaded_bytes,
            timing_downloaded_bytes,
            speed.clone(),
            eta.clone(),
            message.clone(),
            elapsed_seconds,
        );
    }
    update_active_task_progress_fields(
        &mut active_tasks,
        id,
        progress,
        downloaded_bytes,
        timing_downloaded_bytes,
        speed,
        eta,
        message,
        elapsed_seconds,
    );
    drop(active_tasks);
    Ok(())
}

/// 更新历史记录中指定任务的最后错误消息。
///
/// - `store`: 下载存储引用。
/// - `id`: 任务 ID 字符串。
/// - `message`: 可选的错误消息字符串，`None` 表示清除错误信息。
///
/// 在 `store.tasks.history` 中查找指定 ID 的任务并更新其 `last_error_message` 字段。
/// 注意：此函数不会触发历史记录保存，以避免频繁 IO 写入。
pub(in crate::app) fn update_history_last_error(
    store: &DownloadStore,
    id: &str,
    message: Option<String>,
) -> Result<(), String> {
    let Ok(mut history) = store.tasks.history.try_lock() else {
        return Ok(());
    };
    if let Some(item) = history.iter_mut().find(|item| item.id == id) {
        item.last_error_message = message.clone();
    }
    drop(history);
    if let Ok(mut active_tasks) = store.tasks.active_tasks.try_lock() {
        if let Some(item) = active_tasks.iter_mut().find(|item| item.id == id) {
            item.last_error_message = message;
        }
    }
    Ok(())
}

/// 异步更新历史记录中指定任务的完整元数据快照。
///
/// - `store`: 下载存储引用。
/// - `task`: 包含最新元数据的下载任务引用。
///
/// 功能与同步版本 `update_history_metadata` 完全一致，
/// 区别在于使用异步互斥锁（`store.tasks.history.lock().await`）而非 `try_lock_with_retry`，
/// 适用于异步上下文中的调用。更新完成后调度异步历史记录保存。
pub(in crate::app) async fn update_history_metadata_async(
    store: &DownloadStore,
    task: &DownloadTask,
) -> Result<(), String> {
    let mut merged_task_for_active = task.clone();
    let mut history = store.tasks.history.lock().await;
    if let Some(item) = history.iter_mut().find(|item| item.id == task.id) {
        if merged_task_for_active.launch_config.is_none() {
            merged_task_for_active.launch_config = item.launch_config.clone();
        }
        item.extra_args = task.extra_args.clone();
        item.cookies_from_browser = task.cookies_from_browser.clone();
        item.cookies_file = task.cookies_file.clone();
        item.proxy_mode = task.proxy_mode.clone();
        item.proxy_address = task.proxy_address.clone();
        item.proxy_port = task.proxy_port.clone();
        item.proxy_username = task.proxy_username.clone();
        item.proxy_password = task.proxy_password.clone();
        item.hardware_accel = task.hardware_accel.clone();
        item.speed_limit = task.speed_limit.clone();
        item.concurrent_fragments = task.concurrent_fragments;
        item.max_concurrent_downloads = task.max_concurrent_downloads;
        item.media_mode = task.media_mode.clone();
        item.selected_subtitles = task.selected_subtitles.clone();
        item.subtitle_format = task.subtitle_format.clone();
        item.embed_subtitles_mode = task.embed_subtitles_mode.clone();
        item.selected_audio_track = task.selected_audio_track.clone();
        item.download_danmaku = task.download_danmaku;
        item.download_thumbnail = task.download_thumbnail;
        item.download_subtitles = task.download_subtitles;
        item.clip_enabled = task.clip_enabled;
        item.clip_start = task.clip_start;
        item.clip_end = task.clip_end;
        item.clip_mode = task.clip_mode.clone();
        item.clip_subtitle_danmaku_mode = task.clip_subtitle_danmaku_mode.clone();
        item.file_name = task.file_name.clone();
        item.naming_resolved = task.naming_resolved.clone();
        item.title = task.title.clone();
        item.thumbnail = task.thumbnail.clone();
        item.resolution = task.resolution.clone();
        item.container = task.container.clone();
        item.audio_quality = task.audio_quality.clone();
        item.codec = task.codec.clone();
        item.audio_codec = task.audio_codec.clone();
        item.duration = task.duration;
        item.total_bytes = task.total_bytes;
        item.video_total_bytes = task.video_total_bytes;
        if task.downloaded_bytes.is_some() {
            item.downloaded_bytes = task.downloaded_bytes;
        }
        item.max_speed = normalize_max_speed(item.max_speed.clone(), task.max_speed.clone());
        item.average_speed = task.average_speed.clone().or(item.average_speed.clone());
        item.last_message = task.last_message.clone();
        item.last_error_message = task.last_error_message.clone();
        if task.started_at.is_some() {
            item.started_at = task.started_at;
        }
        if task.elapsed_seconds > 0 {
            item.elapsed_seconds = task.elapsed_seconds;
        }
        if task.download_elapsed_seconds.is_some() {
            item.download_elapsed_seconds = task.download_elapsed_seconds;
        }
        if task.video_download_elapsed_seconds.is_some() {
            item.video_download_elapsed_seconds = task.video_download_elapsed_seconds;
        }
        if task.launch_config.is_some() {
            item.launch_config = task.launch_config.clone();
        }
    }
    drop(history);
    if is_active_task_status(&merged_task_for_active.status) {
        upsert_active_task(store, &merged_task_for_active).await;
    }
    schedule_history_save(store, &task.id);
    Ok(())
}

/// 同步更新历史记录中指定任务的状态及相关字段。
///
/// - `store`: 下载存储引用。
/// - `id`: 任务 ID 字符串。
/// - `status`: 新的状态字符串，如 `"running"`、`"paused"`、`"failed"`、`"cancelled"`、`"finished"`、`"idle"`。
/// - `message`: 可选的最新消息字符串。
/// - `progress`: 可选的进度百分比，如果提供则更新。
/// - `elapsed_seconds`: 可选的已耗时秒数，如果提供则更新。
/// - `finished_at`: 可选的完成时间戳字符串。
///
/// 状态更新逻辑：
/// - 当状态为 `"running"` 时，清除 `last_error_message`，但不在这里提前启动计时。
/// - 当状态为 `"idle"` 时，将 `started_at` 设为 `None`。
/// - 当状态为 `"paused"`/`"failed"`/`"cancelled"`/`"finished"` 时，清除 `speed` 和 `eta`，将 `started_at` 设为 `None`。
/// - 始终更新 `finished_at` 字段。
///
/// 更新完成后释放锁并调度异步历史记录保存。
pub(in crate::app) async fn update_history_status(
    store: &DownloadStore,
    id: &str,
    status: &str,
    message: Option<String>,
    progress: Option<f64>,
    elapsed_seconds: Option<u64>,
    finished_at: Option<String>,
) -> Result<(), String> {
    fn apply_status_update_to_task(
        item: &mut DownloadTask,
        status: &str,
        message: Option<String>,
        progress: Option<f64>,
        elapsed_seconds: Option<u64>,
        finished_at: Option<String>,
    ) {
        let current_elapsed_seconds = compute_task_elapsed_seconds(item);
        item.status = status.to_string();
        item.last_message = message;
        if status == "running" {
            item.last_error_message = None;
        }
        if let Some(progress) = progress {
            item.progress = progress;
        }
        if status == "running" {
            item.elapsed_seconds = elapsed_seconds.unwrap_or(item.elapsed_seconds);
        } else if let Some(elapsed_seconds) = elapsed_seconds {
            item.elapsed_seconds = elapsed_seconds;
        } else if status == "paused"
            || status == "failed"
            || status == "cancelled"
            || status == "finished"
        {
            item.elapsed_seconds = current_elapsed_seconds;
        }
        if status == "running"
            || status == "paused"
            || status == "failed"
            || status == "cancelled"
            || status == "finished"
        {
            item.speed = None;
            item.eta = None;
        }
        if status == "idle" {
            item.started_at = None;
        } else if status == "paused"
            || status == "failed"
            || status == "cancelled"
            || status == "finished"
        {
            item.started_at = None;
        }
        item.finished_at = finished_at;
    }

    let mut next_active_snapshot = None;
    let mut found_history_entry = false;
    let mut history = store.tasks.history.lock().await;
    if let Some(item) = history.iter_mut().find(|item| item.id == id) {
        found_history_entry = true;
        apply_status_update_to_task(
            item,
            status,
            message.clone(),
            progress,
            elapsed_seconds,
            finished_at.clone(),
        );
        next_active_snapshot = Some(item.clone());
    }
    drop(history);
    // finished 状态统一在 upsert_completed_history_task 中以最终落盘数据记录一次，这里仅记录失败/取消。
    let stat_snapshot = if matches!(status, "failed" | "cancelled") {
        next_active_snapshot.clone()
    } else {
        None
    };
    if let Some(task) = next_active_snapshot {
        if is_active_task_status(status) {
            upsert_active_task(store, &task).await;
        } else {
            remove_active_task_by_id(store, id).await;
        }
    } else if is_active_task_status(status) {
        let mut active_tasks = store.tasks.active_tasks.lock().await;
        if let Some(item) = active_tasks.iter_mut().find(|item| item.id == id) {
            apply_status_update_to_task(
                item,
                status,
                message.clone(),
                progress,
                elapsed_seconds,
                finished_at.clone(),
            );
        }
    } else {
        remove_active_task_by_id(store, id).await;
    }
    if let Some(stat_task) = stat_snapshot {
        super::record_download_stat_event_async(&stat_task).await;
    }
    if !found_history_entry {
        return Ok(());
    }
    if should_flush_history_immediately(status) {
        if is_history_store_loaded() {
            let _write_guard = history_db_write_lock().lock().await;
            let row = {
                let history = store.tasks.history.lock().await;
                history
                    .iter()
                    .enumerate()
                    .find(|(_, item)| item.id == id)
                    .map(|(index, item)| (index as i64, item.clone()))
            };
            if let Some(record) = row {
                if let Err(err) =
                    upsert_task_records_to_db_async(TASK_SCOPE_HISTORY, &[record]).await
                {
                    store
                        .tasks
                        .history_dirty_ids
                        .lock()
                        .await
                        .insert(id.to_string());
                    return Err(err);
                }
                store.tasks.history_dirty_ids.lock().await.remove(id);
            }
        }
    } else {
        schedule_history_save(store, id);
    }
    Ok(())
}

/// 异步更新历史记录中指定任务的状态及相关字段。
///
/// - `store`: 下载存储引用。
/// - `id`: 任务 ID 字符串。
/// - `status`: 新的状态字符串。
/// - `message`: 可选的最新消息字符串。
/// - `progress`: 可选的进度百分比。
/// - `elapsed_seconds`: 可选的已耗时秒数。
/// - `finished_at`: 可选的完成时间戳字符串。
///
/// 功能与同步版本 `update_history_status` 完全一致，
/// 区别在于使用异步互斥锁（`store.tasks.history.lock().await`）而非 `try_lock_with_retry`，
/// 适用于异步上下文中的调用。更新完成后调度异步历史记录保存。
pub(in crate::app) async fn update_history_status_async(
    store: &DownloadStore,
    id: &str,
    status: &str,
    message: Option<String>,
    progress: Option<f64>,
    elapsed_seconds: Option<u64>,
    finished_at: Option<String>,
) -> Result<(), String> {
    fn apply_status_update_to_task(
        item: &mut DownloadTask,
        status: &str,
        message: Option<String>,
        progress: Option<f64>,
        elapsed_seconds: Option<u64>,
        finished_at: Option<String>,
    ) {
        let current_elapsed_seconds = compute_task_elapsed_seconds(item);
        let previous_status = item.status.clone();
        let previous_started_at = item.started_at;
        let previous_elapsed_seconds = item.elapsed_seconds;
        item.status = status.to_string();
        item.last_message = message;
        if status == "running" {
            item.last_error_message = None;
        }
        if let Some(progress) = progress {
            item.progress = progress;
        }
        if status == "running" {
            item.elapsed_seconds = elapsed_seconds.unwrap_or(item.elapsed_seconds);
        } else if let Some(elapsed_seconds) = elapsed_seconds {
            item.elapsed_seconds = elapsed_seconds;
        } else if status == "paused"
            || status == "failed"
            || status == "cancelled"
            || status == "finished"
        {
            item.elapsed_seconds = current_elapsed_seconds;
        }
        if status == "running"
            || status == "paused"
            || status == "failed"
            || status == "cancelled"
            || status == "finished"
        {
            item.speed = None;
            item.eta = None;
        }
        if status == "idle" {
            item.started_at = None;
        } else if status == "paused"
            || status == "failed"
            || status == "cancelled"
            || status == "finished"
        {
            item.started_at = None;
        }
        item.finished_at = finished_at;
        timing_debug_log(
            "runtime:update_history_status_async:apply",
            &format!(
                "id={} prev_status={} next_status={} prev_started_at={} next_started_at={} prev_elapsed={} next_elapsed={} current_elapsed_seconds={} progress={} message={}",
                item.id,
                previous_status,
                item.status,
                previous_started_at
                    .map(|value| value.to_string())
                    .unwrap_or_else(|| "-".to_string()),
                item.started_at
                    .map(|value| value.to_string())
                    .unwrap_or_else(|| "-".to_string()),
                previous_elapsed_seconds,
                item.elapsed_seconds,
                current_elapsed_seconds,
                item.progress,
                item.last_message.as_deref().unwrap_or("-"),
            ),
        );
    }

    timing_debug_log(
        "runtime:update_history_status_async:input",
        &format!(
            "id={} status={} progress={} elapsed_seconds={} finished_at={} message={}",
            id,
            status,
            progress
                .map(|value| format!("{value:.3}"))
                .unwrap_or_else(|| "-".to_string()),
            elapsed_seconds
                .map(|value| value.to_string())
                .unwrap_or_else(|| "-".to_string()),
            finished_at.as_deref().unwrap_or("-"),
            message.as_deref().unwrap_or("-"),
        ),
    );

    let mut next_active_snapshot = None;
    let mut found_history_entry = false;
    let mut history = store.tasks.history.lock().await;
    if let Some(item) = history.iter_mut().find(|item| item.id == id) {
        found_history_entry = true;
        apply_status_update_to_task(
            item,
            status,
            message.clone(),
            progress,
            elapsed_seconds,
            finished_at.clone(),
        );
        next_active_snapshot = Some(item.clone());
    }
    drop(history);
    // finished 状态统一在 upsert_completed_history_task 中以最终落盘数据记录一次，这里仅记录失败/取消。
    let stat_snapshot = if matches!(status, "failed" | "cancelled") {
        next_active_snapshot.clone()
    } else {
        None
    };
    if let Some(task) = next_active_snapshot {
        if is_active_task_status(status) {
            upsert_active_task(store, &task).await;
        } else {
            remove_active_task_by_id(store, id).await;
        }
    } else if is_active_task_status(status) {
        let mut active_tasks = store.tasks.active_tasks.lock().await;
        if let Some(item) = active_tasks.iter_mut().find(|item| item.id == id) {
            apply_status_update_to_task(
                item,
                status,
                message.clone(),
                progress,
                elapsed_seconds,
                finished_at.clone(),
            );
        }
    } else {
        remove_active_task_by_id(store, id).await;
    }
    if let Some(stat_task) = stat_snapshot {
        super::record_download_stat_event_async(&stat_task).await;
    }
    if !found_history_entry {
        return Ok(());
    }
    if should_flush_history_immediately(status) {
        if is_history_store_loaded() {
            let _write_guard = history_db_write_lock().lock().await;
            let row = {
                let history = store.tasks.history.lock().await;
                history
                    .iter()
                    .enumerate()
                    .find(|(_, item)| item.id == id)
                    .map(|(index, item)| (index as i64, item.clone()))
            };
            if let Some(record) = row {
                if let Err(err) =
                    upsert_task_records_to_db_async(TASK_SCOPE_HISTORY, &[record]).await
                {
                    store
                        .tasks
                        .history_dirty_ids
                        .lock()
                        .await
                        .insert(id.to_string());
                    return Err(err);
                }
                store.tasks.history_dirty_ids.lock().await.remove(id);
            }
        }
    } else {
        schedule_history_save(store, id);
    }
    Ok(())
}

/// 构建面向用户的下载失败消息。
///
/// - `store`: 下载存储引用，用于读取历史记录中的错误和消息信息。
/// - `id`: 任务 ID 字符串。
/// - `exit_code`: 可选的子进程退出码。
///
/// 优先级规则（按优先级从高到低返回第一条非空消息）：
/// 1. 如果 `last_error_message` 非空，直接返回该错误消息。
/// 2. 如果 `last_message` 包含 `"ERROR"`、`"error"` 或 `"失败"`，返回该消息。
/// 3. 如果 `last_message` 非空且退出码存在，返回 `"消息 (退出码 X)"`。
/// 4. 如果 `last_message` 非空且无退出码，返回该消息。
/// 5. 如果无消息但有退出码，返回 `"下载失败，进程退出码 X"`。
/// 6. 兜底返回 `"下载失败"`。
///
/// `last_message` 中属于良性日志（如合并、嵌入缩略图等）的消息会被过滤掉，
/// 不作为错误信息展示。
pub(in crate::app) fn build_download_failure_message(
    store: &DownloadStore,
    id: &str,
    exit_code: Option<i32>,
) -> String {
    let (last_error_message, last_message) = store
        .tasks.history
        .try_lock()
        .ok()
        .and_then(|history| {
            history
                .iter()
                .find(|item| item.id == id)
                .map(|item| (item.last_error_message.clone(), item.last_message.clone()))
        })
        .map(|(last_error_message, last_message)| {
            (
                last_error_message
                    .map(|message| message.trim().to_string())
                    .filter(|message| !message.is_empty()),
                last_message
                    .map(|message| message.trim().to_string())
                    .filter(|message| {
                        !message.is_empty()
                            && message != "start download"
                            && message != "waiting for parsing"
                            && !is_benign_download_log_message(message)
                    }),
            )
        })
        .unwrap_or((None, None));

    if let Some(message) = last_error_message {
        return message;
    }

    let last_message = last_message.filter(|message| !message.is_empty());

    if let Some(message) = last_message.as_ref() {
        if message.contains("ERROR") || message.contains("error") || message.contains("失败") {
            return message.clone();
        }
    }

    match (last_message, exit_code) {
        (Some(message), Some(code)) => format!("{message} (退出码 {code})"),
        (Some(message), None) => message,
        (None, Some(code)) => format!("下载失败，进程退出码 {code}"),
        (None, None) => "下载失败".to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn should_emit_progress_throttles_updates_and_flushes_at_100() {
        let store = DownloadStore::default();
        assert!(should_emit_progress(&store, "t1", 10.0, Some("1MiB/s"), Some("00:10")).unwrap());
        assert!(!should_emit_progress(&store, "t1", 11.0, Some("1MiB/s"), Some("00:09")).unwrap());
        assert!(should_emit_progress(&store, "t1", 100.0, None, None).unwrap());
        clear_progress_emit_state(&store, "t1").unwrap();
        assert!(should_emit_progress(&store, "t1", 5.0, None, None).unwrap());
    }

    #[test]
    fn build_download_failure_message_prioritizes_last_error_and_filters_benign() {
        let store = DownloadStore::default();
        store.tasks.history.blocking_lock().push(DownloadTask {
            id: "f1".to_string(),
            last_error_message: Some("ERROR: HTTP 403".to_string()),
            last_message: Some("start download".to_string()),
            ..Default::default()
        });
        assert_eq!(
            build_download_failure_message(&store, "f1", Some(1)),
            "ERROR: HTTP 403"
        );

        store.tasks.history.blocking_lock().push(DownloadTask {
            id: "f2".to_string(),
            last_error_message: None,
            last_message: Some("start download".to_string()),
            ..Default::default()
        });
        assert_eq!(
            build_download_failure_message(&store, "f2", Some(2)),
            "下载失败，进程退出码 2"
        );
        assert_eq!(
            build_download_failure_message(&store, "missing", None),
            "下载失败"
        );
    }

    #[test]
    fn control_actions_and_direct_cancellations_lifecycle() {
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .expect("rt");
        rt.block_on(async {
            let store = DownloadStore::default();
            set_control_action(&store, "c1", "paused").await.unwrap();
            assert_eq!(take_control_action(&store, "c1").await.unwrap().as_deref(), Some("paused"));
            assert_eq!(take_control_action(&store, "c1").await.unwrap(), None);

            let token = register_direct_download_cancellation(&store, "d1")
                .await
                .unwrap();
            assert!(cancel_direct_download(&store, "d1").await.unwrap());
            assert!(token.is_cancelled());
            remove_direct_download_cancellation(&store, "d1").await.unwrap();
        });
    }
}
