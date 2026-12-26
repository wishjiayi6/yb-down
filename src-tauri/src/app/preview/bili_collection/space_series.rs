use tauri::{AppHandle, Emitter};

use crate::app::models::{CollectionProgressPayload, DownloadRequest, SelectedEntry};
use crate::app::preview::{
    build_bilibili_http_client_async, normalize_collection_entry_title,
    parse_bilibili_access_status_label_from_value, parse_json_string, parse_json_u64,
    read_bilibili_json_response, BiliSpaceVideoItem, BILI_SPACE_HOME_SEASONS_SERIES_API,
    BILI_SPACE_SEASONS_ARCHIVES_API, BILI_SPACE_SEASONS_SERIES_LIST_API,
    BILI_SPACE_SERIES_ARCHIVES_API,
};
use crate::app::resolve_bili_cookie_header_async;
use crate::app::state::DownloadStore;
use super::{
    ensure_bili_space_session_not_cancelled, normalize_bilibili_space_collection_group_title,
    BiliSpaceCollectionArchive, BiliSpaceCollectionGroup, BILI_SPACE_COLLECTION_ARCHIVES_PAGE_SIZE,
    BILI_SPACE_SEASONS_SERIES_PAGE_SIZE,
};

/// 构建 UP 主空间合集的显示标题。
pub(in crate::app::preview) fn build_bilibili_space_title(first_video: Option<&BiliSpaceVideoItem>, mid: u64) -> String {
    first_video
        .and_then(|item| item.author.as_deref())
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(|author| format!("{author} 的投稿视频"))
        .unwrap_or_else(|| format!("UP 主 {mid} 的投稿视频"))
}

/// 规范化 B 站封面 URL，将 `//` 开头的省略协议链接补全为 `https://`。
pub(in crate::app::preview) fn normalize_bilibili_cover_url(url: Option<&str>) -> Option<String> {
    let value = url?.trim();
    if value.is_empty() {
        return None;
    }
    if value.starts_with("//") {
        return Some(format!("https:{value}"));
    }
    Some(value.to_string())
}

/// 解析 B 站时长文本，如 `3:45` 或 `1:02:30`，并转换为总秒数。
pub(in crate::app::preview) fn parse_bilibili_duration_text(value: Option<&str>) -> Option<u64> {
    let raw = value?.trim();
    if raw.is_empty() {
        return None;
    }

    let mut total = 0u64;
    let mut multiplier = 1u64;
    let mut parts = raw
        .split(':')
        .map(|part| part.trim().parse::<u64>().ok())
        .collect::<Option<Vec<_>>>()?;
    parts.reverse();

    for part in parts {
        total = total.saturating_add(part.saturating_mul(multiplier));
        multiplier = multiplier.saturating_mul(60);
    }

    Some(total)
}

/// 根据 UP 空间视频的 `bvid` 或 `aid` 构建对应的 B 站视频 URL。
pub(in crate::app::preview) fn build_bilibili_space_video_url(item: &BiliSpaceVideoItem) -> Option<String> {
    if let Some(bvid) = item
        .bvid
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
    {
        return Some(format!("https://www.bilibili.com/video/{bvid}"));
    }

    item.aid
        .map(|aid| format!("https://www.bilibili.com/video/av{aid}"))
}

/// 根据合集归档视频的 `bvid` 或 `aid` 构建对应的 B 站视频 URL。
pub(in crate::app::preview) fn build_bilibili_space_collection_archive_url(
    item: &BiliSpaceCollectionArchive,
) -> Option<String> {
    if let Some(bvid) = item
        .bvid
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
    {
        return Some(format!("https://www.bilibili.com/video/{bvid}"));
    }

    item.aid
        .map(|aid| format!("https://www.bilibili.com/video/av{aid}"))
}

