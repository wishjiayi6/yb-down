use std::collections::HashSet;

use crate::app::models::{DownloadRequest, SelectedEntry};
use crate::app::preview::{
    build_bilibili_http_client_async, extract_query_param, is_bilibili_url,
    normalize_collection_entry_title, read_bilibili_json_response, with_request_url,
    BiliFavoriteFolder, BiliFavoriteListData, BiliFavoriteLocator, BILI_SPACE_FAV_SEASON_LIST_API,
};
use crate::app::resolve_bili_cookie_header_async;
use super::{
    build_bilibili_favorite_entry_url, extract_bilibili_space_locator,
    fetch_bilibili_collected_folder_list_async, fetch_bilibili_collection_entries_fast_async,
    fetch_bilibili_favorite_collection_entries_by_media_id_async,
    fetch_bilibili_favorite_folder_list_async, fetch_bilibili_favorite_resource_page_async,
    fetch_bilibili_space_fav_nav_folder_candidates_async,
    fetch_bilibili_space_group_archives_async, fetch_bilibili_space_series_groups_async,
    map_bilibili_space_collection_archives_to_entries, normalize_bilibili_cover_url,
    parse_bilibili_favorite_list_data, BiliSpaceCollectionGroup,
};

/// 从 B 站收藏夹 URL 中提取收藏夹定位信息 `media_id`。
pub(in crate::app::preview) fn extract_bilibili_favorite_locator(url: &str) -> Option<BiliFavoriteLocator> {
    if !is_bilibili_url(url) {
        return None;
    }

    let trimmed = url.trim();
    let favorite_type = extract_query_param(trimmed, "ftype")
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(str::to_ascii_lowercase);
    if favorite_type.as_deref() == Some("collect") {
        let up_mid = extract_bilibili_space_locator(trimmed)
            .map(|locator| locator.mid)
            .or_else(|| {
                extract_query_param(trimmed, "up_mid")
                    .and_then(|value| value.trim().parse::<u64>().ok())
            })
            .or_else(|| {
                extract_query_param(trimmed, "vmid")
                    .and_then(|value| value.trim().parse::<u64>().ok())
            });
        let folder_id = extract_query_param(trimmed, "fid")
            .or_else(|| extract_query_param(trimmed, "media_id"))
            .and_then(|value| value.trim().parse::<u64>().ok())?;
        let content_type = extract_query_param(trimmed, "ctype")
            .and_then(|value| value.trim().parse::<u64>().ok());
        return Some(BiliFavoriteLocator::FollowedCollection {
            up_mid,
            folder_id,
            content_type,
        });
    }

    let media_id = extract_query_param(trimmed, "media_id")
        .or_else(|| extract_query_param(trimmed, "fid"))
        .and_then(|value| value.trim().parse::<u64>().ok())
        .or_else(|| extract_bilibili_media_id_from_text(trimmed));
    if let Some(media_id) = media_id {
        return Some(BiliFavoriteLocator::Single { media_id });
    }

    if is_bilibili_space_favlist_url(trimmed) {
        return extract_bilibili_space_locator(trimmed).map(|locator| {
            BiliFavoriteLocator::AllFolders {
                up_mid: locator.mid,
            }
        });
    }

    None
}

/// 从文本中提取 B 站收藏夹 `media_id`，匹配 `ml` 前缀后接数字的模式。
pub(in crate::app::preview) fn extract_bilibili_media_id_from_text(text: &str) -> Option<u64> {
    let lower = text.trim().to_ascii_lowercase();
    if !lower.contains("/list/ml") && !lower.contains("/medialist/play/ml") {
        return None;
    }
    let bytes = lower.as_bytes();
    let mut index = 0usize;

    while index + 2 <= bytes.len() {
        if bytes[index] == b'm' && bytes[index + 1] == b'l' {
            let start = index + 2;
            let mut end = start;
            while end < bytes.len() && bytes[end].is_ascii_digit() {
                end += 1;
            }
            if end > start {
                return lower[start..end].parse::<u64>().ok();
            }
        }
        index += 1;
    }

    None
}

pub(in crate::app::preview) fn is_bilibili_space_favlist_url(url: &str) -> bool {
    let parsed = match reqwest::Url::parse(url.trim()) {
        Ok(value) => value,
        Err(_) => return false,
    };

    let host = parsed.host_str().unwrap_or_default().to_ascii_lowercase();
    if !host.starts_with("space.bilibili.com") {
        return false;
    }

    parsed
        .path_segments()
        .map(|segments| {
            segments
                .filter(|segment| !segment.trim().is_empty())
                .any(|segment| segment.trim().eq_ignore_ascii_case("favlist"))
        })
        .unwrap_or(false)
}

