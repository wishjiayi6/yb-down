use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};

use rusqlite::{params, Connection};

use crate::app::models::DownloadTask;
use super::{
    app_data_dir_async, now_seconds, TASK_SCOPE_COMPLETED, TASK_SCOPE_HISTORY,
    TASK_STATE_DB_BUSY_TIMEOUT, TASK_STATE_DB_FILE_NAME,
};

/// 返回任务状态 SQLite 数据库文件的完整路径。
pub(in crate::app) fn task_state_db_path(base_dir: &Path) -> PathBuf {
    base_dir.join(TASK_STATE_DB_FILE_NAME)
}

/// 构建旧版数据兼容路径。
fn legacy_scope_file_path(base_dir: &Path, scope: &str) -> PathBuf {
    match scope {
        TASK_SCOPE_HISTORY => base_dir.join("history.json"),
        TASK_SCOPE_COMPLETED => base_dir.join("completed_history.json"),
        _ => base_dir.join(format!("{scope}.json")),
    }
}

static INITIALIZED_TASK_DB_PATHS: OnceLock<Mutex<HashSet<PathBuf>>> = OnceLock::new();

/// 打开任务状态数据库并确保所需表结构已初始化（每个路径每进程仅执行一次建表与 WAL 配置）。
pub(in crate::app) fn open_task_state_db(path: &Path) -> Result<Connection, String> {
    let file_existed = path
        .metadata()
        .map(|meta| meta.len() > 0)
        .unwrap_or(false);
    let connection = Connection::open(path).map_err(|err| format!("打开任务数据库失败: {err}"))?;
    connection
        .busy_timeout(TASK_STATE_DB_BUSY_TIMEOUT)
        .map_err(|err| format!("配置任务数据库 busy_timeout 失败: {err}"))?;
    connection
        .execute_batch("PRAGMA synchronous = NORMAL;")
        .map_err(|err| format!("配置任务数据库 synchronous 失败: {err}"))?;

    let normalized_path = path.to_path_buf();
    let initialized_set = INITIALIZED_TASK_DB_PATHS.get_or_init(|| Mutex::new(HashSet::new()));
    let already_initialized = file_existed
        && initialized_set
            .lock()
            .map(|guard| guard.contains(&normalized_path))
            .unwrap_or(false);

    if !already_initialized {
        connection
            .execute_batch(
                "PRAGMA journal_mode = WAL;
                 BEGIN;
                 CREATE TABLE IF NOT EXISTS task_records (
                   scope TEXT NOT NULL,
                   id TEXT NOT NULL,
                   sort_order INTEGER NOT NULL,
                   updated_at INTEGER NOT NULL,
                   task_json TEXT NOT NULL,
                   PRIMARY KEY(scope, id)
                 );
                 CREATE INDEX IF NOT EXISTS idx_task_records_scope_sort
                   ON task_records(scope, sort_order);
                 COMMIT;",
            )
            .map_err(|err| format!("初始化任务数据库失败: {err}"))?;
        if let Ok(mut guard) = initialized_set.lock() {
            guard.insert(normalized_path);
        }
    }
    Ok(connection)
}

/// 从 SQLite 数据库读取指定作用域下的任务记录。
pub(in crate::app) fn load_task_records_from_db_sync(
    path: &Path,
    scope: &str,
) -> Result<Vec<DownloadTask>, String> {
    let connection = open_task_state_db(path)?;
    let mut statement = connection
        .prepare("SELECT task_json FROM task_records WHERE scope = ?1 ORDER BY sort_order ASC")
        .map_err(|err| format!("查询任务数据库失败: {err}"))?;
    let rows = statement
        .query_map(params![scope], |row| row.get::<_, String>(0))
        .map_err(|err| format!("读取任务数据库失败: {err}"))?;

    let mut tasks = Vec::new();
    for row in rows {
        let task_json = row.map_err(|err| format!("读取任务记录失败: {err}"))?;
        match serde_json::from_str::<DownloadTask>(&task_json) {
            Ok(task) => tasks.push(task),
            Err(err) => {
                eprintln!("[task_db] skipping corrupted task_json in scope={scope}: {err}");
            }
        }
    }
    Ok(tasks)
}

