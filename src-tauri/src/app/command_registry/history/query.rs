use std::collections::HashMap;

use chrono::{Local, TimeZone};
use rusqlite::{types::Value, ToSql};
use serde::{Deserialize, Serialize};

use crate::app::models::DownloadTask;
use crate::app::runtime::{
    app_data_dir_async, open_task_state_db, task_state_db_path, TASK_SCOPE_HISTORY,
};

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(in crate::app::command_registry) struct HistoryPageRequest {
    #[serde(default)]
    pub(super) page: Option<usize>,
    #[serde(default)]
    pub(super) page_size: Option<usize>,
    #[serde(default)]
    pub(super) keyword: Option<String>,
    #[serde(default)]
    pub(super) date: Option<String>,
    #[serde(default)]
    pub(super) status: Option<String>,
    #[serde(default)]
    pub(super) platform: Option<String>,
    #[serde(default)]
    pub(super) sort_by: Option<String>,
}

#[derive(Debug, Default, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub(in crate::app::command_registry) struct HistoryDaySummary {
    pub(super) total: usize,
    pub(super) youtube: usize,
    pub(super) bilibili: usize,
}

#[derive(Debug, Default, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub(in crate::app::command_registry) struct HistoryCleanupCounts {
    pub(super) all: usize,
    pub(super) completed: usize,
    pub(super) failed: usize,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub(in crate::app::command_registry) struct HistoryPageResponse {
    pub(super) items: Vec<DownloadTask>,
    pub(super) total: usize,
    pub(super) page: usize,
    pub(super) page_size: usize,
    pub(super) day_summaries: HashMap<String, HistoryDaySummary>,
    pub(super) cleanup_counts: HistoryCleanupCounts,
}

/// 根据历史任务切片统计按天汇总与清理数量（用于内存回退分支）。
pub(super) fn compute_history_day_summaries(
    tasks: &[DownloadTask],
) -> HashMap<String, HistoryDaySummary> {
    let mut map: HashMap<String, HistoryDaySummary> = HashMap::new();
    for task in tasks {
        let day_key = history_task_date_label(task);
        let entry = map.entry(day_key).or_default();
        entry.total += 1;
        match history_task_platform(task) {
            "youtube" => entry.youtube += 1,
            "bilibili" => entry.bilibili += 1,
            _ => {}
        }
    }
    map
}

/// 统计全量非运行中历史任务的清理数量（用于内存回退分支）。
pub(super) fn compute_history_cleanup_counts(tasks: &[DownloadTask]) -> HistoryCleanupCounts {
    let mut counts = HistoryCleanupCounts {
        all: tasks.len(),
        completed: 0,
        failed: 0,
    };
    for task in tasks {
        match task.status.as_str() {
            "finished" => counts.completed += 1,
            "failed" | "cancelled" => counts.failed += 1,
            _ => {}
        }
    }
    counts
}

/// 处理历史记录相关的计算逻辑。
pub(super) fn history_task_platform(task: &DownloadTask) -> &'static str {
    let normalized = task.url.trim().to_ascii_lowercase();
    if normalized.contains("youtube.com")
        || normalized.contains("youtu.be")
        || normalized.contains("m.youtube.com")
        || normalized.contains("music.youtube.com")
    {
        return "youtube";
    }
    if normalized.contains("bilibili.com") || normalized.contains("b23.tv") {
        return "bilibili";
    }
    "other"
}

/// 规范化对应输入、路径或结果。
pub(super) fn normalize_history_timestamp_millis(task: &DownloadTask) -> Option<i64> {
    if let Some(value) = task
        .finished_at
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
    {
        if value.chars().all(|ch| ch.is_ascii_digit()) {
            let numeric = value.parse::<i64>().ok()?;
            return Some(if numeric < 1_000_000_000_000 {
                numeric * 1000
            } else {
                numeric
            });
        }

        if let Ok(parsed) = chrono::DateTime::parse_from_rfc3339(value) {
            return Some(parsed.timestamp_millis());
        }

        for pattern in ["%Y/%m/%d %H:%M:%S", "%Y-%m-%d %H:%M:%S"] {
            if let Ok(parsed) = chrono::NaiveDateTime::parse_from_str(value, pattern) {
                if let Some(local) = Local.from_local_datetime(&parsed).single() {
                    return Some(local.timestamp_millis());
                }
            }
        }
    }

    task.started_at.map(|value| {
        let value = value as i64;
        if value < 1_000_000_000_000 {
            value * 1000
        } else {
            value
        }
    })
}