pub(in crate::app::preview) fn is_bilibili_favorite_all_folders_request(request: &DownloadRequest) -> bool {
    matches!(
        extract_bilibili_favorite_locator(&request.url),
        Some(BiliFavoriteLocator::AllFolders { .. })
    )
}

pub(in crate::app::preview) fn build_bilibili_followed_collection_unsupported_message(
    folder_id: u64,
    content_type: Option<u64>,
) -> String {
    match content_type {
        Some(content_type) => format!(
            "当前仍无法解析 B 站“TA 追的合集/收藏夹”链接（fid={folder_id}, ctype={content_type}）。通常是因为缺少 up_mid、追的目录列表里找不到该 fid，或该 ctype 还没有补完整解析链路。"
        ),
        None => format!(
            "当前仍无法解析 B 站“TA 追的合集/收藏夹”链接（fid={folder_id}）。通常是因为缺少 up_mid、追的目录列表里找不到该 fid，或该入口没有返回可回退的目标链接。"
        ),
    }
}

pub(in crate::app::preview) async fn fetch_bilibili_followed_collection_folder_async(
    request: &DownloadRequest,
    up_mid: Option<u64>,
    folder_id: u64,
) -> Result<Option<BiliFavoriteFolder>, String> {
    let resolved_up_mid = up_mid
        .or_else(|| extract_bilibili_space_locator(&request.url).map(|locator| locator.mid))
        .or_else(|| {
            extract_query_param(&request.url, "up_mid")
                .and_then(|value| value.trim().parse::<u64>().ok())
        })
        .or_else(|| {
            extract_query_param(&request.url, "vmid")
                .and_then(|value| value.trim().parse::<u64>().ok())
        });
    let Some(up_mid) = resolved_up_mid else {
        return Ok(None);
    };
    let Some(data) = fetch_bilibili_collected_folder_list_async(request, up_mid).await? else {
        let nav_folders =
            fetch_bilibili_space_fav_nav_folder_candidates_async(request, up_mid).await?;
        let matched = nav_folders
            .into_iter()
            .find(|folder| folder.id == Some(folder_id));
        return Ok(matched);
    };

    let matched = data
        .list
        .into_iter()
        .find(|folder| folder.id == Some(folder_id));

    Ok(matched)
}

pub(in crate::app::preview) fn normalize_bilibili_followed_collection_target_url(target_url: &str) -> Option<String> {
    let trimmed = target_url.trim();
    if trimmed.is_empty() {
        return None;
    }

    if trimmed.starts_with("http://") || trimmed.starts_with("https://") {
        return Some(trimmed.to_string());
    }

    let (base, query) = trimmed.split_once('?').unwrap_or((trimmed, ""));
    let suffix = if query.trim().is_empty() {
        String::new()
    } else {
        format!("?{}", query.trim())
    };

    if let Some(id) = base.strip_prefix("bilibili://video/").map(str::trim) {
        if !id.is_empty() && id.chars().all(|ch| ch.is_ascii_digit()) {
            return Some(format!("https://www.bilibili.com/video/av{id}{suffix}"));
        }
    }

    if let Some(id) = base
        .strip_prefix("bilibili://bangumi/play/ep")
        .or_else(|| base.strip_prefix("bilibili://bangumi/ep"))
        .map(str::trim)
    {
        if !id.is_empty() && id.chars().all(|ch| ch.is_ascii_digit()) {
            return Some(format!(
                "https://www.bilibili.com/bangumi/play/ep{id}{suffix}"
            ));
        }
    }

    if let Some(id) = base
        .strip_prefix("bilibili://cheese/play/ep")
        .or_else(|| base.strip_prefix("bilibili://cheese/ep"))
        .map(str::trim)
    {
        if !id.is_empty() && id.chars().all(|ch| ch.is_ascii_digit()) {
            return Some(format!(
                "https://www.bilibili.com/cheese/play/ep{id}{suffix}"
            ));
        }
    }

    None
}

pub(in crate::app::preview) async fn resolve_bilibili_followed_collection_yt_dlp_target_url_async(
    request: &DownloadRequest,
) -> Option<String> {
    let BiliFavoriteLocator::FollowedCollection {
        up_mid, folder_id, ..
    } = extract_bilibili_favorite_locator(&request.url)?
    else {
        return None;
    };

    let folder = fetch_bilibili_followed_collection_folder_async(request, up_mid, folder_id)
        .await
        .ok()
        .flatten()?;
    let raw_target_url = folder.target_url.as_deref()?.trim();
    let normalized = normalize_bilibili_followed_collection_target_url(raw_target_url)?;
    Some(normalized)
}

