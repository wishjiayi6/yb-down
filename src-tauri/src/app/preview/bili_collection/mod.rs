use std::collections::HashMap;
use std::sync::{Mutex, OnceLock};
use std::time::Duration;

use crate::app::models::{CollectionProbeResult, DownloadRequest, HeroMetric, SelectedEntry};
use crate::app::preview::{
    build_bilibili_http_client_async, clear_bilibili_wbi_mixin_key_cache, extract_query_param,
    fetch_bilibili_bangumi_season_async, fetch_bilibili_view_fast_async,
    is_bilibili_bangumi_space_url, is_bilibili_pugv_space_url, is_bilibili_url,
    is_probable_bilibili_av_id, json_truthy, normalize_bilibili_av_id,
    normalize_collection_entry_title, parse_json_string, parse_json_u64,
    read_bilibili_json_response, resolve_bilibili_cid, sign_bilibili_wbi_params_async,
    BiliBangumiKind, BiliFavoriteLocator, BiliSpaceArcSearchData, BiliSpaceLocator,
    BiliUgcSeasonEpisode, BiliVideoLocator, BiliViewData, PreviewSeed, BILI_SPACE_ARC_SEARCH_API,
};
use crate::app::state::DownloadStore;
use crate::app::{resolve_bili_cookie_header_async, take_control_action};

mod followed;
mod followed_webview;
mod space_series;
mod favorite;
mod space_stream;
use followed::*;
#[cfg(target_os = "windows")]
use followed_webview::*;
use followed::extract_bilibili_favorite_locator;
pub(super) use followed::resolve_bilibili_followed_collection_yt_dlp_target_url_async;
use space_series::*;
use favorite::*;
pub(super) use favorite::{fetch_bilibili_favorite_preview_seed_async, resolve_bilibili_favorite_entries_async};
use space_stream::*;
pub(super) use space_stream::{fetch_bilibili_space_collection_info_fast_async, fetch_bilibili_space_preview_seed_async, stream_bilibili_favorite_collection_entries_async, stream_bilibili_space_collection_entries_async};
const BILI_SPACE_PAGE_FETCH_CONCURRENCY: usize = 3;
const BILI_SPACE_PAGE_BATCH_DELAY_MS: u64 = 220;
const BILI_FAVORITE_ENTRY_ENRICH_CONCURRENCY: usize = 8;
const BILI_SPACE_FIRST_PAGE_CACHE_TTL_SECONDS: u64 = 15;
const BILI_SPACE_SEASONS_SERIES_PAGE_SIZE: u64 = 20;
const BILI_SPACE_COLLECTION_ARCHIVES_PAGE_SIZE: u64 = 100;
#[cfg(target_os = "windows")]
const BILI_FOLLOWED_COLLECTION_WINDOW_HINT_PREFIX: &str = "__BILI_FOLLOWED_COLLECTION_HINT__";
const BILI_SPACE_CARD_API: &str = "https://api.bilibili.com/x/web-interface/card";
const BILI_SPACE_UPSTAT_API: &str = "https://api.bilibili.com/x/space/upstat";

static BILI_SPACE_FIRST_PAGE_CACHE: OnceLock<Mutex<HashMap<u64, BiliSpaceFirstPageCacheEntry>>> =
    OnceLock::new();

/// 处理 Bilibili 相关逻辑。
fn bili_space_first_page_cache() -> &'static Mutex<HashMap<u64, BiliSpaceFirstPageCacheEntry>> {
    BILI_SPACE_FIRST_PAGE_CACHE.get_or_init(|| Mutex::new(HashMap::new()))
}

#[derive(Debug, Clone)]
struct BiliSpaceFirstPageCacheEntry {
    data: Option<BiliSpaceArcSearchData>,
    expires_at: u64,
}

#[derive(Debug, Clone)]
struct BiliSpaceCollectionGroup {
    title: Option<String>,
    total: Option<u64>,
    season_id: Option<u64>,
    series_id: Option<u64>,
    uploader: Option<String>,
    uploader_uid: Option<String>,
    published_at: Option<String>,
    archives: Vec<BiliSpaceCollectionArchive>,
}

#[derive(Debug, Clone)]
struct BiliSpaceCollectionArchive {
    aid: Option<u64>,
    bvid: Option<String>,
    title: Option<String>,
    pic: Option<String>,
    duration: Option<u64>,
    pubdate: Option<u64>,
    access_status_label: Option<String>,
}