/// 将 B 站合集归档视频列表映射为统一的合集条目结构。
pub(in crate::app::preview) fn map_bilibili_space_collection_archives_to_entries(
    archives: Vec<BiliSpaceCollectionArchive>,
    collection_title: Option<String>,
    uploader: Option<String>,
    uploader_uid: Option<String>,
    published_at: Option<String>,
) -> Vec<SelectedEntry> {
    archives
        .into_iter()
        .filter_map(|item| {
            let url = build_bilibili_space_collection_archive_url(&item)?;
            let title = item
                .title
                .as_deref()
                .and_then(normalize_collection_entry_title)
                .or_else(|| item.title.as_ref().map(|value| value.trim().to_string()));

            Some(SelectedEntry {
                title: title.clone(),
                favorite_folder_title: None,
                collection_title: collection_title.clone(),
                collection_id: None,
                collection_kind: Some("collection".to_string()),
                entry_title: title.clone(),
                av_id: item.aid.map(|value| value.to_string()),
                bv_id: item.bvid.clone(),
                cid: None,
                uploader: uploader.clone(),
                uploader_uid: uploader_uid.clone(),
                category: None,
                published_at: published_at
                    .clone()
                    .or_else(|| item.pubdate.map(|value| value.to_string())),
                access_status_label: item.access_status_label.clone(),
                thumbnail: normalize_bilibili_cover_url(item.pic.as_deref()),
                duration: item.duration,
                resolution: None,
                container: None,
                audio_quality: None,
                codec: None,
                audio_codec: None,
                total_bytes: None,
                url,
            })
        })
        .collect()
}

/// 分页请求 B 站 UP 空间「合集和系列」完整列表（失败时首页兜底）。
pub(in crate::app::preview) async fn fetch_bilibili_space_home_seasons_series_page_async(
    request: &DownloadRequest,
    mid: u64,
    page: u64,
    page_size: u64,
) -> Result<Option<serde_json::Value>, String> {
    let client = build_bilibili_http_client_async(request).await?;
    let cookie_header = resolve_bili_cookie_header_async(None).await;

    let endpoints: &[(&str, String)] = if page == 1 {
        &[
            (
                BILI_SPACE_SEASONS_SERIES_LIST_API,
                format!("https://space.bilibili.com/{mid}/lists"),
            ),
            (
                BILI_SPACE_HOME_SEASONS_SERIES_API,
                format!("https://space.bilibili.com/{mid}"),
            ),
        ]
    } else {
        &[(
            BILI_SPACE_SEASONS_SERIES_LIST_API,
            format!("https://space.bilibili.com/{mid}/lists"),
        )]
    };

    for (index, (api_url, referer)) in endpoints.iter().enumerate() {
        let mut request_builder = client
            .get(*api_url)
            .header("Accept", "application/json, text/plain, */*")
            .header("Origin", "https://space.bilibili.com")
            .header("Referer", referer.as_str());
        if let Some(cookie) = cookie_header.as_deref() {
            request_builder = request_builder.header(reqwest::header::COOKIE, cookie);
        }

        let response = match request_builder
            .query(&[
                ("mid", mid.to_string()),
                ("page_size", page_size.to_string()),
                ("page_num", page.to_string()),
            ])
            .send()
            .await
        {
            Ok(resp) => resp,
            Err(err) => {
                if index + 1 < endpoints.len() {
                    continue;
                }
                return Err(format!("调用 B 站 UP 空间合集和系列接口失败: {err}"));
            }
        };
        let payload = match read_bilibili_json_response::<serde_json::Value>(
            response,
            "B 站 UP 空间合集和系列接口",
        )
        .await
        {
            Ok(data) => data,
            Err(err) => {
                if index + 1 < endpoints.len() {
                    continue;
                }
                return Err(err);
            }
        };

        let code = payload
            .get("code")
            .and_then(serde_json::Value::as_i64)
            .unwrap_or_default();
        if code == 0 {
            if let Some(items_lists) = payload
                .get("data")
                .and_then(|data| data.get("items_lists"))
                .cloned()
            {
                return Ok(Some(items_lists));
            }
        }
    }

    Ok(None)
}

