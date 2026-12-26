use std::path::Path;

use chrono::Local;
use tokio::io::AsyncWriteExt;

use crate::app::runtime::log_data_dir_async;
use super::{daily_log_write_lock, DAILY_LOG_RETENTION_DAYS, LAST_DAILY_LOG_PRUNE_DATE};

/// 每天首次写日志时清理超过保留天数（30 天）的历史 `.log` 文件，避免无限堆积。
pub(super) async fn prune_expired_daily_logs_if_needed(logs_dir: &Path, today: chrono::NaiveDate) {
    let today_key = today.format("%Y-%m-%d").to_string();
    let should_prune = {
        let mut last = LAST_DAILY_LOG_PRUNE_DATE
            .get_or_init(|| std::sync::Mutex::new(String::new()))
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        if *last == today_key {
            false
        } else {
            *last = today_key;
            true
        }
    };
    if !should_prune {
        return;
    }

    let cutoff = today - chrono::Duration::days(DAILY_LOG_RETENTION_DAYS);
    let Ok(mut entries) = tokio::fs::read_dir(logs_dir).await else {
        return;
    };
    while let Ok(Some(entry)) = entries.next_entry().await {
        let path = entry.path();
        if path.extension().and_then(|ext| ext.to_str()) != Some("log") {
            continue;
        }
        let Some(stem) = path.file_stem().and_then(|name| name.to_str()) else {
            continue;
        };
        if let Ok(file_date) = chrono::NaiveDate::parse_from_str(stem, "%Y-%m-%d") {
            if file_date < cutoff {
                let _ = tokio::fs::remove_file(&path).await;
            }
        }
    }
}

#[tauri::command]
pub(in crate::app) async fn append_daily_log(line: String) -> Result<(), String> {
    let normalized = line.trim();
    if normalized.is_empty() {
        return Ok(());
    }

    let _guard = daily_log_write_lock().lock().await;
    let logs_dir = log_data_dir_async().await?;

    let now = Local::now();
    prune_expired_daily_logs_if_needed(&logs_dir, now.date_naive()).await;
    let file_path = logs_dir.join(format!("{}.log", now.format("%Y-%m-%d")));
    let mut file = tokio::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(&file_path)
        .await
        .map_err(|err| format!("打开日志文件失败: {err}"))?;
    let record = format!("{} {}\n", now.format("%Y-%m-%d %H:%M:%S"), normalized);
    file.write_all(record.as_bytes())
        .await
        .map_err(|err| format!("写入日志文件失败: {err}"))?;

    Ok(())
}
