use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::{
    atomic::{AtomicBool, Ordering},
    Mutex, OnceLock,
};

use chrono::{Duration, Local, NaiveDate, TimeZone, Timelike};
use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};

use crate::app::models::DownloadTask;
use crate::app::runtime::{
    app_data_dir_async, now_seconds, open_task_state_db, parse_speed_to_bytes_per_second,
    task_state_db_path, TASK_SCOPE_COMPLETED, TASK_SCOPE_HISTORY,
};

const STATS_META_BACKFILLED_KEY: &str = "backfilled_v1";
const STATS_META_RECLASSIFIED_V2_KEY: &str = "reclassified_v2";
const STATS_META_CONTENT_TYPE_V1_KEY: &str = "content_type_v1";
const STATS_META_MAX_SPEED_V1_KEY: &str = "max_speed_v1";
const STATS_META_RECORDING_ENABLED_KEY: &str = "recording_enabled";

static STATS_RECORDING_ENABLED_CACHE: AtomicBool = AtomicBool::new(true);
static STATS_RECORDING_CACHE_LOADED: AtomicBool = AtomicBool::new(false);
static INITIALIZED_STATS_DB_PATHS: OnceLock<Mutex<HashSet<PathBuf>>> = OnceLock::new();

#[derive(Debug, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub(in crate::app) struct DownloadStatsRequest {
    #[serde(default)]
    pub(in crate::app) range: Option<String>,
    #[serde(default)]
    pub(in crate::app) platform: Option<String>,
}

#[derive(Debug, Serialize, Default, Clone)]
#[serde(rename_all = "camelCase")]
pub(in crate::app) struct DownloadStatsSummary {
    pub(in crate::app) finished_count: u64,
    pub(in crate::app) failed_count: u64,
    pub(in crate::app) cancelled_count: u64,
    pub(in crate::app) total_traffic_bytes: u64,
    pub(in crate::app) total_duration_seconds: u64,
    pub(in crate::app) total_elapsed_seconds: u64,
    pub(in crate::app) average_speed_bytes_per_sec: u64,
    pub(in crate::app) max_speed_bytes_per_sec: u64,
    pub(in crate::app) success_rate: f64,
}

#[derive(Debug, Serialize, Default, Clone)]
#[serde(rename_all = "camelCase")]
pub(in crate::app) struct DownloadStatsTrendPoint {
    pub(in crate::app) key: String,
    pub(in crate::app) label: String,
    pub(in crate::app) video_count: Option<u64>,
    pub(in crate::app) traffic_bytes: Option<u64>,
    pub(in crate::app) bilibili_count: Option<u64>,
    pub(in crate::app) youtube_count: Option<u64>,
}

#[derive(Debug, Serialize, Default, Clone)]
#[serde(rename_all = "camelCase")]
pub(in crate::app) struct DownloadStatsBreakdownItem {
    pub(in crate::app) key: String,
    pub(in crate::app) label: String,
    pub(in crate::app) count: u64,
    pub(in crate::app) traffic_bytes: u64,
}

#[derive(Debug, Serialize, Default, Clone)]
#[serde(rename_all = "camelCase")]
pub(in crate::app) struct DownloadStatsPlatformSummaries {
    pub(in crate::app) bilibili: DownloadStatsSummary,
    pub(in crate::app) youtube: DownloadStatsSummary,
}

#[derive(Debug, Serialize, Default, Clone)]
#[serde(rename_all = "camelCase")]
pub(in crate::app) struct DownloadStatsResponse {
    pub(in crate::app) range: String,
    pub(in crate::app) platform_filter: Option<String>,
    pub(in crate::app) recording_enabled: bool,
    pub(in crate::app) summary: DownloadStatsSummary,
    pub(in crate::app) previous_summary: Option<DownloadStatsSummary>,
    pub(in crate::app) platform_summaries: DownloadStatsPlatformSummaries,
    pub(in crate::app) trend: Vec<DownloadStatsTrendPoint>,
    pub(in crate::app) platforms: Vec<DownloadStatsBreakdownItem>,
    pub(in crate::app) content_types: Vec<DownloadStatsBreakdownItem>,
    pub(in crate::app) resolutions: Vec<DownloadStatsBreakdownItem>,
    pub(in crate::app) media_modes: Vec<DownloadStatsBreakdownItem>,
}

struct StatEventRow {
    task_id: String,
    status: String,
    platform: String,
    content_type: String,
    media_mode: String,
    resolution_bucket: String,
    total_bytes: i64,
    downloaded_bytes: i64,
    duration_seconds: i64,
    elapsed_seconds: i64,
    max_speed_bytes_per_sec: i64,
    event_at_ms: i64,
    event_date: String,
}

pub(in crate::app) fn ensure_stats_schema(
    path: &Path,
    connection: &Connection,
) -> Result<(), String> {
    let normalized_path = path.to_path_buf();
    let initialized_set = INITIALIZED_STATS_DB_PATHS.get_or_init(|| Mutex::new(HashSet::new()));
    let already_initialized = initialized_set
        .lock()
        .map(|guard| guard.contains(&normalized_path))
        .unwrap_or(false)
        && connection
            .query_row(
                "SELECT 1 FROM sqlite_master WHERE type = 'table' AND name = 'download_stats_events'",
                [],
                |_| Ok(()),
            )
            .optional()
            .ok()
            .flatten()
            .is_some();
    if already_initialized {
        return Ok(());
    }

    connection
        .execute_batch(
            "CREATE TABLE IF NOT EXISTS download_stats_events (
               task_id TEXT PRIMARY KEY,
               status TEXT NOT NULL,
               platform TEXT NOT NULL,
               content_type TEXT NOT NULL DEFAULT 'legacy',
               media_mode TEXT NOT NULL,
               resolution_bucket TEXT NOT NULL,
               total_bytes INTEGER NOT NULL,
               downloaded_bytes INTEGER NOT NULL,
               duration_seconds INTEGER NOT NULL,
               elapsed_seconds INTEGER NOT NULL,
               max_speed_bytes_per_sec INTEGER NOT NULL DEFAULT 0,
               event_at_ms INTEGER NOT NULL,
               event_date TEXT NOT NULL,
               updated_at INTEGER NOT NULL
             );
             CREATE INDEX IF NOT EXISTS idx_download_stats_events_date
               ON download_stats_events(event_date);
             CREATE INDEX IF NOT EXISTS idx_download_stats_events_event_at
               ON download_stats_events(event_at_ms);
             CREATE INDEX IF NOT EXISTS idx_download_stats_events_status
               ON download_stats_events(status);
             CREATE TABLE IF NOT EXISTS download_stats_meta (
               key TEXT PRIMARY KEY,
               value TEXT NOT NULL
             );",
        )
        .map_err(|err| format!("初始化下载统计表失败: {err}"))?;

    // 存量表平滑迁移：检查缺失列并追加
    let existing_cols = connection
        .prepare("PRAGMA table_info(download_stats_events)")
        .and_then(|mut stmt| {
            Ok(stmt
                .query_map([], |row| row.get::<_, String>(1))?
                .flatten()
                .collect::<HashSet<_>>())
        })
        .unwrap_or_default();
    if !existing_cols.contains("content_type") {
        connection
            .execute(
                "ALTER TABLE download_stats_events ADD COLUMN content_type TEXT NOT NULL DEFAULT 'legacy'",
                [],
            )
            .map_err(|err| format!("升级下载统计表 content_type 列失败: {err}"))?;
    }
    if !existing_cols.contains("max_speed_bytes_per_sec") {
        connection
            .execute(
                "ALTER TABLE download_stats_events ADD COLUMN max_speed_bytes_per_sec INTEGER NOT NULL DEFAULT 0",
                [],
            )
            .map_err(|err| format!("升级下载统计表 max_speed_bytes_per_sec 列失败: {err}"))?;
    }

    if let Ok(mut guard) = initialized_set.lock() {
        guard.insert(normalized_path);
    }
    Ok(())
}

fn read_meta_value(connection: &Connection, key: &str) -> Result<Option<String>, String> {
    connection
        .query_row(
            "SELECT value FROM download_stats_meta WHERE key = ?1",
            params![key],
            |row| row.get::<_, String>(0),
        )
        .optional()
        .map_err(|err| format!("读取下载统计配置失败: {err}"))
}

