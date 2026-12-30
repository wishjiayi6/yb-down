use std::collections::HashSet;
use std::time::Duration;

use crate::app::models::{CollectionProbeResult, DownloadRequest, SelectedEntry};
use crate::app::preview::{
    build_bilibili_cookie_header_with_buvid_async, build_bilibili_http_client_async,
    build_bilibili_profile_hero_metrics, extract_query_param,
    fetch_bilibili_preview_seed_fast_async, fetch_bilibili_profile_summary_async,
    normalize_collection_entry_title, parse_bilibili_access_status_label_from_value,
    parse_json_string, parse_json_u64, read_bilibili_json_response, unix_timestamp_seconds,
    BiliCollectedFavoriteFolderListData, BiliFavoriteFolder, BiliFavoriteFolderListData,
    BiliFavoriteInfo, BiliFavoriteListData, BiliFavoriteLocator, BiliFavoriteMedia,
    BiliSpaceArcSearchData, BiliSpaceArcSearchList, BiliSpaceArcSearchPage, BiliSpaceVideoItem,
    PreviewSeed, BILI_FAV_FOLDER_COLLECTED_LIST_API, BILI_FAV_FOLDER_LIST_ALL_API,
    BILI_FAV_PAGE_SIZE, BILI_FAV_RESOURCE_LIST_API, BILI_SPACE_FAV_NAV_API, BILI_SPACE_PAGE_SIZE,
};
use crate::app::resolve_bili_cookie_header_async;
use crate::app::state::DownloadStore;
use super::{
    apply_bilibili_created_root_grouping, apply_bilibili_followed_root_grouping,
    bili_space_first_page_cache, build_bilibili_followed_collection_unsupported_message,
    ensure_bili_space_session_not_cancelled, extract_bilibili_favorite_locator,
    fetch_bilibili_collection_entries_fast_async, fetch_bilibili_followed_collection_entries_async,
    fetch_bilibili_followed_collection_folder_async,
    fetch_bilibili_followed_season_list_entries_async,
    fetch_bilibili_space_arc_search_page_uncached_async,
    is_bilibili_followed_root_collection_folder, normalize_bilibili_cover_url,
    resolve_bilibili_favorite_parse_scope, BiliSpaceFirstPageCacheEntry,
    BilibiliFavoriteParseScope, BILI_FAVORITE_ENTRY_ENRICH_CONCURRENCY,
    BILI_SPACE_FIRST_PAGE_CACHE_TTL_SECONDS,
};

/// 分页请求 B 站收藏夹接口，获取指定页码的视频资源列表。
pub(in crate::app::preview) async fn fetch_bilibili_favorite_resource_page_async(
    request: &DownloadRequest,
    media_id: u64,
    page: u64,
    page_size: u64,
) -> Result<Option<BiliFavoriteListData>, String> {
    let client = build_bilibili_http_client_async(request).await?;
    let base_cookie = resolve_bili_cookie_header_async(None).await;
    let mut last_response = None;

    for attempt in 0..2 {
        let force_refresh = attempt > 0;
        let mut request_builder = client
            .get(BILI_FAV_RESOURCE_LIST_API)
            .header("Accept", "application/json, text/plain, */*")
            .header("Origin", "https://space.bilibili.com")
            .header("Referer", format!("https://www.bilibili.com/list/ml{media_id}"));
        if let Some(cookie_header) = build_bilibili_cookie_header_with_buvid_async(
            &client,
            base_cookie.clone(),
            force_refresh,
        )
        .await
        {
            request_builder = request_builder.header(reqwest::header::COOKIE, cookie_header);
        }

        let response = request_builder
            .query(&[
                ("media_id", media_id.to_string()),
                ("pn", page.to_string()),
                ("ps", page_size.to_string()),
                ("platform", "web".to_string()),
            ])
            .send()
            .await
            .map_err(|err| format!("调用 B 站收藏夹接口失败: {err}"))?;

        if response.status() == reqwest::StatusCode::PRECONDITION_FAILED && attempt == 0 {
            continue;
        }
        last_response = Some(response);
        break;
    }

    let response = last_response.ok_or_else(|| "调用 B 站收藏夹接口失败".to_string())?;
    let payload =
        read_bilibili_json_response::<serde_json::Value>(response, "B 站收藏夹接口").await?;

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
            return Err("B 站收藏夹解析需要登录账号或导入浏览器 Cookie 后再重试".to_string());
        }
        return Err(format!("B 站收藏夹接口返回失败: {message} ({code})"));
    }

    let data = payload.get("data").map(parse_bilibili_favorite_list_data);
    Ok(data)
}

/// 解析 B 站收藏夹列表接口返回的 JSON，提取收藏夹信息和视频条目。
pub(in crate::app::preview) fn parse_bilibili_favorite_list_data(value: &serde_json::Value) -> BiliFavoriteListData {
    let info = value.get("info").map(parse_bilibili_favorite_info);
    let medias = value
        .get("medias")
        .and_then(serde_json::Value::as_array)
        .map(|items| {
            items
                .iter()
                .map(parse_bilibili_favorite_media)
                .collect::<Vec<_>>()
        })
        .unwrap_or_default();
    let has_more = value
        .get("has_more")
        .and_then(serde_json::Value::as_bool)
        .unwrap_or(false);

    BiliFavoriteListData {
        info,
        medias,
        has_more,
    }
}

pub(in crate::app::preview) fn parse_bilibili_favorite_folder_list_data(
    value: &serde_json::Value,
) -> BiliFavoriteFolderListData {
    let list = value
        .get("list")
        .and_then(serde_json::Value::as_array)
        .map(|items| {
            items
                .iter()
                .map(parse_bilibili_favorite_folder)
                .collect::<Vec<_>>()
        })
        .unwrap_or_default();

    BiliFavoriteFolderListData { list }
}

