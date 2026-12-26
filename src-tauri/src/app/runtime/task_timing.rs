use super::{
    compute_task_download_elapsed_seconds, compute_task_elapsed_seconds,
    compute_task_video_download_elapsed_seconds, normalize_elapsed_seconds_value, now_seconds,
    schedule_history_save, timing_debug_log,
};
use crate::app::models::DownloadTask;
use crate::app::state::DownloadStore;

/// 验证 `parse_speed_to_bytes_per_second` 的行为是否符合预期。
pub(in crate::app) fn parse_speed_to_bytes_per_second(speed: &str) -> Option<u64> {
    let normalized = speed.trim().replace(' ', "");
    let boundary = normalized
        .find('/')
        .or_else(|| normalized.to_ascii_lowercase().find("ps"))
        .unwrap_or(normalized.len());
    let value_and_unit = normalized.get(..boundary)?.trim();
    let split_at = value_and_unit
        .find(|ch: char| !(ch.is_ascii_digit() || ch == '.'))
        .unwrap_or(value_and_unit.len());
    let (value_text, unit_text) = value_and_unit.split_at(split_at);
    if value_text.is_empty() || unit_text.is_empty() {
        return None;
    }

    let value = value_text.parse::<f64>().ok()?;
    if !value.is_finite() || value <= 0.0 {
        return None;
    }

    let multiplier = match unit_text.to_ascii_uppercase().as_str() {
        "B" => 1_f64,
        "KB" => 1000_f64,
        "KIB" => 1024_f64,
        "MB" => 1000_f64.powi(2),
        "MIB" => 1024_f64.powi(2),
        "GB" => 1000_f64.powi(3),
        "GIB" => 1024_f64.powi(3),
        "TB" => 1000_f64.powi(4),
        "TIB" => 1024_f64.powi(4),
        _ => return None,
    };

    Some((value * multiplier).round() as u64)
}

/// 比较当前速度与新速度，并保留较大的峰值速度。
pub(in crate::app) fn update_max_speed(current: Option<&str>, incoming: Option<&str>) -> Option<String> {
    let incoming = incoming.map(str::trim).filter(|value| !value.is_empty())?;
    let incoming_bytes = parse_speed_to_bytes_per_second(incoming)?;

    let current_bytes = current
        .and_then(|value| parse_speed_to_bytes_per_second(value.trim()))
        .unwrap_or(0);

    if current_bytes >= incoming_bytes {
        current.map(ToString::to_string)
    } else {
        Some(incoming.to_string())
    }
}

/// 合并当前峰值速度与最新速度文本，优先保留更大的有效值。
pub(super) fn normalize_max_speed(current: Option<String>, incoming: Option<String>) -> Option<String> {
    update_max_speed(current.as_deref(), incoming.as_deref()).or(current)
}

/// 判断当前平均速度字段是否需要重新计算。
pub(super) fn should_recompute_average_speed(value: Option<&str>) -> bool {
    value
        .map(str::trim)
        .is_none_or(|value| value.is_empty() || value == "-")
}

/// 根据总字节数和耗时秒数格式化平均下载速度文本。
pub(in crate::app) fn format_average_speed(bytes: u64, elapsed_seconds: u64) -> Option<String> {
    if bytes == 0 || elapsed_seconds == 0 {
        return None;
    }

    let bytes_per_second = bytes as f64 / elapsed_seconds as f64;
    if !bytes_per_second.is_finite() || bytes_per_second <= 0.0 {
        return None;
    }

    let units = ["B/s", "KB/s", "MB/s", "GB/s", "TB/s"];
    let mut value = bytes_per_second;
    let mut unit_index = 0usize;
    while value >= 1024.0 && unit_index < units.len() - 1 {
        value /= 1024.0;
        unit_index += 1;
    }

    let digits = if value >= 100.0 || unit_index == 0 {
        0
    } else if value >= 10.0 {
        1
    } else {
        2
    };

    Some(format!("{:.*}{}", digits, value, units[unit_index]))
}

/// 过滤掉为零或无效的耗时秒数。
pub(super) fn non_zero_elapsed(value: Option<u64>) -> Option<u64> {
    value
        .map(normalize_elapsed_seconds_value)
        .filter(|value| *value > 0)
}