#[derive(Debug, Clone, Default)]
pub(super) struct BiliProfileSummary {
    pub(super) name: Option<String>,
    pub(super) avatar: Option<String>,
    video_count: Option<u64>,
    total_view_count: Option<u64>,
    total_like_count: Option<u64>,
    follower_count: Option<u64>,
    following_count: Option<u64>,
}

fn normalize_bilibili_space_collection_group_title(value: Option<&str>) -> Option<String> {
    value
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(str::to_string)
}

fn format_hero_count(value: Option<u64>) -> String {
    match value {
        Some(value) if value >= 100_000_000 => format!("{:.1}亿", value as f64 / 100_000_000f64),
        Some(value) if value >= 10_000 => format!("{:.1}万", value as f64 / 10_000f64),
        Some(value) => value.to_string(),
        None => "-".to_string(),
    }
}

pub(super) fn build_bilibili_profile_hero_metrics(summary: &BiliProfileSummary) -> Vec<HeroMetric> {
    vec![
        HeroMetric {
            label: "视频总数".to_string(),
            value: format_hero_count(summary.video_count),
        },
        HeroMetric {
            label: "总播放量".to_string(),
            value: format_hero_count(summary.total_view_count),
        },
        HeroMetric {
            label: "获赞数".to_string(),
            value: format_hero_count(summary.total_like_count),
        },
        HeroMetric {
            label: "粉丝数".to_string(),
            value: format_hero_count(summary.follower_count),
        },
        HeroMetric {
            label: "关注数".to_string(),
            value: format_hero_count(summary.following_count),
        },
    ]
}

pub(super) async fn fetch_bilibili_profile_summary_async(
    request: &DownloadRequest,
    mid: u64,
) -> Result<BiliProfileSummary, String> {
    let card = fetch_bilibili_space_card_async(request, mid).await?;
    let upstat = fetch_bilibili_space_upstat_async(request, mid)
        .await
        .ok()
        .flatten();
    let video_count = fetch_bilibili_space_arc_search_page_async(request, mid, 1, 1)
        .await
        .ok()
        .flatten()
        .and_then(|data| data.page.and_then(|page| page.count));

    Ok(BiliProfileSummary {
        name: card
            .as_ref()
            .and_then(|value| parse_json_string(value.get("name"))),
        avatar: card.as_ref().and_then(|value| {
            normalize_bilibili_cover_url(parse_json_string(value.get("face")).as_deref())
        }),
        video_count,
        total_view_count: upstat
            .as_ref()
            .and_then(|value| value.get("archive"))
            .and_then(|archive| parse_json_u64(archive.get("view"))),
        total_like_count: upstat
            .as_ref()
            .and_then(|value| parse_json_u64(value.get("likes"))),
        follower_count: card
            .as_ref()
            .and_then(|value| parse_json_u64(value.get("fans"))),
        following_count: card
            .as_ref()
            .and_then(|value| parse_json_u64(value.get("attention"))),
    })
}

async fn fetch_bilibili_space_card_async(
    request: &DownloadRequest,
    mid: u64,
) -> Result<Option<serde_json::Value>, String> {
    let client = build_bilibili_http_client_async(request).await?;
    let mut request_builder = client
        .get(BILI_SPACE_CARD_API)
        .header("Accept", "application/json, text/plain, */*")
        .header("Referer", format!("https://space.bilibili.com/{mid}"));
    if let Some(cookie_header) = resolve_bili_cookie_header_async(None).await {
        request_builder = request_builder.header(reqwest::header::COOKIE, cookie_header);
    }

    let response = request_builder
        .query(&[("mid", mid.to_string()), ("photo", "true".to_string())])
        .send()
        .await
        .map_err(|err| format!("调用 B 站用户资料接口失败: {err}"))?;
    let payload =
        read_bilibili_json_response::<serde_json::Value>(response, "B 站用户资料接口").await?;

    let code = payload
        .get("code")
        .and_then(serde_json::Value::as_i64)
        .unwrap_or_default();
    if code != 0 {
        return Ok(None);
    }

    Ok(payload
        .get("data")
        .and_then(|data| data.get("card"))
        .cloned())
}