pub(in crate::app::preview) fn parse_bilibili_collected_favorite_folder_list_data(
    value: &serde_json::Value,
) -> BiliCollectedFavoriteFolderListData {
    let list = value
        .get("list")
        .or_else(|| value.get("items"))
        .and_then(serde_json::Value::as_array)
        .map(|items| {
            items
                .iter()
                .map(parse_bilibili_favorite_folder)
                .collect::<Vec<_>>()
        })
        .unwrap_or_default();
    let has_more = value
        .get("has_more")
        .and_then(serde_json::Value::as_bool)
        .unwrap_or_else(|| {
            value
                .get("count")
                .and_then(serde_json::Value::as_u64)
                .map(|count| count > list.len() as u64)
                .unwrap_or(false)
        });

    BiliCollectedFavoriteFolderListData { list, has_more }
}

/// 解析 B 站收藏夹基本信息，包括标题、封面、视频数量和 UP 主名。
pub(in crate::app::preview) fn parse_bilibili_favorite_info(value: &serde_json::Value) -> BiliFavoriteInfo {
    BiliFavoriteInfo {
        id: parse_json_u64(value.get("id")),
        fid: parse_json_u64(value.get("fid")),
        title: parse_json_string(value.get("title"))
            .or_else(|| parse_json_string(value.get("name"))),
        mid: parse_json_u64(value.get("mid")),
        folder_type: parse_json_u64(value.get("type")),
        target_url: parse_json_string(value.get("link"))
            .or_else(|| parse_json_string(value.get("url")))
            .or_else(|| parse_json_string(value.get("jump_url")))
            .or_else(|| parse_json_string(value.get("view_url"))),
        cover: parse_json_string(value.get("cover")),
        media_count: parse_json_u64(value.get("media_count")),
        upper_name: value
            .get("upper")
            .and_then(|upper| parse_json_string(upper.get("name"))),
        upper_mid: value
            .get("upper")
            .and_then(|upper| parse_json_u64(upper.get("mid"))),
    }
}

pub(in crate::app::preview) fn parse_bilibili_favorite_folder(value: &serde_json::Value) -> BiliFavoriteFolder {
    BiliFavoriteFolder {
        id: parse_json_u64(value.get("id"))
            .or_else(|| parse_json_u64(value.get("media_id")))
            .or_else(|| parse_json_u64(value.get("fid"))),
        title: parse_json_string(value.get("title"))
            .or_else(|| parse_json_string(value.get("name"))),
        cover: parse_json_string(value.get("cover")),
        media_count: parse_json_u64(value.get("media_count"))
            .or_else(|| parse_json_u64(value.get("count"))),
        upper_name: value
            .get("upper")
            .and_then(|upper| parse_json_string(upper.get("name")))
            .or_else(|| parse_json_string(value.get("upper_name"))),
        upper_mid: value
            .get("upper")
            .and_then(|upper| parse_json_u64(upper.get("mid")))
            .or_else(|| parse_json_u64(value.get("upper_mid")))
            .or_else(|| parse_json_u64(value.get("mid"))),
        target_url: parse_json_string(value.get("link"))
            .or_else(|| parse_json_string(value.get("url")))
            .or_else(|| parse_json_string(value.get("jump_url")))
            .or_else(|| parse_json_string(value.get("view_url"))),
    }
}

/// 解析 B 站收藏夹中的单个视频条目，包括 ID、标题、封面、时长和 `bvid`。
pub(in crate::app::preview) fn parse_bilibili_favorite_media(value: &serde_json::Value) -> BiliFavoriteMedia {
    BiliFavoriteMedia {
        id: parse_json_u64(value.get("id")),
        media_type: parse_json_u64(value.get("type")),
        title: parse_json_string(value.get("title")),
        cover: parse_json_string(value.get("cover")),
        duration: parse_json_u64(value.get("duration")),
        bvid: parse_json_string(value.get("bvid"))
            .or_else(|| parse_json_string(value.get("bv_id"))),
        link: parse_json_string(value.get("link")),
        access_status_label: parse_bilibili_access_status_label_from_value(value),
    }
}

/// 构建收藏夹的显示标题，优先使用收藏夹名称，回退到 UP 主名或 media_id。
pub(in crate::app::preview) fn build_bilibili_favorite_title(info: Option<&BiliFavoriteInfo>, media_id: u64) -> String {
    info.and_then(|item| item.upper_name.as_deref())
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(|upper| format!("{upper} 的收藏视频"))
        .unwrap_or_else(|| format!("收藏视频 {media_id}"))
}

pub(in crate::app::preview) fn build_bilibili_favorite_owner_title(upper_name: Option<&str>, up_mid: u64) -> String {
    upper_name
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(|upper| format!("{upper} 的收藏视频"))
        .unwrap_or_else(|| format!("UP 主 {up_mid} 的收藏视频"))
}

/// 根据收藏夹条目的 bvid、aid 或 link 构建对应的 B 站视频 URL。
pub(in crate::app::preview) fn build_bilibili_favorite_entry_url(item: &BiliFavoriteMedia) -> Option<String> {
    if let Some(link) = item
        .link
        .as_deref()
        .map(str::trim)
        .filter(|value| value.starts_with("http://") || value.starts_with("https://"))
    {
        return Some(link.to_string());
    }

    if let Some(bvid) = item
        .bvid
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
    {
        return Some(format!("https://www.bilibili.com/video/{bvid}"));
    }

    if let Some(aid) = item.id {
        return Some(format!("https://www.bilibili.com/video/av{aid}"));
    }

    None
}