/// 根据任务总大小和耗时计算平均下载速度。
pub(in crate::app) fn compute_task_average_speed(task: &DownloadTask) -> Option<String> {
    let total_bytes = task.total_bytes.or(task.video_total_bytes)?;
    let elapsed_seconds = non_zero_elapsed(task.download_elapsed_seconds)
        .or_else(|| non_zero_elapsed(Some(task.elapsed_seconds)))
        .unwrap_or(0);

    format_average_speed(total_bytes, elapsed_seconds)
}

/// 判断活动中的任务状态是否成立。
pub(in crate::app) fn is_active_task_status(status: &str) -> bool {
    matches!(status, "running" | "idle" | "paused")
}

pub(super) fn log_active_task_runtime_event(source: &str, event: &str, task: &DownloadTask) {
    let _ = (source, event, task);
}

/// 写入或更新对应的数据记录。
pub(in crate::app) async fn upsert_active_task(store: &DownloadStore, task: &DownloadTask) {
    upsert_active_task_with_source(store, task, "runtime").await;
}

pub(in crate::app) async fn upsert_active_task_with_source(
    store: &DownloadStore,
    task: &DownloadTask,
    source: &str,
) {
    let mut active_tasks = store.tasks.active_tasks.lock().await;
    if let Some(item) = active_tasks.iter_mut().find(|item| item.id == task.id) {
        let mut merged_task = task.clone();
        if merged_task.launch_config.is_none() {
            merged_task.launch_config = item.launch_config.clone();
        }
        log_active_task_runtime_event(source, "update_active", task);
        *item = merged_task;
    } else {
        log_active_task_runtime_event(source, "insert_active", task);
        active_tasks.insert(0, task.clone());
    }
}

/// 从活动任务列表中移除指定任务。
pub(in crate::app) async fn remove_active_task_by_id(store: &DownloadStore, id: &str) {
    let mut active_tasks = store.tasks.active_tasks.lock().await;
    let removed = active_tasks.iter().find(|item| item.id == id).cloned();
    active_tasks.retain(|item| item.id != id);
    if let Some(task) = removed {
        log_active_task_runtime_event("runtime", "remove_active", &task);
    }
}

/// 更新活动任务列表中指定任务的进度字段。
pub(super) fn update_active_task_progress_fields(
    tasks: &mut [DownloadTask],
    id: &str,
    progress: f64,
    downloaded_bytes: Option<u64>,
    timing_downloaded_bytes: Option<u64>,
    speed: Option<String>,
    eta: Option<String>,
    message: Option<String>,
    elapsed_seconds: Option<u64>,
) {
    if let Some(item) = tasks.iter_mut().find(|item| item.id == id) {
        let previous_started_at = item.started_at;
        let previous_elapsed_seconds = item.elapsed_seconds;
        let has_downloaded_bytes = timing_downloaded_bytes.is_some_and(|value| value > 0);
        item.progress = progress;
        if downloaded_bytes.is_some() {
            item.downloaded_bytes = downloaded_bytes;
        }
        item.max_speed = normalize_max_speed(item.max_speed.clone(), speed.clone());
        item.speed = speed;
        item.eta = eta;
        item.last_message = message;
        let should_start_timing = has_downloaded_bytes;
        if item.started_at.is_none() && should_start_timing {
            item.elapsed_seconds = elapsed_seconds.unwrap_or(item.elapsed_seconds);
            item.started_at = Some(now_seconds());
        } else if let Some(elapsed_seconds) = elapsed_seconds {
            item.elapsed_seconds = elapsed_seconds;
            if item.started_at.is_some() {
                item.started_at = Some(now_seconds());
            }
        }
        timing_debug_log(
            "runtime:update_active_progress",
            &format!(
                "id={} progress={:.3} downloaded_bytes={} timing_downloaded_bytes={} should_start_timing={} prev_started_at={} next_started_at={} prev_elapsed={} next_elapsed={} speed={} eta={} message={}",
                id,
                progress,
                downloaded_bytes.map(|value| value.to_string()).unwrap_or_else(|| "-".to_string()),
                timing_downloaded_bytes
                    .map(|value| value.to_string())
                    .unwrap_or_else(|| "-".to_string()),
                should_start_timing,
                previous_started_at
                    .map(|value| value.to_string())
                    .unwrap_or_else(|| "-".to_string()),
                item.started_at
                    .map(|value| value.to_string())
                    .unwrap_or_else(|| "-".to_string()),
                previous_elapsed_seconds,
                item.elapsed_seconds,
                item.speed.as_deref().unwrap_or("-"),
                item.eta.as_deref().unwrap_or("-"),
                item.last_message.as_deref().unwrap_or("-"),
            ),
        );
    }
}