fn write_meta_value(connection: &Connection, key: &str, value: &str) -> Result<(), String> {
    connection
        .execute(
            "INSERT INTO download_stats_meta (key, value) VALUES (?1, ?2)
             ON CONFLICT(key) DO UPDATE SET value = excluded.value",
            params![key, value],
        )
        .map_err(|err| format!("保存下载统计配置失败: {err}"))?;
    Ok(())
}

fn is_stats_recording_enabled_sync(connection: &Connection) -> Result<bool, String> {
    let value = read_meta_value(connection, STATS_META_RECORDING_ENABLED_KEY)?;
    let enabled = !matches!(value.as_deref(), Some("false" | "0"));
    STATS_RECORDING_ENABLED_CACHE.store(enabled, Ordering::Release);
    STATS_RECORDING_CACHE_LOADED.store(true, Ordering::Release);
    Ok(enabled)
}

fn detect_platform(url: &str) -> &'static str {
    let normalized = url.trim().to_ascii_lowercase();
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

fn normalize_media_mode(raw: &str) -> &'static str {
    match raw.trim().to_ascii_lowercase().as_str() {
        "audio" => "audio",
        "video" => "video",
        _ => "av",
    }
}

/// 纯内存零开销识别内容类型（与纯音频/清晰度正交）：
/// - B站：课堂视频 / 番剧影视 / 合集多P / 单条视频
/// - YouTube：Shorts 短视频 / 直播回放 / 播放列表 / 普通视频
fn classify_task_content_type(task: &DownloadTask, platform: &str) -> &'static str {
    let url = task.url.trim().to_ascii_lowercase();
    let has_collection = task
        .collection_id
        .as_deref()
        .map(str::trim)
        .filter(|v| !v.is_empty())
        .is_some()
        || task
            .collection_title
            .as_deref()
            .map(str::trim)
            .filter(|v| !v.is_empty())
            .is_some();

    match platform {
        "bilibili" => {
            if url.contains("/cheese/play/") {
                return "bili_cheese";
            }
            if url.contains("/bangumi/play/") {
                return "bili_bangumi";
            }
            if has_collection
                || url.contains("/medialist/")
                || url.contains("/list/")
                || url.contains("?p=")
                || url.contains("&p=")
            {
                return "bili_collection";
            }
            "bili_single"
        }
        "youtube" => {
            if url.contains("/shorts/") {
                return "yt_shorts";
            }
            if url.contains("/live/") {
                return "yt_live";
            }
            if has_collection || url.contains("list=") {
                return "yt_playlist";
            }
            "yt_video"
        }
        _ => "other",
    }
}

fn extract_dimensions_height(raw: &str) -> Option<(u32, u32)> {
    let bytes = raw.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i].is_ascii_digit() {
            let start_w = i;
            while i < bytes.len() && bytes[i].is_ascii_digit() {
                i += 1;
            }
            if i < bytes.len() && matches!(bytes[i], b'x' | b'*') {
                let w_str = &raw[start_w..i];
                i += 1;
                let start_h = i;
                while i < bytes.len() && bytes[i].is_ascii_digit() {
                    i += 1;
                }
                if i > start_h {
                    let h_str = &raw[start_h..i];
                    if let (Ok(w), Ok(h)) = (w_str.parse::<u32>(), h_str.parse::<u32>()) {
                        if w >= 100 && h >= 100 {
                            return Some((w.min(h), w.max(h)));
                        }
                    }
                }
            }
        } else {
            i += 1;
        }
    }
    None
}

fn extract_p_height(raw: &str) -> Option<u32> {
    let bytes = raw.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i].is_ascii_digit() {
            let start = i;
            while i < bytes.len() && bytes[i].is_ascii_digit() {
                i += 1;
            }
            if i < bytes.len() && matches!(bytes[i], b'p' | b'i') {
                if let Ok(val) = raw[start..i].parse::<u32>() {
                    if (144..=8640).contains(&val) {
                        return Some(val);
                    }
                }
            }
        } else {
            i += 1;
        }
    }
    None
}

fn classify_height_bucket(short_side: u32, long_side: u32) -> &'static str {
    if short_side >= 4320 || long_side >= 7680 {
        "8k"
    } else if short_side >= 2160 || long_side >= 3840 {
        "4k"
    } else if short_side >= 1440 || long_side >= 2560 {
        "2k"
    } else if short_side >= 1080 || long_side >= 1920 {
        "1080p"
    } else if short_side >= 720 || long_side >= 1280 {
        "720p"
    } else {
        "480p_below"
    }
}

/// 三级标准化清晰度归类管道：
/// 1. 媒体类型优先拆分纯音频（media_mode / 音频容器 / 关键词）；
/// 2. 提取数字分辨率（WxH 或 1080p/2160p 等，覆盖 1080P60/高码率/竖屏）；
/// 3. 关键词兜底兼容（4K/杜比/HDR/超清/高清/流畅等）。
fn classify_task_resolution_bucket(task: &DownloadTask) -> &'static str {
    let media_mode = normalize_media_mode(&task.media_mode);
    if media_mode == "audio" {
        return "audio_only";
    }

    let container = task
        .container
        .as_deref()
        .unwrap_or("")
        .trim()
        .to_ascii_lowercase();
    if matches!(
        container.as_str(),
        "mp3" | "m4a" | "flac" | "opus" | "wav" | "aac" | "ogg"
    ) {
        return "audio_only";
    }

    let raw = task
        .resolution
        .as_deref()
        .unwrap_or("")
        .trim()
        .to_ascii_lowercase();

    if raw.contains("audio")
        || raw.contains("纯音频")
        || raw.contains("hi-res")
        || raw.contains("flac")
        || raw.contains("mp3")
        || raw.contains("m4a")
    {
        return "audio_only";
    }

    if raw.is_empty() {
        if task
            .audio_quality
            .as_deref()
            .map(str::trim)
            .filter(|v| !v.is_empty())
            .is_some()
            && task
                .codec
                .as_deref()
                .map(str::trim)
                .filter(|v| !v.is_empty())
                .is_none()
        {
            return "audio_only";
        }
        return "other";
    }

    if let Some((short_side, long_side)) = extract_dimensions_height(&raw) {
        return classify_height_bucket(short_side, long_side);
    }
    if let Some(height) = extract_p_height(&raw) {
        return classify_height_bucket(height, 0);
    }

    if raw.contains("8k") || raw.contains("4320") {
        return "8k";
    }
    if raw.contains("4k") || raw.contains("2160") || raw.contains("uhd") {
        return "4k";
    }
    if raw.contains("2k") || raw.contains("1440") || raw.contains("qhd") {
        return "2k";
    }
    if raw.contains("1080")
        || raw.contains("fhd")
        || raw.contains("高码率")
        || raw.contains("高帧率")
        || raw.contains("超清")
    {
        return "1080p";
    }
    if raw.contains("杜比") || raw.contains("dolby") || raw.contains("hdr") {
        return "4k";
    }
    if raw.contains("720") || raw.contains("高清") {
        return "720p";
    }
    if raw.contains("480")
        || raw.contains("360")
        || raw.contains("240")
        || raw.contains("144")
        || raw.contains("清晰")
        || raw.contains("流畅")
    {
        return "480p_below";
    }
    "other"
}

fn parse_task_event_timestamp_ms(task: &DownloadTask) -> i64 {
    if let Some(value) = task
        .finished_at
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
    {
        if value.chars().all(|ch| ch.is_ascii_digit()) {
            if let Ok(numeric) = value.parse::<i64>() {
                return if numeric < 1_000_000_000_000 {
                    numeric * 1000
                } else {
                    numeric
                };
            }
        }
        if let Ok(parsed) = chrono::DateTime::parse_from_rfc3339(value) {
            return parsed.timestamp_millis();
        }
        for pattern in ["%Y/%m/%d %H:%M:%S", "%Y-%m-%d %H:%M:%S"] {
            if let Ok(parsed) = chrono::NaiveDateTime::parse_from_str(value, pattern) {
                if let Some(local) = Local.from_local_datetime(&parsed).single() {
                    return local.timestamp_millis();
                }
            }
        }
    }

    if let Some(started_at) = task.started_at {
        let numeric = started_at as i64;
        return if numeric < 1_000_000_000_000 {
            numeric * 1000
        } else {
            numeric
        };
    }

    Local::now().timestamp_millis()
}