/// 全量替换写入指定作用域的任务记录。
pub(in crate::app) fn save_task_records_to_db_sync(
    path: &Path,
    scope: &str,
    tasks: &[DownloadTask],
) -> Result<(), String> {
    let mut connection = open_task_state_db(path)?;
    let transaction = connection
        .transaction()
        .map_err(|err| format!("创建任务数据库事务失败: {err}"))?;
    transaction
        .execute("DELETE FROM task_records WHERE scope = ?1", params![scope])
        .map_err(|err| format!("清理旧任务记录失败: {err}"))?;

    let mut statement = transaction
        .prepare(
            "INSERT INTO task_records (scope, id, sort_order, updated_at, task_json)
             VALUES (?1, ?2, ?3, ?4, ?5)",
        )
        .map_err(|err| format!("准备写入任务记录失败: {err}"))?;

    let updated_at = now_seconds() as i64;
    for (index, task) in tasks.iter().enumerate() {
        let task_json =
            serde_json::to_string(task).map_err(|err| format!("序列化任务记录失败: {err}"))?;
        statement
            .execute(params![scope, task.id, index as i64, updated_at, task_json])
            .map_err(|err| format!("写入任务记录失败: {err}"))?;
    }
    drop(statement);
    transaction
        .commit()
        .map_err(|err| format!("提交任务数据库事务失败: {err}"))?;
    Ok(())
}

/// 批量 upsert 指定作用域的任务记录。
pub(super) fn upsert_task_records_to_db_sync(
    path: &Path,
    scope: &str,
    tasks: &[(i64, DownloadTask)],
) -> Result<(), String> {
    if tasks.is_empty() {
        return Ok(());
    }

    let mut connection = open_task_state_db(path)?;
    let transaction = connection
        .transaction()
        .map_err(|err| format!("创建任务数据库事务失败: {err}"))?;
    let mut statement = transaction
        .prepare(
            "INSERT INTO task_records (scope, id, sort_order, updated_at, task_json)
             VALUES (?1, ?2, ?3, ?4, ?5)
             ON CONFLICT(scope, id) DO UPDATE SET
               updated_at = excluded.updated_at,
               task_json = excluded.task_json",
        )
        .map_err(|err| format!("准备写入任务记录失败: {err}"))?;

    let updated_at = now_seconds() as i64;
    for (sort_order, task) in tasks {
        let task_json =
            serde_json::to_string(task).map_err(|err| format!("序列化任务记录失败: {err}"))?;
        statement
            .execute(params![scope, task.id, sort_order, updated_at, task_json])
            .map_err(|err| format!("写入任务记录失败: {err}"))?;
    }
    drop(statement);
    transaction
        .commit()
        .map_err(|err| format!("提交任务数据库事务失败: {err}"))?;
    Ok(())
}

/// 在指定作用域最前面插入一条任务记录（利用索引取 `MIN(sort_order) - 1`，避免 O(N) 全表更新）。
pub(in crate::app) fn prepend_task_record_to_db_sync(
    path: &Path,
    scope: &str,
    task: &DownloadTask,
) -> Result<(), String> {
    let mut connection = open_task_state_db(path)?;
    let transaction = connection
        .transaction()
        .map_err(|err| format!("创建任务数据库事务失败: {err}"))?;
    let next_sort_order: i64 = transaction
        .query_row(
            "SELECT COALESCE(MIN(sort_order), 0) - 1 FROM task_records WHERE scope = ?1",
            params![scope],
            |row| row.get(0),
        )
        .map_err(|err| format!("查询任务最小顺序失败: {err}"))?;

    let task_json =
        serde_json::to_string(task).map_err(|err| format!("序列化任务记录失败: {err}"))?;
    transaction
        .execute(
            "INSERT INTO task_records (scope, id, sort_order, updated_at, task_json)
             VALUES (?1, ?2, ?3, ?4, ?5)
             ON CONFLICT(scope, id) DO UPDATE SET
               sort_order = excluded.sort_order,
               updated_at = excluded.updated_at,
               task_json = excluded.task_json",
            params![scope, task.id, next_sort_order, now_seconds() as i64, task_json],
        )
        .map_err(|err| format!("写入任务记录失败: {err}"))?;
    transaction
        .commit()
        .map_err(|err| format!("提交任务数据库事务失败: {err}"))?;
    Ok(())
}

/// 删除指定作用域下的单条任务记录。
pub(super) fn delete_task_record_from_db_sync(
    path: &Path,
    scope: &str,
    id: &str,
) -> Result<(), String> {
    let connection = open_task_state_db(path)?;
    connection
        .execute(
            "DELETE FROM task_records WHERE scope = ?1 AND id = ?2",
            params![scope, id],
        )
        .map_err(|err| format!("删除任务记录失败: {err}"))?;
    Ok(())
}