async fn fetch_bilibili_space_upstat_async(
    request: &DownloadRequest,
    mid: u64,
) -> Result<Option<serde_json::Value>, String> {
    let client = build_bilibili_http_client_async(request).await?;
    let mut request_builder = client
        .get(BILI_SPACE_UPSTAT_API)
        .header("Accept", "application/json, text/plain, */*")
        .header("Referer", format!("https://space.bilibili.com/{mid}"));
    if let Some(cookie_header) = resolve_bili_cookie_header_async(None).await {
        request_builder = request_builder.header(reqwest::header::COOKIE, cookie_header);
    }

    let response = request_builder
        .query(&[("mid", mid.to_string())])
        .send()
        .await
        .map_err(|err| format!("调用 B 站 UP 统计接口失败: {err}"))?;
    let payload =
        read_bilibili_json_response::<serde_json::Value>(response, "B 站 UP 统计接口").await?;

    let code = payload
        .get("code")
        .and_then(serde_json::Value::as_i64)
        .unwrap_or_default();
    if code != 0 {
        return Ok(None);
    }

    Ok(payload.get("data").cloned())
}

/// 检查当前预览会话是否已被取消。
async fn ensure_bili_space_session_not_cancelled(
    store: Option<&DownloadStore>,
    session_id: Option<&str>,
) -> Result<(), String> {
    let (Some(store), Some(session_id)) = (store, session_id) else {
        return Ok(());
    };
    if let Some(action) = take_control_action(store, session_id).await? {
        if action == "cancelled" {
            return Err("解析已取消".to_string());
        }
    }
    Ok(())
}

/// 获取对应远端接口的响应数据。
async fn fetch_bilibili_space_arc_search_page_uncached_async(
    request: &DownloadRequest,
    mid: u64,
    page: u64,
    page_size: u64,
) -> Result<Option<BiliSpaceArcSearchData>, String> {
    let client = build_bilibili_http_client_async(request).await?;
    fetch_bilibili_space_arc_search_page_with_client_async(&client, mid, page, page_size).await
}

/// 复用 HTTP Client 请求单页 UP 主空间投稿列表，并对风控/WBI 签名过期进行清缓存重试。
async fn fetch_bilibili_space_arc_search_page_with_client_async(
    client: &reqwest::Client,
    mid: u64,
    page: u64,
    page_size: u64,
) -> Result<Option<BiliSpaceArcSearchData>, String> {
    let mut last_error = None;
    for retry_after_clear in [false, true] {
        if retry_after_clear {
            clear_bilibili_wbi_mixin_key_cache();
        }

        match fetch_bilibili_space_arc_search_page_once_async(client, mid, page, page_size).await {
            Ok(data) => return Ok(data),
            Err(error)
                if !retry_after_clear
                    && (error.contains("<!DOCTYPE html>")
                        || error.contains("expected value at line 1 column 1")
                        || error.contains("(-352)")
                        || error.contains("(-403)")
                        || error.contains("(-799)")) =>
            {
                let delay_ms = if error.contains("(-799)") { 600 } else { 300 };
                tokio::time::sleep(Duration::from_millis(delay_ms)).await;
                last_error = Some(error);
            }
            Err(error) => return Err(error),
        }
    }

    Err(last_error.unwrap_or_else(|| "调用 B 站 UP 空间视频接口失败".to_string()))
}

/// 获取对应远端接口的响应数据。
async fn fetch_bilibili_space_arc_search_page_once_async(
    client: &reqwest::Client,
    mid: u64,
    page: u64,
    page_size: u64,
) -> Result<Option<BiliSpaceArcSearchData>, String> {
    let signed_params = sign_bilibili_wbi_params_async(
        client,
        vec![
            ("mid".to_string(), mid.to_string()),
            ("pn".to_string(), page.to_string()),
            ("ps".to_string(), page_size.to_string()),
            ("order".to_string(), "pubdate".to_string()),
        ],
    )
    .await?;

    let mut request_builder = client
        .get(BILI_SPACE_ARC_SEARCH_API)
        .header("Accept", "application/json, text/plain, */*")
        .header("Origin", "https://space.bilibili.com")
        .header("Referer", format!("https://space.bilibili.com/{mid}/video"));
    if let Some(cookie_header) = resolve_bili_cookie_header_async(None).await {
        request_builder = request_builder.header(reqwest::header::COOKIE, cookie_header);
    }

    let response = request_builder
        .query(&signed_params)
        .send()
        .await
        .map_err(|err| format!("调用 B 站 UP 空间视频接口失败: {err}"))?;

    let payload =
        read_bilibili_json_response::<serde_json::Value>(response, "B 站 UP 空间视频接口").await?;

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
        return match code {
            -352 | -412 => Err(format!(
                "B 站 UP 空间接口触发风控校验 ({code})，请先登录 B 站账号或导入浏览器 Cookie 后重试"
            )),
            -101 => Err(
                "B 站 UP 空间解析需要先登录 B 站账号或导入浏览器 Cookie 后重试 (-101)"
                    .to_string(),
            ),
            -799 => Err("B 站 UP 空间接口请求过于频繁 (-799)，请稍后重试".to_string()),
            -403 => Err(
                "B 站 UP 空间接口签名或权限校验失败 (-403)，请重新登录或导入浏览器 Cookie 后重试"
                    .to_string(),
            ),
            _ => Err(format!("B 站 UP 空间视频接口返回失败: {message} ({code})")),
        };
    }

    Ok(payload
        .get("data")
        .map(parse_bilibili_space_arc_search_data))
}