fn task_to_stat_event(task: &DownloadTask) -> Option<StatEventRow> {
    let status = match task.status.as_str() {
        "finished" | "failed" | "cancelled" => task.status.clone(),
        _ => return None,
    };
    let platform = detect_platform(&task.url).to_string();
    let content_type = classify_task_content_type(task, &platform).to_string();
    let media_mode = normalize_media_mode(&task.media_mode).to_string();
    let resolution_bucket = classify_task_resolution_bucket(task).to_string();

    let raw_total = task.total_bytes.unwrap_or(0);
    let raw_downloaded = task.downloaded_bytes.unwrap_or(0);
    let (total_bytes, downloaded_bytes) = if status == "finished" {
        let effective = if raw_total > 0 {
            raw_total
        } else {
            raw_downloaded
        };
        (effective, raw_downloaded.max(effective))
    } else {
        (raw_total, raw_downloaded)
    };

    let duration_seconds = task.duration.unwrap_or(0);
    let elapsed_seconds = task
        .download_elapsed_seconds
        .filter(|&v| v > 0)
        .unwrap_or(task.elapsed_seconds);
    let max_speed_bytes_per_sec = task
        .max_speed
        .as_deref()
        .and_then(parse_speed_to_bytes_per_second)
        .or_else(|| {
            task.average_speed
                .as_deref()
                .and_then(parse_speed_to_bytes_per_second)
        })
        .unwrap_or(0);

    let event_at_ms = parse_task_event_timestamp_ms(task);
    let event_date = Local
        .timestamp_millis_opt(event_at_ms)
        .single()
        .unwrap_or_else(Local::now)
        .format("%Y-%m-%d")
        .to_string();

    Some(StatEventRow {
        task_id: task.id.clone(),
        status,
        platform,
        content_type,
        media_mode,
        resolution_bucket,
        total_bytes: total_bytes.min(i64::MAX as u64) as i64,
        downloaded_bytes: downloaded_bytes.min(i64::MAX as u64) as i64,
        duration_seconds: duration_seconds.min(i64::MAX as u64) as i64,
        elapsed_seconds: elapsed_seconds.min(i64::MAX as u64) as i64,
        max_speed_bytes_per_sec: max_speed_bytes_per_sec.min(i64::MAX as u64) as i64,
        event_at_ms,
        event_date,
    })
}

fn upsert_stat_event_stmt(
    connection: &Connection,
    row: &StatEventRow,
    ignore_existing: bool,
) -> Result<(), String> {
    let sql = if ignore_existing {
        "INSERT OR IGNORE INTO download_stats_events (
           task_id, status, platform, content_type, media_mode, resolution_bucket,
           total_bytes, downloaded_bytes, duration_seconds, elapsed_seconds,
           max_speed_bytes_per_sec, event_at_ms, event_date, updated_at
         ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14)"
    } else {
        "INSERT INTO download_stats_events (
           task_id, status, platform, content_type, media_mode, resolution_bucket,
           total_bytes, downloaded_bytes, duration_seconds, elapsed_seconds,
           max_speed_bytes_per_sec, event_at_ms, event_date, updated_at
         ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14)
         ON CONFLICT(task_id) DO UPDATE SET
           status = excluded.status,
           platform = excluded.platform,
           content_type = excluded.content_type,
           media_mode = excluded.media_mode,
           resolution_bucket = excluded.resolution_bucket,
           total_bytes = excluded.total_bytes,
           downloaded_bytes = excluded.downloaded_bytes,
           duration_seconds = excluded.duration_seconds,
           elapsed_seconds = excluded.elapsed_seconds,
           max_speed_bytes_per_sec = excluded.max_speed_bytes_per_sec,
           event_at_ms = excluded.event_at_ms,
           event_date = excluded.event_date,
           updated_at = excluded.updated_at"
    };
    connection
        .execute(
            sql,
            params![
                row.task_id,
                row.status,
                row.platform,
                row.content_type,
                row.media_mode,
                row.resolution_bucket,
                row.total_bytes,
                row.downloaded_bytes,
                row.duration_seconds,
                row.elapsed_seconds,
                row.max_speed_bytes_per_sec,
                row.event_at_ms,
                row.event_date,
                now_seconds() as i64,
            ],
        )
        .map_err(|err| format!("写入下载统计事件失败: {err}"))?;
    Ok(())
}