pub(in crate::app::preview) async fn fetch_bilibili_favorite_folder_list_async(
    request: &DownloadRequest,
    up_mid: u64,
) -> Result<Option<BiliFavoriteFolderListData>, String> {
    let client = build_bilibili_http_client_async(request).await?;
    let base_cookie = resolve_bili_cookie_header_async(None).await;
    let mut last_response = None;

    for attempt in 0..2 {
        let force_refresh = attempt > 0;
        let mut request_builder = client
            .get(BILI_FAV_FOLDER_LIST_ALL_API)
            .header("Accept", "application/json, text/plain, */*")
            .header("Origin", "https://space.bilibili.com")
            .header(
                "Referer",
                format!("https://space.bilibili.com/{up_mid}/favlist"),
            );
        if let Some(cookie_header) = build_bilibili_cookie_header_with_buvid_async(
            &client,
            base_cookie.clone(),
            force_refresh,
        )
        .await
        {
            request_builder = request_builder.header(reqwest::header::COOKIE, cookie_header);
        }

        let response = request_builder
            .query(&[
                ("up_mid", up_mid.to_string()),
                ("type", "2".to_string()),
                ("rid", "0".to_string()),
            ])
            .send()
            .await
            .map_err(|err| format!("调用 B 站收藏夹分组接口失败: {err}"))?;

        if response.status() == reqwest::StatusCode::PRECONDITION_FAILED && attempt == 0 {
            continue;
        }
        last_response = Some(response);
        break;
    }

    let response = last_response.ok_or_else(|| "调用 B 站收藏夹分组接口失败".to_string())?;
    let payload =
        read_bilibili_json_response::<serde_json::Value>(response, "B 站收藏夹分组接口").await?;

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
            return Err("B 站收藏夹解析需要登录账号或导入浏览器 Cookie 后再重试".to_string());
        }
        return Err(format!("B 站收藏夹分组接口返回失败: {message} ({code})"));
    }

    Ok(payload
        .get("data")
        .map(parse_bilibili_favorite_folder_list_data))
}

pub(in crate::app::preview) async fn fetch_bilibili_collected_folder_list_page_async(
    request: &DownloadRequest,
    up_mid: u64,
    page: u64,
    page_size: u64,
) -> Result<Option<BiliCollectedFavoriteFolderListData>, String> {
    let client = build_bilibili_http_client_async(request).await?;
    let base_cookie = resolve_bili_cookie_header_async(None).await;
    let mut last_response = None;

    for attempt in 0..2 {
        let force_refresh = attempt > 0;
        let mut request_builder = client
            .get(BILI_FAV_FOLDER_COLLECTED_LIST_API)
            .header("Accept", "application/json, text/plain, */*")
            .header("Origin", "https://space.bilibili.com")
            .header(
                "Referer",
                format!("https://space.bilibili.com/{up_mid}/favlist"),
            );
        if let Some(cookie_header) = build_bilibili_cookie_header_with_buvid_async(
            &client,
            base_cookie.clone(),
            force_refresh,
        )
        .await
        {
            request_builder = request_builder.header(reqwest::header::COOKIE, cookie_header);
        }

        let response = request_builder
            .query(&[
                ("up_mid", up_mid.to_string()),
                ("pn", page.to_string()),
                ("ps", page_size.to_string()),
                ("platform", "web".to_string()),
                ("web_location", "333.1387".to_string()),
            ])
            .send()
            .await
            .map_err(|err| format!("调用 B 站追的收藏夹列表接口失败: {err}"))?;

        if response.status() == reqwest::StatusCode::PRECONDITION_FAILED && attempt == 0 {
            continue;
        }
        last_response = Some(response);
        break;
    }

    let response = last_response.ok_or_else(|| "调用 B 站追的收藏夹列表接口失败".to_string())?;
    let payload =
        read_bilibili_json_response::<serde_json::Value>(response, "B 站追的收藏夹列表接口")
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
            return Err("B 站追的收藏夹解析需要登录账号或导入浏览器 Cookie 后再重试".to_string());
        }
        return Err(format!(
            "B 站追的收藏夹列表接口返回失败: {message} ({code})"
        ));
    }

    Ok(payload
        .get("data")
        .map(parse_bilibili_collected_favorite_folder_list_data))
}

pub(in crate::app::preview) async fn fetch_bilibili_collected_folder_list_async(
    request: &DownloadRequest,
    up_mid: u64,
) -> Result<Option<BiliFavoriteFolderListData>, String> {
    let mut page = 1u64;
    let mut all = Vec::new();

    loop {
        let Some(data) =
            fetch_bilibili_collected_folder_list_page_async(request, up_mid, page, 20).await?
        else {
            break;
        };

        let page_len = data.list.len();
        all.extend(data.list);
        if !data.has_more || page_len == 0 {
            break;
        }
        page = page.saturating_add(1);
    }

    if all.is_empty() {
        return Ok(None);
    }

    Ok(Some(BiliFavoriteFolderListData { list: all }))
}