pub(in crate::app::preview) async fn fetch_bilibili_space_season_group_by_id_async(
    request: &DownloadRequest,
    mid: u64,
    season_id: u64,
) -> Result<Option<BiliSpaceCollectionGroup>, String> {
    let groups = fetch_bilibili_space_series_groups_async(request, mid).await?;
    Ok(groups
        .into_iter()
        .find(|group| group.season_id == Some(season_id)))
}

pub(in crate::app::preview) async fn fetch_bilibili_followed_season_entries_async(
    request: &DownloadRequest,
    up_mid: u64,
    season_id: u64,
) -> Result<Option<Vec<SelectedEntry>>, String> {
    let Some(group) =
        fetch_bilibili_space_season_group_by_id_async(request, up_mid, season_id).await?
    else {
        return Ok(None);
    };
    fetch_bilibili_followed_season_entries_by_group_async(request, up_mid, season_id, group).await
}

pub(in crate::app::preview) async fn fetch_bilibili_space_fav_season_list_page_async(
    request: &DownloadRequest,
    season_id: u64,
    page: u64,
    page_size: u64,
) -> Result<Option<BiliFavoriteListData>, String> {
    let client = build_bilibili_http_client_async(request).await?;
    let mut request_builder = client
        .get(BILI_SPACE_FAV_SEASON_LIST_API)
        .header("Accept", "application/json, text/plain, */*")
        .header("Origin", "https://space.bilibili.com")
        .header("Referer", &request.url);
    if let Some(cookie_header) = resolve_bili_cookie_header_async(None).await {
        request_builder = request_builder.header(reqwest::header::COOKIE, cookie_header);
    }

    let response = request_builder
        .query(&[
            ("season_id", season_id.to_string()),
            ("pn", page.to_string()),
            ("ps", page_size.to_string()),
        ])
        .send()
        .await
        .map_err(|err| format!("调用 B 站追的合集视频列表接口失败: {err}"))?;
    let payload =
        read_bilibili_json_response::<serde_json::Value>(response, "B 站追的合集视频列表接口")
            .await?;

    let code = payload
        .get("code")
        .and_then(serde_json::Value::as_i64)
        .unwrap_or_default();
    if code != 0 {
        let message = payload
            .get("message")
            .or_else(|| payload.get("msg"))
            .and_then(serde_json::Value::as_str)
            .map(str::trim)
            .filter(|value| !value.is_empty())
            .unwrap_or("未知错误");
        if matches!(code, -101 | -403) {
            return Err("B 站追的合集解析需要登录账号或导入浏览器 Cookie 后再重试".to_string());
        }
        return Err(format!(
            "B 站追的合集视频列表接口返回失败: {message} ({code})"
        ));
    }

    Ok(payload.get("data").map(parse_bilibili_favorite_list_data))
}

pub(in crate::app::preview) async fn fetch_bilibili_followed_season_list_entries_async(
    request: &DownloadRequest,
    season_id: u64,
    favorite_folder_title: Option<String>,
) -> Result<Option<Vec<SelectedEntry>>, String> {
    let mut page = 1u64;
    let mut entries = Vec::new();
    let mut resolved_folder_title = favorite_folder_title;

    loop {
        let Some(data) =
            fetch_bilibili_space_fav_season_list_page_async(request, season_id, page, 40).await?
        else {
            break;
        };

        if resolved_folder_title.is_none() {
            resolved_folder_title = data
                .info
                .as_ref()
                .and_then(|info| info.title.as_deref())
                .map(str::trim)
                .filter(|value| !value.is_empty())
                .map(str::to_string);
        }

        let page_len = data.medias.len();
        for item in data.medias {
            let Some(url) = build_bilibili_favorite_entry_url(&item) else {
                continue;
            };
            let title = item
                .title
                .as_deref()
                .and_then(normalize_collection_entry_title)
                .or_else(|| item.title.as_ref().map(|value| value.trim().to_string()));
            entries.push(SelectedEntry {
                title: title.clone(),
                favorite_folder_title: resolved_folder_title.clone(),
                collection_title: resolved_folder_title.clone(),
                collection_id: None,
                collection_kind: Some("collection".to_string()),
                entry_title: title,
                av_id: item.id.map(|value| value.to_string()),
                bv_id: item.bvid.clone(),
                cid: None,
                uploader: None,
                uploader_uid: None,
                category: None,
                published_at: None,
                access_status_label: item.access_status_label.clone(),
                thumbnail: normalize_bilibili_cover_url(item.cover.as_deref()),
                duration: item.duration,
                resolution: None,
                container: None,
                audio_quality: None,
                codec: None,
                audio_codec: None,
                total_bytes: None,
                url,
            });
        }

        let total = data
            .info
            .as_ref()
            .and_then(|info| info.media_count)
            .unwrap_or_default();
        if page_len == 0 || entries.len() as u64 >= total.max(page_len as u64) {
            break;
        }
        page = page.saturating_add(1);
    }

    if entries.is_empty() {
        return Ok(None);
    }

    Ok(Some(entries))
}