/// 首次升级时从已有 task_records（completed + history）回填统计表，并对存量 other 记录做一次 v2 重新归类（幂等）。
pub(in crate::app) fn ensure_stats_backfilled_sync(path: &Path) -> Result<(), String> {
    let mut connection = open_task_state_db(path)?;
    ensure_stats_schema(path, &connection)?;

    let backfilled = read_meta_value(&connection, STATS_META_BACKFILLED_KEY)?.as_deref() == Some("1");
    if !backfilled {
        let mut rows_to_insert: Vec<StatEventRow> = Vec::new();
        for scope in [TASK_SCOPE_COMPLETED, TASK_SCOPE_HISTORY] {
            let mut stmt = connection
                .prepare("SELECT task_json FROM task_records WHERE scope = ?1")
                .map_err(|err| format!("读取历史任务用于统计回填失败: {err}"))?;
            let iter = stmt
                .query_map(params![scope], |row| row.get::<_, String>(0))
                .map_err(|err| format!("遍历历史任务用于统计回填失败: {err}"))?;
            for item in iter.flatten() {
                if let Ok(task) = serde_json::from_str::<DownloadTask>(&item) {
                    if let Some(event) = task_to_stat_event(&task) {
                        rows_to_insert.push(event);
                    }
                }
            }
        }

        let tx = connection
            .transaction()
            .map_err(|err| format!("创建统计回填事务失败: {err}"))?;
        for row in &rows_to_insert {
            upsert_stat_event_stmt(&tx, row, true)?;
        }
        write_meta_value(&tx, STATS_META_BACKFILLED_KEY, "1")?;
        write_meta_value(&tx, STATS_META_RECLASSIFIED_V2_KEY, "1")?;
        write_meta_value(&tx, STATS_META_CONTENT_TYPE_V1_KEY, "1")?;
        write_meta_value(&tx, STATS_META_MAX_SPEED_V1_KEY, "1")?;
        tx.commit()
            .map_err(|err| format!("提交统计回填事务失败: {err}"))?;
        return Ok(());
    }

    let reclassified_v2 =
        read_meta_value(&connection, STATS_META_RECLASSIFIED_V2_KEY)?.as_deref() == Some("1");
    if !reclassified_v2 {
        let mut other_ids: HashSet<String> = HashSet::new();
        {
            let mut stmt = connection
                .prepare("SELECT task_id FROM download_stats_events WHERE resolution_bucket = 'other'")
                .map_err(|err| format!("查询待重新归类的统计记录失败: {err}"))?;
            let iter = stmt
                .query_map([], |row| row.get::<_, String>(0))
                .map_err(|err| format!("遍历待重新归类的统计记录失败: {err}"))?;
            for id in iter.flatten() {
                other_ids.insert(id);
            }
        }

        let mut updates: Vec<(String, String)> = Vec::new();
        if !other_ids.is_empty() {
            for scope in [TASK_SCOPE_COMPLETED, TASK_SCOPE_HISTORY] {
                let mut stmt = connection
                    .prepare("SELECT id, task_json FROM task_records WHERE scope = ?1")
                    .map_err(|err| format!("读取历史任务用于重新归类失败: {err}"))?;
                let iter = stmt
                    .query_map(params![scope], |row| {
                        Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
                    })
                    .map_err(|err| format!("遍历历史任务用于重新归类失败: {err}"))?;
                for item in iter.flatten() {
                    let (id, json) = item;
                    if !other_ids.contains(&id) {
                        continue;
                    }
                    if let Ok(task) = serde_json::from_str::<DownloadTask>(&json) {
                        let bucket = classify_task_resolution_bucket(&task);
                        if bucket != "other" {
                            updates.push((id.clone(), bucket.to_string()));
                            other_ids.remove(&id);
                        }
                    }
                }
            }
        }

        let tx = connection
            .transaction()
            .map_err(|err| format!("创建统计重新归类事务失败: {err}"))?;
        // Also ensure any audio media_mode rows still tagged as 'other' are promoted to 'audio_only'
        tx.execute(
            "UPDATE download_stats_events SET resolution_bucket = 'audio_only'
             WHERE resolution_bucket = 'other' AND media_mode = 'audio'",
            [],
        )
        .map_err(|err| format!("更新纯音频清晰度归类失败: {err}"))?;
        for (task_id, bucket) in &updates {
            tx.execute(
                "UPDATE download_stats_events SET resolution_bucket = ?1 WHERE task_id = ?2",
                params![bucket, task_id],
            )
            .map_err(|err| format!("更新清晰度归类失败: {err}"))?;
        }
        write_meta_value(&tx, STATS_META_RECLASSIFIED_V2_KEY, "1")?;
        tx.commit()
            .map_err(|err| format!("提交统计重新归类事务失败: {err}"))?;
    }

    let content_type_migrated =
        read_meta_value(&connection, STATS_META_CONTENT_TYPE_V1_KEY)?.as_deref() == Some("1");
    if !content_type_migrated {
        let mut legacy_ids: HashSet<String> = HashSet::new();
        {
            let mut stmt = connection
                .prepare("SELECT task_id FROM download_stats_events WHERE content_type = 'legacy'")
                .map_err(|err| format!("查询待回填内容类型的统计记录失败: {err}"))?;
            let iter = stmt
                .query_map([], |row| row.get::<_, String>(0))
                .map_err(|err| format!("遍历待回填内容类型的统计记录失败: {err}"))?;
            for id in iter.flatten() {
                legacy_ids.insert(id);
            }
        }

        let mut updates: Vec<(String, String)> = Vec::new();
        if !legacy_ids.is_empty() {
            for scope in [TASK_SCOPE_COMPLETED, TASK_SCOPE_HISTORY] {
                let mut stmt = connection
                    .prepare("SELECT id, task_json FROM task_records WHERE scope = ?1")
                    .map_err(|err| format!("读取历史任务用于回填内容类型失败: {err}"))?;
                let iter = stmt
                    .query_map(params![scope], |row| {
                        Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
                    })
                    .map_err(|err| format!("遍历历史任务用于回填内容类型失败: {err}"))?;
                for item in iter.flatten() {
                    let (id, json) = item;
                    if !legacy_ids.contains(&id) {
                        continue;
                    }
                    if let Ok(task) = serde_json::from_str::<DownloadTask>(&json) {
                        let platform = detect_platform(&task.url);
                        let ct = classify_task_content_type(&task, platform);
                        updates.push((id.clone(), ct.to_string()));
                        legacy_ids.remove(&id);
                    }
                }
            }
        }

        let tx = connection
            .transaction()
            .map_err(|err| format!("创建内容类型回填事务失败: {err}"))?;
        for (task_id, ct) in &updates {
            tx.execute(
                "UPDATE download_stats_events SET content_type = ?1 WHERE task_id = ?2",
                params![ct, task_id],
            )
            .map_err(|err| format!("更新内容类型失败: {err}"))?;
        }
        write_meta_value(&tx, STATS_META_CONTENT_TYPE_V1_KEY, "1")?;
        tx.commit()
            .map_err(|err| format!("提交内容类型回填事务失败: {err}"))?;
    }

    let max_speed_migrated =
        read_meta_value(&connection, STATS_META_MAX_SPEED_V1_KEY)?.as_deref() == Some("1");
    if !max_speed_migrated {
        let mut zero_speed_ids: HashSet<String> = HashSet::new();
        {
            let mut stmt = connection
                .prepare("SELECT task_id FROM download_stats_events WHERE max_speed_bytes_per_sec = 0")
                .map_err(|err| format!("查询待回填最大速度的统计记录失败: {err}"))?;
            let iter = stmt
                .query_map([], |row| row.get::<_, String>(0))
                .map_err(|err| format!("遍历待回填最大速度的统计记录失败: {err}"))?;
            for id in iter.flatten() {
                zero_speed_ids.insert(id);
            }
        }

        let mut updates: Vec<(String, i64)> = Vec::new();
        if !zero_speed_ids.is_empty() {
            for scope in [TASK_SCOPE_COMPLETED, TASK_SCOPE_HISTORY] {
                let mut stmt = connection
                    .prepare("SELECT id, task_json FROM task_records WHERE scope = ?1")
                    .map_err(|err| format!("读取历史任务用于回填最大速度失败: {err}"))?;
                let iter = stmt
                    .query_map(params![scope], |row| {
                        Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
                    })
                    .map_err(|err| format!("遍历历史任务用于回填最大速度失败: {err}"))?;
                for item in iter.flatten() {
                    let (id, json) = item;
                    if !zero_speed_ids.contains(&id) {
                        continue;
                    }
                    if let Ok(task) = serde_json::from_str::<DownloadTask>(&json) {
                        let speed = task
                            .max_speed
                            .as_deref()
                            .and_then(parse_speed_to_bytes_per_second)
                            .or_else(|| {
                                task.average_speed
                                    .as_deref()
                                    .and_then(parse_speed_to_bytes_per_second)
                            })
                            .unwrap_or(0);
                        if speed > 0 {
                            updates.push((id.clone(), speed.min(i64::MAX as u64) as i64));
                            zero_speed_ids.remove(&id);
                        }
                    }
                }
            }
        }

        let tx = connection
            .transaction()
            .map_err(|err| format!("创建最大速度回填事务失败: {err}"))?;
        for (task_id, speed) in &updates {
            tx.execute(
                "UPDATE download_stats_events SET max_speed_bytes_per_sec = ?1 WHERE task_id = ?2",
                params![speed, task_id],
            )
            .map_err(|err| format!("更新最大速度失败: {err}"))?;
        }
        write_meta_value(&tx, STATS_META_MAX_SPEED_V1_KEY, "1")?;
        tx.commit()
            .map_err(|err| format!("提交最大速度回填事务失败: {err}"))?;
    }

    Ok(())
}

pub(in crate::app) fn record_download_stat_event_sync(
    path: &Path,
    task: &DownloadTask,
) -> Result<(), String> {
    let Some(event) = task_to_stat_event(task) else {
        return Ok(());
    };
    let connection = open_task_state_db(path)?;
    ensure_stats_schema(path, &connection)?;
    if !is_stats_recording_enabled_sync(&connection)? {
        return Ok(());
    }
    upsert_stat_event_stmt(&connection, &event, false)
}

pub(in crate::app) async fn record_download_stat_event_async(task: &DownloadTask) {
    if !matches!(task.status.as_str(), "finished" | "failed" | "cancelled") {
        return;
    }
    if STATS_RECORDING_CACHE_LOADED.load(Ordering::Acquire)
        && !STATS_RECORDING_ENABLED_CACHE.load(Ordering::Acquire)
    {
        return;
    }
    let Ok(base_dir) = app_data_dir_async().await else {
        return;
    };
    let db_path = task_state_db_path(&base_dir);
    let snapshot = task.clone();
    let _ = tauri::async_runtime::spawn_blocking(move || {
        let _ = record_download_stat_event_sync(&db_path, &snapshot);
    })
    .await;
}

pub(in crate::app) fn set_download_stats_recording_enabled_sync(
    path: &Path,
    enabled: bool,
) -> Result<bool, String> {
    let connection = open_task_state_db(path)?;
    ensure_stats_schema(path, &connection)?;
    write_meta_value(
        &connection,
        STATS_META_RECORDING_ENABLED_KEY,
        if enabled { "true" } else { "false" },
    )?;
    STATS_RECORDING_ENABLED_CACHE.store(enabled, Ordering::Release);
    STATS_RECORDING_CACHE_LOADED.store(true, Ordering::Release);
    Ok(enabled)
}

pub(in crate::app) fn reset_download_stats_sync(path: &Path) -> Result<u64, String> {
    let connection = open_task_state_db(path)?;
    ensure_stats_schema(path, &connection)?;
    let deleted = connection
        .execute("DELETE FROM download_stats_events", [])
        .map_err(|err| format!("重置下载统计失败: {err}"))?;
    write_meta_value(&connection, STATS_META_BACKFILLED_KEY, "1")?;
    write_meta_value(&connection, STATS_META_RECLASSIFIED_V2_KEY, "1")?;
    write_meta_value(&connection, STATS_META_CONTENT_TYPE_V1_KEY, "1")?;
    write_meta_value(&connection, STATS_META_MAX_SPEED_V1_KEY, "1")?;
    Ok(deleted as u64)
}

