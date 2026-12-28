use std::collections::HashSet;
use std::sync::Arc;
use std::time::Duration;

use tauri::{AppHandle, Emitter};

use crate::app::models::{
    CollectionDonePayload, CollectionEntryPayload, CollectionProbeResult,
    CollectionProgressPayload, DownloadRequest, SelectedEntry, VideoInfo,
};
use crate::app::preview::{
    build_bilibili_http_client_async, build_bilibili_profile_hero_metrics,
    fetch_bilibili_profile_summary_async, json_truthy, normalize_bilibili_access_status_label,
    normalize_collection_entry_title, BiliFavoriteLocator, BiliSpaceVideoItem, PreviewSeed,
    BILI_SPACE_PAGE_SIZE,
};
#[cfg(target_os = "windows")]
use crate::app::preview::with_request_url;
use crate::app::state::DownloadStore;
#[cfg(target_os = "windows")]
use super::{
    fetch_bilibili_followed_collection_entries_via_webview_async,
    fetch_bilibili_followed_collection_urls_via_webview_async,
    fetch_bilibili_followed_root_favlist_candidates_async,
};
use super::{
    build_bilibili_space_title, build_bilibili_space_video_url,
    ensure_bili_space_session_not_cancelled, extract_bilibili_favorite_locator,
    extract_bilibili_space_locator, fetch_bilibili_favorite_collection_entries_async,
    fetch_bilibili_space_arc_search_page_async,
    fetch_bilibili_space_arc_search_page_with_client_async,
    fetch_bilibili_space_grouped_collections_and_series_async, normalize_bilibili_cover_url,
    parse_bilibili_duration_text, resolve_bilibili_favorite_entries_async,
    should_use_bilibili_favorite_api, should_use_bilibili_favorite_yt_dlp,
    should_use_bilibili_space_api, BILI_SPACE_PAGE_BATCH_DELAY_MS,
    BILI_SPACE_PAGE_FETCH_CONCURRENCY,
};