/// 异步从 SQLite 数据库读取指定作用域下的任务记录。
pub(super) async fn load_task_records_from_db_async(
    scope: &str,
) -> Result<Vec<DownloadTask>, String> {
    let base_dir = app_data_dir_async().await?;
    let db_path = task_state_db_path(&base_dir);
    let scope = scope.to_string();
    tauri::async_runtime::spawn_blocking(move || load_task_records_from_db_sync(&db_path, &scope))
        .await
        .map_err(|err| format!("读取任务数据库线程失败: {err}"))?
}

/// 异步全量保存指定作用域的任务记录。
pub(super) async fn save_task_records_to_db_async(
    scope: &str,
    tasks: &[DownloadTask],
) -> Result<(), String> {
    let base_dir = app_data_dir_async().await?;
    let db_path = task_state_db_path(&base_dir);
    let scope = scope.to_string();
    let snapshot = tasks.to_vec();
    tauri::async_runtime::spawn_blocking(move || {
        save_task_records_to_db_sync(&db_path, &scope, &snapshot)
    })
    .await
    .map_err(|err| format!("写入任务数据库线程失败: {err}"))?
}

/// 异步批量 upsert 指定作用域的任务记录。
pub(super) async fn upsert_task_records_to_db_async(
    scope: &str,
    tasks: &[(i64, DownloadTask)],
) -> Result<(), String> {
    if tasks.is_empty() {
        return Ok(());
    }

    let base_dir = app_data_dir_async().await?;
    let db_path = task_state_db_path(&base_dir);
    let scope = scope.to_string();
    let snapshot = tasks.to_vec();
    tauri::async_runtime::spawn_blocking(move || {
        upsert_task_records_to_db_sync(&db_path, &scope, &snapshot)
    })
    .await
    .map_err(|err| format!("写入任务数据库线程失败: {err}"))?
}

/// 异步在目标作用域前部插入任务记录。
pub(in crate::app) async fn prepend_task_record_to_db_async(
    scope: &str,
    task: &DownloadTask,
) -> Result<(), String> {
    let base_dir = app_data_dir_async().await?;
    let db_path = task_state_db_path(&base_dir);
    let scope = scope.to_string();
    let task = task.clone();
    tauri::async_runtime::spawn_blocking(move || {
        prepend_task_record_to_db_sync(&db_path, &scope, &task)
    })
    .await
    .map_err(|err| format!("写入任务数据库线程失败: {err}"))?
}

/// 异步删除目标作用域的单条任务记录。
pub(in crate::app) async fn delete_task_record_from_db_async(
    scope: &str,
    id: &str,
) -> Result<(), String> {
    let base_dir = app_data_dir_async().await?;
    let db_path = task_state_db_path(&base_dir);
    let scope = scope.to_string();
    let id = id.to_string();
    tauri::async_runtime::spawn_blocking(move || {
        delete_task_record_from_db_sync(&db_path, &scope, &id)
    })
    .await
    .map_err(|err| format!("删除任务数据库线程失败: {err}"))?
}

/// 按 ID 从 SQLite 读取单条任务记录（用于内存缓存未命中时的回查）。
pub(in crate::app) async fn load_task_record_from_db_async(
    scope: &str,
    id: &str,
) -> Result<Option<DownloadTask>, String> {
    let base_dir = app_data_dir_async().await?;
    let db_path = task_state_db_path(&base_dir);
    let scope = scope.to_string();
    let id = id.to_string();
    tauri::async_runtime::spawn_blocking(move || -> Result<Option<DownloadTask>, String> {
        let connection = open_task_state_db(&db_path)?;
        let mut stmt = connection
            .prepare("SELECT task_json FROM task_records WHERE scope = ?1 AND id = ?2 LIMIT 1")
            .map_err(|err| format!("查询任务记录失败: {err}"))?;
        let mut rows = stmt
            .query(params![scope, id])
            .map_err(|err| format!("读取任务记录失败: {err}"))?;
        if let Some(row) = rows
            .next()
            .map_err(|err| format!("遍历任务记录失败: {err}"))?
        {
            let task_json: String = row
                .get(0)
                .map_err(|err| format!("提取任务记录 JSON 失败: {err}"))?;
            let task = serde_json::from_str::<DownloadTask>(&task_json)
                .map_err(|err| format!("反序列化任务记录失败: {err}"))?;
            return Ok(Some(task));
        }
        Ok(None)
    })
    .await
    .map_err(|err| format!("查询任务数据库线程失败: {err}"))?
}