fn platform_label(key: &str) -> &'static str {
    match key {
        "bilibili" => "B站",
        "youtube" => "YouTube",
        _ => "其他",
    }
}

fn content_type_label(key: &str) -> &'static str {
    match key {
        "bili_single" => "单条视频",
        "bili_collection" => "合集 / 多P",
        "bili_bangumi" => "番剧 / 影视",
        "bili_cheese" => "课堂视频",
        "yt_video" => "普通视频",
        "yt_playlist" => "播放列表",
        "yt_shorts" => "Shorts 短视频",
        "yt_live" => "直播 / 回放",
        "legacy" => "历史未分类",
        _ => "其他",
    }
}

fn content_type_sort_rank(key: &str) -> u8 {
    match key {
        "bili_single" => 0,
        "bili_collection" => 1,
        "bili_bangumi" => 2,
        "bili_cheese" => 3,
        "yt_video" => 4,
        "yt_playlist" => 5,
        "yt_shorts" => 6,
        "yt_live" => 7,
        "legacy" => 98,
        _ => 99,
    }
}

fn resolution_label(key: &str) -> &'static str {
    match key {
        "8k" => "8K",
        "4k" => "4K",
        "2k" => "2K",
        "1080p" => "1080P",
        "720p" => "720P",
        "480p_below" => "480P及以下",
        "audio_only" => "纯音频",
        _ => "其他",
    }
}

fn resolution_sort_rank(key: &str) -> u8 {
    match key {
        "8k" => 0,
        "4k" => 1,
        "2k" => 2,
        "1080p" => 3,
        "720p" => 4,
        "480p_below" => 5,
        "audio_only" => 6,
        _ => 7,
    }
}

fn media_mode_label(key: &str) -> &'static str {
    match key {
        "av" => "音视频",
        "video" => "纯视频",
        "audio" => "纯音频",
        _ => "其他",
    }
}

fn apply_summary_row(
    target: &mut DownloadStatsSummary,
    status: &str,
    count: u64,
    bytes: u64,
    duration: u64,
    elapsed: u64,
    max_speed: u64,
) {
    match status {
        "finished" => {
            target.finished_count = target.finished_count.saturating_add(count);
            target.total_traffic_bytes = target.total_traffic_bytes.saturating_add(bytes);
            target.total_duration_seconds = target.total_duration_seconds.saturating_add(duration);
            target.total_elapsed_seconds = target.total_elapsed_seconds.saturating_add(elapsed);
            target.max_speed_bytes_per_sec = target.max_speed_bytes_per_sec.max(max_speed);
        }
        "failed" => target.failed_count = target.failed_count.saturating_add(count),
        "cancelled" => target.cancelled_count = target.cancelled_count.saturating_add(count),
        _ => {}
    }
}

fn finalize_summary(target: &mut DownloadStatsSummary) {
    if target.total_elapsed_seconds > 0 && target.total_traffic_bytes > 0 {
        target.average_speed_bytes_per_sec =
            target.total_traffic_bytes / target.total_elapsed_seconds;
    }
    if target.max_speed_bytes_per_sec < target.average_speed_bytes_per_sec {
        target.max_speed_bytes_per_sec = target.average_speed_bytes_per_sec;
    }
    let attempted = target.finished_count + target.failed_count;
    if attempted > 0 {
        target.success_rate =
            ((target.finished_count as f64 / attempted as f64) * 1000.0).round() / 10.0;
    }
}

fn query_period_summary(
    connection: &Connection,
    start_date: &str,
    end_date: &str,
    platform_filter: Option<&str>,
) -> Result<DownloadStatsSummary, String> {
    let mut summary = DownloadStatsSummary::default();
    let sql = if platform_filter.is_some() {
        "SELECT status, COUNT(*), COALESCE(SUM(total_bytes), 0), COALESCE(SUM(duration_seconds), 0), COALESCE(SUM(elapsed_seconds), 0), COALESCE(MAX(max_speed_bytes_per_sec), 0)
         FROM download_stats_events
         WHERE event_date >= ?1 AND event_date <= ?2 AND platform = ?3
         GROUP BY status"
    } else {
        "SELECT status, COUNT(*), COALESCE(SUM(total_bytes), 0), COALESCE(SUM(duration_seconds), 0), COALESCE(SUM(elapsed_seconds), 0), COALESCE(MAX(max_speed_bytes_per_sec), 0)
         FROM download_stats_events
         WHERE event_date >= ?1 AND event_date <= ?2
         GROUP BY status"
    };
    let mut stmt = connection
        .prepare(sql)
        .map_err(|err| format!("查询上一周期汇总失败: {err}"))?;
    let mut rows = if let Some(pf) = platform_filter {
        stmt.query(params![start_date, end_date, pf])
    } else {
        stmt.query(params![start_date, end_date])
    }
    .map_err(|err| format!("执行上一周期汇总查询失败: {err}"))?;

    while let Some(row) = rows
        .next()
        .map_err(|err| format!("读取上一周期汇总行失败: {err}"))?
    {
        let status: String = row.get(0).unwrap_or_default();
        let count = row.get::<_, i64>(1).unwrap_or(0).max(0) as u64;
        let bytes = row.get::<_, i64>(2).unwrap_or(0).max(0) as u64;
        let duration = row.get::<_, i64>(3).unwrap_or(0).max(0) as u64;
        let elapsed = row.get::<_, i64>(4).unwrap_or(0).max(0) as u64;
        let max_speed = row.get::<_, i64>(5).unwrap_or(0).max(0) as u64;
        apply_summary_row(&mut summary, &status, count, bytes, duration, elapsed, max_speed);
    }
    finalize_summary(&mut summary);
    Ok(summary)
}

