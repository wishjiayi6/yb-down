use std::path::PathBuf;

use chrono::{Local, TimeZone};
use dirs::download_dir;

use crate::app::models::{BiliNamingMode, DownloadNamingResolved, DownloadRequest, DownloadTask};
use crate::app::preview::{
    extract_query_param, fetch_video_info_async, is_bilibili_url, is_youtube_url,
    resolve_collection_entries,
};
use crate::app::runtime::{now_seconds, sanitize_output_title};
use crate::app::{
    build_task_from_entry, build_task_from_preview, build_task_from_selected_entry,
    build_task_from_video_info, with_task_preferences,
};

/// 判断路径段（去掉首个点号后的扩展名）是否为 Windows 保留设备名。
pub(super) fn is_windows_reserved_device_name(name: &str) -> bool {
    let base = name
        .split('.')
        .next()
        .unwrap_or(name)
        .trim()
        .to_ascii_uppercase();
    matches!(
        base.as_str(),
        "CON"
            | "PRN"
            | "AUX"
            | "NUL"
            | "COM1"
            | "COM2"
            | "COM3"
            | "COM4"
            | "COM5"
            | "COM6"
            | "COM7"
            | "COM8"
            | "COM9"
            | "LPT1"
            | "LPT2"
            | "LPT3"
            | "LPT4"
            | "LPT5"
            | "LPT6"
            | "LPT7"
            | "LPT8"
            | "LPT9"
    )
}

/// 清洗单个路径片段，过滤非法字符、控制字符、尾随点号/空格及 Windows 保留设备名。
fn sanitize_path_segment(value: &str) -> Option<String> {
    let mut sanitized = String::new();
    let mut last_was_space = false;

    for ch in value.chars() {
        if ch.is_control() && !ch.is_whitespace() {
            continue;
        }
        let mapped = match ch {
            '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|' => '_',
            _ => ch,
        };

        if mapped.is_whitespace() {
            if !last_was_space {
                sanitized.push(' ');
            }
            last_was_space = true;
        } else {
            sanitized.push(mapped);
            last_was_space = false;
        }
    }

    let mut trimmed = sanitized
        .trim_matches(|ch: char| ch.is_whitespace() || ch == '.')
        .to_string();

    if trimmed.is_empty() {
        return None;
    }

    if is_windows_reserved_device_name(&trimmed) {
        trimmed = format!("_{trimmed}");
    }

    Some(trimmed)
}

/// 单个文件夹路径段最大字符数（防止多层拼接触发 Windows MAX_PATH 260 字符限制）。
const MAX_FOLDER_SEGMENT_CHARS: usize = 90;
/// 最终文件名主干最大字符数（留出扩展名与临时后缀空间）。
const MAX_FILE_NAME_SEGMENT_CHARS: usize = 120;

/// 按字符数安全截断路径段，并再次清理尾部空白/点号及 Windows 保留名。
fn truncate_path_segment(value: &str, max_chars: usize) -> Option<String> {
    let truncated: String = value.chars().take(max_chars).collect();
    let mut trimmed = truncated
        .trim_matches(|ch: char| ch.is_whitespace() || ch == '.')
        .to_string();
    if trimmed.is_empty() {
        return None;
    }
    if is_windows_reserved_device_name(&trimmed) {
        trimmed = format!("_{trimmed}");
    }
    Some(trimmed)
}

/// 清洗并拼接命名规则生成的多个路径片段，按需根据最大字符数安全截断。
fn join_naming_segments(values: &[String], max_chars: Option<usize>) -> Option<String> {
    let parts = values
        .iter()
        .filter_map(|value| sanitize_path_segment(value))
        .collect::<Vec<_>>();
    if parts.is_empty() {
        None
    } else {
        let joined = parts.join(" ");
        match max_chars {
            Some(limit) => truncate_path_segment(&joined, limit),
            None => sanitize_path_segment(&joined),
        }
    }
}

/// 根据请求类型判断当前应使用单视频还是合集命名规则。
fn resolve_bili_naming_mode(request: &DownloadRequest) -> BiliNamingMode {
    if request.download_collection
        || request
            .selected_entries
            .as_ref()
            .is_some_and(|entries| !entries.is_empty())
    {
        BiliNamingMode::Collection
    } else {
        BiliNamingMode::Single
    }
}

/// 根据任务媒体模式返回展示用的媒体类型文案。
fn resolve_media_type_label(task: &DownloadTask) -> String {
    match task.media_mode.as_str() {
        "audio" => "音频".to_string(),
        "video" => "视频".to_string(),
        _ => "音视频".to_string(),
    }
}

/// 提取下载任务 ID 的简短展示片段。
fn resolve_download_id(task: &DownloadTask) -> Option<String> {
    task.id.split('-').next().map(|value| value.to_string())
}

/// 将下载开始时间戳格式化为可展示文本。
fn format_download_started_at(download_started_at: u64) -> String {
    let timestamp = i64::try_from(download_started_at).unwrap_or_default();
    Local
        .timestamp_opt(timestamp, 0)
        .single()
        .map(|value| value.format("%Y-%m-%d %H-%M-%S").to_string())
        .unwrap_or_else(|| download_started_at.to_string())
}

/// 规范化发布时间文本，统一输出为可展示格式。
fn format_published_at(value: Option<&str>) -> Option<String> {
    let trimmed = value.map(str::trim).filter(|value| !value.is_empty())?;
    if trimmed.len() == 8 && trimmed.chars().all(|ch| ch.is_ascii_digit()) {
        return Some(format!(
            "{}-{}-{}",
            &trimmed[0..4],
            &trimmed[4..6],
            &trimmed[6..8]
        ));
    }

    if trimmed.len() == 10 && trimmed.chars().all(|ch| ch.is_ascii_digit()) {
        let timestamp = trimmed.parse::<i64>().ok()?;
        return Local
            .timestamp_opt(timestamp, 0)
            .single()
            .map(|value| value.format("%Y-%m-%d %H-%M-%S").to_string())
            .or_else(|| Some(trimmed.to_string()));
    }

    Some(trimmed.to_string())
}

/// 从 B 站链接中回退提取 BV 号。
fn resolve_bili_bv_id_from_url(url: &str) -> Option<String> {
    let trimmed = url.trim();
    if trimmed.is_empty() {
        return None;
    }
    extract_path_value_after(trimmed, "/video/")
        .filter(|value| value.to_ascii_uppercase().starts_with("BV") && value.len() >= 10)
        .or_else(|| {
            extract_query_param(trimmed, "bvid")
                .map(str::to_string)
                .filter(|value| value.to_ascii_uppercase().starts_with("BV") && value.len() >= 10)
        })
}