pub(in crate::app::preview) fn collect_bilibili_space_fav_nav_folder_candidates(
    value: &serde_json::Value,
    output: &mut Vec<BiliFavoriteFolder>,
    seen: &mut HashSet<(u64, String)>,
) {
    match value {
        serde_json::Value::Object(map) => {
            let id = parse_json_u64(map.get("id"))
                .or_else(|| parse_json_u64(map.get("media_id")))
                .or_else(|| parse_json_u64(map.get("fid")))
                .or_else(|| parse_json_u64(map.get("season_id")))
                .or_else(|| parse_json_u64(map.get("sid")));
            let title = parse_json_string(map.get("title"))
                .or_else(|| parse_json_string(map.get("name")))
                .map(|value| value.trim().to_string())
                .filter(|value| !value.is_empty())
                .filter(|value| value.len() <= 80)
                .filter(|value| {
                    !matches!(
                        value.as_str(),
                        "主页" | "动态" | "投稿" | "合集和系列" | "收藏" | "追番追剧"
                    )
                });
            let media_count = parse_json_u64(map.get("media_count"))
                .or_else(|| parse_json_u64(map.get("count")))
                .or_else(|| parse_json_u64(map.get("total")));
            let target_url = parse_json_string(map.get("link"))
                .or_else(|| parse_json_string(map.get("url")))
                .or_else(|| parse_json_string(map.get("jump_url")))
                .or_else(|| parse_json_string(map.get("view_url")));

            if let (Some(id), Some(title)) = (id, title.clone()) {
                let candidate_key = (id, title.clone());
                let looks_like_folder = media_count.is_some()
                    || target_url.is_some()
                    || map.get("cover").is_some()
                    || map.get("upper").is_some();
                if looks_like_folder && seen.insert(candidate_key) {
                    output.push(BiliFavoriteFolder {
                        id: Some(id),
                        title: Some(title),
                        cover: parse_json_string(map.get("cover")),
                        media_count,
                        upper_name: map
                            .get("upper")
                            .and_then(|upper| parse_json_string(upper.get("name")))
                            .or_else(|| parse_json_string(map.get("upper_name"))),
                        upper_mid: map
                            .get("upper")
                            .and_then(|upper| parse_json_u64(upper.get("mid")))
                            .or_else(|| parse_json_u64(map.get("upper_mid")))
                            .or_else(|| parse_json_u64(map.get("mid"))),
                        target_url,
                    });
                }
            }

            for child in map.values() {
                collect_bilibili_space_fav_nav_folder_candidates(child, output, seen);
            }
        }
        serde_json::Value::Array(items) => {
            for item in items {
                collect_bilibili_space_fav_nav_folder_candidates(item, output, seen);
            }
        }
        _ => {}
    }
}

pub(in crate::app::preview) async fn fetch_bilibili_space_fav_nav_folder_candidates_async(
    request: &DownloadRequest,
    up_mid: u64,
) -> Result<Vec<BiliFavoriteFolder>, String> {
    let client = build_bilibili_http_client_async(request).await?;
    let mut request_builder = client
        .get(BILI_SPACE_FAV_NAV_API)
        .header("Accept", "application/json, text/plain, */*")
        .header("Origin", "https://space.bilibili.com")
        .header(
            "Referer",
            format!("https://space.bilibili.com/{up_mid}/favlist"),
        );
    if let Some(cookie_header) = resolve_bili_cookie_header_async(None).await {
        request_builder = request_builder.header(reqwest::header::COOKIE, cookie_header);
    }

    let response = request_builder
        .query(&[
            ("mid", up_mid.to_string()),
            ("web_location", "333.1387".to_string()),
        ])
        .send()
        .await
        .map_err(|err| format!("调用 B 站收藏夹导航接口失败: {err}"))?;
    let payload =
        read_bilibili_json_response::<serde_json::Value>(response, "B 站收藏夹导航接口").await?;

    let code = payload
        .get("code")
        .and_then(serde_json::Value::as_i64)
        .unwrap_or_default();
    if code != 0 {
        return Ok(Vec::new());
    }

    let mut candidates = Vec::new();
    let mut seen = HashSet::new();
    if let Some(data) = payload.get("data") {
        collect_bilibili_space_fav_nav_folder_candidates(data, &mut candidates, &mut seen);
    }

    Ok(candidates)
}

/// 分页请求 B 站 UP 主空间视频接口，获取指定页码的视频列表（带 WBI 签名）。
pub(in crate::app::preview) async fn fetch_bilibili_space_arc_search_page_async(
    request: &DownloadRequest,
    mid: u64,
    page: u64,
    page_size: u64,
) -> Result<Option<BiliSpaceArcSearchData>, String> {
    if page == 1 && page_size == BILI_SPACE_PAGE_SIZE {
        let now = unix_timestamp_seconds();
        if let Ok(cache) = bili_space_first_page_cache().lock() {
            if let Some(entry) = cache.get(&mid).filter(|entry| entry.expires_at > now) {
                return Ok(entry.data.clone());
            }
        }

        let data =
            fetch_bilibili_space_arc_search_page_uncached_async(request, mid, page, page_size)
                .await?;
        if data.is_some() {
            if let Ok(mut cache) = bili_space_first_page_cache().lock() {
                cache.retain(|_, entry| entry.expires_at > now);
                cache.insert(
                    mid,
                    BiliSpaceFirstPageCacheEntry {
                        data: data.clone(),
                        expires_at: now.saturating_add(BILI_SPACE_FIRST_PAGE_CACHE_TTL_SECONDS),
                    },
                );
            }
        }
        return Ok(data);
    }

    fetch_bilibili_space_arc_search_page_uncached_async(request, mid, page, page_size).await
}

/// 解析 B 站 UP 空间视频搜索接口返回的 JSON，提取视频列表和分页信息。
pub(in crate::app::preview) fn parse_bilibili_space_arc_search_data(value: &serde_json::Value) -> BiliSpaceArcSearchData {
    let list = value
        .get("list")
        .and_then(|list| list.get("vlist"))
        .and_then(serde_json::Value::as_array)
        .map(|items| BiliSpaceArcSearchList {
            vlist: Some(
                items
                    .iter()
                    .map(parse_bilibili_space_video_item)
                    .collect::<Vec<_>>(),
            ),
        });

    let page = value.get("page").map(|page| BiliSpaceArcSearchPage {
        count: parse_json_u64(page.get("count")),
        ps: parse_json_u64(page.get("ps")),
    });

    BiliSpaceArcSearchData { list, page }
}