/// 分页请求 B 站 season 合集下的视频条目。
pub(in crate::app::preview) async fn fetch_bilibili_space_season_archives_page_async(
    request: &DownloadRequest,
    mid: u64,
    season_id: u64,
    page: u64,
    page_size: u64,
) -> Result<Option<serde_json::Value>, String> {
    let client = build_bilibili_http_client_async(request).await?;
    let mut request_builder = client
        .get(BILI_SPACE_SEASONS_ARCHIVES_API)
        .header("Accept", "application/json, text/plain, */*")
        .header("Origin", "https://space.bilibili.com")
        .header(
            "Referer",
            format!("https://space.bilibili.com/{mid}/lists/{season_id}"),
        );
    if let Some(cookie_header) = resolve_bili_cookie_header_async(None).await {
        request_builder = request_builder.header(reqwest::header::COOKIE, cookie_header);
    }

    let response = request_builder
        .query(&[
            ("mid", mid.to_string()),
            ("season_id", season_id.to_string()),
            ("sort_reverse", "false".to_string()),
            ("page_size", page_size.to_string()),
            ("page_num", page.to_string()),
        ])
        .send()
        .await
        .map_err(|err| format!("调用 B 站 season 合集视频接口失败: {err}"))?;
    let payload =
        read_bilibili_json_response::<serde_json::Value>(response, "B 站 season 合集视频接口")
            .await?;

    let code = payload
        .get("code")
        .and_then(serde_json::Value::as_i64)
        .unwrap_or_default();
    if code != 0 {
        return Ok(None);
    }

    Ok(payload.get("data").cloned())
}

/// 分页请求 B 站 series 系列下的视频条目。
pub(in crate::app::preview) async fn fetch_bilibili_space_series_archives_page_async(
    request: &DownloadRequest,
    mid: u64,
    series_id: u64,
    page: u64,
    page_size: u64,
) -> Result<Option<serde_json::Value>, String> {
    let client = build_bilibili_http_client_async(request).await?;
    let mut request_builder = client
        .get(BILI_SPACE_SERIES_ARCHIVES_API)
        .header("Accept", "application/json, text/plain, */*")
        .header("Origin", "https://space.bilibili.com")
        .header(
            "Referer",
            format!("https://space.bilibili.com/{mid}/lists/{series_id}"),
        );
    if let Some(cookie_header) = resolve_bili_cookie_header_async(None).await {
        request_builder = request_builder.header(reqwest::header::COOKIE, cookie_header);
    }

    let response = request_builder
        .query(&[
            ("mid", mid.to_string()),
            ("current_mid", mid.to_string()),
            ("series_id", series_id.to_string()),
            ("only_normal", "true".to_string()),
            ("sort", "desc".to_string()),
            ("ps", page_size.to_string()),
            ("pn", page.to_string()),
        ])
        .send()
        .await
        .map_err(|err| format!("调用 B 站 series 系列视频接口失败: {err}"))?;
    let payload =
        read_bilibili_json_response::<serde_json::Value>(response, "B 站 series 系列视频接口")
            .await?;

    let code = payload
        .get("code")
        .and_then(serde_json::Value::as_i64)
        .unwrap_or_default();
    if code != 0 {
        return Ok(None);
    }

    Ok(payload.get("data").cloned())
}

pub(in crate::app::preview) fn parse_bilibili_space_collection_archive(
    value: &serde_json::Value,
) -> BiliSpaceCollectionArchive {
    BiliSpaceCollectionArchive {
        aid: parse_json_u64(value.get("aid")),
        bvid: parse_json_string(value.get("bvid")),
        title: parse_json_string(value.get("title")),
        pic: parse_json_string(value.get("pic")),
        duration: parse_json_u64(value.get("duration")),
        pubdate: parse_json_u64(value.get("pubdate"))
            .or_else(|| parse_json_u64(value.get("ctime"))),
        access_status_label: parse_bilibili_access_status_label_from_value(value),
    }
}