/// 处理历史记录相关的计算逻辑。
pub(super) fn history_task_date_label(task: &DownloadTask) -> String {
    normalize_history_timestamp_millis(task)
        .and_then(|value| Local.timestamp_millis_opt(value).single())
        .map(|value| value.format("%Y-%m-%d").to_string())
        .unwrap_or_default()
}

/// 处理历史记录相关的计算逻辑。
pub(super) fn history_task_matches_keyword(task: &DownloadTask, keyword: &str) -> bool {
    let keyword = keyword.trim().to_ascii_lowercase();
    if keyword.is_empty() {
        return true;
    }

    [
        task.title.as_deref(),
        Some(task.url.as_str()),
        Some(task.output_dir.as_str()),
        task.last_message.as_deref(),
        task.last_error_message.as_deref(),
    ]
    .into_iter()
    .flatten()
    .any(|value| value.to_ascii_lowercase().contains(&keyword))
}

/// 处理 `filter_history_items` 的相关逻辑。
pub(super) fn filter_history_items(tasks: &[DownloadTask], request: &HistoryPageRequest) -> Vec<DownloadTask> {
    let keyword = request
        .keyword
        .as_deref()
        .map(str::trim)
        .unwrap_or_default();
    let date = request.date.as_deref().map(str::trim).unwrap_or_default();
    let status = request.status.as_deref().map(str::trim).unwrap_or("all");
    let platform = request.platform.as_deref().map(str::trim).unwrap_or("all");

    tasks
        .iter()
        .filter(|task| date.is_empty() || history_task_date_label(task) == date)
        .filter(|task| status == "all" || task.status == status)
        .filter(|task| platform == "all" || history_task_platform(task) == platform)
        .filter(|task| history_task_matches_keyword(task, keyword))
        .cloned()
        .collect()
}

/// 处理 `sort_history_items` 的相关逻辑。
pub(super) fn sort_history_items(tasks: &mut [DownloadTask], request: &HistoryPageRequest) {
    let sort_by = request
        .sort_by
        .as_deref()
        .map(str::trim)
        .unwrap_or("newest");
    tasks.sort_by(|left, right| {
        if sort_by == "title" {
            return left
                .title
                .as_deref()
                .unwrap_or(left.url.as_str())
                .to_ascii_lowercase()
                .cmp(
                    &right
                        .title
                        .as_deref()
                        .unwrap_or(right.url.as_str())
                        .to_ascii_lowercase(),
                );
        }

        if sort_by == "oldest" {
            normalize_history_timestamp_millis(left)
                .unwrap_or_default()
                .cmp(&normalize_history_timestamp_millis(right).unwrap_or_default())
        } else {
            normalize_history_timestamp_millis(right)
                .unwrap_or_default()
                .cmp(&normalize_history_timestamp_millis(left).unwrap_or_default())
        }
    });
}

/// 转义 SQLite `LIKE` 通配符（`\`、`%`、`_`），配合 `ESCAPE '\'` 使用。
pub(super) fn escape_sqlite_like_pattern(keyword: &str) -> String {
    let mut escaped = String::with_capacity(keyword.len() + 4);
    for ch in keyword.chars() {
        match ch {
            '\\' | '%' | '_' => {
                escaped.push('\\');
                escaped.push(ch);
            }
            _ => escaped.push(ch),
        }
    }
    escaped
}