/// 从 B 站链接中回退提取 AV 号。
fn resolve_bili_av_id_from_url(url: &str) -> Option<String> {
    let trimmed = url.trim();
    if trimmed.is_empty() {
        return None;
    }
    extract_path_value_after(trimmed, "/video/")
        .filter(|value| {
            let lower = value.to_ascii_lowercase();
            lower.starts_with("av")
                && lower.len() > 2
                && lower[2..].chars().all(|ch| ch.is_ascii_digit())
        })
        .or_else(|| {
            extract_query_param(trimmed, "aid")
                .filter(|value| !value.is_empty() && value.chars().all(|ch| ch.is_ascii_digit()))
                .map(|value| format!("av{value}"))
        })
}

/// 按命名规则键名解析 B 站任务可用的占位值。
fn resolve_bili_rule_values(
    key: &str,
    task: &DownloadTask,
    request: &DownloadRequest,
    download_started_at: u64,
) -> Option<String> {
    match key {
        "视频标题" => task.title.clone(),
        "合集标题" => task.collection_title.clone(),
        "分P/单集标题" | "单集标题" => task.entry_title.clone().or_else(|| task.title.clone()),
        "媒体类型" => Some(resolve_media_type_label(task)),
        "下载编号" => resolve_download_id(task),
        "发布时间" => format_published_at(task.published_at.as_deref()),
        "下载时间" => Some(format_download_started_at(download_started_at)),
        "UP主昵称" => task.uploader.clone(),
        "UP主 UID" | "UP主UID" => task.uploader_uid.clone(),
        "AV号" => task
            .av_id
            .clone()
            .or_else(|| resolve_bili_av_id_from_url(task.url.as_str())),
        "BV号" => task
            .bv_id
            .clone()
            .or_else(|| resolve_bili_bv_id_from_url(task.url.as_str())),
        "CID" => task.cid.clone(),
        "集合ID" | "集合ID/系列ID" => task
            .collection_id
            .clone()
            .or_else(|| {
                request
                    .preview
                    .as_ref()
                    .and_then(|preview| preview.collection_id.clone())
            })
            .or_else(|| resolve_bili_collection_id(task.url.as_str()))
            .or_else(|| resolve_bili_collection_id(request.url.as_str())),
        "分辨率" => task.resolution.clone(),
        "比特率" => task.audio_quality.clone(),
        "编码格式" => task.codec.clone(),
        "流媒体格式" => task.container.clone(),
        _ => None,
    }
}

/// 从 YouTube 链接中提取视频 ID。
fn resolve_youtube_video_id(url: &str) -> Option<String> {
    let trimmed = url.trim();
    if trimmed.is_empty() {
        return None;
    }

    extract_query_param(trimmed, "v")
        .map(str::to_string)
        .or_else(|| extract_query_param(trimmed, "vi").map(str::to_string))
        .or_else(|| extract_path_value_after(trimmed, "youtu.be/"))
        .or_else(|| extract_path_value_after(trimmed, "/shorts/"))
        .or_else(|| extract_path_value_after(trimmed, "/embed/"))
        .or_else(|| extract_path_value_after(trimmed, "/live/"))
}

/// 从任务或请求链接中提取 YouTube 播放列表 ID。
fn resolve_youtube_playlist_id(task: &DownloadTask, request: &DownloadRequest) -> Option<String> {
    task.collection_id
        .clone()
        .filter(|value| !value.trim().is_empty())
        .or_else(|| extract_query_param(task.url.as_str(), "list").map(str::to_string))
        .or_else(|| extract_query_param(request.url.as_str(), "list").map(str::to_string))
}

/// 解析 YouTube 播放列表标题，必要时回退到预览标题。
fn resolve_youtube_playlist_title(
    task: &DownloadTask,
    request: &DownloadRequest,
) -> Option<String> {
    task.collection_title.clone().or_else(|| {
        request
            .preview
            .as_ref()
            .and_then(|preview| preview.collection_title.clone())
    })
}

/// 从任务信息或链接中提取 YouTube 频道 ID。
fn resolve_youtube_channel_id(task: &DownloadTask, request: &DownloadRequest) -> Option<String> {
    task.uploader_uid
        .clone()
        .or_else(|| extract_path_value_after(task.url.as_str(), "/channel/"))
        .or_else(|| extract_path_value_after(request.url.as_str(), "/channel/"))
}

/// 从 URL 的指定路径片段后提取标识值。
fn extract_path_value_after(url: &str, marker: &str) -> Option<String> {
    let start = url.find(marker)? + marker.len();
    let suffix = &url[start..];
    let value = suffix
        .split(['&', '#', '/', '?'])
        .next()
        .map(str::trim)
        .filter(|item| !item.is_empty())?;
    Some(value.to_string())
}

/// 按命名规则键名解析 YouTube 任务可用的占位值。
fn resolve_youtube_rule_values(
    key: &str,
    task: &DownloadTask,
    request: &DownloadRequest,
    download_started_at: u64,
) -> Option<String> {
    match key {
        "视频标题" => task.title.clone(),
        "播放列表标题" => resolve_youtube_playlist_title(task, request),
        "单集标题" => task.entry_title.clone().or_else(|| task.title.clone()),
        "媒体类型" => Some(resolve_media_type_label(task)),
        "下载编号" => resolve_download_id(task),
        "上传日期" => format_published_at(task.published_at.as_deref()),
        "下载时间" => Some(format_download_started_at(download_started_at)),
        "频道名称" => task.uploader.clone(),
        "频道 ID" | "频道ID" => resolve_youtube_channel_id(task, request),
        "视频 ID" | "视频ID" => resolve_youtube_video_id(task.url.as_str()),
        "播放列表 ID" | "播放列表ID" => resolve_youtube_playlist_id(task, request),
        "分辨率" => task.resolution.clone(),
        "比特率" => task.audio_quality.clone(),
        "编码格式" => task.codec.clone(),
        "流媒体格式" => task.container.clone(),
        _ => None,
    }
}

/// 从 B 站链接中提取合集/番剧/课堂/收藏夹标识。
fn resolve_bili_collection_id(url: &str) -> Option<String> {
    let trimmed = url.trim();
    if trimmed.is_empty() {
        return None;
    }

    extract_bili_collection_id_from_query(trimmed, "media_id")
        .or_else(|| extract_bili_collection_id_from_query(trimmed, "fid"))
        .or_else(|| extract_bili_collection_id_from_query(trimmed, "season_id"))
        .or_else(|| extract_bili_collection_id_from_query(trimmed, "series_id"))
        .or_else(|| extract_bili_collection_id_from_path(trimmed, "/bangumi/play/ss", "ss"))
        .or_else(|| extract_bili_collection_id_from_path(trimmed, "/bangumi/play/ep", "ep"))
        .or_else(|| extract_bili_collection_id_from_path(trimmed, "/cheese/play/ss", "cheese_ss"))
        .or_else(|| extract_bili_collection_id_from_path(trimmed, "/cheese/play/ep", "cheese_ep"))
        .or_else(|| extract_bili_collection_id_from_path(trimmed, "/lists/", "list"))
        .or_else(|| extract_bili_collection_id_from_path(trimmed, "/list/ml", "ml"))
        .or_else(|| extract_bili_collection_id_from_path(trimmed, "space.bilibili.com/", "mid"))
}