/// 快速探测 B 站链接是否为合集，优先使用官方 API，回退到 yt-dlp。
pub(super) async fn probe_bilibili_collection_fast_async(
    request: &DownloadRequest,
) -> Result<Option<CollectionProbeResult>, String> {
    if should_use_bilibili_favorite_api(request) {
        if let Some(result) = probe_bilibili_favorite_collection_fast_async(request).await? {
            return Ok(Some(result));
        }
        return Ok(None);
    }
    if should_use_bilibili_favorite_yt_dlp(request) {
        return Ok(None);
    }
    if should_use_bilibili_space_api(request) {
        if let Some(result) = probe_bilibili_space_collection_fast_async(request).await? {
            return Ok(Some(result));
        }
        return Ok(None);
    }
    if should_use_bilibili_space_yt_dlp(request) {
        return Ok(None);
    }

    if let Some(season) = fetch_bilibili_bangumi_season_async(request).await? {
        let entry_count = (!season.episodes.is_empty()).then_some(season.episodes.len() as u64);
        return Ok(Some(CollectionProbeResult {
            is_collection: entry_count.unwrap_or(0) > 1,
            title: season.series_title.clone().or(season.title.clone()),
            entry_count,
        }));
    }

    let Some(view) = fetch_bilibili_view_fast_async(request).await? else {
        return Ok(None);
    };

    let entry_count = collect_bilibili_ugc_season_episodes(&view)
        .map(|episodes| episodes.len() as u64)
        .filter(|count| *count > 0)
        .or_else(|| {
            view.pages
                .as_ref()
                .map(|pages| pages.len() as u64)
                .filter(|count| *count > 0)
        })
        .or(view.videos)
        .filter(|count| *count > 0);

    Ok(Some(CollectionProbeResult {
        is_collection: entry_count.unwrap_or(0) > 1,
        title: view.title,
        entry_count,
    }))
}

/// 快速获取 B 站合集条目列表，优先使用官方 API，回退到 yt-dlp。
pub(super) async fn fetch_bilibili_collection_entries_fast_async(
    request: &DownloadRequest,
) -> Result<Option<Vec<SelectedEntry>>, String> {
    if should_use_bilibili_favorite_api(request) {
        if let Some(entries) = fetch_bilibili_favorite_collection_entries_async(request).await? {
            return Ok(Some(entries));
        }
        return Ok(None);
    }
    if should_use_bilibili_favorite_yt_dlp(request) {
        return Ok(None);
    }
    if should_use_bilibili_space_api(request) {
        if let Some(entries) =
            fetch_bilibili_space_collection_entries_async(None, None, None, request).await?
        {
            return Ok(Some(entries));
        }
        return Ok(None);
    }
    if should_use_bilibili_space_yt_dlp(request) {
        return Ok(None);
    }

    fetch_bilibili_bangumi_collection_entries_official_async(request).await
}

pub(super) async fn fetch_bilibili_bangumi_all_entries_official_async(
    request: &DownloadRequest,
) -> Result<Option<Vec<SelectedEntry>>, String> {
    fetch_bilibili_bangumi_entries_official_inner_async(request, true).await
}

pub(super) async fn fetch_bilibili_bangumi_collection_entries_official_async(
    request: &DownloadRequest,
) -> Result<Option<Vec<SelectedEntry>>, String> {
    if let Some(entries) =
        fetch_bilibili_bangumi_entries_official_inner_async(request, false).await?
    {
        return Ok(Some(entries));
    }

    fetch_bilibili_video_collection_entries_fast_async(request).await
}