/// 解析 B 站 UP 空间中的单个视频条目，包括 `bvid`、标题、封面、时长和作者。
pub(in crate::app::preview) fn parse_bilibili_space_video_item(value: &serde_json::Value) -> BiliSpaceVideoItem {
    BiliSpaceVideoItem {
        bvid: parse_json_string(value.get("bvid")),
        aid: parse_json_u64(value.get("aid")),
        title: parse_json_string(value.get("title")),
        pic: parse_json_string(value.get("pic")),
        length: parse_json_string(value.get("length")),
        author: parse_json_string(value.get("author")),
        is_charging_arc: value.get("is_charging_arc").cloned(),
        is_upower_exclusive: value
            .get("is_upower_exclusive")
            .cloned()
            .or_else(|| value.get("rights").and_then(|r| r.get("is_upower_exclusive")).cloned()),
        elec_arc_type: parse_json_u64(value.get("elec_arc_type")),
        badge: parse_json_string(value.get("badge"))
            .or_else(|| parse_json_string(value.get("badge_text"))),
    }
}

/// 读取收藏夹首页信息，生成合集预览弹窗使用的种子数据。
pub(in crate::app::preview) async fn fetch_bilibili_favorite_preview_seed_async(
    request: &DownloadRequest,
) -> Result<Option<PreviewSeed>, String> {
    let Some(locator) = extract_bilibili_favorite_locator(&request.url) else {
        return Ok(None);
    };
    let (raw_title, uploader, uploader_uid, profile_mid, fallback_thumbnail) = match &locator {
        BiliFavoriteLocator::Single { media_id } => {
            let Some(data) = fetch_bilibili_favorite_resource_page_async(
                request,
                *media_id,
                1,
                BILI_FAV_PAGE_SIZE,
            )
            .await?
            else {
                return Ok(None);
            };
            let first_media = data.medias.first();
            (
                Some(build_bilibili_favorite_title(data.info.as_ref(), *media_id)),
                data.info.as_ref().and_then(|info| info.upper_name.clone()),
                data.info
                    .as_ref()
                    .and_then(|info| info.upper_mid)
                    .map(|value| value.to_string()),
                data.info.as_ref().and_then(|info| info.upper_mid),
                data.info
                    .as_ref()
                    .and_then(|info| normalize_bilibili_cover_url(info.cover.as_deref()))
                    .or_else(|| {
                        first_media
                            .and_then(|item| normalize_bilibili_cover_url(item.cover.as_deref()))
                    }),
            )
        }
        BiliFavoriteLocator::AllFolders { up_mid } => {
            let Some(data) = fetch_bilibili_favorite_folder_list_async(request, *up_mid).await?
            else {
                return Ok(None);
            };
            let first_folder = data.list.first();
            let upper_name = first_folder.and_then(|folder| folder.upper_name.clone());
            (
                Some(build_bilibili_favorite_owner_title(
                    upper_name.as_deref(),
                    *up_mid,
                )),
                upper_name,
                Some(up_mid.to_string()),
                Some(*up_mid),
                first_folder
                    .and_then(|folder| normalize_bilibili_cover_url(folder.cover.as_deref())),
            )
        }
        BiliFavoriteLocator::FollowedCollection {
            up_mid,
            folder_id,
            content_type,
        } => {
            let Some(folder) =
                fetch_bilibili_followed_collection_folder_async(request, *up_mid, *folder_id)
                    .await?
            else {
                return Err(build_bilibili_followed_collection_unsupported_message(
                    *folder_id,
                    *content_type,
                ));
            };
            let upper_name = folder.upper_name.clone();
            let upper_mid = folder.upper_mid;
            (
                folder
                    .title
                    .clone()
                    .or_else(|| Some(format!("追的收藏夹 {folder_id}"))),
                upper_name,
                upper_mid.map(|value| value.to_string()),
                upper_mid,
                normalize_bilibili_cover_url(folder.cover.as_deref()),
            )
        }
    };
    let profile_summary = match profile_mid {
        Some(mid) => fetch_bilibili_profile_summary_async(request, mid)
            .await
            .ok(),
        None => None,
    };
    let thumbnail = profile_summary
        .as_ref()
        .and_then(|summary| summary.avatar.clone())
        .or(fallback_thumbnail);
    let resolved_uploader = profile_summary
        .as_ref()
        .and_then(|summary| summary.name.clone())
        .or(uploader);
    let final_title = match &locator {
        BiliFavoriteLocator::Single { media_id } => resolved_uploader
            .as_deref()
            .map(str::trim)
            .filter(|value| !value.is_empty())
            .map(|upper| format!("{upper} 的收藏视频"))
            .or(raw_title.clone())
            .or_else(|| Some(format!("收藏视频 {media_id}"))),
        BiliFavoriteLocator::AllFolders { up_mid } => Some(build_bilibili_favorite_owner_title(
            resolved_uploader.as_deref(),
            *up_mid,
        )),
        BiliFavoriteLocator::FollowedCollection { folder_id, .. } => raw_title
            .clone()
            .or_else(|| Some(format!("追的收藏夹 {folder_id}"))),
    };

    let collection_id = match &locator {
        BiliFavoriteLocator::Single { media_id } => Some(media_id.to_string()),
        BiliFavoriteLocator::AllFolders { up_mid } => Some(up_mid.to_string()),
        BiliFavoriteLocator::FollowedCollection { folder_id, .. } => Some(folder_id.to_string()),
    };

    Ok(Some(PreviewSeed {
        title: final_title.clone(),
        collection_title: final_title.clone(),
        collection_id,
        entry_title: None,
        av_id: None,
        bv_id: None,
        cid: None,
        uploader: resolved_uploader,
        uploader_uid,
        category: None,
        published_at: None,
        thumbnail,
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
        hero_metrics: profile_summary
            .as_ref()
            .map(build_bilibili_profile_hero_metrics),
    }))
}