pub(in crate::app::preview) fn match_bilibili_followed_space_group_by_hint(
    groups: Vec<BiliSpaceCollectionGroup>,
    preferred_ids: &[u64],
    preferred_title: Option<&str>,
    preferred_total: Option<u64>,
) -> Option<BiliSpaceCollectionGroup> {
    for preferred_id in preferred_ids {
        if let Some(group) = groups
            .iter()
            .find(|group| {
                group.season_id == Some(*preferred_id) || group.series_id == Some(*preferred_id)
            })
            .cloned()
        {
            return Some(group);
        }
    }

    let normalized_title = preferred_title
        .map(str::trim)
        .filter(|value| !value.is_empty());
    if let Some(normalized_title) = normalized_title {
        if let Some(group) = groups
            .iter()
            .find(|group| group.title.as_deref().map(str::trim) == Some(normalized_title))
            .cloned()
        {
            return Some(group);
        }
    }

    if let Some(preferred_total) = preferred_total {
        let matched = groups
            .iter()
            .filter(|group| group.total == Some(preferred_total))
            .cloned()
            .collect::<Vec<_>>();
        if matched.len() == 1 {
            return matched.into_iter().next();
        }
    }

    None
}

pub(in crate::app::preview) fn extract_bilibili_html_string_candidates(body: &str, marker: &str) -> Vec<String> {
    let mut values = Vec::new();
    let mut start = 0usize;

    while let Some(offset) = body.get(start..).and_then(|value| value.find(marker)) {
        let begin = start + offset + marker.len();
        let Some(remainder) = body.get(begin..) else {
            break;
        };
        let mut escaped = false;
        let mut raw = String::new();

        for ch in remainder.chars() {
            if escaped {
                raw.push('\\');
                raw.push(ch);
                escaped = false;
                continue;
            }

            match ch {
                '\\' => escaped = true,
                '"' => break,
                _ => raw.push(ch),
            }
        }

        if let Ok(value) = serde_json::from_str::<String>(&format!("\"{raw}\"")) {
            let normalized = value.trim();
            if !normalized.is_empty() {
                values.push(normalized.to_string());
            }
        }

        start = begin;
    }

    values
}

pub(in crate::app::preview) fn push_bilibili_target_candidate(candidates: &mut Vec<String>, value: &str) {
    let trimmed = value.trim();
    if trimmed.is_empty() {
        return;
    }

    let normalized = if trimmed.starts_with("//") {
        format!("https:{trimmed}")
    } else if trimmed.starts_with("/video/")
        || trimmed.starts_with("/bangumi/play/")
        || trimmed.starts_with("/cheese/play/")
    {
        format!("https://www.bilibili.com{trimmed}")
    } else if trimmed.starts_with("/lists/") {
        format!("https://space.bilibili.com{trimmed}")
    } else {
        trimmed.to_string()
    };

    let looks_supported = normalized.starts_with("https://www.bilibili.com/video/")
        || normalized.starts_with("https://www.bilibili.com/bangumi/play/")
        || normalized.starts_with("https://www.bilibili.com/cheese/play/")
        || normalized.contains("/lists/");
    if !looks_supported {
        return;
    }

    if !candidates.iter().any(|item| item == &normalized) {
        candidates.push(normalized);
    }
}