/// 读取 UP 主空间首页信息，生成空间合集预览使用的种子数据。
pub(in crate::app::preview) async fn fetch_bilibili_space_preview_seed_async(
    request: &DownloadRequest,
) -> Result<Option<PreviewSeed>, String> {
    if extract_bilibili_favorite_locator(&request.url).is_some() {
        return Ok(None);
    }
    let Some(locator) = extract_bilibili_space_locator(&request.url) else {
        return Ok(None);
    };
    let data = fetch_bilibili_space_arc_search_page_async(
        request,
        locator.mid,
        1,
        BILI_SPACE_PAGE_SIZE,
    )
    .await
    .ok()
    .flatten();
    let first_video = data
        .as_ref()
        .and_then(|item| item.list.as_ref())
        .and_then(|list| list.vlist.as_ref())
        .and_then(|videos| videos.first());

    let profile_summary = fetch_bilibili_profile_summary_async(request, locator.mid)
        .await
        .ok();
    let title = Some(if first_video.is_some() {
        build_bilibili_space_title(first_video, locator.mid)
    } else if let Some(name) = profile_summary
        .as_ref()
        .and_then(|summary| summary.name.as_deref())
        .map(str::trim)
        .filter(|value| !value.is_empty())
    {
        format!("{name} 的投稿视频")
    } else {
        build_bilibili_space_title(None, locator.mid)
    });
    let thumbnail = profile_summary
        .as_ref()
        .and_then(|summary| summary.avatar.clone())
        .or_else(|| normalize_bilibili_cover_url(first_video.and_then(|item| item.pic.as_deref())));

    Ok(Some(PreviewSeed {
        title: title.clone(),
        collection_title: title.clone(),
        collection_id: None,
        entry_title: None,
        av_id: None,
        bv_id: None,
        cid: None,
        uploader: profile_summary
            .as_ref()
            .and_then(|summary| summary.name.clone())
            .or_else(|| first_video.and_then(|item| item.author.clone())),
        uploader_uid: Some(locator.mid.to_string()),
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

/// 快速构造 UP 主空间合集信息，避免额外走 `yt-dlp --flat-playlist`。
pub(in crate::app::preview) async fn fetch_bilibili_space_collection_info_fast_async(
    request: &DownloadRequest,
) -> Result<Option<VideoInfo>, String> {
    if extract_bilibili_favorite_locator(&request.url).is_some() {
        return Ok(None);
    }
    let Some(locator) = extract_bilibili_space_locator(&request.url) else {
        return Ok(None);
    };
    let Some(data) =
        fetch_bilibili_space_arc_search_page_async(request, locator.mid, 1, BILI_SPACE_PAGE_SIZE)
            .await?
    else {
        return Ok(None);
    };

    let first_video = data
        .list
        .as_ref()
        .and_then(|list| list.vlist.as_ref())
        .and_then(|videos| videos.first());
    let playlist_count = data.page.as_ref().and_then(|page| page.count);

    Ok(Some(VideoInfo {
        title: Some(build_bilibili_space_title(first_video, locator.mid)),
        uploader: first_video.and_then(|item| item.author.clone()),
        channel: None,
        uploader_uid: Some(locator.mid.to_string()),
        channel_id: None,
        upload_date: None,
        release_date: None,
        category: None,
        categories: None,
        thumbnail: normalize_bilibili_cover_url(first_video.and_then(|item| item.pic.as_deref())),
        thumbnails: None,
        resolution: None,
        ext: None,
        vcodec: None,
        acodec: None,
        abr: None,
        asr: None,
        width: None,
        height: None,
        duration: None,
        filesize: None,
        filesize_approx: None,
        view_count: None,
        channel_follower_count: None,
        uploader_follower_count: None,
        channel_creation_date: None,
        modified_date: None,
        playlist_count,
        availability: None,
        n_entries: playlist_count,
        subtitles: None,
        automatic_captions: None,
        formats: None,
        requested_downloads: None,
        requested_formats: None,
        audio_tracks: None,
        entries: None,
    }))
}

/// 快速探测 UP 主空间链接是否可视为合集，并返回视频数量概览。
pub(in crate::app::preview) async fn probe_bilibili_space_collection_fast_async(
    request: &DownloadRequest,
) -> Result<Option<CollectionProbeResult>, String> {
    let Some(locator) = extract_bilibili_space_locator(&request.url) else {
        return Ok(None);
    };
    let Some(data) =
        fetch_bilibili_space_arc_search_page_async(request, locator.mid, 1, BILI_SPACE_PAGE_SIZE)
            .await?
    else {
        return Ok(None);
    };

    let videos = data
        .list
        .as_ref()
        .and_then(|list| list.vlist.as_ref())
        .cloned()
        .unwrap_or_default();
    let entry_count = data
        .page
        .as_ref()
        .and_then(|page| page.count)
        .filter(|count| *count > 0)
        .or_else(|| (!videos.is_empty()).then_some(videos.len() as u64));

    Ok(Some(CollectionProbeResult {
        is_collection: entry_count.unwrap_or(0) > 1,
        title: Some(build_bilibili_space_title(videos.first(), locator.mid)),
        entry_count,
    }))
}

/// 按解析范围分页拉取 UP 主空间中的视频/合集/系列条目，支持取消检查与 HTTP Client 复用。
pub(in crate::app::preview) async fn fetch_bilibili_space_collection_entries_async(
    app: Option<&AppHandle>,
    store: Option<&DownloadStore>,
    session_id: Option<&str>,
    request: &DownloadRequest,
) -> Result<Option<Vec<SelectedEntry>>, String> {
    let Some(locator) = extract_bilibili_space_locator(&request.url) else {
        return Ok(None);
    };

    ensure_bili_space_session_not_cancelled(store, session_id).await?;
    let parse_scope = resolve_bilibili_space_parse_scope(request);
    let need_uploads = matches!(
        parse_scope,
        BilibiliSpaceParseScope::All | BilibiliSpaceParseScope::Videos
    );
    let need_collections = matches!(
        parse_scope,
        BilibiliSpaceParseScope::All
            | BilibiliSpaceParseScope::Collections
            | BilibiliSpaceParseScope::Lists
    );
    let need_series = matches!(
        parse_scope,
        BilibiliSpaceParseScope::All
            | BilibiliSpaceParseScope::Series
            | BilibiliSpaceParseScope::Lists
    );

    let mut upload_entries = Vec::new();
    if need_uploads {
        let Some(first_page) = fetch_bilibili_space_arc_search_page_async(
            request,
            locator.mid,
            1,
            BILI_SPACE_PAGE_SIZE,
        )
        .await?
        else {
            return Ok(None);
        };

        let total_pages = first_page
            .page
            .as_ref()
            .and_then(|item| item.count.zip(item.ps))
            .map(|(count, ps)| {
                if ps == 0 {
                    1
                } else {
                    ((count + ps - 1) / ps).max(1)
                }
            })
            .unwrap_or(1);

        let mut paged_entries = Vec::new();
        let first_entries = map_bilibili_space_videos_to_entries(
            first_page
                .list
                .and_then(|list| list.vlist)
                .unwrap_or_default(),
        );
        if !first_entries.is_empty() {
            paged_entries.push((1u64, first_entries));
        }

        if total_pages > 1 {
            let shared_client = Arc::new(build_bilibili_http_client_async(request).await?);
            let mut next_page = 2u64;
            while next_page <= total_pages {
                ensure_bili_space_session_not_cancelled(store, session_id).await?;
                let mut tasks = tokio::task::JoinSet::new();
                let batch_end =
                    (next_page + BILI_SPACE_PAGE_FETCH_CONCURRENCY as u64 - 1).min(total_pages);

                for page in next_page..=batch_end {
                    let client = Arc::clone(&shared_client);
                    tasks.spawn(async move {
                        let data = fetch_bilibili_space_arc_search_page_with_client_async(
                            &client,
                            locator.mid,
                            page,
                            BILI_SPACE_PAGE_SIZE,
                        )
                        .await?;
                        Ok::<_, String>((page, data))
                    });
                }

                while let Some(result) = tasks.join_next().await {
                    let (page, data) =
                        result.map_err(|err| format!("B站 UP 主空间分页任务失败: {err}"))??;
                    let entries = map_bilibili_space_videos_to_entries(
                        data.and_then(|item| item.list)
                            .and_then(|list| list.vlist)
                            .unwrap_or_default(),
                    );
                    if !entries.is_empty() {
                        paged_entries.push((page, entries));
                    }
                }

                if let (Some(app), Some(session_id)) = (app, session_id) {
                    let _ = app.emit(
                        "collection://progress",
                        CollectionProgressPayload {
                            session_id: session_id.to_string(),
                            current: batch_end as usize,
                            total: total_pages as usize,
                            progress: ((batch_end as f64) / (total_pages as f64) * 50.0).min(50.0),
                            message: format!(
                                "正在获取 UP 主投稿视频列表: 第 {batch_end}/{total_pages} 页"
                            ),
                        },
                    );
                }

                next_page = batch_end.saturating_add(1);
                if next_page <= total_pages {
                    tokio::time::sleep(Duration::from_millis(BILI_SPACE_PAGE_BATCH_DELAY_MS)).await;
                }
            }
        }

        paged_entries.sort_by_key(|(page, _)| *page);
        upload_entries = paged_entries
            .into_iter()
            .flat_map(|(_, items)| items)
            .filter(|entry| !entry.url.is_empty())
            .collect::<Vec<_>>();
    }

    let (mut collection_entries, mut series_entries) =
        fetch_bilibili_space_grouped_collections_and_series_async(
            app,
            store,
            session_id,
            request,
            locator.mid,
            need_collections,
            need_series,
        )
        .await?;

    let mut inferred_space_uploader = upload_entries
        .iter()
        .chain(collection_entries.iter())
        .chain(series_entries.iter())
        .find_map(|entry| {
            entry
                .uploader
                .as_deref()
                .map(str::trim)
                .filter(|value| !value.is_empty())
                .map(str::to_string)
        });
    if inferred_space_uploader.is_none()
        && (!collection_entries.is_empty() || !series_entries.is_empty())
    {
        if let Ok(Some(first_page)) =
            fetch_bilibili_space_arc_search_page_async(request, locator.mid, 1, BILI_SPACE_PAGE_SIZE)
                .await
        {
            inferred_space_uploader = first_page
                .list
                .and_then(|list| list.vlist)
                .and_then(|items| {
                    items.into_iter().find_map(|item| {
                        item.author
                            .as_deref()
                            .map(str::trim)
                            .filter(|value| !value.is_empty())
                            .map(str::to_string)
                    })
                });
        }
    }

    for entry in collection_entries
        .iter_mut()
        .chain(series_entries.iter_mut())
        .chain(upload_entries.iter_mut())
    {
        if entry
            .uploader
            .as_deref()
            .map(str::trim)
            .unwrap_or_default()
            .is_empty()
        {
            if let Some(ref uploader) = inferred_space_uploader {
                entry.uploader = Some(uploader.clone());
            }
        }
        if entry
            .uploader_uid
            .as_deref()
            .map(str::trim)
            .unwrap_or_default()
            .is_empty()
        {
            entry.uploader_uid = Some(locator.mid.to_string());
        }
    }

    let scoped_entries = match parse_scope {
        BilibiliSpaceParseScope::All => upload_entries
            .into_iter()
            .chain(collection_entries.into_iter())
            .chain(series_entries.into_iter())
            .collect::<Vec<_>>(),
        BilibiliSpaceParseScope::Videos => upload_entries,
        BilibiliSpaceParseScope::Collections => collection_entries,
        BilibiliSpaceParseScope::Series => series_entries,
        BilibiliSpaceParseScope::Lists => collection_entries
            .into_iter()
            .chain(series_entries.into_iter())
            .collect::<Vec<_>>(),
    };
    let merged_entries = dedupe_bilibili_space_entries(scoped_entries, parse_scope);
    if merged_entries.is_empty() {
        return Ok(None);
    }

    Ok(Some(merged_entries))
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(in crate::app::preview) enum BilibiliSpaceParseScope {
    All,
    Videos,
    Collections,
    Series,
    Lists,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(in crate::app::preview) enum BilibiliFavoriteParseScope {
    All,
    Created,
    Followed,
}

pub(in crate::app::preview) fn is_bilibili_space_lists_root_url(url: &str) -> bool {
    let normalized = url
        .trim()
        .to_ascii_lowercase();
    let without_query = normalized
        .split(['?', '#'])
        .next()
        .unwrap_or_default()
        .trim_end_matches('/');
    let Some(pos) = without_query.find("space.bilibili.com/") else {
        return false;
    };
    let tail = &without_query[pos + "space.bilibili.com/".len()..];
    let mut parts = tail.split('/');
    let Some(mid) = parts.next() else {
        return false;
    };
    let Some(tab) = parts.next() else {
        return false;
    };
    !mid.is_empty()
        && mid.chars().all(|ch| ch.is_ascii_digit())
        && tab == "lists"
        && parts.next().is_none()
}

pub(in crate::app::preview) fn is_bilibili_space_videos_root_url(url: &str) -> bool {
    let normalized = url.trim().to_ascii_lowercase();
    let without_query = normalized
        .split(['?', '#'])
        .next()
        .unwrap_or_default()
        .trim_end_matches('/');
    let Some(pos) = without_query.find("space.bilibili.com/") else {
        return false;
    };
    let tail = &without_query[pos + "space.bilibili.com/".len()..];
    let parts = tail.split('/').collect::<Vec<_>>();
    match parts.as_slice() {
        [mid, "video"] | [mid, "upload", "video"] => {
            !mid.is_empty() && mid.chars().all(|ch| ch.is_ascii_digit())
        }
        _ => false,
    }
}

pub(in crate::app::preview) fn resolve_bilibili_space_parse_scope(request: &DownloadRequest) -> BilibiliSpaceParseScope {
    match request
        .bilibili_space_parse_scope
        .as_deref()
        .map(str::trim)
        .unwrap_or_default()
    {
        "videos" => BilibiliSpaceParseScope::Videos,
        "collections" => BilibiliSpaceParseScope::Collections,
        "series" => BilibiliSpaceParseScope::Series,
        "lists" => BilibiliSpaceParseScope::Lists,
        "" if is_bilibili_space_lists_root_url(&request.url) => BilibiliSpaceParseScope::Lists,
        "" if is_bilibili_space_videos_root_url(&request.url) => BilibiliSpaceParseScope::Videos,
        _ => BilibiliSpaceParseScope::All,
    }
}

pub(in crate::app::preview) fn resolve_bilibili_favorite_parse_scope(request: &DownloadRequest) -> BilibiliFavoriteParseScope {
    match request
        .bilibili_favorite_parse_scope
        .as_deref()
        .map(str::trim)
        .unwrap_or_default()
    {
        "created" => BilibiliFavoriteParseScope::Created,
        "followed" => BilibiliFavoriteParseScope::Followed,
        _ => BilibiliFavoriteParseScope::All,
    }
}

pub(in crate::app::preview) fn is_bilibili_followed_root_collection_folder(
    content_type: Option<u64>,
    target_url: Option<&str>,
    entry: Option<&SelectedEntry>,
) -> bool {
    if content_type == Some(21) {
        return true;
    }

    if let Some(url) = target_url.map(str::trim) {
        if url.contains("is_from_ugc_season=1")
            || url.contains("/lists/")
            || url.contains("ctype=21")
        {
            return true;
        }
    }

    entry
        .and_then(|item| item.collection_kind.as_deref())
        .is_some_and(|kind| matches!(kind, "collection" | "series" | "course_section"))
}

pub(in crate::app::preview) fn apply_bilibili_created_root_grouping(
    entry: &mut SelectedEntry,
    subgroup_title: Option<String>,
) {
    let resolved_subgroup_title = subgroup_title
        .map(|value| value.trim().to_string())
        .filter(|value| !value.is_empty())
        .or_else(|| {
            entry
                .favorite_folder_title
                .as_deref()
                .map(str::trim)
                .filter(|value| !value.is_empty())
                .map(str::to_string)
        })
        .or_else(|| {
            entry
                .collection_title
                .as_deref()
                .map(str::trim)
                .filter(|value| !value.is_empty())
                .map(str::to_string)
        });

    entry.favorite_folder_title = Some("TA创建的收藏夹".to_string());
    entry.collection_title = resolved_subgroup_title;
    entry.collection_kind = Some("favorite_folder".to_string());
}

pub(in crate::app::preview) fn apply_bilibili_followed_root_grouping(
    entry: &mut SelectedEntry,
    subgroup_title: Option<String>,
    is_collection: bool,
) {
    let resolved_subgroup_title = subgroup_title
        .map(|value| value.trim().to_string())
        .filter(|value| !value.is_empty())
        .or_else(|| {
            entry
                .collection_title
                .as_deref()
                .map(str::trim)
                .filter(|value| !value.is_empty())
                .map(str::to_string)
        })
        .or_else(|| {
            entry
                .favorite_folder_title
                .as_deref()
                .map(str::trim)
                .filter(|value| !value.is_empty())
                .map(str::to_string)
        });

    entry.favorite_folder_title = Some("TA追的合集/收藏夹".to_string());
    entry.collection_title = resolved_subgroup_title;
    if is_collection {
        if entry
            .collection_kind
            .as_deref()
            .map(str::trim)
            .unwrap_or_default()
            .is_empty()
        {
            entry.collection_kind = Some("collection".to_string());
        }
    } else {
        entry.collection_kind = Some("favorite_folder".to_string());
    }
}

pub(in crate::app::preview) fn dedupe_bilibili_space_entries(
    entries: Vec<SelectedEntry>,
    _parse_scope: BilibiliSpaceParseScope,
) -> Vec<SelectedEntry> {
    let mut merged_entries = Vec::new();
    let mut seen_entry_keys = HashSet::<String>::new();

    for entry in entries {
        if entry.url.is_empty() {
            continue;
        }
        let dedupe_key = if entry.collection_kind.as_deref() == Some("series") {
            format!(
                "series::{}::{}",
                entry.collection_title.as_deref().unwrap_or(""),
                entry.url
            )
        } else if entry
            .collection_title
            .as_deref()
            .map(str::trim)
            .is_some_and(|title| !title.is_empty())
        {
            format!(
                "collection::{}::{}",
                entry.collection_title.as_deref().unwrap_or(""),
                entry.url
            )
        } else {
            format!("video::{}", entry.url)
        };
        if !seen_entry_keys.insert(dedupe_key) {
            continue;
        }
        merged_entries.push(entry);
    }

    merged_entries
}

/// 将 B 站空间视频列表映射为统一的合集条目结构。
pub(in crate::app::preview) fn map_bilibili_space_videos_to_entries(videos: Vec<BiliSpaceVideoItem>) -> Vec<SelectedEntry> {
    videos
        .into_iter()
        .filter_map(|item| {
            let url = build_bilibili_space_video_url(&item)?;
            let title = item
                .title
                .as_deref()
                .and_then(normalize_collection_entry_title)
                .or_else(|| item.title.as_ref().map(|value| value.trim().to_string()));

            let access_status_label = if json_truthy(item.is_charging_arc.as_ref())
                || json_truthy(item.is_upower_exclusive.as_ref())
                || item.elec_arc_type.is_some_and(|v| v > 0)
            {
                Some("充电专属".to_string())
            } else {
                item.badge
                    .as_deref()
                    .and_then(normalize_bilibili_access_status_label)
            };

            Some(SelectedEntry {
                title: title.clone(),
                favorite_folder_title: None,
                collection_title: None,
                collection_id: None,
                collection_kind: None,
                entry_title: title.clone(),
                av_id: item.aid.map(|value| value.to_string()),
                bv_id: item.bvid.clone(),
                cid: None,
                uploader: item.author.clone(),
                uploader_uid: None,
                category: None,
                published_at: None,
                access_status_label,
                thumbnail: normalize_bilibili_cover_url(item.pic.as_deref()),
                duration: parse_bilibili_duration_text(item.length.as_deref()),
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

/// 按页拉取并持续发送 B 站空间合集条目。
pub(in crate::app::preview) async fn stream_bilibili_space_collection_entries_async(
    app: &AppHandle,
    store: &DownloadStore,
    session_id: &str,
    request: &DownloadRequest,
) -> Result<bool, String> {
    if !should_use_bilibili_space_api(request) {
        return Ok(false);
    }

    let Some(entries) = fetch_bilibili_space_collection_entries_async(
        Some(app),
        Some(store),
        Some(session_id),
        request,
    )
    .await?
    else {
        return Err("未找到合集视频条目".to_string());
    };

    let total = entries.iter().filter(|entry| !entry.url.is_empty()).count();
    if total == 0 {
        return Err("未找到合集视频条目".to_string());
    }

    let mut emitted = 0usize;
    for entry in entries {
        ensure_bili_space_session_not_cancelled(Some(store), Some(session_id)).await?;

        if entry.url.is_empty() {
            continue;
        }

        emitted += 1;
        let payload = CollectionEntryPayload {
            session_id: session_id.to_string(),
            url: entry.url.clone(),
            entry,
        };
        let _ = app.emit("collection://entry", payload);
        let _ = app.emit(
            "collection://progress",
            CollectionProgressPayload {
                session_id: session_id.to_string(),
                current: emitted,
                total,
                progress: ((emitted as f64) / (total as f64) * 100.0).min(100.0),
                message: format!("当前已解析数量: {emitted}/{total}"),
            },
        );
    }

    let _ = app.emit(
        "collection://done",
        CollectionDonePayload {
            session_id: session_id.to_string(),
            total: emitted,
        },
    );

    Ok(true)
}

/// 解析收藏夹条目，并将其中的合集型视频展开为完整合集视频列表后发送给前端。
pub(in crate::app::preview) async fn stream_bilibili_favorite_collection_entries_async(
    app: &AppHandle,
    store: &DownloadStore,
    session_id: &str,
    request: &DownloadRequest,
) -> Result<bool, String> {
    if !should_use_bilibili_favorite_api(request) && !should_use_bilibili_favorite_yt_dlp(request) {
        return Ok(false);
    }

    let locator = extract_bilibili_favorite_locator(&request.url);
    if matches!(
        locator,
        Some(BiliFavoriteLocator::FollowedCollection { .. })
    ) && should_use_bilibili_favorite_yt_dlp(request)
    {
        return Ok(false);
    }
    let favorite_parse_scope = resolve_bilibili_favorite_parse_scope(request);
    #[cfg_attr(not(target_os = "windows"), allow(unused_mut))]
    let mut entries = match fetch_bilibili_favorite_collection_entries_async(request).await {
        Ok(Some(entries)) => entries,
        Ok(None) => {
            if matches!(locator, Some(BiliFavoriteLocator::AllFolders { .. }))
                && !matches!(favorite_parse_scope, BilibiliFavoriteParseScope::Created)
            {
                Vec::new()
            } else {
                return Ok(false);
            }
        }
        Err(error) => {
            #[cfg(target_os = "windows")]
            {
                if matches!(
                    locator,
                    Some(BiliFavoriteLocator::FollowedCollection {
                        content_type: Some(21),
                        ..
                    })
                ) {
                    if let Some(entries) =
                        fetch_bilibili_followed_collection_entries_via_webview_async(
                            app, request, None,
                        )
                        .await
                    {
                        entries
                    } else {
                        return Err(error);
                    }
                } else {
                    return Err(error);
                }
            }
            #[cfg(not(target_os = "windows"))]
            {
                return Err(error);
            }
        }
    };

    #[cfg(target_os = "windows")]
    if matches!(locator, Some(BiliFavoriteLocator::AllFolders { .. }))
        && !matches!(favorite_parse_scope, BilibiliFavoriteParseScope::Created)
    {
        let mut followed_urls =
            fetch_bilibili_followed_collection_urls_via_webview_async(app, request).await;
        if followed_urls.is_empty() {
            followed_urls = fetch_bilibili_followed_root_favlist_candidates_async(request)
                .await
                .unwrap_or_default();
        }
        if !followed_urls.is_empty() {
            let mut seen = entries
                .iter()
                .map(|entry| {
                    format!(
                        "{}::{}::{}",
                        entry.url,
                        entry.favorite_folder_title.clone().unwrap_or_default(),
                        entry.collection_title.clone().unwrap_or_default()
                    )
                })
                .collect::<HashSet<_>>();
            for url in followed_urls {
                ensure_bili_space_session_not_cancelled(Some(store), Some(session_id)).await?;
                let entry_request = with_request_url(request, &url);
                let mut extra_entries =
                    fetch_bilibili_favorite_collection_entries_async(&entry_request)
                        .await
                        .unwrap_or(None)
                        .unwrap_or_default();
                for entry in &mut extra_entries {
                    let resolved_collection_title = entry.collection_title.clone().or_else(|| {
                        entry
                            .favorite_folder_title
                            .as_deref()
                            .map(str::trim)
                            .filter(|value| !value.is_empty())
                            .map(str::to_string)
                    });
                    apply_bilibili_followed_root_grouping(entry, resolved_collection_title, true);
                }
                for entry in extra_entries {
                    let identity = format!(
                        "{}::{}::{}",
                        entry.url,
                        entry.favorite_folder_title.clone().unwrap_or_default(),
                        entry.collection_title.clone().unwrap_or_default()
                    );
                    if seen.insert(identity) {
                        entries.push(entry);
                    }
                }
            }
        }
    }

    let entries = if should_use_bilibili_favorite_yt_dlp(request) {
        if matches!(locator, Some(BiliFavoriteLocator::Single { .. })) {
            resolve_bilibili_favorite_entries_async(Some(store), Some(session_id), request, entries)
                .await?
        } else {
            entries
        }
    } else {
        resolve_bilibili_favorite_entries_async(Some(store), Some(session_id), request, entries)
            .await?
    };
    let total = entries.iter().filter(|entry| !entry.url.is_empty()).count();
    if total == 0 {
        return Err("未找到合集视频条目".to_string());
    }

    let mut emitted = 0usize;
    for entry in entries {
        ensure_bili_space_session_not_cancelled(Some(store), Some(session_id)).await?;

        if entry.url.is_empty() {
            continue;
        }

        emitted += 1;
        let payload = CollectionEntryPayload {
            session_id: session_id.to_string(),
            url: entry.url.clone(),
            entry,
        };
        let _ = app.emit("collection://entry", payload);
        let _ = app.emit(
            "collection://progress",
            CollectionProgressPayload {
                session_id: session_id.to_string(),
                current: emitted,
                total,
                progress: ((emitted as f64) / (total as f64) * 100.0).min(100.0),
                message: format!("当前已解析数量: {emitted}/{total}"),
            },
        );
    }

    let _ = app.emit(
        "collection://done",
        CollectionDonePayload {
            session_id: session_id.to_string(),
            total: emitted,
        },
    );

    Ok(true)
}
