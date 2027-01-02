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
            *last = today_key.clone();
            true
        }
    };
    if !should_prune {
        return;
    }

    let cutoff = today - chrono::Duration::days(DAILY_LOG_RETENTION_DAYS);
    let Ok(mut entries) = tokio::fs::read_dir(logs_dir).await else {
        // 读取失败时回退今日标记，避免瞬时 I/O 错误导致当天跳过清理。
        if let Ok(mut last) = LAST_DAILY_LOG_PRUNE_DATE
            .get_or_init(|| std::sync::Mutex::new(String::new()))
            .lock()
        {
            if *last == today_key {
                last.clear();
            }
        }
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

async fn clear_daily_log_files_in_dir(logs_dir: &Path, today_file_name: &str) -> Result<u32, String> {
    let mut cleared_count: u32 = 0;
    let Ok(mut entries) = tokio::fs::read_dir(logs_dir).await else {
        return Ok(0);
    };

    while let Some(entry) = entries
        .next_entry()
        .await
        .map_err(|err| format!("读取日志目录失败: {err}"))?
    {
        let path = entry.path();
        if path.extension().and_then(|ext| ext.to_str()) != Some("log") {
            continue;
        }
        let file_name = path
            .file_name()
            .and_then(|name| name.to_str())
            .unwrap_or_default();
        if file_name == today_file_name {
            tokio::fs::write(&path, b"")
                .await
                .map_err(|err| format!("清空当天日志文件失败: {err}"))?;
            cleared_count += 1;
        } else {
            tokio::fs::remove_file(&path)
                .await
                .map_err(|err| format!("删除历史日志文件失败: {err}"))?;
            cleared_count += 1;
        }
    }

    Ok(cleared_count)
}

#[tauri::command]
pub(in crate::app) async fn clear_daily_log_files() -> Result<u32, String> {
    let _guard = daily_log_write_lock().lock().await;
    let logs_dir = log_data_dir_async().await?;
    let today_file_name = format!("{}.log", Local::now().format("%Y-%m-%d"));
    clear_daily_log_files_in_dir(&logs_dir, &today_file_name).await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clear_daily_log_files_truncates_today_and_removes_other_logs() {
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .expect("rt");
        rt.block_on(async {
            let dir = std::env::temp_dir().join(format!(
                "yb_clear_logs_test_{}_{}",
                std::process::id(),
                std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .unwrap()
                    .as_nanos()
            ));
            let _ = tokio::fs::create_dir_all(&dir).await;
            let today_log = dir.join("2027-01-01.log");
            let old_log = dir.join("2026-12-31.log");
            let other_file = dir.join("readme.txt");
            tokio::fs::write(&today_log, b"today line\n").await.unwrap();
            tokio::fs::write(&old_log, b"old line\n").await.unwrap();
            tokio::fs::write(&other_file, b"keep me").await.unwrap();

            let cleared = clear_daily_log_files_in_dir(&dir, "2027-01-01.log")
                .await
                .unwrap();

            assert_eq!(cleared, 2);
            assert!(today_log.exists());
            assert_eq!(tokio::fs::read(&today_log).await.unwrap(), b"");
            assert!(!old_log.exists());
            assert!(other_file.exists());

            let _ = tokio::fs::remove_dir_all(&dir).await;
        });
    }

    #[test]
    fn prune_expired_daily_logs_removes_old_log_files_and_keeps_recent_and_non_log() {
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .expect("rt");
        rt.block_on(async {
            let dir = std::env::temp_dir().join(format!(
                "yb_daily_logs_test_{}_{}",
                std::process::id(),
                std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .unwrap()
                    .as_nanos()
            ));
            let _ = tokio::fs::create_dir_all(&dir).await;
            let today = chrono::NaiveDate::from_ymd_opt(2026, 12, 27).unwrap();
            let old_log = dir.join("2026-10-01.log");
            let recent_log = dir.join("2026-12-20.log");
            let non_log = dir.join("2026-01-01.txt");
            let named_log = dir.join("debug.log");
            for p in [&old_log, &recent_log, &non_log, &named_log] {
                tokio::fs::write(p, b"entry").await.unwrap();
            }

            // Force prune run for deterministic test date
            if let Some(m) = LAST_DAILY_LOG_PRUNE_DATE.get() {
                if let Ok(mut guard) = m.lock() {
                    guard.clear();
                }
            }
            prune_expired_daily_logs_if_needed(&dir, today).await;

            assert!(!old_log.exists());
            assert!(recent_log.exists());
            assert!(non_log.exists());
            assert!(named_log.exists());

            let _ = tokio::fs::remove_dir_all(&dir).await;
        });
    }
}