async fn fetch_bilibili_bangumi_entries_official_inner_async(
    request: &DownloadRequest,
    allow_single_episode: bool,
) -> Result<Option<Vec<SelectedEntry>>, String> {
    if let Some(season) = fetch_bilibili_bangumi_season_async(request).await? {
        let collection_title = season.series_title.clone().or(season.title.clone());
        let entries = season
            .episodes
            .iter()
            .filter_map(|episode| {
                let cid = episode.cid?;
                let bvid = episode
                    .bvid
                    .as_deref()
                    .map(str::trim)
                    .filter(|value| !value.is_empty())
                    .map(str::to_string);
                if bvid.is_none() && episode.aid.is_none() {
                    return None;
                }
                let title = episode
                    .title
                    .as_deref()
                    .and_then(normalize_collection_entry_title);
                Some(SelectedEntry {
                    title: title.clone(),
                    favorite_folder_title: None,
                    collection_title: if matches!(season.kind, BiliBangumiKind::Cheese) {
                        episode
                            .section_title
                            .clone()
                            .or_else(|| collection_title.clone())
                    } else {
                        collection_title.clone()
                    },
                    collection_id: season.season_id.map(|value| value.to_string()),
                    collection_kind: Some(if matches!(season.kind, BiliBangumiKind::Cheese) {
                        "course_section".to_string()
                    } else {
                        "collection".to_string()
                    }),
                    entry_title: title,
                    av_id: episode.aid.map(|value| value.to_string()),
                    bv_id: bvid,
                    cid: Some(cid.to_string()),
                    uploader: season.uploader.clone(),
                    uploader_uid: season.uploader_uid.clone(),
                    category: season.category.clone(),
                    published_at: season.published_at.map(|value| value.to_string()),
                    access_status_label: episode.access_status_label.clone(),
                    thumbnail: episode.cover.clone().or_else(|| season.cover.clone()),
                    duration: episode.duration,
                    resolution: None,
                    container: None,
                    audio_quality: None,
                    codec: None,
                    audio_codec: None,
                    total_bytes: None,
                    url: match season.kind {
                        BiliBangumiKind::Bangumi => {
                            format!("https://www.bilibili.com/bangumi/play/ep{}", episode.ep_id)
                        }
                        BiliBangumiKind::Cheese => {
                            format!("https://www.bilibili.com/cheese/play/ep{}", episode.ep_id)
                        }
                    },
                })
            })
            .collect::<Vec<_>>();

        let min_count = if allow_single_episode { 1 } else { 2 };
        if entries.len() >= min_count {
            return Ok(Some(entries));
        }
        return Ok(None);
    }

    Ok(None)
}