/// 从查询参数中提取 B 站合集标识（要求参数名前存在 `?` 或 `&` 边界，避免 `my_fid=` 误命中 `fid=`）。
fn extract_bili_collection_id_from_query(url: &str, key: &str) -> Option<String> {
    let marker = format!("{key}=");
    let bytes = url.as_bytes();
    let mut search_from = 0usize;
    while let Some(rel) = url[search_from..].find(&marker) {
        let idx = search_from + rel;
        let has_boundary = idx > 0 && matches!(bytes[idx - 1], b'?' | b'&');
        let start = idx + marker.len();
        if has_boundary {
            let value = &url[start..];
            return value
                .split(['&', '#', '/', '?'])
                .next()
                .map(str::trim)
                .filter(|item| !item.is_empty())
                .map(ToString::to_string);
        }
        search_from = start;
    }
    None
}

/// 从路径片段中提取 B 站合集标识。
fn extract_bili_collection_id_from_path(url: &str, marker: &str, prefix: &str) -> Option<String> {
    let start = url.find(marker)? + marker.len();
    let suffix = &url[start..];
    let id = suffix
        .split(['&', '#', '/', '?'])
        .next()
        .map(str::trim)
        .filter(|value| !value.is_empty())?;
    Some(format!("{prefix}:{id}"))
}

/// 按当前规则渲染 B 站命名片段文本。
fn render_bili_naming_segments(
    rule_values: &[String],
    task: &DownloadTask,
    request: &DownloadRequest,
    download_started_at: u64,
    max_chars: usize,
    auto_truncate: bool,
) -> Option<String> {
    let resolved = rule_values
        .iter()
        .filter_map(|value| {
            resolve_bili_rule_values(value.as_str(), task, request, download_started_at)
        })
        .collect::<Vec<_>>();
    let limit = auto_truncate.then_some(max_chars);
    join_naming_segments(&resolved, limit)
}

/// 按当前规则渲染 YouTube 命名片段文本。
fn render_youtube_naming_segments(
    rule_values: &[String],
    task: &DownloadTask,
    request: &DownloadRequest,
    download_started_at: u64,
    max_chars: usize,
    auto_truncate: bool,
) -> Option<String> {
    let resolved = rule_values
        .iter()
        .filter_map(|value| {
            resolve_youtube_rule_values(value.as_str(), task, request, download_started_at)
        })
        .collect::<Vec<_>>();
    let limit = auto_truncate.then_some(max_chars);
    join_naming_segments(&resolved, limit)
}

/// 过滤不适合放在 B 站合集外层目录中的单集维度规则项（如单集发布时间），避免同一合集被拆散到多个目录。
fn filter_bili_outer_collection_rules(rule_values: &[String]) -> Vec<String> {
    rule_values
        .iter()
        .filter(|value| value.as_str() != "发布时间")
        .cloned()
        .collect()
}

/// 过滤不适合放在 YouTube 合集外层目录中的命名规则项。
fn filter_youtube_outer_collection_rules(rule_values: &[String]) -> Vec<String> {
    rule_values
        .iter()
        .filter(|value| value.as_str() != "上传日期" && value.as_str() != "下载时间")
        .cloned()
        .collect()
}

/// 将 B 站命名规则应用到下载任务的输出目录和文件名。
fn apply_bili_naming_with_mode(
    request: &DownloadRequest,
    mut task: DownloadTask,
    output_dir: &str,
    download_started_at: u64,
    mode: BiliNamingMode,
) -> DownloadTask {
    if task.collection_id.is_none() {
        task.collection_id = request
            .preview
            .as_ref()
            .and_then(|preview| preview.collection_id.clone())
            .or_else(|| resolve_bili_collection_id(task.url.as_str()))
            .or_else(|| resolve_bili_collection_id(request.url.as_str()));
    }
    let rules = &request.naming_templates.bili;
    let outer_rule_values = match mode {
        BiliNamingMode::Single => rules.outer_folder.single.clone(),
        BiliNamingMode::Collection => {
            filter_bili_outer_collection_rules(&rules.outer_folder.collection)
        }
    };
    let sub_rule_values = match mode {
        BiliNamingMode::Single => &rules.sub_folder.single,
        BiliNamingMode::Collection => &rules.sub_folder.collection,
    };
    let file_rule_values = match mode {
        BiliNamingMode::Single => &rules.file_name.single,
        BiliNamingMode::Collection => &rules.file_name.collection,
    };
    let fallback_auto_truncate = request.naming_templates.auto_truncate;
    let outer_folder = render_bili_naming_segments(
        &outer_rule_values,
        &task,
        request,
        download_started_at,
        MAX_FOLDER_SEGMENT_CHARS,
        rules
            .outer_folder
            .resolve_auto_truncate(&mode, fallback_auto_truncate),
    );
    let sub_folder = render_bili_naming_segments(
        sub_rule_values,
        &task,
        request,
        download_started_at,
        MAX_FOLDER_SEGMENT_CHARS,
        rules
            .sub_folder
            .resolve_auto_truncate(&mode, fallback_auto_truncate),
    );
    let file_name = render_bili_naming_segments(
        file_rule_values,
        &task,
        request,
        download_started_at,
        MAX_FILE_NAME_SEGMENT_CHARS,
        rules
            .file_name
            .resolve_auto_truncate(&mode, fallback_auto_truncate),
    );

    let mut next_output_dir = PathBuf::from(output_dir);
    if let Some(ref value) = outer_folder {
        next_output_dir.push(value);
    }
    if let Some(ref value) = sub_folder {
        next_output_dir.push(value);
    }

    let previous_resolved_file_name = task
        .naming_resolved
        .as_ref()
        .and_then(|resolved| resolved.file_name.clone());
    task.output_dir = next_output_dir.to_string_lossy().to_string();
    if previous_resolved_file_name.is_none() || previous_resolved_file_name != file_name {
        task.file_name = file_name.clone();
    }
    task.naming_resolved = Some(DownloadNamingResolved {
        outer_folder,
        sub_folder,
        file_name,
        base_output_dir: Some(output_dir.to_string()),
        naming_mode: Some(mode),
        download_started_at: Some(download_started_at),
    });
    task
}