pub(in crate::app) fn query_download_stats_sync(
    path: &Path,
    range_raw: Option<&str>,
    platform_raw: Option<&str>,
) -> Result<DownloadStatsResponse, String> {
    ensure_stats_backfilled_sync(path)?;
    let connection = open_task_state_db(path)?;
    ensure_stats_schema(path, &connection)?;
    let recording_enabled = is_stats_recording_enabled_sync(&connection)?;

    let range = match range_raw.map(str::trim).unwrap_or("today") {
        "today" => "today",
        "7d" => "7d",
        "30d" => "30d",
        "all" => "all",
        _ => "today",
    };

    let platform_filter: Option<&'static str> = match platform_raw.map(str::trim).unwrap_or("") {
        "bilibili" => Some("bilibili"),
        "youtube" => Some("youtube"),
        "other" => Some("other"),
        _ => None,
    };

    let now = Local::now();
    let today = now.date_naive();
    let current_hour = now.hour() as usize;
    let start_date_opt: Option<NaiveDate> = match range {
        "today" => Some(today),
        "7d" => Some(today - Duration::days(6)),
        "30d" => Some(today - Duration::days(29)),
        _ => None,
    };
    let start_date_str = start_date_opt.map(|d| d.format("%Y-%m-%d").to_string());

    // 1. Summary aggregation (overall / filtered + per-platform Bilibili / YouTube)
    let mut summary = DownloadStatsSummary::default();
    let mut platform_summaries = DownloadStatsPlatformSummaries::default();
    let summary_sql = if start_date_str.is_some() {
        "SELECT platform, status, COUNT(*), COALESCE(SUM(total_bytes), 0), COALESCE(SUM(duration_seconds), 0), COALESCE(SUM(elapsed_seconds), 0), COALESCE(MAX(max_speed_bytes_per_sec), 0)
         FROM download_stats_events
         WHERE event_date >= ?1
         GROUP BY platform, status"
    } else {
        "SELECT platform, status, COUNT(*), COALESCE(SUM(total_bytes), 0), COALESCE(SUM(duration_seconds), 0), COALESCE(SUM(elapsed_seconds), 0), COALESCE(MAX(max_speed_bytes_per_sec), 0)
         FROM download_stats_events
         GROUP BY platform, status"
    };

    {
        let mut stmt = connection
            .prepare(summary_sql)
            .map_err(|err| format!("查询下载统计汇总失败: {err}"))?;
        let mut rows = if let Some(ref start_date) = start_date_str {
            stmt.query(params![start_date])
        } else {
            stmt.query([])
        }
        .map_err(|err| format!("执行下载统计汇总查询失败: {err}"))?;

        while let Some(row) = rows
            .next()
            .map_err(|err| format!("读取下载统计汇总行失败: {err}"))?
        {
            let platform: String = row.get(0).unwrap_or_default();
            let status: String = row.get(1).unwrap_or_default();
            let count = row.get::<_, i64>(2).unwrap_or(0).max(0) as u64;
            let bytes = row.get::<_, i64>(3).unwrap_or(0).max(0) as u64;
            let duration = row.get::<_, i64>(4).unwrap_or(0).max(0) as u64;
            let elapsed = row.get::<_, i64>(5).unwrap_or(0).max(0) as u64;
            let max_speed = row.get::<_, i64>(6).unwrap_or(0).max(0) as u64;

            if platform_filter.is_none() || platform_filter == Some(platform.as_str()) {
                apply_summary_row(
                    &mut summary,
                    &status,
                    count,
                    bytes,
                    duration,
                    elapsed,
                    max_speed,
                );
            }
            match platform.as_str() {
                "bilibili" => apply_summary_row(
                    &mut platform_summaries.bilibili,
                    &status,
                    count,
                    bytes,
                    duration,
                    elapsed,
                    max_speed,
                ),
                "youtube" => apply_summary_row(
                    &mut platform_summaries.youtube,
                    &status,
                    count,
                    bytes,
                    duration,
                    elapsed,
                    max_speed,
                ),
                _ => {}
            }
        }
    }

    finalize_summary(&mut summary);
    finalize_summary(&mut platform_summaries.bilibili);
    finalize_summary(&mut platform_summaries.youtube);

    // 1b. Previous period summary for delta comparison (today / 7d / 30d)
    let previous_summary = match range {
        "today" => {
            let prev = (today - Duration::days(1)).format("%Y-%m-%d").to_string();
            Some(query_period_summary(&connection, &prev, &prev, platform_filter)?)
        }
        "7d" => {
            let prev_start = (today - Duration::days(13)).format("%Y-%m-%d").to_string();
            let prev_end = (today - Duration::days(7)).format("%Y-%m-%d").to_string();
            Some(query_period_summary(
                &connection,
                &prev_start,
                &prev_end,
                platform_filter,
            )?)
        }
        "30d" => {
            let prev_start = (today - Duration::days(59)).format("%Y-%m-%d").to_string();
            let prev_end = (today - Duration::days(30)).format("%Y-%m-%d").to_string();
            Some(query_period_summary(
                &connection,
                &prev_start,
                &prev_end,
                platform_filter,
            )?)
        }
        _ => None,
    };

    // 2. Trend series (finished downloads, respects platform filter)
    let trend = build_trend_series(
        &connection,
        range,
        today,
        current_hour,
        start_date_opt,
        start_date_str.as_deref(),
        platform_filter,
    )?;

    // 3. Breakdowns: platforms stays unfiltered by platform so user can cross-filter freely;
    // resolutions & media_modes respect platform_filter.
    let platforms = query_breakdown(
        &connection,
        "platform",
        start_date_str.as_deref(),
        None,
        platform_label,
    )?;
    let mut content_types = query_breakdown(
        &connection,
        "content_type",
        start_date_str.as_deref(),
        platform_filter,
        content_type_label,
    )?;
    content_types.sort_by(|a, b| {
        content_type_sort_rank(&a.key)
            .cmp(&content_type_sort_rank(&b.key))
            .then_with(|| b.count.cmp(&a.count))
    });
    let mut resolutions = query_breakdown(
        &connection,
        "resolution_bucket",
        start_date_str.as_deref(),
        platform_filter,
        resolution_label,
    )?;
    resolutions.sort_by(|a, b| {
        resolution_sort_rank(&a.key)
            .cmp(&resolution_sort_rank(&b.key))
            .then_with(|| b.count.cmp(&a.count))
    });
    let media_modes = query_breakdown(
        &connection,
        "media_mode",
        start_date_str.as_deref(),
        platform_filter,
        media_mode_label,
    )?;

    Ok(DownloadStatsResponse {
        range: range.to_string(),
        platform_filter: platform_filter.map(str::to_string),
        recording_enabled,
        summary,
        previous_summary,
        platform_summaries,
        trend,
        platforms,
        content_types,
        resolutions,
        media_modes,
    })
}