pub(in crate::app::preview) fn extract_bilibili_followed_collection_target_candidates_from_html(
    body: &str,
    owner_mid: Option<u64>,
) -> Vec<String> {
    let mut candidates = Vec::new();
    for marker in [
        "\"jump_url\":\"",
        "\"target_url\":\"",
        "\"view_url\":\"",
        "\"url\":\"https:\\/\\/",
        "\"url\":\"http:\\/\\/",
        "\"link\":\"https:\\/\\/",
        "\"link\":\"http:\\/\\/",
        "\"share_url\":\"https:\\/\\/",
        "\"share_url\":\"http:\\/\\/",
    ] {
        for value in extract_bilibili_html_string_candidates(body, marker) {
            push_bilibili_target_candidate(&mut candidates, &value);
        }
    }

    let patterns = [
        "https://www.bilibili.com/video/",
        "https://www.bilibili.com/bangumi/play/",
        "https://www.bilibili.com/cheese/play/",
        "https://space.bilibili.com/",
        "//www.bilibili.com/video/",
        "//www.bilibili.com/bangumi/play/",
        "//www.bilibili.com/cheese/play/",
    ];
    for pattern in patterns {
        let mut start = 0usize;
        while let Some(offset) = body.get(start..).and_then(|value| value.find(pattern)) {
            let begin = start + offset;
            let Some(remainder) = body.get(begin..) else {
                break;
            };
            let end = remainder
                .find(|ch: char| ch == '"' || ch == '\'' || ch == '<' || ch.is_whitespace())
                .unwrap_or(remainder.len());
            if let Some(candidate) = remainder.get(..end) {
                push_bilibili_target_candidate(&mut candidates, candidate);
            }
            start = begin + pattern.len();
        }
    }

    if let Some(owner_mid) = owner_mid {
        let owned_lists_prefix = format!("https://space.bilibili.com/{owner_mid}/lists/");
        candidates.retain(|value| {
            !value.starts_with("https://space.bilibili.com/")
                || value.starts_with(&owned_lists_prefix)
                || value.contains("/video/")
                || value.contains("/bangumi/play/")
                || value.contains("/cheese/play/")
        });
    }

    candidates
}

#[cfg_attr(not(target_os = "windows"), allow(dead_code))]
pub(in crate::app::preview) fn push_bilibili_followed_root_favlist_candidate(output: &mut Vec<String>, value: &str) {
    let normalized = value
        .replace("\\/", "/")
        .replace("&amp;", "&")
        .trim()
        .trim_matches('"')
        .trim_matches('\'')
        .to_string();
    if normalized.is_empty() {
        return;
    }

    let resolved = if normalized.starts_with("//") {
        format!("https:{normalized}")
    } else if normalized.starts_with('/') {
        format!("https://space.bilibili.com{normalized}")
    } else {
        normalized
    };

    if !resolved.contains("/favlist?") {
        return;
    }
    if !resolved.contains("ftype=collect") {
        return;
    }
    if !resolved.contains("ctype=21") {
        return;
    }
    if !resolved.contains("fid=") {
        return;
    }
    if !output.iter().any(|item| item == &resolved) {
        output.push(resolved);
    }
}

#[cfg_attr(not(target_os = "windows"), allow(dead_code))]
pub(in crate::app::preview) fn extract_bilibili_followed_root_favlist_candidates_from_html(body: &str) -> Vec<String> {
    let mut candidates = Vec::new();

    for marker in [
        "\"https://space.bilibili.com/",
        "\"http://space.bilibili.com/",
        "\"//space.bilibili.com/",
        "\"/favlist?",
        "\"url\":\"https:\\/\\/space.bilibili.com\\/",
        "\"url\":\"\\/favlist?",
        "\"link\":\"https:\\/\\/space.bilibili.com\\/",
        "\"link\":\"\\/favlist?",
        "\"href\":\"https:\\/\\/space.bilibili.com\\/",
        "\"href\":\"\\/favlist?",
    ] {
        for value in extract_bilibili_html_string_candidates(body, marker) {
            push_bilibili_followed_root_favlist_candidate(&mut candidates, &value);
        }
    }

    let mut start = 0usize;
    while let Some(offset) = body.get(start..).and_then(|value| value.find("/favlist?")) {
        let begin = start + offset;
        let Some(remainder) = body.get(begin..) else {
            break;
        };
        let end = remainder
            .find(|ch: char| ch == '"' || ch == '\'' || ch == '<' || ch.is_whitespace())
            .unwrap_or(remainder.len());
        if let Some(candidate) = remainder.get(..end) {
            push_bilibili_followed_root_favlist_candidate(&mut candidates, candidate);
        }
        start = begin + "/favlist?".len();
    }

    candidates
}