/// 快速探测 B 站收藏夹链接是否可视为合集，并返回条目数量概览。
pub(in crate::app::preview) async fn probe_bilibili_favorite_collection_fast_async(
    request: &DownloadRequest,
) -> Result<Option<CollectionProbeResult>, String> {
    let Some(locator) = extract_bilibili_favorite_locator(&request.url) else {
        return Ok(None);
    };
    match locator {
        BiliFavoriteLocator::Single { media_id } => {
            let Some(data) = fetch_bilibili_favorite_resource_page_async(
                request,
                media_id,
                1,
                BILI_FAV_PAGE_SIZE,
            )
            .await?
            else {
                return Ok(None);
            };

            let entry_count = data
                .info
                .as_ref()
                .and_then(|info| info.media_count)
                .filter(|count| *count > 0)
                .or_else(|| (!data.medias.is_empty()).then_some(data.medias.len() as u64));

            Ok(Some(CollectionProbeResult {
                is_collection: entry_count.unwrap_or(0) > 1,
                title: Some(build_bilibili_favorite_title(data.info.as_ref(), media_id)),
                entry_count,
            }))
        }
        BiliFavoriteLocator::AllFolders { up_mid } => {
            let created_data = fetch_bilibili_favorite_folder_list_async(request, up_mid).await?;
            let mut collected_data =
                fetch_bilibili_collected_folder_list_async(request, up_mid).await?;
            let parse_scope = resolve_bilibili_favorite_parse_scope(request);
            if collected_data.is_none() {
                let nav_candidates =
                    fetch_bilibili_space_fav_nav_folder_candidates_async(request, up_mid).await?;
                if !nav_candidates.is_empty() {
                    collected_data = Some(BiliFavoriteFolderListData {
                        list: nav_candidates,
                    });
                }
            }
            let created_count = created_data
                .as_ref()
                .map(|data| data.list.len())
                .unwrap_or(0);
            let collected_count = collected_data
                .as_ref()
                .map(|data| data.list.len())
                .unwrap_or(0);
            let scoped_created_count =
                if matches!(parse_scope, BilibiliFavoriteParseScope::Followed) {
                    0
                } else {
                    created_count
                };
            let scoped_collected_count =
                if matches!(parse_scope, BilibiliFavoriteParseScope::Created) {
                    0
                } else {
                    collected_count
                };
            if scoped_created_count == 0 && scoped_collected_count == 0 {
                return Ok(None);
            }
            let upper_name = created_data
                .as_ref()
                .and_then(|data| data.list.first())
                .and_then(|folder| folder.upper_name.clone())
                .or_else(|| {
                    collected_data
                        .as_ref()
                        .and_then(|data| data.list.first())
                        .and_then(|folder| folder.upper_name.clone())
                });
            let entry_count = (if matches!(parse_scope, BilibiliFavoriteParseScope::Followed) {
                0
            } else {
                created_data
                    .as_ref()
                    .map(|data| {
                        data.list
                            .iter()
                            .map(|folder| folder.media_count.unwrap_or(0))
                            .sum::<u64>()
                    })
                    .unwrap_or(0)
            })
            .saturating_add(
                if matches!(parse_scope, BilibiliFavoriteParseScope::Created) {
                    0
                } else {
                    collected_data
                        .as_ref()
                        .map(|data| {
                            data.list
                                .iter()
                                .map(|folder| folder.media_count.unwrap_or(0))
                                .sum::<u64>()
                        })
                        .unwrap_or(0)
                },
            );
            Ok(Some(CollectionProbeResult {
                is_collection: scoped_created_count + scoped_collected_count > 0,
                title: Some(build_bilibili_favorite_owner_title(
                    upper_name.as_deref(),
                    up_mid,
                )),
                entry_count: Some(entry_count),
            }))
        }
        BiliFavoriteLocator::FollowedCollection {
            up_mid,
            folder_id,
            content_type,
        } => {
            let Some(folder) =
                fetch_bilibili_followed_collection_folder_async(request, up_mid, folder_id).await?
            else {
                return Err(build_bilibili_followed_collection_unsupported_message(
                    folder_id,
                    content_type,
                ));
            };
            let entry_count = folder.media_count;
            Ok(Some(CollectionProbeResult {
                is_collection: entry_count.unwrap_or(0) > 1,
                title: folder
                    .title
                    .clone()
                    .or_else(|| Some(format!("追的收藏夹 {folder_id}"))),
                entry_count,
            }))
        }
    }
}