/// 更新历史记录中指定任务的进度字段。
pub(super) fn update_history_task_progress_fields(
    tasks: &mut [DownloadTask],
    id: &str,
    progress: f64,
    downloaded_bytes: Option<u64>,
    timing_downloaded_bytes: Option<u64>,
    speed: Option<String>,
    eta: Option<String>,
    message: Option<String>,
    elapsed_seconds: Option<u64>,
) {
    if let Some(item) = tasks.iter_mut().find(|item| item.id == id) {
        let previous_started_at = item.started_at;
        let previous_elapsed_seconds = item.elapsed_seconds;
        let has_downloaded_bytes = timing_downloaded_bytes.is_some_and(|value| value > 0);
        item.progress = progress;
        if downloaded_bytes.is_some() {
            item.downloaded_bytes = downloaded_bytes;
        }
        item.max_speed = normalize_max_speed(item.max_speed.clone(), speed.clone());
        item.speed = speed;
        item.eta = eta;
        item.last_message = message;
        let should_start_timing = has_downloaded_bytes;
        if item.started_at.is_none() && should_start_timing {
            item.elapsed_seconds = elapsed_seconds.unwrap_or(item.elapsed_seconds);
            item.started_at = Some(now_seconds());
        } else if let Some(elapsed_seconds) = elapsed_seconds {
            item.elapsed_seconds = elapsed_seconds;
            if item.started_at.is_some() {
                item.started_at = Some(now_seconds());
            }
        }
        timing_debug_log(
            "runtime:update_history_progress_fields",
            &format!(
                "id={} progress={:.3} downloaded_bytes={} timing_downloaded_bytes={} should_start_timing={} prev_started_at={} next_started_at={} prev_elapsed={} next_elapsed={} speed={} eta={} message={}",
                id,
                progress,
                downloaded_bytes.map(|value| value.to_string()).unwrap_or_else(|| "-".to_string()),
                timing_downloaded_bytes
                    .map(|value| value.to_string())
                    .unwrap_or_else(|| "-".to_string()),
                should_start_timing,
                previous_started_at
                    .map(|value| value.to_string())
                    .unwrap_or_else(|| "-".to_string()),
                item.started_at
                    .map(|value| value.to_string())
                    .unwrap_or_else(|| "-".to_string()),
                previous_elapsed_seconds,
                item.elapsed_seconds,
                item.speed.as_deref().unwrap_or("-"),
                item.eta.as_deref().unwrap_or("-"),
                item.last_message.as_deref().unwrap_or("-"),
            ),
        );
    }
}

/// 从历史记录中读取任务的当前计时状态，计算实时耗时秒数。
pub(in crate::app) fn compute_history_task_elapsed_seconds(
    store: &DownloadStore,
    id: &str,
    fallback_task: &DownloadTask,
) -> u64 {
    if let Some(task) = store
        .tasks.active_tasks
        .try_lock()
        .ok()
        .and_then(|tasks| tasks.iter().find(|item| item.id == id).cloned())
    {
        let active_elapsed = compute_task_elapsed_seconds(&task);
        if active_elapsed > 0 {
            return active_elapsed;
        }
    }
    store
        .tasks.history
        .try_lock()
        .ok()
        .and_then(|history| history.iter().find(|item| item.id == id).cloned())
        .map(|task| compute_task_elapsed_seconds(&task))
        .unwrap_or_else(|| compute_task_elapsed_seconds(fallback_task))
}

#[derive(Clone, Copy)]
pub(in crate::app) struct HistoryTaskTimingSnapshot {
    pub(in crate::app) elapsed_seconds: u64,
    pub(in crate::app) download_elapsed_seconds: u64,
    pub(in crate::app) video_download_elapsed_seconds: u64,
}