/// 在单个事务中批量删除指定作用域下的一组任务 ID。
pub(in crate::app) async fn delete_task_records_by_ids_from_db_async(
    scope: &str,
    ids: &[String],
) -> Result<u64, String> {
    if ids.is_empty() {
        return Ok(0);
    }
    let base_dir = app_data_dir_async().await?;
    let db_path = task_state_db_path(&base_dir);
    let scope = scope.to_string();
    let ids = ids.to_vec();
    tauri::async_runtime::spawn_blocking(move || -> Result<u64, String> {
        let mut connection = open_task_state_db(&db_path)?;
        let transaction = connection
            .transaction()
            .map_err(|err| format!("开启批量删除事务失败: {err}"))?;
        let mut removed = 0u64;
        {
            let sql = if scope == TASK_SCOPE_HISTORY {
                "DELETE FROM task_records WHERE scope = ?1 AND id = ?2 AND COALESCE(json_extract(task_json, '$.status'), '') NOT IN ('idle', 'running', 'paused')"
            } else {
                "DELETE FROM task_records WHERE scope = ?1 AND id = ?2"
            };
            let mut stmt = transaction
                .prepare(sql)
                .map_err(|err| format!("预编译批量删除语句失败: {err}"))?;
            for id in &ids {
                removed += stmt
                    .execute(params![&scope, id])
                    .map_err(|err| format!("批量删除任务记录失败: {err}"))?
                    as u64;
            }
        }
        transaction
            .commit()
            .map_err(|err| format!("提交批量删除事务失败: {err}"))?;
        Ok(removed)
    })
    .await
    .map_err(|err| format!("批量删除任务数据库线程失败: {err}"))?
}

/// 在单个事务中按状态集合删除历史作用域记录。
pub(in crate::app) async fn delete_history_records_by_status_from_db_async(
    statuses: &[&str],
) -> Result<u64, String> {
    if statuses.is_empty() {
        return Ok(0);
    }
    let base_dir = app_data_dir_async().await?;
    let db_path = task_state_db_path(&base_dir);
    let statuses = statuses
        .iter()
        .map(|s| (*s).to_string())
        .collect::<Vec<_>>();
    tauri::async_runtime::spawn_blocking(move || -> Result<u64, String> {
        let connection = open_task_state_db(&db_path)?;
        let placeholders = statuses.iter().map(|_| "?").collect::<Vec<_>>().join(", ");
        let sql = format!(
            "DELETE FROM task_records WHERE scope = ? AND COALESCE(json_extract(task_json, '$.status'), '') IN ({placeholders})"
        );
        let mut values: Vec<rusqlite::types::Value> =
            Vec::with_capacity(statuses.len() + 1);
        values.push(rusqlite::types::Value::Text(TASK_SCOPE_HISTORY.to_string()));
        for status in statuses {
            values.push(rusqlite::types::Value::Text(status));
        }
        let params_ref = values
            .iter()
            .map(|value| value as &dyn rusqlite::ToSql)
            .collect::<Vec<_>>();
        let removed = connection
            .execute(&sql, params_ref.as_slice())
            .map_err(|err| format!("按状态清理历史记录失败: {err}"))? as u64;
        Ok(removed)
    })
    .await
    .map_err(|err| format!("按状态清理历史数据库线程失败: {err}"))?
}

/// 删除历史作用域中所有非活跃记录（与分页查询保持一致的排除口径，覆盖所有非 idle/running/paused 记录）。
pub(in crate::app) async fn delete_non_active_history_records_from_db_async() -> Result<u64, String>
{
    let base_dir = app_data_dir_async().await?;
    let db_path = task_state_db_path(&base_dir);
    tauri::async_runtime::spawn_blocking(move || -> Result<u64, String> {
        let connection = open_task_state_db(&db_path)?;
        let removed = connection
            .execute(
                "DELETE FROM task_records WHERE scope = ?1 AND COALESCE(json_extract(task_json, '$.status'), '') NOT IN ('idle', 'running', 'paused')",
                params![TASK_SCOPE_HISTORY],
            )
            .map_err(|err| format!("清空非活跃历史记录失败: {err}"))? as u64;
        Ok(removed)
    })
    .await
    .map_err(|err| format!("清空非活跃历史数据库线程失败: {err}"))?
}