pub(in crate::app::preview) fn parse_bilibili_space_collection_group(
    value: &serde_json::Value,
    title_keys: &[&str],
    id_key: &str,
) -> BiliSpaceCollectionGroup {
    let meta = value.get("meta");
    let title = title_keys
        .iter()
        .find_map(|key| {
            meta.and_then(|meta| parse_json_string(meta.get(*key)))
                .or_else(|| parse_json_string(value.get(*key)))
        })
        .and_then(|value| normalize_bilibili_space_collection_group_title(Some(value.as_str())));
    let total = meta
        .and_then(|meta| parse_json_u64(meta.get("total")))
        .or_else(|| meta.and_then(|meta| parse_json_u64(meta.get("count"))))
        .or_else(|| meta.and_then(|meta| parse_json_u64(meta.get("archives_count"))))
        .or_else(|| meta.and_then(|meta| parse_json_u64(meta.get("media_count"))))
        .or_else(|| parse_json_u64(value.get("total")))
        .or_else(|| parse_json_u64(value.get("count")))
        .or_else(|| parse_json_u64(value.get("archives_count")))
        .or_else(|| parse_json_u64(value.get("media_count")));
    let collection_id = meta
        .and_then(|meta| parse_json_u64(meta.get(id_key)))
        .or_else(|| parse_json_u64(value.get(id_key)));
    let uploader = meta
        .and_then(|meta| {
            meta.get("upper")
                .and_then(|upper| parse_json_string(upper.get("name")))
                .or_else(|| {
                    meta.get("author")
                        .and_then(serde_json::Value::as_str)
                        .map(str::to_string)
                })
        })
        .or_else(|| {
            value
                .get("upper")
                .and_then(|upper| parse_json_string(upper.get("name")))
                .or_else(|| parse_json_string(value.get("author")))
        });
    let uploader_uid = meta
        .and_then(|meta| {
            meta.get("upper")
                .and_then(|upper| parse_json_u64(upper.get("mid")))
                .map(|mid| mid.to_string())
        })
        .or_else(|| {
            value
                .get("upper")
                .and_then(|upper| parse_json_u64(upper.get("mid")))
                .map(|mid| mid.to_string())
        });
    let published_at = meta
        .and_then(|meta| {
            parse_json_u64(meta.get("ptime"))
                .or_else(|| parse_json_u64(meta.get("pubdate")))
                .or_else(|| parse_json_u64(meta.get("ctime")))
                .or_else(|| parse_json_u64(meta.get("mtime")))
        })
        .or_else(|| {
            parse_json_u64(value.get("ptime"))
                .or_else(|| parse_json_u64(value.get("pubdate")))
                .or_else(|| parse_json_u64(value.get("ctime")))
                .or_else(|| parse_json_u64(value.get("mtime")))
        })
        .map(|value| value.to_string());
    let archives = value
        .get("archives")
        .and_then(serde_json::Value::as_array)
        .map(|items| {
            items
                .iter()
                .map(parse_bilibili_space_collection_archive)
                .collect::<Vec<_>>()
        })
        .unwrap_or_default();

    let (season_id, series_id) = if id_key == "season_id" {
        (collection_id, None)
    } else {
        (None, collection_id)
    };

    BiliSpaceCollectionGroup {
        title,
        total,
        season_id,
        series_id,
        uploader,
        uploader_uid,
        published_at,
        archives,
    }
}

pub(in crate::app::preview) fn parse_bilibili_space_collection_groups(
    value: &serde_json::Value,
) -> (
    Vec<BiliSpaceCollectionGroup>,
    Vec<BiliSpaceCollectionGroup>,
    Option<u64>,
) {
    let total = value
        .get("page")
        .and_then(|page| parse_json_u64(page.get("total")));
    let seasons = value
        .get("seasons_list")
        .and_then(serde_json::Value::as_array)
        .map(|items| {
            items
                .iter()
                .map(|item| {
                    parse_bilibili_space_collection_group(
                        item,
                        &["name", "title", "season_title"],
                        "season_id",
                    )
                })
                .collect::<Vec<_>>()
        })
        .unwrap_or_default();
    let series = value
        .get("series_list")
        .and_then(serde_json::Value::as_array)
        .map(|items| {
            items
                .iter()
                .map(|item| {
                    parse_bilibili_space_collection_group(
                        item,
                        &["name", "title", "series_name"],
                        "series_id",
                    )
                })
                .collect::<Vec<_>>()
        })
        .unwrap_or_default();

    (seasons, series, total)
}