#[cfg_attr(not(target_os = "windows"), allow(dead_code))]
pub(in crate::app::preview) fn extract_bilibili_followed_root_favlist_candidates_from_api(
    request_url: &str,
    api_candidates: &[String],
) -> Vec<String> {
    let mid = reqwest::Url::parse(request_url)
        .ok()
        .and_then(|parsed| {
            parsed
                .path_segments()
                .and_then(|mut segments| segments.next().map(str::to_string))
        })
        .filter(|value| !value.is_empty())
        .unwrap_or_default();
    if mid.is_empty() {
        return Vec::new();
    }

    let mut candidates = Vec::new();
    for value in api_candidates {
        let Some(season_id) = value
            .split("season_id=")
            .nth(1)
            .and_then(|tail| tail.split('&').next())
            .map(str::trim)
            .filter(|season_id| {
                !season_id.is_empty() && season_id.chars().all(|ch| ch.is_ascii_digit())
            })
        else {
            continue;
        };
        push_bilibili_followed_root_favlist_candidate(
            &mut candidates,
            &format!(
                "https://space.bilibili.com/{mid}/favlist?fid={season_id}&ftype=collect&ctype=21"
            ),
        );
    }

    candidates
}

pub(in crate::app::preview) fn build_selected_entry_from_bilibili_url(
    url: &str,
    favorite_folder_title: Option<String>,
) -> SelectedEntry {
    let title = reqwest::Url::parse(url)
        .ok()
        .and_then(|parsed| {
            parsed
                .path_segments()
                .and_then(|segments| segments.last().map(str::to_string))
        })
        .and_then(|value| normalize_collection_entry_title(value.as_str()));

    SelectedEntry {
        title: title.clone(),
        favorite_folder_title,
        collection_title: None,
        collection_id: None,
        collection_kind: None,
        entry_title: title,
        av_id: None,
        bv_id: None,
        cid: None,
        uploader: None,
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
        url: url.to_string(),
    }
}


pub(in crate::app::preview) async fn fetch_bilibili_followed_collection_page_candidates_async(
    request: &DownloadRequest,
    owner_mid: Option<u64>,
) -> Result<Vec<String>, String> {
    let client = build_bilibili_http_client_async(request).await?;
    let mut request_builder = client
        .get(&request.url)
        .header(
            "Accept",
            "text/html,application/xhtml+xml,application/xml;q=0.9,*/*;q=0.8",
        )
        .header("Accept-Language", "zh-CN,zh;q=0.9,en;q=0.8")
        .header("Referer", "https://www.bilibili.com/");
    if let Some(cookie_header) = resolve_bili_cookie_header_async(None).await {
        request_builder = request_builder.header(reqwest::header::COOKIE, cookie_header);
    }

    let response = request_builder
        .send()
        .await
        .map_err(|err| format!("获取 B 站追的合集页面失败: {err}"))?;
    let body = response
        .text()
        .await
        .map_err(|err| format!("读取 B 站追的合集页面失败: {err}"))?;

    if body.contains("验证码_哔哩哔哩") || body.contains("risk-captcha-app") {
        return Ok(Vec::new());
    }

    let candidates =
        extract_bilibili_followed_collection_target_candidates_from_html(&body, owner_mid);
    Ok(candidates)
}

#[cfg_attr(not(target_os = "windows"), allow(dead_code))]
pub(in crate::app::preview) async fn fetch_bilibili_followed_root_favlist_candidates_async(
    request: &DownloadRequest,
) -> Result<Vec<String>, String> {
    let client = build_bilibili_http_client_async(request).await?;
    let mut request_builder = client
        .get(&request.url)
        .header(
            "Accept",
            "text/html,application/xhtml+xml,application/xml;q=0.9,*/*;q=0.8",
        )
        .header("Accept-Language", "zh-CN,zh;q=0.9,en;q=0.8")
        .header("Referer", "https://www.bilibili.com/");
    if let Some(cookie_header) = resolve_bili_cookie_header_async(None).await {
        request_builder = request_builder.header(reqwest::header::COOKIE, cookie_header);
    }

    let response = request_builder
        .send()
        .await
        .map_err(|err| format!("获取 B 站收藏夹根页面失败: {err}"))?;
    let body = response
        .text()
        .await
        .map_err(|err| format!("读取 B 站收藏夹根页面失败: {err}"))?;
    let candidates = extract_bilibili_followed_root_favlist_candidates_from_html(&body);
    Ok(candidates)
}

pub(in crate::app::preview) async fn fetch_bilibili_followed_space_group_by_hint_async(
    request: &DownloadRequest,
    up_mid: u64,
    preferred_ids: &[u64],
    preferred_title: Option<&str>,
    preferred_total: Option<u64>,
) -> Result<Option<BiliSpaceCollectionGroup>, String> {
    let groups = fetch_bilibili_space_series_groups_async(request, up_mid).await?;
    Ok(match_bilibili_followed_space_group_by_hint(
        groups,
        preferred_ids,
        preferred_title,
        preferred_total,
    ))
}