/// 快速获取普通 B 站视频链接对应的合集条目列表，不处理收藏夹或 UP 空间分支。
async fn fetch_bilibili_video_collection_entries_fast_async(
    request: &DownloadRequest,
) -> Result<Option<Vec<SelectedEntry>>, String> {
    let Some(locator) = extract_bilibili_video_locator(&request.url) else {
        return Ok(None);
    };
    let Some(view) = fetch_bilibili_view_fast_async(request).await? else {
        return Ok(None);
    };
    let season_collection_title = view
        .ugc_season
        .as_ref()
        .and_then(|season| season.title.as_deref())
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(ToString::to_string);
    let season_collection_id = view
        .ugc_season
        .as_ref()
        .and_then(|season| season.id.map(|value| value.to_string()));
    if let Some(episodes) = collect_bilibili_ugc_season_episodes(&view) {
        if episodes.len() > 1 {
            let entries = episodes
                .into_iter()
                .filter_map(|episode| {
                    let url = build_bilibili_episode_url(&episode)?;
                    let title = episode
                        .title
                        .as_deref()
                        .and_then(normalize_collection_entry_title)
                        .or_else(|| {
                            episode
                                .arc
                                .as_ref()
                                .and_then(|arc| arc.title.as_deref())
                                .and_then(normalize_collection_entry_title)
                        });

                    Some(SelectedEntry {
                        title: title.clone(),
                        favorite_folder_title: None,
                        collection_title: season_collection_title.clone().or(view.title.clone()),
                        collection_id: season_collection_id.clone(),
                        collection_kind: Some("collection".to_string()),
                        entry_title: title.clone(),
                        av_id: episode.aid.map(|value| value.to_string()),
                        bv_id: episode.bvid.clone(),
                        cid: episode.cid.map(|value| value.to_string()),
                        uploader: view.owner.as_ref().and_then(|owner| owner.name.clone()),
                        uploader_uid: view
                            .owner
                            .as_ref()
                            .and_then(|owner| owner.mid.map(|value| value.to_string())),
                        category: view.tname.clone(),
                        published_at: view.pubdate.map(|value| value.to_string()),
                        access_status_label: episode
                            .access_status_label
                            .clone()
                            .or_else(|| {
                                episode.arc.as_ref().and_then(|arc| {
                                    if json_truthy(arc.is_charging_arc.as_ref())
                                        || json_truthy(arc.is_upower_exclusive.as_ref())
                                        || arc.elec_arc_type.is_some_and(|v| v > 0)
                                    {
                                        Some("充电专属".to_string())
                                    } else {
                                        None
                                    }
                                })
                            })
                            .or_else(|| {
                                let matches_current_view = episode
                                    .bvid
                                    .as_deref()
                                    .zip(view.bvid.as_deref())
                                    .is_some_and(|(a, b)| a.eq_ignore_ascii_case(b))
                                    || episode
                                        .aid
                                        .zip(view.aid)
                                        .is_some_and(|(a, b)| a == b);
                                if matches_current_view {
                                    view.access_status_label.clone()
                                } else {
                                    None
                                }
                            }),
                        thumbnail: episode
                            .arc
                            .as_ref()
                            .and_then(|arc| arc.pic.clone())
                            .or_else(|| view.pic.clone()),
                        duration: episode
                            .arc
                            .as_ref()
                            .and_then(|arc| arc.duration)
                            .or(view.duration),
                        resolution: None,
                        container: None,
                        audio_quality: None,
                        codec: None,
                        audio_codec: None,
                        total_bytes: None,
                        url,
                    })
                })
                .collect::<Vec<_>>();

            if entries.len() > 1 {
                return Ok(Some(entries));
            }
        }
    }

    let Some(pages) = view.pages.as_ref() else {
        return Ok(None);
    };

    if pages.len() <= 1 {
        return Ok(None);
    }

    let base_url = locator
        .bvid
        .as_deref()
        .or(view.bvid.as_deref())
        .map(|bvid| format!("https://www.bilibili.com/video/{bvid}"))
        .or_else(|| {
            locator
                .aid
                .or(view.aid)
                .map(|aid| format!("https://www.bilibili.com/video/av{aid}"))
        })
        .ok_or_else(|| "未能从 B 站链接解析到视频 ID".to_string())?;

    let entries = pages
        .iter()
        .enumerate()
        .map(|(index, page)| {
            let page_number = page.page.unwrap_or((index + 1) as u64);
            let raw_title = page
                .part
                .as_deref()
                .map(str::trim)
                .filter(|value| !value.is_empty());
            let title = raw_title
                .and_then(normalize_collection_entry_title)
                .or_else(|| Some(format!("P{page_number}")));

            SelectedEntry {
                title: title.clone(),
                favorite_folder_title: None,
                collection_title: view.title.clone(),
                collection_id: view
                    .bvid
                    .clone()
                    .or_else(|| view.aid.map(|value| format!("av{value}"))),
                collection_kind: Some("collection".to_string()),
                entry_title: title.clone(),
                av_id: view.aid.map(|value| value.to_string()),
                bv_id: view.bvid.clone(),
                cid: page.cid.map(|value| value.to_string()),
                uploader: view.owner.as_ref().and_then(|owner| owner.name.clone()),
                uploader_uid: view
                    .owner
                    .as_ref()
                    .and_then(|owner| owner.mid.map(|value| value.to_string())),
                category: view.tname.clone(),
                published_at: view.pubdate.map(|value| value.to_string()),
                access_status_label: view.access_status_label.clone(),
                thumbnail: view.pic.clone(),
                duration: page.duration.or(view.duration),
                resolution: None,
                container: None,
                audio_quality: None,
                codec: None,
                audio_codec: None,
                total_bytes: None,
                url: format!("{base_url}?p={page_number}"),
            }
        })
        .collect::<Vec<_>>();

    Ok(Some(entries))
}