/// 分页拉取 B 站收藏夹中的视频条目，并转换为可下载的合集项列表。
pub(in crate::app::preview) async fn fetch_bilibili_favorite_collection_entries_async(
    request: &DownloadRequest,
) -> Result<Option<Vec<SelectedEntry>>, String> {
    let Some(locator) = extract_bilibili_favorite_locator(&request.url) else {
        return Ok(None);
    };

    match locator {
        BiliFavoriteLocator::Single { media_id } => {
            fetch_bilibili_favorite_collection_entries_by_media_id_async(
                request,
                media_id,
                None,
                Some(false),
            )
            .await
        }
        BiliFavoriteLocator::AllFolders { up_mid } => {
            let parse_scope = resolve_bilibili_favorite_parse_scope(request);
            let created_data = fetch_bilibili_favorite_folder_list_async(request, up_mid).await?;
            let mut collected_data = if !matches!(parse_scope, BilibiliFavoriteParseScope::Created) {
                fetch_bilibili_collected_folder_list_async(request, up_mid)
                    .await
                    .ok()
                    .flatten()
            } else {
                None
            };
            if !matches!(parse_scope, BilibiliFavoriteParseScope::Created)
                && collected_data.is_none()
            {
                let nav_candidates =
                    fetch_bilibili_space_fav_nav_folder_candidates_async(request, up_mid)
                        .await
                        .unwrap_or_default();
                if !nav_candidates.is_empty() {
                    collected_data = Some(BiliFavoriteFolderListData {
                        list: nav_candidates,
                    });
                }
            }
            let mut entries = Vec::new();
            let created_ids = created_data
                .as_ref()
                .map(|data| {
                    data.list
                        .iter()
                        .filter_map(|folder| folder.id)
                        .collect::<HashSet<_>>()
                })
                .unwrap_or_default();
            if !matches!(parse_scope, BilibiliFavoriteParseScope::Followed) {
                if let Some(data) = created_data {
                    for folder in data.list {
                        let Some(media_id) = folder.id else {
                            continue;
                        };
                        let title = folder
                            .title
                            .as_deref()
                            .map(str::trim)
                            .filter(|value| !value.is_empty())
                            .map(str::to_string);
                        let mut folder_entries =
                            match fetch_bilibili_favorite_collection_entries_by_media_id_async(
                                request,
                                media_id,
                                title.clone(),
                                Some(false),
                            )
                            .await
                            {
                                Ok(Some(items)) => items,
                                _ => continue,
                            };
                        for entry in &mut folder_entries {
                            apply_bilibili_created_root_grouping(entry, title.clone());
                        }
                        entries.extend(folder_entries);
                    }
                }
            }

            if !matches!(parse_scope, BilibiliFavoriteParseScope::Created) {
                if let Some(data) = collected_data {
                    for folder in data.list {
                        let Some(folder_id) = folder.id else {
                            continue;
                        };
                        if created_ids.contains(&folder_id) {
                            continue;
                        }
                        let title = folder
                            .title
                            .as_deref()
                            .map(str::trim)
                            .filter(|value| !value.is_empty())
                            .map(str::to_string);
                        let content_type = folder
                            .target_url
                            .as_deref()
                            .and_then(|url| extract_query_param(url, "ctype"))
                            .and_then(|value| value.trim().parse::<u64>().ok());

                        let season_list_entries =
                            match fetch_bilibili_followed_season_list_entries_async(
                                request,
                                folder_id,
                                title.clone(),
                            )
                            .await
                            {
                                Ok(entries) => entries,
                                Err(_error) => None,
                            };
                        let mut folder_entries = if let Some(entries) =
                            season_list_entries.filter(|items| !items.is_empty())
                        {
                            entries
                        } else {
                            match fetch_bilibili_followed_collection_entries_async(
                                request,
                                Some(up_mid),
                                folder_id,
                                content_type,
                            )
                            .await
                            {
                                Ok(Some(entries)) => entries,
                                Ok(None) => continue,
                                Err(_) => continue,
                            }
                        };

                        for entry in &mut folder_entries {
                            let resolved_collection_title = entry
                                .collection_title
                                .clone()
                                .or_else(|| title.clone())
                                .or_else(|| entry.favorite_folder_title.clone());
                            let is_followed_collection =
                                is_bilibili_followed_root_collection_folder(
                                    content_type,
                                    folder.target_url.as_deref(),
                                    Some(entry),
                                );
                            apply_bilibili_followed_root_grouping(
                                entry,
                                resolved_collection_title,
                                is_followed_collection,
                            );
                        }
                        entries.extend(folder_entries);
                    }
                }
            }

            if entries.is_empty() {
                return Ok(None);
            }

            Ok(Some(entries))
        }
        BiliFavoriteLocator::FollowedCollection {
            up_mid,
            folder_id,
            content_type,
        } => {
            fetch_bilibili_followed_collection_entries_async(
                request,
                up_mid,
                folder_id,
                content_type,
            )
            .await
        }
    }
}

pub(in crate::app::preview) async fn fetch_bilibili_favorite_collection_entries_by_media_id_async(
    request: &DownloadRequest,
    media_id: u64,
    favorite_folder_title: Option<String>,
    favorite_folder_is_collection: Option<bool>,
) -> Result<Option<Vec<SelectedEntry>>, String> {
    let normalized_favorite_folder_title = favorite_folder_title
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(str::to_string);
    let mut resolved_favorite_folder_title = normalized_favorite_folder_title.clone();
    let treat_as_collection =
        favorite_folder_is_collection.unwrap_or_else(|| normalized_favorite_folder_title.is_some());
    let mut page = 1u64;
    let mut entries = Vec::new();

    loop {
        let Some(data) = fetch_bilibili_favorite_resource_page_async(
            request,
            media_id,
            page,
            BILI_FAV_PAGE_SIZE,
        )
        .await?
        else {
            break;
        };

        if data.medias.is_empty() {
            break;
        }

        if resolved_favorite_folder_title.is_none() {
            resolved_favorite_folder_title = data
                .info
                .as_ref()
                .and_then(|info| info.title.as_deref())
                .map(str::trim)
                .filter(|value| !value.is_empty())
                .map(str::to_string);
        }

        entries.extend(data.medias.into_iter().filter_map(|item| {
            if item.media_type.unwrap_or(2) != 2 {
                return None;
            }
            let url = build_bilibili_favorite_entry_url(&item)?;
            let title = item
                .title
                .as_deref()
                .and_then(normalize_collection_entry_title)
                .or_else(|| item.title.as_deref().map(str::trim).map(str::to_string));

            Some(SelectedEntry {
                title: title.clone(),
                favorite_folder_title: resolved_favorite_folder_title.clone(),
                collection_title: if treat_as_collection {
                    resolved_favorite_folder_title.clone()
                } else {
                    None
                },
                collection_id: Some(media_id.to_string()),
                collection_kind: if treat_as_collection {
                    resolved_favorite_folder_title
                        .as_ref()
                        .map(|_| "collection".to_string())
                } else {
                    None
                },
                entry_title: title.clone(),
                av_id: item.id.map(|value| value.to_string()),
                bv_id: item.bvid.clone(),
                cid: None,
                uploader: data.info.as_ref().and_then(|info| info.upper_name.clone()),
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
            })
        }));

        if !data.has_more {
            break;
        }
        page = page.saturating_add(1);
    }

    if entries.is_empty() {
        return Ok(None);
    }

    Ok(Some(entries))
}