/// 处理历史记录相关的计算逻辑。
pub(super) fn history_timestamp_sql_expr() -> &'static str {
    "COALESCE(
        CASE
            WHEN TRIM(COALESCE(json_extract(task_json, '$.finishedAt'), '')) NOT GLOB '*[^0-9]*'
                 AND TRIM(COALESCE(json_extract(task_json, '$.finishedAt'), '')) <> ''
            THEN CASE
                WHEN CAST(TRIM(json_extract(task_json, '$.finishedAt')) AS INTEGER) < 1000000000000
                THEN CAST(TRIM(json_extract(task_json, '$.finishedAt')) AS INTEGER) * 1000
                ELSE CAST(TRIM(json_extract(task_json, '$.finishedAt')) AS INTEGER)
            END
            WHEN INSTR(TRIM(COALESCE(json_extract(task_json, '$.finishedAt'), '')), 'T') > 0
            THEN CAST(strftime('%s', TRIM(json_extract(task_json, '$.finishedAt'))) AS INTEGER) * 1000
            WHEN INSTR(TRIM(COALESCE(json_extract(task_json, '$.finishedAt'), '')), '/') > 0
            THEN CAST(strftime('%s', REPLACE(TRIM(json_extract(task_json, '$.finishedAt')), '/', '-'), 'utc') AS INTEGER) * 1000
            WHEN INSTR(TRIM(COALESCE(json_extract(task_json, '$.finishedAt'), '')), '-') > 0
                 AND INSTR(TRIM(COALESCE(json_extract(task_json, '$.finishedAt'), '')), ':') > 0
            THEN CAST(strftime('%s', TRIM(json_extract(task_json, '$.finishedAt')), 'utc') AS INTEGER) * 1000
            ELSE NULL
        END,
        CASE
            WHEN json_extract(task_json, '$.startedAt') IS NOT NULL
            THEN CASE
                WHEN CAST(json_extract(task_json, '$.startedAt') AS INTEGER) < 1000000000000
                THEN CAST(json_extract(task_json, '$.startedAt') AS INTEGER) * 1000
                ELSE CAST(json_extract(task_json, '$.startedAt') AS INTEGER)
            END
            ELSE 0
        END
    )"
}

/// 构建历史记录分页sortclause。
pub(super) fn build_history_page_sort_clause(sort_by: &str) -> &'static str {
    match sort_by {
        "title" => "LOWER(COALESCE(json_extract(task_json, '$.title'), json_extract(task_json, '$.url'), '')) ASC, sort_order ASC",
        "oldest" => "COALESCE(0, 0) ASC",
        _ => "COALESCE(0, 0) DESC",
    }
}