/// 从 B 站 view 数据中提取 UGC 合集（合集视频分 P）的所有分集条目。
fn collect_bilibili_ugc_season_episodes(view: &BiliViewData) -> Option<Vec<BiliUgcSeasonEpisode>> {
    let episodes = view
        .ugc_season
        .as_ref()?
        .sections
        .as_ref()?
        .iter()
        .flat_map(|section| section.episodes.clone().unwrap_or_default())
        .collect::<Vec<_>>();

    if episodes.is_empty() {
        None
    } else {
        Some(episodes)
    }
}

/// 根据 UGC 合集分集的 `bvid` 或 `aid` 构建对应的 B 站视频 URL。
fn build_bilibili_episode_url(episode: &BiliUgcSeasonEpisode) -> Option<String> {
    if let Some(bvid) = episode
        .bvid
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
    {
        return Some(format!("https://www.bilibili.com/video/{bvid}"));
    }

    episode
        .aid
        .map(|aid| format!("https://www.bilibili.com/video/av{aid}"))
}

/// 通过 B 站官方 view 接口快速获取预览种子数据，如标题、缩略图、时长等。
pub(in crate::app) async fn fetch_bilibili_preview_seed_fast_async(
    request: &DownloadRequest,
) -> Result<Option<PreviewSeed>, String> {
    let Some(view) = fetch_bilibili_view_fast_async(request).await? else {
        return Ok(None);
    };

    let locator = extract_bilibili_video_locator(&request.url);
    let page_duration = locator
        .as_ref()
        .and_then(|item| item.page)
        .and_then(|page| {
            view.pages
                .as_ref()
                .and_then(|pages| pages.get(page.saturating_sub(1)))
        })
        .and_then(|page| page.duration);
    let multi_page_collection_title = view
        .pages
        .as_ref()
        .filter(|pages| pages.len() > 1)
        .and_then(|_| view.title.as_deref())
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(ToString::to_string);
    let multi_page_collection_id = view
        .pages
        .as_ref()
        .filter(|pages| pages.len() > 1)
        .and_then(|_| {
            view.bvid
                .clone()
                .or_else(|| view.aid.map(|value| format!("av{value}")))
        });

    Ok(Some(PreviewSeed {
        title: view.title.clone(),
        collection_title: view
            .ugc_season
            .as_ref()
            .and_then(|season| season.title.as_deref())
            .map(str::trim)
            .filter(|value| !value.is_empty())
            .map(ToString::to_string)
            .or(multi_page_collection_title),
        collection_id: view
            .ugc_season
            .as_ref()
            .and_then(|season| season.id.map(|value| value.to_string()))
            .or(multi_page_collection_id),
        entry_title: locator
            .as_ref()
            .and_then(|item| item.page)
            .and_then(|page| {
                view.pages
                    .as_ref()
                    .and_then(|pages| pages.get(page.saturating_sub(1)))
            })
            .and_then(|page| page.part.clone()),
        av_id: view.aid.map(|value| value.to_string()),
        bv_id: view.bvid.clone(),
        cid: resolve_bilibili_cid(&view, locator.as_ref().and_then(|item| item.page))
            .map(|value| value.to_string()),
        uploader: view.owner.as_ref().and_then(|owner| owner.name.clone()),
        uploader_uid: view
            .owner
            .as_ref()
            .and_then(|owner| owner.mid.map(|value| value.to_string())),
        category: view.tname,
        published_at: view.pubdate.map(|value| value.to_string()),
        thumbnail: view.pic,
        thumbnail_format: None,
        resolution: None,
        container: None,
        audio_quality: None,
        codec: None,
        audio_codec: None,
        duration: page_duration.or(view.duration),
        total_bytes: None,
        video_total_bytes: None,
        view_count: view.stat.and_then(|stat| stat.view),
        hero_metrics: None,
    }))
}

/// 从 B 站视频 URL 中提取视频定位信息，如 `bvid`/`aid` 和分 P 号。
pub(super) fn extract_bilibili_video_locator(url: &str) -> Option<BiliVideoLocator> {
    if !is_bilibili_url(url) {
        return None;
    }

    let trimmed = url.trim();
    let page = extract_query_param(trimmed, "p").and_then(|value| value.parse::<usize>().ok());

    if let Some(index) = trimmed.find("/video/") {
        let suffix = &trimmed[index + "/video/".len()..];
        let id = suffix
            .split(['?', '#', '/', '&'])
            .next()
            .map(str::trim)
            .filter(|value| !value.is_empty())?;

        if id.starts_with("BV") || id.starts_with("bv") {
            return Some(BiliVideoLocator {
                bvid: Some(id.to_string()),
                aid: None,
                page,
            });
        }

        if is_probable_bilibili_av_id(id) {
            let aid = normalize_bilibili_av_id(id)
                .trim_start_matches("av")
                .parse::<u64>()
                .ok()?;
            return Some(BiliVideoLocator {
                bvid: None,
                aid: Some(aid),
                page,
            });
        }
    }

    None
}