pub(in crate::app::preview) fn parse_bilibili_space_collection_archives(
    value: &serde_json::Value,
) -> (Vec<BiliSpaceCollectionArchive>, Option<u64>) {
    let archives = value
        .get("archives")
        .or_else(|| value.get("items"))
        .and_then(serde_json::Value::as_array)
        .map(|items| {
            items
                .iter()
                .map(parse_bilibili_space_collection_archive)
                .collect::<Vec<_>>()
        })
        .unwrap_or_default();
    let total = value
        .get("page")
        .and_then(|page| parse_json_u64(page.get("total")))
        .or_else(|| {
            value
                .get("meta")
                .and_then(|meta| parse_json_u64(meta.get("total")))
        });

    (archives, total)
}

pub(in crate::app::preview) async fn fetch_bilibili_space_series_groups_async(
    request: &DownloadRequest,
    mid: u64,
) -> Result<Vec<BiliSpaceCollectionGroup>, String> {
    fetch_bilibili_space_series_groups_with_session_async(None, None, request, mid).await
}

pub(in crate::app::preview) async fn fetch_bilibili_space_series_groups_with_session_async(
    store: Option<&DownloadStore>,
    session_id: Option<&str>,
    request: &DownloadRequest,
    mid: u64,
) -> Result<Vec<BiliSpaceCollectionGroup>, String> {
    let mut page = 1u64;
    let mut groups = Vec::new();
    let mut total_pages = 1u64;

    while page <= total_pages {
        ensure_bili_space_session_not_cancelled(store, session_id).await?;
        let Some(data) = fetch_bilibili_space_home_seasons_series_page_async(
            request,
            mid,
            page,
            BILI_SPACE_SEASONS_SERIES_PAGE_SIZE,
        )
        .await?
        else {
            break;
        };

        let (seasons, series, total) = parse_bilibili_space_collection_groups(&data);
        if seasons.is_empty() && series.is_empty() {
            break;
        }
        let mut added_count = 0usize;
        for group in seasons.into_iter().chain(series.into_iter()) {
            let duplicate = groups.iter().any(|existing: &BiliSpaceCollectionGroup| {
                (group.season_id.is_some() && existing.season_id == group.season_id)
                    || (group.series_id.is_some() && existing.series_id == group.series_id)
            });
            if !duplicate {
                groups.push(group);
                added_count += 1;
            }
        }
        if added_count == 0 {
            break;
        }

        total_pages = total
            .map(|count| {
                if BILI_SPACE_SEASONS_SERIES_PAGE_SIZE == 0 {
                    1
                } else {
                    ((count + BILI_SPACE_SEASONS_SERIES_PAGE_SIZE - 1)
                        / BILI_SPACE_SEASONS_SERIES_PAGE_SIZE)
                        .max(1)
                }
            })
            .unwrap_or(page);
        page = page.saturating_add(1);
    }

    Ok(groups)
}

pub(in crate::app::preview) async fn fetch_bilibili_space_group_archives_async(
    request: &DownloadRequest,
    mid: u64,
    group: &BiliSpaceCollectionGroup,
) -> Result<Vec<BiliSpaceCollectionArchive>, String> {
    let mut archives = group.archives.clone();
    let should_force_fetch_all_pages = group.series_id.is_some();
    let embedded_count = archives.len() as u64;
    let expected_total = group.total.unwrap_or(embedded_count);
    if !should_force_fetch_all_pages && expected_total <= embedded_count {
        return Ok(archives);
    }

    let mut page = 1u64;
    let mut fetched = Vec::new();
    loop {
        let data = if let Some(season_id) = group.season_id {
            fetch_bilibili_space_season_archives_page_async(
                request,
                mid,
                season_id,
                page,
                BILI_SPACE_COLLECTION_ARCHIVES_PAGE_SIZE,
            )
            .await?
        } else if let Some(series_id) = group.series_id {
            fetch_bilibili_space_series_archives_page_async(
                request,
                mid,
                series_id,
                page,
                BILI_SPACE_COLLECTION_ARCHIVES_PAGE_SIZE,
            )
            .await?
        } else {
            None
        };

        let Some(data) = data else {
            break;
        };

        let (page_archives, total) = parse_bilibili_space_collection_archives(&data);
        if page_archives.is_empty() {
            break;
        }
        fetched.extend(page_archives);

        let total = total.unwrap_or(expected_total);
        if fetched.len() as u64 >= total
            || page as usize * BILI_SPACE_COLLECTION_ARCHIVES_PAGE_SIZE as usize >= total as usize
        {
            break;
        }
        page = page.saturating_add(1);
    }

    if !fetched.is_empty() {
        archives = fetched;
    }

    Ok(archives)
}