/// 将 YouTube 命名规则应用到下载任务的输出目录和文件名。
fn apply_youtube_naming_with_mode(
    request: &DownloadRequest,
    mut task: DownloadTask,
    output_dir: &str,
    download_started_at: u64,
    mode: BiliNamingMode,
) -> DownloadTask {
    if task.collection_id.is_none() {
        task.collection_id = resolve_youtube_playlist_id(&task, request);
    }
    let rules = &request.naming_templates.youtube;
    let outer_rule_values = match mode {
        BiliNamingMode::Single => &rules.outer_folder.single,
        BiliNamingMode::Collection => &rules.outer_folder.collection,
    };
    let sub_rule_values = match mode {
        BiliNamingMode::Single => &rules.sub_folder.single,
        BiliNamingMode::Collection => &rules.sub_folder.collection,
    };
    let file_rule_values = match mode {
        BiliNamingMode::Single => &rules.file_name.single,
        BiliNamingMode::Collection => &rules.file_name.collection,
    };
    let filtered_outer_rule_values = match mode {
        BiliNamingMode::Single => outer_rule_values.to_vec(),
        BiliNamingMode::Collection => filter_youtube_outer_collection_rules(outer_rule_values),
    };
    let fallback_auto_truncate = request.naming_templates.auto_truncate;
    let outer_folder = render_youtube_naming_segments(
        &filtered_outer_rule_values,
        &task,
        request,
        download_started_at,
        MAX_FOLDER_SEGMENT_CHARS,
        rules
            .outer_folder
            .resolve_auto_truncate(&mode, fallback_auto_truncate),
    );
    let sub_folder = render_youtube_naming_segments(
        sub_rule_values,
        &task,
        request,
        download_started_at,
        MAX_FOLDER_SEGMENT_CHARS,
        rules
            .sub_folder
            .resolve_auto_truncate(&mode, fallback_auto_truncate),
    );
    let file_name = render_youtube_naming_segments(
        file_rule_values,
        &task,
        request,
        download_started_at,
        MAX_FILE_NAME_SEGMENT_CHARS,
        rules
            .file_name
            .resolve_auto_truncate(&mode, fallback_auto_truncate),
    );

    let mut next_output_dir = PathBuf::from(output_dir);
    if let Some(ref value) = outer_folder {
        next_output_dir.push(value);
    }
    if let Some(ref value) = sub_folder {
        next_output_dir.push(value);
    }

    let previous_resolved_file_name = task
        .naming_resolved
        .as_ref()
        .and_then(|resolved| resolved.file_name.clone());
    task.output_dir = next_output_dir.to_string_lossy().to_string();
    if previous_resolved_file_name.is_none() || previous_resolved_file_name != file_name {
        task.file_name = file_name.clone();
    }
    task.naming_resolved = Some(DownloadNamingResolved {
        outer_folder,
        sub_folder,
        file_name,
        base_output_dir: Some(output_dir.to_string()),
        naming_mode: Some(mode),
        download_started_at: Some(download_started_at),
    });
    task
}

/// 按站点类型为下载任务应用对应的命名规则（支持同一批次共享 `download_started_at`）。
pub(in crate::app) fn apply_download_naming(
    request: &DownloadRequest,
    task: DownloadTask,
    output_dir: &str,
    download_started_at: u64,
) -> DownloadTask {
    let mode = resolve_bili_naming_mode(request);
    let mut named = if is_bilibili_url(&request.url) || is_bilibili_url(&task.url) {
        apply_bili_naming_with_mode(request, task, output_dir, download_started_at, mode)
    } else if is_youtube_url(&request.url) || is_youtube_url(&task.url) {
        apply_youtube_naming_with_mode(request, task, output_dir, download_started_at, mode)
    } else {
        task
    };

    if let Some(clip) = crate::app::download::clip::resolve_clip_config(request) {
        let base_stem = named
            .file_name
            .as_deref()
            .or(named.title.as_deref())
            .map(sanitize_output_title)
            .filter(|value| !value.is_empty());
        if let Some(stem) = base_stem {
            named.file_name = Some(crate::app::download::clip::append_clip_suffix_to_file_name(
                &stem, &clip,
            ));
        }
    }

    named
}

/// 判断当前激活的命名规则是否依赖任务尚未补全的元数据字段（如 YouTube 合集上传日期、B 站 CID/集合ID）。
pub(in crate::app) fn naming_rules_require_hydration(
    task: &DownloadTask,
    request: &DownloadRequest,
) -> bool {
    let mode = task
        .naming_resolved
        .as_ref()
        .and_then(|resolved| resolved.naming_mode.clone())
        .unwrap_or_else(|| resolve_bili_naming_mode(request));

    if is_bilibili_url(&task.url) || is_bilibili_url(&request.url) {
        let rules = &request.naming_templates.bili;
        let active_tokens = match mode {
            BiliNamingMode::Single => rules
                .outer_folder
                .single
                .iter()
                .chain(rules.sub_folder.single.iter())
                .chain(rules.file_name.single.iter())
                .map(String::as_str)
                .collect::<Vec<_>>(),
            BiliNamingMode::Collection => rules
                .outer_folder
                .collection
                .iter()
                .chain(rules.sub_folder.collection.iter())
                .chain(rules.file_name.collection.iter())
                .map(String::as_str)
                .collect::<Vec<_>>(),
        };
        return active_tokens.iter().any(|token| match *token {
            "CID" => task.cid.is_none(),
            "集合ID" | "集合ID/系列ID" => task.collection_id.is_none(),
            "发布时间" => task.published_at.is_none(),
            "UP主昵称" => task.uploader.is_none(),
            "UP主 UID" | "UP主UID" => task.uploader_uid.is_none(),
            _ => false,
        });
    }

    if is_youtube_url(&task.url) || is_youtube_url(&request.url) {
        let rules = &request.naming_templates.youtube;
        let active_tokens = match mode {
            BiliNamingMode::Single => rules
                .outer_folder
                .single
                .iter()
                .chain(rules.sub_folder.single.iter())
                .chain(rules.file_name.single.iter())
                .map(String::as_str)
                .collect::<Vec<_>>(),
            BiliNamingMode::Collection => rules
                .outer_folder
                .collection
                .iter()
                .chain(rules.sub_folder.collection.iter())
                .chain(rules.file_name.collection.iter())
                .map(String::as_str)
                .collect::<Vec<_>>(),
        };
        return active_tokens.iter().any(|token| match *token {
            "上传日期" => task.published_at.is_none(),
            "频道名称" => task.uploader.is_none(),
            "频道 ID" | "频道ID" => task.uploader_uid.is_none(),
            _ => false,
        });
    }

    false
}

/// 在下载前元数据补全完成后，沿用原批次的基础目录、命名模式与时间戳重新渲染命名。
pub(in crate::app) fn reapply_download_naming_after_hydration(
    request: &DownloadRequest,
    task: DownloadTask,
) -> DownloadTask {
    let Some(resolved) = task.naming_resolved.as_ref() else {
        return task;
    };
    let Some(base_output_dir) = resolved
        .base_output_dir
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(ToString::to_string)
    else {
        return task;
    };
    let mode = resolved
        .naming_mode
        .clone()
        .unwrap_or_else(|| resolve_bili_naming_mode(request));
    let download_started_at = resolved
        .download_started_at
        .unwrap_or_else(now_seconds);

    if is_bilibili_url(&task.url) || is_bilibili_url(&request.url) {
        return apply_bili_naming_with_mode(
            request,
            task,
            &base_output_dir,
            download_started_at,
            mode,
        );
    }
    if is_youtube_url(&task.url) || is_youtube_url(&request.url) {
        return apply_youtube_naming_with_mode(
            request,
            task,
            &base_output_dir,
            download_started_at,
            mode,
        );
    }
    task
}