/// 从 B 站 UP 主空间 URL 中提取 UP 主的 `mid`。
pub(super) fn extract_bilibili_space_locator(url: &str) -> Option<BiliSpaceLocator> {
    if !is_bilibili_url(url)
        || is_bilibili_pugv_space_url(url)
        || is_bilibili_bangumi_space_url(url)
    {
        return None;
    }

    let trimmed = url.trim();
    let marker = "space.bilibili.com/";
    let start = trimmed.to_ascii_lowercase().find(marker)? + marker.len();
    let suffix = &trimmed[start..];
    let mid = suffix
        .split(['?', '#', '/', '&'])
        .next()
        .map(str::trim)
        .filter(|value| !value.is_empty())?
        .parse::<u64>()
        .ok()?;

    Some(BiliSpaceLocator { mid })
}

/// 判断是否应使用 B 站收藏夹官方 API 解析，要求 URL 为收藏夹且解析模式非 `yt-dlp`。
pub(super) fn should_use_bilibili_favorite_api(request: &DownloadRequest) -> bool {
    extract_bilibili_favorite_locator(&request.url).is_some()
        && (!matches!(request.bili_parse_mode.as_deref(), Some("yt-dlp"))
            || is_bilibili_favorite_all_folders_request(request))
}

/// 判断是否应使用 `yt-dlp` 解析 B 站收藏夹，要求 URL 为收藏夹且解析模式为 `yt-dlp`。
pub(super) fn should_use_bilibili_favorite_yt_dlp(request: &DownloadRequest) -> bool {
    matches!(
        extract_bilibili_favorite_locator(&request.url),
        Some(BiliFavoriteLocator::Single { .. } | BiliFavoriteLocator::FollowedCollection { .. })
    ) && matches!(request.bili_parse_mode.as_deref(), Some("yt-dlp"))
}

/// 判断是否应使用 B 站 UP 空间官方 API 解析（排除显式选择 yt-dlp 模式）。
pub(super) fn should_use_bilibili_space_api(request: &DownloadRequest) -> bool {
    extract_bilibili_space_locator(&request.url).is_some()
        && !extract_bilibili_favorite_locator(&request.url).is_some()
        && !matches!(request.bili_parse_mode.as_deref(), Some("yt-dlp"))
}

/// 判断是否应使用 `yt-dlp` 解析 B 站 UP 空间，要求 URL 为空间页且解析模式为 `yt-dlp`。
pub(super) fn should_use_bilibili_space_yt_dlp(request: &DownloadRequest) -> bool {
    extract_bilibili_space_locator(&request.url).is_some()
        && !extract_bilibili_favorite_locator(&request.url).is_some()
        && matches!(request.bili_parse_mode.as_deref(), Some("yt-dlp"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extract_bilibili_space_and_favorite_routing() {
        let loc = extract_bilibili_space_locator("https://space.bilibili.com/123456/video")
            .expect("space locator");
        assert_eq!(loc.mid, 123456);
        assert!(extract_bilibili_space_locator("https://space.bilibili.com/123456/pugv").is_none());
        assert!(extract_bilibili_space_locator("https://space.bilibili.com/123456/bangumi").is_none());

        let fav_req = DownloadRequest {
            url: "https://space.bilibili.com/123/favlist?fid=456".to_string(),
            bili_parse_mode: Some("official".to_string()),
            ..Default::default()
        };
        assert!(should_use_bilibili_favorite_api(&fav_req));
        assert!(!should_use_bilibili_favorite_yt_dlp(&fav_req));

        let space_yt_dlp_req = DownloadRequest {
            url: "https://space.bilibili.com/123456/video".to_string(),
            bili_parse_mode: Some("yt-dlp".to_string()),
            ..Default::default()
        };
        assert!(!should_use_bilibili_space_api(&space_yt_dlp_req));
    }
}