/// 构建历史记录分页sqlfilters。
pub(super) fn build_history_page_sql_filters(request: &HistoryPageRequest) -> (String, Vec<Value>, bool) {
    let keyword = request
        .keyword
        .as_deref()
        .map(str::trim)
        .unwrap_or_default();
    let date = request.date.as_deref().map(str::trim).unwrap_or_default();
    let status = request.status.as_deref().map(str::trim).unwrap_or("all");
    let platform = request.platform.as_deref().map(str::trim).unwrap_or("all");

    let mut clauses = vec![
        "scope = ?".to_string(),
        "COALESCE(json_extract(task_json, '$.status'), '') NOT IN ('idle', 'running', 'paused')"
            .to_string(),
    ];
    let mut values = vec![Value::Text(TASK_SCOPE_HISTORY.to_string())];

    if status != "all" && !status.is_empty() {
        clauses.push("COALESCE(json_extract(task_json, '$.status'), '') = ?".to_string());
        values.push(Value::Text(status.to_string()));
    }

    if !date.is_empty() {
        clauses.push(format!(
            "strftime('%Y-%m-%d', ({} / 1000), 'unixepoch', 'localtime') = ?",
            history_timestamp_sql_expr()
        ));
        values.push(Value::Text(date.to_string()));
    }

    if platform == "youtube" {
        clauses.push(
            "(LOWER(COALESCE(json_extract(task_json, '$.url'), '')) LIKE '%youtube.com%' OR \
              LOWER(COALESCE(json_extract(task_json, '$.url'), '')) LIKE '%youtu.be%' OR \
              LOWER(COALESCE(json_extract(task_json, '$.url'), '')) LIKE '%m.youtube.com%' OR \
              LOWER(COALESCE(json_extract(task_json, '$.url'), '')) LIKE '%music.youtube.com%')"
                .to_string(),
        );
    } else if platform == "bilibili" {
        clauses.push(
            "(LOWER(COALESCE(json_extract(task_json, '$.url'), '')) LIKE '%bilibili.com%' OR \
              LOWER(COALESCE(json_extract(task_json, '$.url'), '')) LIKE '%b23.tv%')"
                .to_string(),
        );
    } else if platform == "other" {
        clauses.push(
            "(LOWER(COALESCE(json_extract(task_json, '$.url'), '')) NOT LIKE '%youtube.com%' AND \
              LOWER(COALESCE(json_extract(task_json, '$.url'), '')) NOT LIKE '%youtu.be%' AND \
              LOWER(COALESCE(json_extract(task_json, '$.url'), '')) NOT LIKE '%m.youtube.com%' AND \
              LOWER(COALESCE(json_extract(task_json, '$.url'), '')) NOT LIKE '%music.youtube.com%' AND \
              LOWER(COALESCE(json_extract(task_json, '$.url'), '')) NOT LIKE '%bilibili.com%' AND \
              LOWER(COALESCE(json_extract(task_json, '$.url'), '')) NOT LIKE '%b23.tv%')"
                .to_string(),
        );
    }

    if !keyword.is_empty() {
        clauses.push(
            "(LOWER(COALESCE(json_extract(task_json, '$.title'), '')) LIKE ? ESCAPE '\\' OR \
              LOWER(COALESCE(json_extract(task_json, '$.url'), '')) LIKE ? ESCAPE '\\' OR \
              LOWER(COALESCE(json_extract(task_json, '$.outputDir'), '')) LIKE ? ESCAPE '\\' OR \
              LOWER(COALESCE(json_extract(task_json, '$.lastMessage'), '')) LIKE ? ESCAPE '\\' OR \
              LOWER(COALESCE(json_extract(task_json, '$.lastErrorMessage'), '')) LIKE ? ESCAPE '\\')"
                .to_string(),
        );
        let pattern = format!("%{}%", escape_sqlite_like_pattern(&keyword.to_ascii_lowercase()));
        for _ in 0..5 {
            values.push(Value::Text(pattern.clone()));
        }
    }

    (clauses.join(" AND "), values, false)
}