/// 计算历史任务当前的耗时、下载耗时和视频下载耗时快照。
pub(in crate::app) fn compute_history_task_timing_snapshot(
    store: &DownloadStore,
    id: &str,
    fallback_task: &DownloadTask,
) -> HistoryTaskTimingSnapshot {
    let fallback = HistoryTaskTimingSnapshot {
        elapsed_seconds: compute_task_elapsed_seconds(fallback_task),
        download_elapsed_seconds: compute_task_download_elapsed_seconds(fallback_task),
        video_download_elapsed_seconds: compute_task_video_download_elapsed_seconds(fallback_task),
    };

    let active_snapshot = store
        .tasks.active_tasks
        .try_lock()
        .ok()
        .and_then(|tasks| tasks.iter().find(|item| item.id == id).cloned())
        .map(|task| HistoryTaskTimingSnapshot {
            elapsed_seconds: compute_task_elapsed_seconds(&task),
            download_elapsed_seconds: compute_task_download_elapsed_seconds(&task),
            video_download_elapsed_seconds: compute_task_video_download_elapsed_seconds(&task),
        });
    let history_snapshot = store
        .tasks.history
        .try_lock()
        .ok()
        .and_then(|history| history.iter().find(|item| item.id == id).cloned())
        .map(|task| HistoryTaskTimingSnapshot {
            elapsed_seconds: compute_task_elapsed_seconds(&task),
            download_elapsed_seconds: compute_task_download_elapsed_seconds(&task),
            video_download_elapsed_seconds: compute_task_video_download_elapsed_seconds(&task),
        });

    HistoryTaskTimingSnapshot {
        elapsed_seconds: active_snapshot
            .map(|snapshot| snapshot.elapsed_seconds)
            .filter(|value| *value > 0)
            .or_else(|| {
                history_snapshot
                    .map(|snapshot| snapshot.elapsed_seconds)
                    .filter(|value| *value > 0)
            })
            .unwrap_or(fallback.elapsed_seconds),
        download_elapsed_seconds: active_snapshot
            .map(|snapshot| snapshot.download_elapsed_seconds)
            .filter(|value| *value > 0)
            .or_else(|| {
                history_snapshot
                    .map(|snapshot| snapshot.download_elapsed_seconds)
                    .filter(|value| *value > 0)
            })
            .unwrap_or(fallback.download_elapsed_seconds),
        video_download_elapsed_seconds: active_snapshot
            .map(|snapshot| snapshot.video_download_elapsed_seconds)
            .filter(|value| *value > 0)
            .or_else(|| {
                history_snapshot
                    .map(|snapshot| snapshot.video_download_elapsed_seconds)
                    .filter(|value| *value > 0)
            })
            .unwrap_or(fallback.video_download_elapsed_seconds),
    }
}

/// 计算历史任务的下载阶段耗时秒数。
pub(in crate::app) fn compute_history_task_download_elapsed_seconds(
    store: &DownloadStore,
    id: &str,
    fallback_task: &DownloadTask,
) -> u64 {
    if let Some(task) = store
        .tasks.active_tasks
        .try_lock()
        .ok()
        .and_then(|tasks| tasks.iter().find(|item| item.id == id).cloned())
    {
        let active_elapsed = compute_task_download_elapsed_seconds(&task);
        if active_elapsed > 0 {
            return active_elapsed;
        }
    }
    store
        .tasks.history
        .try_lock()
        .ok()
        .and_then(|history| history.iter().find(|item| item.id == id).cloned())
        .map(|task| compute_task_download_elapsed_seconds(&task))
        .unwrap_or_else(|| compute_task_download_elapsed_seconds(fallback_task))
}

/// 计算历史任务的视频下载阶段耗时秒数。
pub(in crate::app) fn compute_history_task_video_download_elapsed_seconds(
    store: &DownloadStore,
    id: &str,
    fallback_task: &DownloadTask,
) -> u64 {
    if let Some(task) = store
        .tasks.active_tasks
        .try_lock()
        .ok()
        .and_then(|tasks| tasks.iter().find(|item| item.id == id).cloned())
    {
        let active_elapsed = compute_task_video_download_elapsed_seconds(&task);
        if active_elapsed > 0 {
            return active_elapsed;
        }
    }
    store
        .tasks.history
        .try_lock()
        .ok()
        .and_then(|history| history.iter().find(|item| item.id == id).cloned())
        .map(|task| compute_task_video_download_elapsed_seconds(&task))
        .unwrap_or_else(|| compute_task_video_download_elapsed_seconds(fallback_task))
}