/// 按需拉取 UP 主空间的合集（seasons）与系列（series）条目，支持取消检查与分阶段进度上报。
pub(in crate::app::preview) async fn fetch_bilibili_space_grouped_collections_and_series_async(
    app: Option<&AppHandle>,
    store: Option<&DownloadStore>,
    session_id: Option<&str>,
    request: &DownloadRequest,
    mid: u64,
    need_collections: bool,
    need_series: bool,
) -> Result<(Vec<SelectedEntry>, Vec<SelectedEntry>), String> {
    if !need_collections && !need_series {
        return Ok((Vec::new(), Vec::new()));
    }

    let groups =
        fetch_bilibili_space_series_groups_with_session_async(store, session_id, request, mid)
            .await?
            .into_iter()
            .filter(|group| {
                (need_collections && group.season_id.is_some())
                    || (need_series && group.series_id.is_some())
            })
            .collect::<Vec<_>>();
    if groups.is_empty() {
        return Ok((Vec::new(), Vec::new()));
    }

    let uploader_uid = Some(mid.to_string());
    let total_groups = groups.len();
    let mut collection_entries = Vec::new();
    let mut series_entries = Vec::new();

    for (index, group) in groups.into_iter().enumerate() {
        ensure_bili_space_session_not_cancelled(store, session_id).await?;
        let current_group = index + 1;
        if let (Some(app), Some(session_id)) = (app, session_id) {
            let _ = app.emit(
                "collection://progress",
                CollectionProgressPayload {
                    session_id: session_id.to_string(),
                    current: current_group,
                    total: total_groups,
                    progress: ((current_group as f64) / (total_groups as f64) * 50.0).min(50.0),
                    message: format!("正在获取 UP 主合集/系列列表: {current_group}/{total_groups}"),
                },
            );
        }

        let archives = match fetch_bilibili_space_group_archives_async(request, mid, &group).await {
            Ok(items) => items,
            Err(_) if !group.archives.is_empty() => group.archives.clone(),
            Err(_) => continue,
        };
        let mut mapped = map_bilibili_space_collection_archives_to_entries(
            archives,
            group.title.clone(),
            group.uploader.clone(),
            group.uploader_uid.clone().or_else(|| uploader_uid.clone()),
            group.published_at.clone(),
        );
        if mapped.is_empty() && !group.archives.is_empty() {
            mapped = map_bilibili_space_collection_archives_to_entries(
                group.archives.clone(),
                group.title.clone(),
                group.uploader.clone(),
                group.uploader_uid.clone().or_else(|| uploader_uid.clone()),
                group.published_at.clone(),
            );
        }

        if let Some(series_id) = group.series_id {
            for entry in &mut mapped {
                entry.collection_kind = Some("series".to_string());
                entry.collection_id = Some(series_id.to_string());
            }
            series_entries.extend(mapped.into_iter().filter(|entry| !entry.url.is_empty()));
        } else if let Some(season_id) = group.season_id {
            for entry in &mut mapped {
                entry.collection_kind = Some("collection".to_string());
                entry.collection_id = Some(season_id.to_string());
            }
            collection_entries.extend(mapped.into_iter().filter(|entry| !entry.url.is_empty()));
        }
    }

    Ok((collection_entries, series_entries))
}