/// 加载对应的数据或状态。
pub(super) async fn load_history_page_from_sqlite(
    request: &HistoryPageRequest,
) -> Result<Option<HistoryPageResponse>, String> {
    let sort_by = request
        .sort_by
        .as_deref()
        .map(str::trim)
        .unwrap_or("newest");
    let page_size = request.page_size.unwrap_or(20).clamp(1, 100);
    let requested_page = request.page.unwrap_or(1);
    let (where_clause, values, _) = build_history_page_sql_filters(request);

    let base_dir = app_data_dir_async().await?;
    let db_path = task_state_db_path(&base_dir);
    let sort_clause = match sort_by {
        "title" => build_history_page_sort_clause(sort_by).to_string(),
        "oldest" => format!("{} ASC, sort_order ASC", history_timestamp_sql_expr()),
        _ => format!("{} DESC, sort_order ASC", history_timestamp_sql_expr()),
    };
    let values_for_thread = values.clone();

    let (items, total, page, day_summaries, cleanup_counts) =
        tauri::async_runtime::spawn_blocking(move || -> Result<_, String> {
            let connection = open_task_state_db(&db_path)?;
            let count_sql = format!("SELECT COUNT(*) FROM task_records WHERE {where_clause}");
            let count_params = values_for_thread
                .iter()
                .map(|value| value as &dyn ToSql)
                .collect::<Vec<_>>();
            let total = connection
                .query_row(&count_sql, count_params.as_slice(), |row| row.get::<_, i64>(0))
                .map_err(|err| format!("统计历史分页记录失败: {err}"))? as usize;

            let day_summary_sql = format!(
                "SELECT \
                    COALESCE(strftime('%Y-%m-%d', ({ts_expr} / 1000), 'unixepoch', 'localtime'), '') AS day_key, \
                    COUNT(*) AS total_count, \
                    COALESCE(SUM(CASE WHEN \
                        LOWER(COALESCE(json_extract(task_json, '$.url'), '')) LIKE '%youtube.com%' OR \
                        LOWER(COALESCE(json_extract(task_json, '$.url'), '')) LIKE '%youtu.be%' OR \
                        LOWER(COALESCE(json_extract(task_json, '$.url'), '')) LIKE '%m.youtube.com%' OR \
                        LOWER(COALESCE(json_extract(task_json, '$.url'), '')) LIKE '%music.youtube.com%' \
                        THEN 1 ELSE 0 END), 0) AS youtube_count, \
                    COALESCE(SUM(CASE WHEN \
                        LOWER(COALESCE(json_extract(task_json, '$.url'), '')) LIKE '%bilibili.com%' OR \
                        LOWER(COALESCE(json_extract(task_json, '$.url'), '')) LIKE '%b23.tv%' \
                        THEN 1 ELSE 0 END), 0) AS bilibili_count \
                 FROM task_records \
                 WHERE {where_clause} \
                 GROUP BY day_key",
                ts_expr = history_timestamp_sql_expr()
            );
            let mut day_summaries = HashMap::new();
            {
                let mut stmt = connection
                    .prepare(&day_summary_sql)
                    .map_err(|err| format!("统计历史按天汇总失败: {err}"))?;
                let rows = stmt
                    .query_map(count_params.as_slice(), |row| {
                        Ok((
                            row.get::<_, String>(0)?,
                            HistoryDaySummary {
                                total: row.get::<_, i64>(1)?.max(0) as usize,
                                youtube: row.get::<_, i64>(2)?.max(0) as usize,
                                bilibili: row.get::<_, i64>(3)?.max(0) as usize,
                            },
                        ))
                    })
                    .map_err(|err| format!("读取历史按天汇总失败: {err}"))?;
                for row in rows {
                    let (day_key, summary) =
                        row.map_err(|err| format!("读取历史按天汇总行失败: {err}"))?;
                    day_summaries.insert(day_key, summary);
                }
            }

            let cleanup_counts = connection
                .query_row(
                    "SELECT \
                        COUNT(*), \
                        COALESCE(SUM(CASE WHEN COALESCE(json_extract(task_json, '$.status'), '') = 'finished' THEN 1 ELSE 0 END), 0), \
                        COALESCE(SUM(CASE WHEN COALESCE(json_extract(task_json, '$.status'), '') IN ('failed', 'cancelled') THEN 1 ELSE 0 END), 0) \
                     FROM task_records \
                     WHERE scope = ?1 AND COALESCE(json_extract(task_json, '$.status'), '') NOT IN ('idle', 'running', 'paused')",
                    rusqlite::params![TASK_SCOPE_HISTORY],
                    |row| {
                        Ok(HistoryCleanupCounts {
                            all: row.get::<_, i64>(0)?.max(0) as usize,
                            completed: row.get::<_, i64>(1)?.max(0) as usize,
                            failed: row.get::<_, i64>(2)?.max(0) as usize,
                        })
                    },
                )
                .map_err(|err| format!("统计历史清理数量失败: {err}"))?;

            let total_pages = total.max(1).div_ceil(page_size);
            let page = requested_page.clamp(1, total_pages);
            let offset = (page - 1) * page_size;

            let page_sql = format!(
                "SELECT task_json FROM task_records WHERE {where_clause} ORDER BY {sort_clause} LIMIT ? OFFSET ?"
            );
            let mut page_values = values_for_thread;
            page_values.push(Value::Integer(page_size as i64));
            page_values.push(Value::Integer(offset as i64));
            let page_params = page_values
                .iter()
                .map(|value| value as &dyn ToSql)
                .collect::<Vec<_>>();
            let mut statement = connection
                .prepare(&page_sql)
                .map_err(|err| format!("查询历史分页记录失败: {err}"))?;
            let rows = statement
                .query_map(page_params.as_slice(), |row| row.get::<_, String>(0))
                .map_err(|err| format!("读取历史分页记录失败: {err}"))?;

            let mut items = Vec::new();
            for row in rows {
                let task_json = row.map_err(|err| format!("读取历史分页行失败: {err}"))?;
                match serde_json::from_str::<DownloadTask>(&task_json) {
                    Ok(task) => items.push(task),
                    Err(err) => {
                        eprintln!("[history_query] skipping corrupted task_json: {err}");
                    }
                }
            }
            Ok((items, total, page, day_summaries, cleanup_counts))
        })
        .await
        .map_err(|err| format!("历史分页数据库线程失败: {err}"))??;

    Ok(Some(HistoryPageResponse {
        items,
        total,
        page,
        page_size,
        day_summaries,
        cleanup_counts,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn make_task(id: &str, url: &str, title: &str, status: &str, finished_at: &str) -> DownloadTask {
        DownloadTask {
            id: id.to_string(),
            url: url.to_string(),
            title: Some(title.to_string()),
            output_dir: "D:/Downloads".to_string(),
            status: status.to_string(),
            finished_at: Some(finished_at.to_string()),
            ..Default::default()
        }
    }

    #[test]
    fn history_query_helpers_filter_sort_summarize_and_escape_like() {
        let t1 = make_task("1", "https://www.youtube.com/watch?v=a", "Beta Video", "finished", "1700000100");
        let t2 = make_task("2", "https://www.bilibili.com/video/BV1", "Alpha Video", "failed", "1700000200");
        let t3 = make_task("3", "https://example.com/v", "Gamma", "cancelled", "1700000300");

        assert_eq!(history_task_platform(&t1), "youtube");
        assert_eq!(history_task_platform(&t2), "bilibili");
        assert_eq!(history_task_platform(&t3), "other");
        assert!(history_task_matches_keyword(&t1, "beta"));
        assert!(!history_task_matches_keyword(&t1, "alpha"));

        let counts = compute_history_cleanup_counts(&[t1.clone(), t2.clone(), t3.clone()]);
        assert_eq!(counts.all, 3);
        assert_eq!(counts.completed, 1);
        assert_eq!(counts.failed, 2);

        let summaries = compute_history_day_summaries(&[t1.clone(), t2.clone()]);
        assert_eq!(summaries.values().map(|s| s.total).sum::<usize>(), 2);
        assert_eq!(summaries.values().map(|s| s.youtube).sum::<usize>(), 1);
        assert_eq!(summaries.values().map(|s| s.bilibili).sum::<usize>(), 1);

        let mut list = vec![t1.clone(), t2.clone(), t3.clone()];
        let sort_title_req = HistoryPageRequest {
            page: None,
            page_size: None,
            keyword: None,
            date: None,
            status: None,
            platform: None,
            sort_by: Some("title".to_string()),
        };
        sort_history_items(&mut list, &sort_title_req);
        assert_eq!(
            list.iter().map(|t| t.id.as_str()).collect::<Vec<_>>(),
            vec!["2", "1", "3"]
        );

        let filter_req = HistoryPageRequest {
            page: None,
            page_size: None,
            keyword: Some("video".to_string()),
            date: None,
            status: Some("finished".to_string()),
            platform: Some("youtube".to_string()),
            sort_by: None,
        };
        let filtered = filter_history_items(&list, &filter_req);
        assert_eq!(filtered.len(), 1);
        assert_eq!(filtered[0].id, "1");

        assert_eq!(escape_sqlite_like_pattern(r"100%_test\path"), r"100\%\_test\\path");
    }

    #[test]
    fn normalize_history_timestamp_millis_supports_multiple_formats() {
        let secs = make_task("1", "https://example.com", "A", "finished", "1700000000");
        assert_eq!(normalize_history_timestamp_millis(&secs), Some(1_700_000_000_000));
        let ms = make_task("2", "https://example.com", "B", "finished", "1700000000123");
        assert_eq!(normalize_history_timestamp_millis(&ms), Some(1_700_000_000_123));
        let dash = make_task("3", "https://example.com", "C", "finished", "2026-12-27 09:00:00");
        assert!(normalize_history_timestamp_millis(&dash).is_some());
        let slash = make_task("4", "https://example.com", "D", "finished", "2026/12/27 09:00:00");
        assert!(normalize_history_timestamp_millis(&slash).is_some());
        let bad = make_task("5", "https://example.com", "E", "finished", "not-a-date");
        assert!(normalize_history_timestamp_millis(&bad).is_none());
    }
}