/// 从旧版 JSON 文件读取指定作用域下的任务记录。
pub(super) async fn load_legacy_task_records_async(scope: &str) -> Vec<DownloadTask> {
    let base_dir = match app_data_dir_async().await {
        Ok(path) => path,
        Err(_) => return Vec::new(),
    };
    let path = legacy_scope_file_path(&base_dir, scope);
    let content = match tokio::fs::read_to_string(&path).await {
        Ok(content) => content,
        Err(_) => return Vec::new(),
    };
    serde_json::from_str(&content).unwrap_or_default()
}

/// 标记旧版 JSON 文件已完成迁移（重命名为 `.migrated.bak`），避免用户清空历史后重启再次导入。
pub(super) async fn mark_legacy_task_records_migrated_async(scope: &str) {
    let Ok(base_dir) = app_data_dir_async().await else {
        return;
    };
    let path = legacy_scope_file_path(&base_dir, scope);
    let mut backup_os = path.as_os_str().to_os_string();
    backup_os.push(".migrated.bak");
    let backup_path = std::path::PathBuf::from(backup_os);
    if tokio::fs::rename(&path, &backup_path).await.is_err() {
        let _ = tokio::fs::remove_file(&path).await;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use uuid::Uuid;

    fn temp_db_path(label: &str) -> PathBuf {
        std::env::temp_dir().join(format!("yb_down_task_db_{label}_{}.sqlite", Uuid::new_v4()))
    }

    fn sample_task(id: &str, status: &str, title: &str) -> DownloadTask {
        DownloadTask {
            id: id.to_string(),
            url: format!("https://www.bilibili.com/video/{id}"),
            output_dir: "D:/Downloads".to_string(),
            status: status.to_string(),
            progress: if status == "finished" { 100.0 } else { 25.0 },
            title: Some(title.to_string()),
            ..Default::default()
        }
    }

    #[test]
    fn save_load_upsert_prepend_and_delete_preserve_order_and_scope_isolation() {
        let db_path = temp_db_path("crud");
        let t1 = sample_task("BV1", "finished", "Video 1");
        let t2 = sample_task("BV2", "failed", "Video 2");
        let t3 = sample_task("BV3", "running", "Video 3");

        save_task_records_to_db_sync(&db_path, TASK_SCOPE_HISTORY, &[t1.clone(), t2.clone()])
            .expect("save history");
        save_task_records_to_db_sync(&db_path, TASK_SCOPE_COMPLETED, &[t1.clone()])
            .expect("save completed");

        let loaded_history =
            load_task_records_from_db_sync(&db_path, TASK_SCOPE_HISTORY).expect("load history");
        assert_eq!(loaded_history.len(), 2);
        assert_eq!(loaded_history[0].id, "BV1");
        assert_eq!(loaded_history[1].id, "BV2");

        // Prepend shifts existing sort orders and puts BV3 at index 0
        prepend_task_record_to_db_sync(&db_path, TASK_SCOPE_HISTORY, &t3).expect("prepend");
        let after_prepend =
            load_task_records_from_db_sync(&db_path, TASK_SCOPE_HISTORY).expect("load after prepend");
        assert_eq!(
            after_prepend.iter().map(|t| t.id.as_str()).collect::<Vec<_>>(),
            vec!["BV3", "BV1", "BV2"]
        );

        // Upsert updates existing record without removing others or breaking prepended order
        let mut t2_updated = t2.clone();
        t2_updated.status = "finished".to_string();
        upsert_task_records_to_db_sync(&db_path, TASK_SCOPE_HISTORY, &[(2, t2_updated)])
            .expect("upsert");
        let after_upsert =
            load_task_records_from_db_sync(&db_path, TASK_SCOPE_HISTORY).expect("load after upsert");
        assert_eq!(
            after_upsert.iter().map(|t| t.id.as_str()).collect::<Vec<_>>(),
            vec!["BV3", "BV1", "BV2"]
        );
        assert_eq!(after_upsert[2].status, "finished");

        // Updating prepended head item in-place keeps it at the front
        let mut t3_updated = t3.clone();
        t3_updated.status = "finished".to_string();
        upsert_task_records_to_db_sync(&db_path, TASK_SCOPE_HISTORY, &[(0, t3_updated)])
            .expect("upsert head");
        let after_head_upsert = load_task_records_from_db_sync(&db_path, TASK_SCOPE_HISTORY)
            .expect("load after head upsert");
        assert_eq!(
            after_head_upsert.iter().map(|t| t.id.as_str()).collect::<Vec<_>>(),
            vec!["BV3", "BV1", "BV2"]
        );
        assert_eq!(after_head_upsert[0].status, "finished");

        // Delete from history does not affect completed scope
        delete_task_record_from_db_sync(&db_path, TASK_SCOPE_HISTORY, "BV1").expect("delete");
        let remaining_history =
            load_task_records_from_db_sync(&db_path, TASK_SCOPE_HISTORY).expect("load remaining");
        assert_eq!(
            remaining_history.iter().map(|t| t.id.as_str()).collect::<Vec<_>>(),
            vec!["BV3", "BV2"]
        );
        let completed =
            load_task_records_from_db_sync(&db_path, TASK_SCOPE_COMPLETED).expect("load completed");
        assert_eq!(completed.len(), 1);
        assert_eq!(completed[0].id, "BV1");

        let _ = std::fs::remove_file(&db_path);
        let _ = std::fs::remove_file(db_path.with_extension("sqlite-wal"));
        let _ = std::fs::remove_file(db_path.with_extension("sqlite-shm"));

        // Re-opening after deletion must re-initialize schema cleanly
        let recreated =
            load_task_records_from_db_sync(&db_path, TASK_SCOPE_HISTORY).expect("recreate db");
        assert!(recreated.is_empty());

        let _ = std::fs::remove_file(&db_path);
        let _ = std::fs::remove_file(db_path.with_extension("sqlite-wal"));
        let _ = std::fs::remove_file(db_path.with_extension("sqlite-shm"));
    }

    #[test]
    fn load_skips_corrupted_json_rows_and_sets_synchronous_normal() {
        let db_path = temp_db_path("corrupted_row");
        let valid = sample_task("BV_OK", "finished", "Valid Video");
        save_task_records_to_db_sync(&db_path, TASK_SCOPE_HISTORY, &[valid]).expect("save valid");

        // Re-open connection and verify per-connection PRAGMA synchronous = NORMAL (1)
        let conn = open_task_state_db(&db_path).expect("reopen db");
        let sync_mode: i64 = conn
            .query_row("PRAGMA synchronous;", [], |row| row.get(0))
            .expect("query synchronous");
        assert_eq!(sync_mode, 1, "expected PRAGMA synchronous = NORMAL (1)");

        // Inject a corrupted JSON row directly into task_records
        conn.execute(
            "INSERT INTO task_records (scope, id, sort_order, updated_at, task_json) VALUES (?1, ?2, ?3, ?4, ?5)",
            params![TASK_SCOPE_HISTORY, "BV_BAD", 1_i64, 1_i64, "{not-valid-json"],
        )
        .expect("insert bad row");
        drop(conn);

        let loaded = load_task_records_from_db_sync(&db_path, TASK_SCOPE_HISTORY)
            .expect("load should skip corrupted row");
        assert_eq!(loaded.len(), 1);
        assert_eq!(loaded[0].id, "BV_OK");

        let _ = std::fs::remove_file(&db_path);
        let _ = std::fs::remove_file(db_path.with_extension("sqlite-wal"));
        let _ = std::fs::remove_file(db_path.with_extension("sqlite-shm"));
    }

    #[test]
    fn prepend_existing_id_moves_to_front_without_duplicates_and_empty_upsert_noop() {
        let db_path = temp_db_path("prepend_conflict");
        let t1 = sample_task("T1", "finished", "First");
        let t2 = sample_task("T2", "finished", "Second");
        save_task_records_to_db_sync(&db_path, TASK_SCOPE_COMPLETED, &[t1.clone(), t2.clone()])
            .expect("save initial");

        upsert_task_records_to_db_sync(&db_path, TASK_SCOPE_COMPLETED, &[]).expect("empty upsert");

        let mut updated_t2 = t2.clone();
        updated_t2.title = Some("Second Updated".to_string());
        prepend_task_record_to_db_sync(&db_path, TASK_SCOPE_COMPLETED, &updated_t2)
            .expect("prepend existing");

        let loaded =
            load_task_records_from_db_sync(&db_path, TASK_SCOPE_COMPLETED).expect("reload");
        assert_eq!(loaded.len(), 2);
        assert_eq!(loaded[0].id, "T2");
        assert_eq!(loaded[0].title.as_deref(), Some("Second Updated"));
        assert_eq!(loaded[1].id, "T1");

        let _ = std::fs::remove_file(&db_path);
        let _ = std::fs::remove_file(db_path.with_extension("sqlite-wal"));
        let _ = std::fs::remove_file(db_path.with_extension("sqlite-shm"));
    }
}