pub(in crate::app::preview) async fn fetch_bilibili_followed_season_entries_by_group_async(
    request: &DownloadRequest,
    up_mid: u64,
    _trace_id: u64,
    group: BiliSpaceCollectionGroup,
) -> Result<Option<Vec<SelectedEntry>>, String> {
    let archives = fetch_bilibili_space_group_archives_async(request, up_mid, &group).await?;
    let mut entries = map_bilibili_space_collection_archives_to_entries(
        archives,
        group.title.clone(),
        group.uploader.clone(),
        group.uploader_uid.clone().or(Some(up_mid.to_string())),
        group.published_at.clone(),
    );
    if entries.is_empty() && !group.archives.is_empty() {
        entries = map_bilibili_space_collection_archives_to_entries(
            group.archives.clone(),
            group.title.clone(),
            group.uploader.clone(),
            group.uploader_uid.clone().or(Some(up_mid.to_string())),
            group.published_at.clone(),
        );
    }

    Ok((!entries.is_empty()).then_some(entries))
}

pub(in crate::app::preview) async fn fetch_bilibili_followed_owner_favorite_entries_async(
    request: &DownloadRequest,
    owner_mid: u64,
    media_id: Option<u64>,
    fid: Option<u64>,
    favorite_folder_title: Option<String>,
) -> Result<Option<Vec<SelectedEntry>>, String> {
    let Some(folder_list) = fetch_bilibili_favorite_folder_list_async(request, owner_mid).await?
    else {
        return Ok(None);
    };

    let matched_folder = folder_list.list.iter().find(|folder| {
        folder.id == media_id
            || folder.id == fid
            || (favorite_folder_title.as_deref().is_some()
                && folder.title.as_deref().map(str::trim)
                    == favorite_folder_title.as_deref().map(str::trim))
    });

    let mut seen_candidate_media_ids = HashSet::new();
    let candidate_media_ids = [matched_folder.and_then(|folder| folder.id), media_id, fid]
        .into_iter()
        .flatten()
        .filter(|candidate_media_id| seen_candidate_media_ids.insert(*candidate_media_id))
        .collect::<Vec<_>>();

    for candidate_media_id in candidate_media_ids {
        let entries = fetch_bilibili_favorite_collection_entries_by_media_id_async(
            request,
            candidate_media_id,
            favorite_folder_title.clone(),
            None,
        )
        .await?;
        if let Some(entries) = entries.filter(|items| !items.is_empty()) {
            return Ok(Some(entries));
        }
    }

    Ok(None)
}