/// 将历史任务当前的下载耗时固化到任务字段中。
pub(in crate::app) fn freeze_history_task_download_elapsed_seconds(
    store: &DownloadStore,
    id: &str,
    fallback_task: &DownloadTask,
) -> u64 {
    let computed = compute_history_task_elapsed_seconds(store, id, fallback_task).max(1);
    if let Ok(mut history) = store.tasks.history.try_lock() {
        if let Some(item) = history.iter_mut().find(|item| item.id == id) {
            if item.download_elapsed_seconds.unwrap_or(0) == 0 {
                item.download_elapsed_seconds = Some(computed);
                schedule_history_save(store, id);
            }
            return item.download_elapsed_seconds.unwrap_or(computed);
        }
    }
    fallback_task
        .download_elapsed_seconds
        .filter(|value| *value > 0)
        .unwrap_or(computed)
}

/// 将给定的下载耗时写回历史任务并同步到活动任务。
pub(in crate::app) fn freeze_history_task_download_elapsed_seconds_with_value(
    store: &DownloadStore,
    id: &str,
    fallback_task: &DownloadTask,
    computed: u64,
) -> u64 {
    let mut frozen = None;
    if let Ok(mut history) = store.tasks.history.try_lock() {
        if let Some(item) = history.iter_mut().find(|item| item.id == id) {
            if item.download_elapsed_seconds.unwrap_or(0) == 0 {
                item.download_elapsed_seconds = Some(computed);
                schedule_history_save(store, id);
            }
            frozen = item.download_elapsed_seconds;
        }
    }
    let resolved = frozen
        .or_else(|| fallback_task.download_elapsed_seconds.filter(|value| *value > 0))
        .unwrap_or(computed);
    if let Ok(mut active) = store.tasks.active_tasks.try_lock() {
        if let Some(item) = active.iter_mut().find(|item| item.id == id) {
            if item.download_elapsed_seconds.unwrap_or(0) == 0 {
                item.download_elapsed_seconds = Some(resolved);
            }
        }
    }
    resolved
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn speed_parsing_max_speed_and_average_speed_formatting() {
        assert_eq!(parse_speed_to_bytes_per_second("1.50MiB/s"), Some(1_572_864));
        assert_eq!(parse_speed_to_bytes_per_second("500 KB/s"), Some(500_000));
        assert_eq!(parse_speed_to_bytes_per_second("0B/s"), None);
        assert_eq!(parse_speed_to_bytes_per_second("invalid"), None);

        assert_eq!(
            update_max_speed(Some("1.00MiB/s"), Some("2.50MiB/s")),
            Some("2.50MiB/s".to_string())
        );
        assert_eq!(
            update_max_speed(Some("5.00MiB/s"), Some("2.50MiB/s")),
            Some("5.00MiB/s".to_string())
        );

        assert_eq!(format_average_speed(0, 10), None);
        assert_eq!(format_average_speed(1024, 0), None);
        assert_eq!(format_average_speed(10 * 1024 * 1024, 2), Some("5.00MB/s".to_string()));

        assert!(is_active_task_status("running"));
        assert!(is_active_task_status("idle"));
        assert!(is_active_task_status("paused"));
        assert!(!is_active_task_status("finished"));
        assert!(!is_active_task_status("failed"));
    }

    #[test]
    fn update_active_task_progress_starts_timer_only_after_bytes_downloaded() {
        let mut tasks = vec![DownloadTask {
            id: "t1".to_string(),
            status: "running".to_string(),
            ..Default::default()
        }];

        update_active_task_progress_fields(
            &mut tasks,
            "t1",
            0.0,
            Some(0),
            Some(0),
            None,
            None,
            Some("正在解析".to_string()),
            None,
        );
        assert!(tasks[0].started_at.is_none());

        update_active_task_progress_fields(
            &mut tasks,
            "t1",
            12.5,
            Some(1024),
            Some(1024),
            Some("1.00MiB/s".to_string()),
            Some("00:10".to_string()),
            Some("下载中".to_string()),
            Some(1),
        );
        assert!(tasks[0].started_at.is_some());
        assert_eq!(tasks[0].max_speed.as_deref(), Some("1.00MiB/s"));
        assert_eq!(tasks[0].progress, 12.5);
    }
}