/// 解析最终输出目录；若请求未指定，则回退到系统默认下载目录。
pub(super) fn resolve_output_dir(request: &DownloadRequest) -> Result<String, String> {
    request
        .output_dir
        .clone()
        .filter(|dir| !dir.trim().is_empty())
        .or_else(|| download_dir().map(|dir| dir.to_string_lossy().to_string()))
        .ok_or_else(|| "无法推断默认下载目录，请手动填写输出目录".to_string())
}

/// 根据下载请求和输出目录构建初始下载任务。
pub(super) fn build_download_task(request: &DownloadRequest, output_dir: &str) -> DownloadTask {
    let task = with_task_preferences(
        build_task_from_preview(&request.url, output_dir, request.preview.as_ref()),
        request,
    );
    apply_download_naming(request, task, output_dir, now_seconds())
}

/// 为同批次中落在同一输出目录且主文件名（按最终落盘清洗结果）相同的合集任务自动追加编号，避免临时文件与成片互相覆盖。
fn dedupe_collection_task_output_names(tasks: &mut [DownloadTask]) {
    let mut used_keys: std::collections::HashSet<(String, String)> =
        std::collections::HashSet::new();
    for task in tasks.iter_mut() {
        let stem = task
            .file_name
            .as_deref()
            .or(task.title.as_deref())
            .map(str::trim)
            .filter(|value| !value.is_empty())
            .unwrap_or("video")
            .to_string();
        let dir_key = task.output_dir.trim().to_ascii_lowercase();
        let make_key = |name: &str| {
            let normalized = sanitize_output_title(name);
            let final_stem = if normalized.is_empty() {
                "video".to_string()
            } else {
                normalized
            };
            (dir_key.clone(), final_stem.to_ascii_lowercase())
        };
        if used_keys.insert(make_key(&stem)) {
            continue;
        }
        let mut suffix = 2_usize;
        loop {
            let candidate = format!("{stem} ({suffix})");
            if used_keys.insert(make_key(&candidate)) {
                task.file_name = Some(candidate);
                break;
            }
            suffix += 1;
        }
    }
}

fn stamp_collection_group_metadata(request: &DownloadRequest, tasks: &mut [DownloadTask]) {
    if tasks.len() <= 1 {
        return;
    }
    let group_id = format!("col-{}", uuid::Uuid::new_v4());
    let total_count = tasks.len() as u32;
    let fallback_title = request
        .preview
        .as_ref()
        .and_then(|preview| preview.collection_title.as_deref())
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(ToOwned::to_owned)
        .or_else(|| {
            tasks.iter().find_map(|task| {
                task.collection_title
                    .as_deref()
                    .map(str::trim)
                    .filter(|value| !value.is_empty())
                    .map(ToOwned::to_owned)
            })
        })
        .or_else(|| {
            tasks.first().and_then(|task| {
                task.title
                    .as_deref()
                    .map(str::trim)
                    .filter(|value| !value.is_empty())
                    .map(ToOwned::to_owned)
            })
        })
        .unwrap_or_else(|| "合集下载".to_string());

    for (index, task) in tasks.iter_mut().enumerate() {
        task.collection_group_id = Some(group_id.clone());
        task.collection_order = Some(index as u32);
        task.collection_total_count = Some(total_count);
        if task
            .collection_title
            .as_deref()
            .map(str::trim)
            .unwrap_or("")
            .is_empty()
        {
            task.collection_title = Some(fallback_title.clone());
        }
    }
}