pub(in crate::app::preview) async fn fetch_bilibili_followed_collection_entries_async(
    request: &DownloadRequest,
    up_mid: Option<u64>,
    folder_id: u64,
    content_type: Option<u64>,
) -> Result<Option<Vec<SelectedEntry>>, String> {
    if content_type == Some(21) {
        if let Some(entries) =
            fetch_bilibili_followed_season_list_entries_async(request, folder_id, None).await?
        {
            return Ok(Some(entries));
        }

        let resolved_up_mid = up_mid
            .or_else(|| extract_bilibili_space_locator(&request.url).map(|locator| locator.mid))
            .or_else(|| {
                extract_query_param(&request.url, "up_mid")
                    .and_then(|value| value.trim().parse::<u64>().ok())
            })
            .or_else(|| {
                extract_query_param(&request.url, "vmid")
                    .and_then(|value| value.trim().parse::<u64>().ok())
            });
        if let Some(resolved_up_mid) = resolved_up_mid {
            if let Some(entries) =
                fetch_bilibili_followed_season_entries_async(request, resolved_up_mid, folder_id)
                    .await?
            {
                return Ok(Some(entries));
            }
        }
    }

    let folder =
        fetch_bilibili_followed_collection_folder_async(request, up_mid, folder_id).await?;
    let folder_title = folder
        .as_ref()
        .and_then(|item| item.title.as_deref())
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(str::to_string);

    if let Some(entries) = fetch_bilibili_favorite_collection_entries_by_media_id_async(
        request,
        folder_id,
        folder_title.clone(),
        None,
    )
    .await?
    .filter(|entries| !entries.is_empty())
    {
        return Ok(Some(entries));
    }

    let owner_favorite_info =
        fetch_bilibili_favorite_resource_page_async(request, folder_id, 1, 20)
            .await?
            .and_then(|data| data.info);

    if let Some(info) = owner_favorite_info {
        if let Some(target_url) = info
            .target_url
            .as_deref()
            .map(str::trim)
            .filter(|value| value.starts_with("http://") || value.starts_with("https://"))
            .map(str::to_string)
        {
            let entry_request = with_request_url(request, &target_url);
            if let Some(mut entries) =
                Box::pin(fetch_bilibili_collection_entries_fast_async(&entry_request))
                    .await?
                    .filter(|items| !items.is_empty())
            {
                for entry in &mut entries {
                    entry.favorite_folder_title =
                        entry.favorite_folder_title.clone().or(folder_title.clone());
                }
                return Ok(Some(entries));
            }
        }

        if content_type == Some(21) && info.folder_type == Some(11) {
            let resolved_up_mid = info
                .upper_mid
                .or(info.mid)
                .or(up_mid)
                .or_else(|| extract_bilibili_space_locator(&request.url).map(|locator| locator.mid))
                .or_else(|| {
                    extract_query_param(&request.url, "up_mid")
                        .and_then(|value| value.trim().parse::<u64>().ok())
                })
                .or_else(|| {
                    extract_query_param(&request.url, "vmid")
                        .and_then(|value| value.trim().parse::<u64>().ok())
                });
            if let Some(resolved_up_mid) = resolved_up_mid {
                let preferred_ids = [Some(folder_id), info.id, info.fid]
                    .into_iter()
                    .flatten()
                    .collect::<Vec<_>>();
                let preferred_title = folder_title.as_deref().or(info.title.as_deref());
                if let Some(group) = fetch_bilibili_followed_space_group_by_hint_async(
                    request,
                    resolved_up_mid,
                    &preferred_ids,
                    preferred_title,
                    info.media_count,
                )
                .await?
                {
                    if let Some(entries) = fetch_bilibili_followed_season_entries_by_group_async(
                        request,
                        resolved_up_mid,
                        folder_id,
                        group,
                    )
                    .await?
                    {
                        return Ok(Some(entries));
                    }
                }
            }
        }

        if let Some(owner_mid) = info.upper_mid.or(info.mid) {
            if let Some(mut entries) = fetch_bilibili_followed_owner_favorite_entries_async(
                request,
                owner_mid,
                info.id,
                info.fid,
                folder_title.clone(),
            )
            .await?
            {
                for entry in &mut entries {
                    entry.favorite_folder_title =
                        entry.favorite_folder_title.clone().or(folder_title.clone());
                }
                return Ok(Some(entries));
            }
        }

        let html_candidates = fetch_bilibili_followed_collection_page_candidates_async(
            request,
            info.upper_mid.or(info.mid),
        )
        .await?;
        if !html_candidates.is_empty() {
            let direct_video_candidates = html_candidates
                .iter()
                .filter(|value| {
                    value.starts_with("https://www.bilibili.com/video/")
                        || value.starts_with("https://www.bilibili.com/bangumi/play/ep")
                        || value.starts_with("https://www.bilibili.com/cheese/play/ep")
                })
                .cloned()
                .collect::<Vec<_>>();
            if direct_video_candidates.len() > 1 {
                let entries = direct_video_candidates
                    .into_iter()
                    .map(|url| build_selected_entry_from_bilibili_url(&url, folder_title.clone()))
                    .collect::<Vec<_>>();
                return Ok(Some(entries));
            }

            for target_url in html_candidates {
                if target_url == request.url {
                    continue;
                }
                let entry_request = with_request_url(request, &target_url);
                if let Some(mut entries) =
                    Box::pin(fetch_bilibili_collection_entries_fast_async(&entry_request))
                        .await?
                        .filter(|items| !items.is_empty())
                {
                    for entry in &mut entries {
                        entry.favorite_folder_title =
                            entry.favorite_folder_title.clone().or(folder_title.clone());
                    }
                    return Ok(Some(entries));
                }
            }
        }
    }

    let Some(target_url) = folder
        .as_ref()
        .and_then(|item| item.target_url.as_deref())
        .map(str::trim)
        .filter(|value| value.starts_with("http://") || value.starts_with("https://"))
        .map(str::to_string)
    else {
        return Err(build_bilibili_followed_collection_unsupported_message(
            folder_id,
            content_type,
        ));
    };

    let entry_request = with_request_url(request, &target_url);
    let Some(mut entries) =
        Box::pin(fetch_bilibili_collection_entries_fast_async(&entry_request)).await?
    else {
        return Err(build_bilibili_followed_collection_unsupported_message(
            folder_id,
            content_type,
        ));
    };

    for entry in &mut entries {
        entry.favorite_folder_title = entry.favorite_folder_title.clone().or(folder_title.clone());
    }

    Ok((!entries.is_empty()).then_some(entries))
}