/// 将收藏夹条目展开为实际可展示的普通视频或合集内全部视频，并去重。
pub(in crate::app::preview) async fn resolve_bilibili_favorite_entries_async(
    store: Option<&DownloadStore>,
    session_id: Option<&str>,
    request: &DownloadRequest,
    entries: Vec<SelectedEntry>,
) -> Result<Vec<SelectedEntry>, String> {
    let mut resolved_entries = Vec::new();
    let mut next_index = 0usize;

    while next_index < entries.len() {
        ensure_bili_space_session_not_cancelled(store, session_id).await?;
        let batch_end = (next_index + BILI_FAVORITE_ENTRY_ENRICH_CONCURRENCY).min(entries.len());
        let mut tasks = tokio::task::JoinSet::new();

        for (index, entry) in entries[next_index..batch_end].iter().cloned().enumerate() {
            let request = request.clone();
            tasks.spawn(async move {
                let entry_request = DownloadRequest {
                    url: entry.url.clone(),
                    output_dir: request.output_dir.clone(),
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
                    selected_audio_track: request.selected_audio_track.clone(),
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
                };

                let is_created_favorite_folder_entry = entry.favorite_folder_title.as_deref()
                    == Some("TA创建的收藏夹")
                    && entry.collection_kind.as_deref() == Some("favorite_folder");

                let mut resolved = if is_created_favorite_folder_entry {
                    vec![entry.clone()]
                } else if let Ok(Some(collection_entries)) =
                    fetch_bilibili_collection_entries_fast_async(&entry_request).await
                {
                    if collection_entries.len() > 1 {
                        collection_entries
                            .into_iter()
                            .map(|mut item| {
                                item.favorite_folder_title = entry.favorite_folder_title.clone();
                                item
                            })
                            .collect::<Vec<_>>()
                    } else {
                        vec![entry.clone()]
                    }
                } else {
                    vec![entry.clone()]
                };

                let needs_seed_enrich = resolved.len() == 1
                    && resolved.first().is_some_and(|single| {
                        single
                            .title
                            .as_deref()
                            .map(str::trim)
                            .unwrap_or_default()
                            .is_empty()
                            || single.thumbnail.is_none()
                            || single.cid.is_none()
                    });
                if needs_seed_enrich {
                    if let Ok(Some(seed)) =
                        fetch_bilibili_preview_seed_fast_async(&entry_request).await
                    {
                        if let Some(single) = resolved.get_mut(0) {
                            if !is_created_favorite_folder_entry {
                                single.collection_title = single
                                    .collection_title
                                    .clone()
                                    .or(seed.collection_title);
                            }
                            single.favorite_folder_title = single
                                .favorite_folder_title
                                .clone()
                                .or(entry.favorite_folder_title.clone());
                            single.entry_title = seed.entry_title.or(single.entry_title.clone());
                            single.title = seed.title.or(single.title.clone());
                            single.av_id = seed.av_id.or(single.av_id.clone());
                            single.bv_id = seed.bv_id.or(single.bv_id.clone());
                            single.cid = seed.cid.or(single.cid.clone());
                            single.uploader = seed.uploader.or(single.uploader.clone());
                            single.uploader_uid = seed.uploader_uid.or(single.uploader_uid.clone());
                            single.category = seed.category.or(single.category.clone());
                            single.published_at = seed.published_at.or(single.published_at.clone());
                            single.thumbnail = seed.thumbnail.or(single.thumbnail.clone());
                            single.duration = seed.duration.or(single.duration);
                        }
                    }
                }

                (next_index + index, resolved)
            });
        }

        while let Some(result) = tasks.join_next().await {
            if let Ok((index, resolved)) = result {
                resolved_entries.push((index, resolved));
            }
        }

        next_index = batch_end;
        if next_index < entries.len() {
            tokio::time::sleep(Duration::from_millis(120)).await;
        }
    }

    resolved_entries.sort_by_key(|(index, _)| *index);

    let mut seen_entries = HashSet::<String>::new();
    Ok(resolved_entries
        .into_iter()
        .flat_map(|(_, entries)| entries)
        .filter(|entry| {
            !entry.url.is_empty()
                && seen_entries.insert(format!(
                    "{}::{}::{}::{}",
                    entry.favorite_folder_title.as_deref().unwrap_or(""),
                    entry.collection_kind.as_deref().unwrap_or(""),
                    entry.collection_title.as_deref().unwrap_or(""),
                    entry.url
                ))
        })
        .collect())
}