fn build_trend_series(
    connection: &Connection,
    range: &str,
    today: NaiveDate,
    current_hour: usize,
    start_date_opt: Option<NaiveDate>,
    start_date_str: Option<&str>,
    platform_filter: Option<&str>,
) -> Result<Vec<DownloadStatsTrendPoint>, String> {
    if range == "today" {
        let today_str = today.format("%Y-%m-%d").to_string();
        let mut hourly: Vec<DownloadStatsTrendPoint> = (0..24)
            .map(|hour| {
                let is_future = hour > current_hour;
                DownloadStatsTrendPoint {
                    key: format!("{hour:02}"),
                    label: format!("{hour:02}:00"),
                    video_count: if is_future { None } else { Some(0) },
                    traffic_bytes: if is_future { None } else { Some(0) },
                    bilibili_count: if is_future { None } else { Some(0) },
                    youtube_count: if is_future { None } else { Some(0) },
                }
            })
            .collect();

        let sql = if platform_filter.is_some() {
            "SELECT event_at_ms, total_bytes, platform
             FROM download_stats_events
             WHERE status = 'finished' AND event_date = ?1 AND platform = ?2"
        } else {
            "SELECT event_at_ms, total_bytes, platform
             FROM download_stats_events
             WHERE status = 'finished' AND event_date = ?1"
        };
        let mut stmt = connection
            .prepare(sql)
            .map_err(|err| format!("查询今日趋势失败: {err}"))?;
        let mut rows = if let Some(pf) = platform_filter {
            stmt.query(params![today_str, pf])
        } else {
            stmt.query(params![today_str])
        }
        .map_err(|err| format!("执行今日趋势查询失败: {err}"))?;
        while let Some(row) = rows
            .next()
            .map_err(|err| format!("读取今日趋势行失败: {err}"))?
        {
            let event_at_ms = row.get::<_, i64>(0).unwrap_or(0);
            let bytes = row.get::<_, i64>(1).unwrap_or(0).max(0) as u64;
            let platform: String = row.get(2).unwrap_or_default();
            if let Some(dt) = Local.timestamp_millis_opt(event_at_ms).single() {
                let hour = (dt.hour() as usize).min(23);
                let point = &mut hourly[hour];
                point.video_count = Some(point.video_count.unwrap_or(0) + 1);
                point.traffic_bytes = Some(point.traffic_bytes.unwrap_or(0).saturating_add(bytes));
                match platform.as_str() {
                    "bilibili" => point.bilibili_count = Some(point.bilibili_count.unwrap_or(0) + 1),
                    "youtube" => point.youtube_count = Some(point.youtube_count.unwrap_or(0) + 1),
                    _ => {}
                }
            }
        }
        return Ok(hourly);
    }

    if let Some(start_date) = start_date_opt {
        let mut map: HashMap<String, DownloadStatsTrendPoint> = HashMap::new();
        let sql = if platform_filter.is_some() {
            "SELECT event_date,
                    COUNT(*),
                    COALESCE(SUM(total_bytes), 0),
                    COALESCE(SUM(CASE WHEN platform = 'bilibili' THEN 1 ELSE 0 END), 0),
                    COALESCE(SUM(CASE WHEN platform = 'youtube' THEN 1 ELSE 0 END), 0)
             FROM download_stats_events
             WHERE status = 'finished' AND event_date >= ?1 AND platform = ?2
             GROUP BY event_date
             ORDER BY event_date ASC"
        } else {
            "SELECT event_date,
                    COUNT(*),
                    COALESCE(SUM(total_bytes), 0),
                    COALESCE(SUM(CASE WHEN platform = 'bilibili' THEN 1 ELSE 0 END), 0),
                    COALESCE(SUM(CASE WHEN platform = 'youtube' THEN 1 ELSE 0 END), 0)
             FROM download_stats_events
             WHERE status = 'finished' AND event_date >= ?1
             GROUP BY event_date
             ORDER BY event_date ASC"
        };
        let mut stmt = connection
            .prepare(sql)
            .map_err(|err| format!("查询按日趋势失败: {err}"))?;
        let mut rows = if let Some(pf) = platform_filter {
            stmt.query(params![start_date_str.unwrap_or_default(), pf])
        } else {
            stmt.query(params![start_date_str.unwrap_or_default()])
        }
        .map_err(|err| format!("执行按日趋势查询失败: {err}"))?;
        while let Some(row) = rows
            .next()
            .map_err(|err| format!("读取按日趋势行失败: {err}"))?
        {
            let date_key: String = row.get(0).unwrap_or_default();
            let video_count = row.get::<_, i64>(1).unwrap_or(0).max(0) as u64;
            let traffic_bytes = row.get::<_, i64>(2).unwrap_or(0).max(0) as u64;
            let bilibili_count = row.get::<_, i64>(3).unwrap_or(0).max(0) as u64;
            let youtube_count = row.get::<_, i64>(4).unwrap_or(0).max(0) as u64;
            map.insert(
                date_key.clone(),
                DownloadStatsTrendPoint {
                    key: date_key.clone(),
                    label: date_key.get(5..).unwrap_or(&date_key).to_string(),
                    video_count: Some(video_count),
                    traffic_bytes: Some(traffic_bytes),
                    bilibili_count: Some(bilibili_count),
                    youtube_count: Some(youtube_count),
                },
            );
        }

        let mut points = Vec::new();
        let mut cursor = start_date;
        while cursor <= today {
            let key = cursor.format("%Y-%m-%d").to_string();
            let label = cursor.format("%m-%d").to_string();
            if let Some(mut existing) = map.remove(&key) {
                existing.label = label;
                points.push(existing);
            } else {
                points.push(DownloadStatsTrendPoint {
                    key,
                    label,
                    video_count: Some(0),
                    traffic_bytes: Some(0),
                    bilibili_count: Some(0),
                    youtube_count: Some(0),
                });
            }
            cursor += Duration::days(1);
        }
        return Ok(points);
    }

    // "all": decide daily vs monthly based on date span
    let (min_date, max_date): (Option<String>, Option<String>) = if let Some(pf) = platform_filter {
        connection
            .query_row(
                "SELECT MIN(event_date), MAX(event_date)
                 FROM download_stats_events
                 WHERE status = 'finished' AND platform = ?1",
                params![pf],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .unwrap_or((None, None))
    } else {
        connection
            .query_row(
                "SELECT MIN(event_date), MAX(event_date)
                 FROM download_stats_events
                 WHERE status = 'finished'",
                [],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .unwrap_or((None, None))
    };

    let group_by_month = match (min_date.as_deref(), max_date.as_deref()) {
        (Some(min_s), Some(max_s)) => {
            match (
                NaiveDate::parse_from_str(min_s, "%Y-%m-%d"),
                NaiveDate::parse_from_str(max_s, "%Y-%m-%d"),
            ) {
                (Ok(min_d), Ok(max_d)) => (max_d - min_d).num_days() > 90,
                _ => false,
            }
        }
        _ => false,
    };

    let bucket_expr = if group_by_month {
        "substr(event_date, 1, 7)"
    } else {
        "event_date"
    };
    let sql = if platform_filter.is_some() {
        format!(
            "SELECT {bucket_expr} AS bucket,
                    COUNT(*),
                    COALESCE(SUM(total_bytes), 0),
                    COALESCE(SUM(CASE WHEN platform = 'bilibili' THEN 1 ELSE 0 END), 0),
                    COALESCE(SUM(CASE WHEN platform = 'youtube' THEN 1 ELSE 0 END), 0)
             FROM download_stats_events
             WHERE status = 'finished' AND platform = ?1
             GROUP BY bucket
             ORDER BY bucket ASC"
        )
    } else {
        format!(
            "SELECT {bucket_expr} AS bucket,
                    COUNT(*),
                    COALESCE(SUM(total_bytes), 0),
                    COALESCE(SUM(CASE WHEN platform = 'bilibili' THEN 1 ELSE 0 END), 0),
                    COALESCE(SUM(CASE WHEN platform = 'youtube' THEN 1 ELSE 0 END), 0)
             FROM download_stats_events
             WHERE status = 'finished'
             GROUP BY bucket
             ORDER BY bucket ASC"
        )
    };

    let mut stmt = connection
        .prepare(&sql)
        .map_err(|err| format!("查询全部趋势失败: {err}"))?;
    let mut rows = if let Some(pf) = platform_filter {
        stmt.query(params![pf])
    } else {
        stmt.query([])
    }
    .map_err(|err| format!("执行全部趋势查询失败: {err}"))?;
    let mut points = Vec::new();
    while let Some(row) = rows
        .next()
        .map_err(|err| format!("读取全部趋势行失败: {err}"))?
    {
        let key: String = row.get(0).unwrap_or_default();
        let label = if group_by_month {
            key.clone()
        } else {
            key.get(5..).unwrap_or(&key).to_string()
        };
        points.push(DownloadStatsTrendPoint {
            key,
            label,
            video_count: Some(row.get::<_, i64>(1).unwrap_or(0).max(0) as u64),
            traffic_bytes: Some(row.get::<_, i64>(2).unwrap_or(0).max(0) as u64),
            bilibili_count: Some(row.get::<_, i64>(3).unwrap_or(0).max(0) as u64),
            youtube_count: Some(row.get::<_, i64>(4).unwrap_or(0).max(0) as u64),
        });
    }
    Ok(points)
}

fn query_breakdown(
    connection: &Connection,
    column: &str,
    start_date_str: Option<&str>,
    platform_filter: Option<&str>,
    label_fn: fn(&str) -> &'static str,
) -> Result<Vec<DownloadStatsBreakdownItem>, String> {
    let mut items = Vec::new();
    match (start_date_str, platform_filter) {
        (Some(start_date), Some(pf)) => {
            let sql = format!(
                "SELECT {column}, COUNT(*), COALESCE(SUM(total_bytes), 0)
                 FROM download_stats_events
                 WHERE status = 'finished' AND event_date >= ?1 AND platform = ?2
                 GROUP BY {column}
                 ORDER BY COUNT(*) DESC, SUM(total_bytes) DESC"
            );
            let mut stmt = connection
                .prepare(&sql)
                .map_err(|err| format!("查询分布统计失败: {err}"))?;
            let mut rows = stmt
                .query(params![start_date, pf])
                .map_err(|err| format!("执行分布统计查询失败: {err}"))?;
            collect_breakdown_rows(&mut rows, label_fn, &mut items)?;
        }
        (Some(start_date), None) => {
            let sql = format!(
                "SELECT {column}, COUNT(*), COALESCE(SUM(total_bytes), 0)
                 FROM download_stats_events
                 WHERE status = 'finished' AND event_date >= ?1
                 GROUP BY {column}
                 ORDER BY COUNT(*) DESC, SUM(total_bytes) DESC"
            );
            let mut stmt = connection
                .prepare(&sql)
                .map_err(|err| format!("查询分布统计失败: {err}"))?;
            let mut rows = stmt
                .query(params![start_date])
                .map_err(|err| format!("执行分布统计查询失败: {err}"))?;
            collect_breakdown_rows(&mut rows, label_fn, &mut items)?;
        }
        (None, Some(pf)) => {
            let sql = format!(
                "SELECT {column}, COUNT(*), COALESCE(SUM(total_bytes), 0)
                 FROM download_stats_events
                 WHERE status = 'finished' AND platform = ?1
                 GROUP BY {column}
                 ORDER BY COUNT(*) DESC, SUM(total_bytes) DESC"
            );
            let mut stmt = connection
                .prepare(&sql)
                .map_err(|err| format!("查询分布统计失败: {err}"))?;
            let mut rows = stmt
                .query(params![pf])
                .map_err(|err| format!("执行分布统计查询失败: {err}"))?;
            collect_breakdown_rows(&mut rows, label_fn, &mut items)?;
        }
        (None, None) => {
            let sql = format!(
                "SELECT {column}, COUNT(*), COALESCE(SUM(total_bytes), 0)
                 FROM download_stats_events
                 WHERE status = 'finished'
                 GROUP BY {column}
                 ORDER BY COUNT(*) DESC, SUM(total_bytes) DESC"
            );
            let mut stmt = connection
                .prepare(&sql)
                .map_err(|err| format!("查询分布统计失败: {err}"))?;
            let mut rows = stmt
                .query([])
                .map_err(|err| format!("执行分布统计查询失败: {err}"))?;
            collect_breakdown_rows(&mut rows, label_fn, &mut items)?;
        }
    }
    Ok(items)
}

fn collect_breakdown_rows(
    rows: &mut rusqlite::Rows<'_>,
    label_fn: fn(&str) -> &'static str,
    items: &mut Vec<DownloadStatsBreakdownItem>,
) -> Result<(), String> {
    while let Some(row) = rows
        .next()
        .map_err(|err| format!("读取分布统计行失败: {err}"))?
    {
        let key: String = row.get(0).unwrap_or_default();
        items.push(DownloadStatsBreakdownItem {
            label: label_fn(&key).to_string(),
            key,
            count: row.get::<_, i64>(1).unwrap_or(0).max(0) as u64,
            traffic_bytes: row.get::<_, i64>(2).unwrap_or(0).max(0) as u64,
        });
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::runtime::save_task_records_to_db_sync;

    fn sample_task(id: &str, url: &str, status: &str, bytes: u64, resolution: &str) -> DownloadTask {
        let mut task = DownloadTask::default();
        task.id = id.to_string();
        task.url = url.to_string();
        task.status = status.to_string();
        task.media_mode = "av".to_string();
        task.resolution = Some(resolution.to_string());
        task.total_bytes = Some(bytes);
        task.downloaded_bytes = Some(bytes);
        task.duration = Some(120);
        task.elapsed_seconds = 10;
        task.finished_at = Some(Local::now().format("%Y-%m-%d %H:%M:%S").to_string());
        task
    }

    #[test]
    fn resolution_classifier_handles_audio_high_fps_and_dimensions() {
        let mut t = sample_task("a1", "https://bilibili.com/video/BV1", "finished", 10, "");
        t.container = Some("mp3".to_string());
        assert_eq!(classify_task_resolution_bucket(&t), "audio_only");

        let mut t2 = sample_task("v1", "https://bilibili.com/video/BV2", "finished", 10, "1080P 高码率");
        assert_eq!(classify_task_resolution_bucket(&t2), "1080p");

        t2.resolution = Some("1080x1920".to_string());
        assert_eq!(classify_task_resolution_bucket(&t2), "1080p");

        t2.resolution = Some("杜比视界".to_string());
        assert_eq!(classify_task_resolution_bucket(&t2), "4k");

        t2.resolution = Some("1080P60".to_string());
        assert_eq!(classify_task_resolution_bucket(&t2), "1080p");
    }

    #[test]
    fn content_type_classifier_handles_bilibili_and_youtube() {
        let mut t = sample_task("b1", "https://www.bilibili.com/video/BV1xx411c7mD", "finished", 10, "1080p");
        assert_eq!(classify_task_content_type(&t, "bilibili"), "bili_single");

        t.collection_title = Some("合集A".to_string());
        assert_eq!(classify_task_content_type(&t, "bilibili"), "bili_collection");

        t.collection_title = None;
        t.url = "https://www.bilibili.com/bangumi/play/ep12345".to_string();
        assert_eq!(classify_task_content_type(&t, "bilibili"), "bili_bangumi");

        t.url = "https://www.bilibili.com/cheese/play/ep67890".to_string();
        assert_eq!(classify_task_content_type(&t, "bilibili"), "bili_cheese");

        t.url = "https://www.youtube.com/watch?v=abc".to_string();
        assert_eq!(classify_task_content_type(&t, "youtube"), "yt_video");

        t.url = "https://www.youtube.com/shorts/xyz".to_string();
        assert_eq!(classify_task_content_type(&t, "youtube"), "yt_shorts");

        t.url = "https://www.youtube.com/live/live123".to_string();
        assert_eq!(classify_task_content_type(&t, "youtube"), "yt_live");

        t.url = "https://www.youtube.com/watch?v=abc&list=PL123".to_string();
        assert_eq!(classify_task_content_type(&t, "youtube"), "yt_playlist");
    }

    #[test]
    fn stats_backfill_record_filter_and_reset_work() {
        let tmp = std::env::temp_dir().join(format!(
            "yb_down_stats_test_{}.db",
            uuid::Uuid::new_v4()
        ));
        let t1 = sample_task(
            "t1",
            "https://www.bilibili.com/video/BV1xx411c7mD",
            "finished",
            100_000_000,
            "1080P 高码率",
        );
        let t2 = sample_task(
            "t2",
            "https://www.youtube.com/watch?v=dQw4w9WgXcQ",
            "failed",
            50_000_000,
            "2160p",
        );
        save_task_records_to_db_sync(&tmp, TASK_SCOPE_HISTORY, &[t1.clone(), t2.clone()])
            .expect("seed history");

        let stats = query_download_stats_sync(&tmp, Some("30d"), None).expect("query stats");
        assert_eq!(stats.summary.finished_count, 1);
        assert_eq!(stats.summary.failed_count, 1);
        assert_eq!(stats.summary.total_traffic_bytes, 100_000_000);
        assert_eq!(stats.platform_summaries.bilibili.finished_count, 1);
        assert_eq!(stats.platform_summaries.youtube.failed_count, 1);
        assert_eq!(stats.platforms.len(), 1);
        assert_eq!(stats.platforms[0].key, "bilibili");

        // Retry t2 -> finished should update in place without double-counting
        let mut t2_done = t2.clone();
        t2_done.status = "finished".to_string();
        record_download_stat_event_sync(&tmp, &t2_done).expect("record retry success");
        let stats2 = query_download_stats_sync(&tmp, Some("all"), None).expect("query stats2");
        assert_eq!(stats2.summary.finished_count, 2);
        assert_eq!(stats2.summary.failed_count, 0);
        assert_eq!(stats2.summary.total_traffic_bytes, 150_000_000);

        // Platform filter should narrow summary & resolutions while preserving full platforms list
        let filtered =
            query_download_stats_sync(&tmp, Some("all"), Some("youtube")).expect("query filtered");
        assert_eq!(filtered.platform_filter.as_deref(), Some("youtube"));
        assert_eq!(filtered.summary.finished_count, 1);
        assert_eq!(filtered.summary.total_traffic_bytes, 50_000_000);
        assert_eq!(filtered.platforms.len(), 2);

        // Today future hours should be None
        let today_stats = query_download_stats_sync(&tmp, Some("today"), None).expect("today");
        let now_hour = Local::now().hour() as usize;
        if now_hour < 23 {
            assert!(today_stats.trend[23].video_count.is_none());
        }

        // Pause recording
        set_download_stats_recording_enabled_sync(&tmp, false).expect("disable recording");
        let t3 = sample_task(
            "t3",
            "https://www.youtube.com/watch?v=abc",
            "finished",
            10_000_000,
            "720p",
        );
        record_download_stat_event_sync(&tmp, &t3).expect("ignored while disabled");
        let stats3 = query_download_stats_sync(&tmp, Some("all"), None).expect("query stats3");
        assert!(!stats3.recording_enabled);
        assert_eq!(stats3.summary.finished_count, 2);

        // Reset should clear and NOT backfill again
        let deleted = reset_download_stats_sync(&tmp).expect("reset");
        assert_eq!(deleted, 2);
        let stats4 = query_download_stats_sync(&tmp, Some("all"), None).expect("query stats4");
        assert_eq!(stats4.summary.finished_count, 0);

        let _ = std::fs::remove_file(&tmp);
    }

    #[test]
    fn ensure_stats_schema_recreates_tables_after_db_file_deleted_at_same_path() {
        let tmp = std::env::temp_dir().join(format!(
            "yb_down_stats_recreate_{}.db",
            uuid::Uuid::new_v4()
        ));
        let t1 = sample_task(
            "recreate-1",
            "https://www.bilibili.com/video/BV1xx411c7mD",
            "finished",
            10_000,
            "1080p",
        );
        record_download_stat_event_sync(&tmp, &t1).expect("first record");
        assert_eq!(
            query_download_stats_sync(&tmp, Some("all"), None)
                .expect("query before delete")
                .summary
                .finished_count,
            1
        );

        // Delete DB file and recreate at the exact same path
        let _ = std::fs::remove_file(&tmp);
        let _ = std::fs::remove_file(tmp.with_extension("db-wal"));
        let _ = std::fs::remove_file(tmp.with_extension("db-shm"));

        record_download_stat_event_sync(&tmp, &t1).expect("record after db recreate");
        let after = query_download_stats_sync(&tmp, Some("all"), None).expect("query after recreate");
        assert_eq!(after.summary.finished_count, 1);

        let _ = std::fs::remove_file(&tmp);
    }
}