/// 根据合集条目批量构建下载任务列表。
pub(super) async fn build_collection_tasks(
    request: &DownloadRequest,
    output_dir: &str,
) -> Result<Vec<DownloadTask>, String> {
    // 同一批合集任务共享同一个下载时间戳，避免跨秒边界被拆进两个外层目录。
    let batch_started_at = now_seconds();
    if let Some(selected_entries) = request.selected_entries.clone() {
        if selected_entries.is_empty() {
            return Ok(Vec::new());
        }

        let mut tasks: Vec<DownloadTask> = selected_entries
            .iter()
            .map(|entry| {
                let task = with_task_preferences(
                    build_task_from_selected_entry(entry, output_dir),
                    request,
                );
                apply_download_naming(request, task, output_dir, batch_started_at)
            })
            .collect();
        dedupe_collection_task_output_names(&mut tasks);
        stamp_collection_group_metadata(request, &mut tasks);
        return Ok(tasks);
    }

    let video_info = fetch_video_info_async(request).await?;
    let mut tasks = match resolve_collection_entries(request, &video_info).await {
        Ok(entries) if !entries.is_empty() => entries
            .iter()
            .map(|entry| {
                let task =
                    with_task_preferences(build_task_from_entry(entry, output_dir), request);
                apply_download_naming(request, task, output_dir, batch_started_at)
            })
            .collect(),
        _ => vec![apply_download_naming(
            request,
            with_task_preferences(
                build_task_from_video_info(&request.url, output_dir, &video_info),
                request,
            ),
            output_dir,
            batch_started_at,
        )],
    };
    dedupe_collection_task_output_names(&mut tasks);
    stamp_collection_group_metadata(request, &mut tasks);
    Ok(tasks)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::models::{
        BiliNamingRuleSet, DownloadNamingTemplates, PreviewSeed, SelectedEntry,
        YoutubeNamingTemplateSet,
    };
    use tauri::async_runtime;

    #[test]
    fn resolve_bili_ids_and_truncate_long_segments() {
        assert_eq!(
            resolve_bili_bv_id_from_url("https://www.bilibili.com/video/BV1xx411c7mD?p=2"),
            Some("BV1xx411c7mD".to_string())
        );
        assert_eq!(
            resolve_bili_av_id_from_url("https://www.bilibili.com/video/av170001"),
            Some("av170001".to_string())
        );
        assert_eq!(
            resolve_bili_collection_id("https://www.bilibili.com/bangumi/play/ss28747"),
            Some("ss:28747".to_string())
        );
        assert_eq!(
            resolve_bili_collection_id("https://www.bilibili.com/cheese/play/ss1234"),
            Some("cheese_ss:1234".to_string())
        );
        let long_title = "超长标题".repeat(50);
        let truncated = join_naming_segments(&[long_title.clone()], Some(MAX_FOLDER_SEGMENT_CHARS))
            .expect("should truncate long segment");
        assert!(truncated.chars().count() <= MAX_FOLDER_SEGMENT_CHARS);
        let untruncated = join_naming_segments(&[long_title.clone()], None)
            .expect("should keep full length when auto_truncate is disabled");
        assert_eq!(untruncated.chars().count(), long_title.chars().count());
    }

    /// 构造测试用的基础下载请求。
    fn base_request(url: &str) -> DownloadRequest {
        DownloadRequest {
            url: url.to_string(),
            output_dir: None,
            extra_args: None,
            cookies_from_browser: None,
            cookies_file: None,
            youtube_cookie_mode: None,
            proxy_mode: None,
            proxy_address: None,
            proxy_port: None,
            proxy_username: None,
            proxy_password: None,
            bili_parse_mode: None,
            bili_cdn_host: None,
            bili_collection_parse_mode: None,
            hardware_accel: None,
            speed_limit: None,
            concurrent_fragments: None,
            max_concurrent_downloads: None,
            youtube_collection_request_pacing_mode: None,
            media_mode: "av".to_string(),
            selected_resolution: None,
            selected_container: None,
            selected_thumbnail_format: None,
            selected_subtitles: None,
            subtitle_format: None,
            embed_subtitles_mode: None,
            audio_quality: None,
            codec: None,
            audio_codec: None,
            selected_audio_track: None,
            youtube_channel_parse_scope: None,
            bilibili_space_parse_scope: None,
            bilibili_favorite_parse_scope: None,
            debug_request_id: None,
            debug_request_source: None,
            download_collection: false,
            selected_entries: None,
            preview: None,
            download_danmaku: false,
            download_thumbnail: false,
            download_subtitles: false,
            clip_enabled: false,
            clip_start: None,
            clip_end: None,
            clip_mode: None,
            clip_subtitle_danmaku_mode: None,
            naming_templates: DownloadNamingTemplates::default(),
        }
    }

    #[test]
    /// 支持从常见 YouTube 链接中解析视频 ID。
    fn resolve_youtube_video_id_supports_watch_and_short_links() {
        assert_eq!(
            resolve_youtube_video_id("https://www.youtube.com/watch?v=dQw4w9WgXcQ"),
            Some("dQw4w9WgXcQ".to_string())
        );
        assert_eq!(
            resolve_youtube_video_id("https://youtu.be/dQw4w9WgXcQ?t=42"),
            Some("dQw4w9WgXcQ".to_string())
        );
        assert_eq!(
            resolve_youtube_video_id("https://www.youtube.com/shorts/dQw4w9WgXcQ?feature=share"),
            Some("dQw4w9WgXcQ".to_string())
        );
    }

    #[test]
    fn extract_bili_collection_id_from_query_requires_param_boundary() {
        assert_eq!(
            extract_bili_collection_id_from_query("https://space.bilibili.com/1/favlist?my_fid=999", "fid"),
            None
        );
        assert_eq!(
            extract_bili_collection_id_from_query(
                "https://space.bilibili.com/1/favlist?my_fid=999&fid=123",
                "fid"
            ),
            Some("123".to_string())
        );
    }

    #[test]
    /// 为 YouTube 合集任务生成输出目录和文件名。
    fn apply_youtube_naming_builds_output_dir_and_file_name() {
        let mut request = base_request("https://www.youtube.com/playlist?list=PL1234567890ABCDE");
        request.download_collection = true;
        request.naming_templates.youtube.outer_folder.collection = vec![
            "播放列表标题".to_string(),
            "上传日期".to_string(),
            "下载时间".to_string(),
            "频道名称".to_string(),
        ];
        request.naming_templates.youtube.sub_folder.collection =
            vec!["单集标题".to_string(), "视频 ID".to_string()];
        request.naming_templates.youtube.file_name.collection =
            vec!["视频标题".to_string(), "分辨率".to_string()];
        request.preview = Some(PreviewSeed {
            collection_title: Some("Rust 播放列表".to_string()),
            collection_id: None,
            entry_title: Some("第1集".to_string()),
            av_id: None,
            bv_id: None,
            cid: None,
            uploader: Some("OpenAI Channel".to_string()),
            uploader_uid: Some("UCOPENAI123".to_string()),
            category: None,
            published_at: Some("2025-05-01".to_string()),
            title: Some("第1集".to_string()),
            thumbnail: None,
            thumbnail_format: None,
            resolution: Some("1080p".to_string()),
            container: Some("mp4".to_string()),
            audio_quality: Some("192k".to_string()),
            codec: Some("H.264".to_string()),
            audio_codec: Some("AAC".to_string()),
            duration: None,
            total_bytes: None,
            video_total_bytes: None,
            view_count: None,
            hero_metrics: None,
        });

        let task = build_download_task(&request, "output-root");

        assert_eq!(
            PathBuf::from(&task.output_dir),
            PathBuf::from("output-root")
                .join("Rust 播放列表 OpenAI Channel")
                .join("第1集")
        );
        assert_eq!(task.file_name, Some("第1集 1080p".to_string()));
        let naming = task.naming_resolved.expect("naming should be resolved");
        assert_eq!(
            naming.outer_folder,
            Some("Rust 播放列表 OpenAI Channel".to_string())
        );
        assert_eq!(naming.sub_folder, Some("第1集".to_string()));
        assert_eq!(naming.file_name, Some("第1集 1080p".to_string()));
    }

    #[test]
    /// 从 YouTube 链接中提取视频 ID、播放列表 ID 和频道 ID。
    fn apply_youtube_naming_resolves_video_and_playlist_ids_from_urls() {
        let request = DownloadRequest {
            selected_entries: Some(vec![SelectedEntry {
                title: Some("Entry".to_string()),
                favorite_folder_title: None,
                collection_title: Some("List".to_string()),
                collection_id: None,
                collection_kind: None,
                entry_title: Some("Entry".to_string()),
                av_id: None,
                bv_id: None,
                cid: None,
                uploader: Some("Channel".to_string()),
                uploader_uid: None,
                category: None,
                published_at: None,
                access_status_label: None,
                thumbnail: None,
                duration: None,
                resolution: None,
                container: None,
                audio_quality: None,
                codec: None,
                audio_codec: None,
                total_bytes: None,
                url: "https://www.youtube.com/watch?v=dQw4w9WgXcQ&list=PL1234567890ABCDE"
                    .to_string(),
            }]),
            naming_templates: DownloadNamingTemplates {
                youtube: YoutubeNamingTemplateSet {
                    outer_folder: BiliNamingRuleSet {
                        single: Vec::new(),
                        collection: vec!["播放列表 ID".to_string()],
                        ..BiliNamingRuleSet::default()
                    },
                    sub_folder: BiliNamingRuleSet {
                        single: Vec::new(),
                        collection: vec!["视频 ID".to_string()],
                        ..BiliNamingRuleSet::default()
                    },
                    file_name: BiliNamingRuleSet {
                        single: Vec::new(),
                        collection: vec!["频道 ID".to_string()],
                        ..BiliNamingRuleSet::default()
                    },
                },
                ..DownloadNamingTemplates::default()
            },
            ..base_request("https://www.youtube.com/playlist?list=PL1234567890ABCDE")
        };

        let tasks = async_runtime::block_on(build_collection_tasks(&request, "output-root"))
            .expect("collection tasks should build");
        let task = tasks.first().expect("one task expected");

        assert_eq!(
            PathBuf::from(&task.output_dir),
            PathBuf::from("output-root")
                .join("PL1234567890ABCDE")
                .join("dQw4w9WgXcQ")
        );
        assert_eq!(task.file_name, None);
    }

    #[test]
    /// 优先使用预览中的播放列表标题生成合集外层目录。
    fn apply_youtube_naming_uses_preview_collection_title_for_collection_outer_folder() {
        let mut request = base_request("https://www.youtube.com/playlist?list=PL1234567890ABCDE");
        request.download_collection = true;
        request.preview = Some(PreviewSeed {
            collection_title: Some("Rust 播放列表".to_string()),
            collection_id: None,
            entry_title: Some("第1集".to_string()),
            av_id: None,
            bv_id: None,
            cid: None,
            uploader: Some("OpenAI Channel".to_string()),
            uploader_uid: Some("UCOPENAI123".to_string()),
            category: None,
            published_at: None,
            title: Some("Rust 播放列表".to_string()),
            thumbnail: None,
            thumbnail_format: None,
            resolution: None,
            container: None,
            audio_quality: None,
            codec: None,
            audio_codec: None,
            duration: None,
            total_bytes: None,
            video_total_bytes: None,
            view_count: None,
            hero_metrics: None,
        });
        request.naming_templates.youtube.outer_folder.collection =
            vec!["播放列表标题".to_string(), "频道名称".to_string()];
        request.selected_entries = Some(vec![SelectedEntry {
            title: Some("第1集".to_string()),
            favorite_folder_title: None,
            collection_title: None,
            collection_id: None,
            collection_kind: None,
            entry_title: Some("第1集".to_string()),
            av_id: None,
            bv_id: None,
            cid: None,
            uploader: Some("OpenAI Channel".to_string()),
            uploader_uid: Some("UCOPENAI123".to_string()),
            category: None,
            published_at: None,
            access_status_label: None,
            thumbnail: None,
            duration: None,
            resolution: None,
            container: None,
            audio_quality: None,
            codec: None,
            audio_codec: None,
            total_bytes: None,
            url: "https://www.youtube.com/watch?v=dQw4w9WgXcQ&list=PL1234567890ABCDE".to_string(),
        }]);

        let tasks = async_runtime::block_on(build_collection_tasks(&request, "output-root"))
            .expect("collection tasks should build");
        let task = tasks.first().expect("one task expected");

        assert_eq!(
            PathBuf::from(&task.output_dir),
            PathBuf::from("output-root").join("Rust 播放列表 OpenAI Channel")
        );
    }

    #[test]
    /// 当缺少播放列表标题时，不生成该命名片段，但保留其他命名片段。
    fn apply_youtube_naming_skips_missing_playlist_title_without_falling_back_to_video_title() {
        let mut request = base_request("https://www.youtube.com/playlist?list=PL1234567890ABCDE");
        request.download_collection = true;
        request.preview = Some(PreviewSeed {
            title: Some("Google AdSense 教学".to_string()),
            collection_title: None,
            collection_id: None,
            entry_title: None,
            av_id: None,
            bv_id: None,
            cid: None,
            uploader: Some("科技猎奇".to_string()),
            uploader_uid: Some("UC123".to_string()),
            category: None,
            published_at: None,
            thumbnail: None,
            thumbnail_format: None,
            resolution: None,
            container: None,
            audio_quality: None,
            codec: None,
            audio_codec: None,
            duration: None,
            total_bytes: None,
            video_total_bytes: None,
            view_count: None,
            hero_metrics: None,
        });
        request.naming_templates.youtube.outer_folder.collection = vec!["播放列表标题".to_string()];
        request.naming_templates.youtube.file_name.collection = vec!["视频标题".to_string()];
        request.selected_entries = Some(vec![SelectedEntry {
            title: Some("YouTube开通获利流程｜AdSense账号审核不过".to_string()),
            favorite_folder_title: None,
            collection_title: None,
            collection_id: None,
            collection_kind: None,
            entry_title: Some("YouTube开通获利流程｜AdSense账号审核不过".to_string()),
            av_id: None,
            bv_id: None,
            cid: None,
            uploader: Some("科技猎奇".to_string()),
            uploader_uid: Some("UC123".to_string()),
            category: None,
            published_at: None,
            access_status_label: None,
            thumbnail: None,
            duration: None,
            resolution: None,
            container: None,
            audio_quality: None,
            codec: None,
            audio_codec: None,
            total_bytes: None,
            url: "https://www.youtube.com/watch?v=dQw4w9WgXcQ&list=PL1234567890ABCDE".to_string(),
        }]);

        let tasks = async_runtime::block_on(build_collection_tasks(&request, "output-root"))
            .expect("collection tasks should build");
        let task = tasks.first().expect("one task expected");

        assert_eq!(
            PathBuf::from(&task.output_dir),
            PathBuf::from("output-root")
        );
        assert_eq!(
            task.file_name,
            Some("YouTube开通获利流程｜AdSense账号审核不过".to_string())
        );
    }

    #[test]
    /// 当缺少 B 站合集标题时，不应回退使用单视频标题生成外层目录。
    fn apply_bili_naming_skips_missing_collection_title_without_falling_back_to_video_title() {
        let mut request = base_request("https://www.bilibili.com/video/BV1xx411c7mD");
        request.naming_templates.bili.outer_folder.single = vec!["合集标题".to_string()];
        request.naming_templates.bili.file_name.single = vec!["视频标题".to_string()];
        request.preview = Some(PreviewSeed {
            title: Some("第 1 集".to_string()),
            collection_title: None,
            collection_id: None,
            entry_title: Some("第 1 集".to_string()),
            av_id: None,
            bv_id: Some("BV1xx411c7mD".to_string()),
            cid: None,
            uploader: Some("测试 UP".to_string()),
            uploader_uid: Some("123456".to_string()),
            category: None,
            published_at: None,
            thumbnail: None,
            thumbnail_format: None,
            resolution: None,
            container: None,
            audio_quality: None,
            codec: None,
            audio_codec: None,
            duration: None,
            total_bytes: None,
            video_total_bytes: None,
            view_count: None,
            hero_metrics: None,
        });

        let task = build_download_task(&request, "output-root");

        assert_eq!(
            PathBuf::from(&task.output_dir),
            PathBuf::from("output-root")
        );
        assert_eq!(task.file_name, Some("第 1 集".to_string()));
        let naming = task.naming_resolved.expect("naming should be resolved");
        assert_eq!(naming.outer_folder, None);
        assert_eq!(naming.file_name, Some("第 1 集".to_string()));
    }

    #[test]
    fn apply_bili_collection_naming_resolves_collection_id_and_cid() {
        let mut request = base_request("https://www.bilibili.com/video/BV1xx411c7mD");
        request.download_collection = true;
        request.naming_templates.bili.outer_folder.collection =
            vec!["合集标题".to_string(), "集合ID".to_string()];
        request.naming_templates.bili.file_name.collection =
            vec!["单集标题".to_string(), "CID".to_string()];
        request.selected_entries = Some(vec![SelectedEntry {
            title: Some("第一集".to_string()),
            favorite_folder_title: None,
            collection_title: Some("测试UGC合集".to_string()),
            collection_id: Some("987654".to_string()),
            collection_kind: Some("collection".to_string()),
            entry_title: Some("第一集".to_string()),
            av_id: Some("170001".to_string()),
            bv_id: Some("BV1xx411c7mD".to_string()),
            cid: Some("22334455".to_string()),
            uploader: Some("测试UP".to_string()),
            uploader_uid: Some("10086".to_string()),
            category: None,
            published_at: None,
            access_status_label: None,
            thumbnail: None,
            duration: Some(120),
            resolution: Some("1080p".to_string()),
            container: Some("mp4".to_string()),
            audio_quality: None,
            codec: None,
            audio_codec: None,
            total_bytes: Some(1024),
            url: "https://www.bilibili.com/video/BV1xx411c7mD".to_string(),
        }]);

        let tasks = async_runtime::block_on(build_collection_tasks(&request, "output-root"))
            .expect("bili collection tasks should build");
        assert_eq!(tasks.len(), 1);
        let task = &tasks[0];
        assert_eq!(
            task.output_dir,
            PathBuf::from("output-root")
                .join("测试UGC合集 987654")
                .to_string_lossy()
                .to_string()
        );
        assert_eq!(task.file_name, Some("第一集 22334455".to_string()));
    }

    #[test]
    fn reapply_youtube_collection_naming_after_hydration_fills_upload_date_and_keeps_playlist_title()
    {
        let mut request =
            base_request("https://www.youtube.com/playlist?list=PL1234567890ABCDE");
        request.download_collection = true;
        request.naming_templates.youtube.outer_folder.collection =
            vec!["播放列表标题".to_string(), "播放列表 ID".to_string()];
        request.naming_templates.youtube.file_name.collection =
            vec!["单集标题".to_string(), "上传日期".to_string()];
        request.selected_entries = Some(vec![SelectedEntry {
            title: Some("Episode 1".to_string()),
            favorite_folder_title: None,
            collection_title: Some("My Playlist".to_string()),
            collection_id: None,
            collection_kind: None,
            entry_title: Some("Episode 1".to_string()),
            av_id: None,
            bv_id: None,
            cid: None,
            uploader: Some("Demo Channel".to_string()),
            uploader_uid: Some("UC123".to_string()),
            category: None,
            published_at: None,
            access_status_label: None,
            thumbnail: None,
            duration: Some(120),
            resolution: Some("1080p".to_string()),
            container: Some("mp4".to_string()),
            audio_quality: None,
            codec: None,
            audio_codec: None,
            total_bytes: Some(1024),
            url: "https://www.youtube.com/watch?v=dQw4w9WgXcQ".to_string(),
        }]);

        let tasks = async_runtime::block_on(build_collection_tasks(&request, "output-root"))
            .expect("youtube collection tasks should build");
        assert_eq!(tasks.len(), 1);
        let mut task = tasks[0].clone();
        let item_request = build_collection_download_request(&request, &task);
        assert!(naming_rules_require_hydration(&task, &item_request));
        assert_eq!(task.file_name, Some("Episode 1".to_string()));

        task.published_at = Some("2025-03-14".to_string());
        let reapplied = reapply_download_naming_after_hydration(&item_request, task);
        assert_eq!(
            reapplied.output_dir,
            PathBuf::from("output-root")
                .join("My Playlist PL1234567890ABCDE")
                .to_string_lossy()
                .to_string()
        );
        assert_eq!(
            reapplied.file_name,
            Some("Episode 1 2025-03-14".to_string())
        );
        assert!(!naming_rules_require_hydration(&reapplied, &item_request));
    }

    #[test]
    fn build_collection_tasks_supports_batch_video_and_audio_with_post_assets_and_dedup() {
        let req = DownloadRequest {
            url: "https://www.bilibili.com/video/BV1xx411c7mD".to_string(),
            media_mode: "audio".to_string(),
            selected_container: Some("mp3".to_string()),
            download_thumbnail: true,
            download_subtitles: true,
            download_danmaku: true,
            speed_limit: Some("limit_20mbps".to_string()),
            concurrent_fragments: Some(4),
            selected_entries: Some(vec![
                serde_json::from_value(serde_json::json!({
                    "title": "Same Title",
                    "url": "https://www.bilibili.com/video/BV1xx411c7mD?p=1",
                    "duration": 120,
                    "uploader": "UP"
                }))
                .expect("entry 1"),
                serde_json::from_value(serde_json::json!({
                    "title": "Same Title",
                    "url": "https://www.bilibili.com/video/BV1xx411c7mD?p=2",
                    "duration": 180,
                    "uploader": "UP"
                }))
                .expect("entry 2"),
            ]),
            ..Default::default()
        };

        let tasks = async_runtime::block_on(build_collection_tasks(&req, "D:/Out"))
            .expect("build collection tasks");
        assert_eq!(tasks.len(), 2);
        assert_eq!(tasks[0].media_mode, "audio");
        assert_eq!(tasks[1].media_mode, "audio");
        assert_eq!(tasks[0].speed_limit.as_deref(), Some("limit_20mbps"));
        assert_eq!(tasks[0].concurrent_fragments, Some(4));
        // Duplicate titles in same output dir get deduplicated
        assert_ne!(tasks[0].file_name, tasks[1].file_name);

        let per_item_req = build_collection_download_request(&req, &tasks[0]);
        assert!(!per_item_req.download_collection);
        assert_eq!(per_item_req.media_mode, "audio");
        assert!(per_item_req.download_thumbnail);
        assert!(per_item_req.download_subtitles);
        assert!(per_item_req.download_danmaku);
        assert_eq!(per_item_req.selected_container.as_deref(), Some("mp3"));
    }

    #[test]
    fn format_published_at_and_resolve_bili_collection_id_variants() {
        assert_eq!(format_published_at(Some("20261227")).as_deref(), Some("2026-12-27"));
        assert!(format_published_at(Some("1700000000")).is_some());
        assert_eq!(format_published_at(Some("   ")), None);

        assert!(resolve_bili_collection_id("https://www.bilibili.com/bangumi/play/ss12345").is_some());
        assert!(resolve_bili_collection_id("https://space.bilibili.com/42/favlist?fid=98765").is_some());
        assert!(resolve_bili_collection_id("https://www.bilibili.com/cheese/play/ep999").is_some());
    }
}

/// 基于合集子条目重建单个下载请求，供逐项入队下载。
pub(super) fn build_collection_download_request(
    request: &DownloadRequest,
    task: &DownloadTask,
) -> DownloadRequest {
    DownloadRequest {
        url: task.url.clone(),
        output_dir: Some(task.output_dir.clone()),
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
        selected_audio_track: task.selected_audio_track.clone(),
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
    }
}
