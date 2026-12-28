use std::collections::HashMap;
use std::process::Command;
use std::sync::{Mutex, OnceLock};

use tauri::AppHandle;

use crate::app::models::{DownloadRequest, PreviewSeed};
use crate::app::runtime::{configure_background_command, resolve_yt_dlp_command};
use crate::app::state::DownloadStore;
use crate::app::{
    append_bilibili_yt_dlp_compat_args, append_proxy_args, configure_yt_dlp_command,
    render_command_for_debug,
};

mod bili_collection;
mod bili_parse;
mod option_collect;
#[path = "task_builders.rs"]
mod task_builders;
mod url_helpers;
mod bili_types;
mod bili_bangumi;
mod bili_bangumi_space;
mod youtube_channel;
mod collection_entries;
mod bili_api;
mod yt_dlp_runner;
mod preview_builder;
pub(super) use yt_dlp_runner::*;
pub(super) use preview_builder::*;
pub(super) use bili_types::*;
use bili_bangumi::*;
use bili_bangumi_space::*;
use youtube_channel::*;
pub(super) use collection_entries::*;
pub(super) use bili_api::*;

pub(in crate::app) use bili_collection::fetch_bilibili_preview_seed_fast_async;
pub(in crate::app) use bili_parse::normalize_bili_cdn_host;
use bili_collection::{
    build_bilibili_profile_hero_metrics, extract_bilibili_space_locator,
    extract_bilibili_video_locator, fetch_bilibili_bangumi_all_entries_official_async,
    fetch_bilibili_collection_entries_fast_async, fetch_bilibili_favorite_preview_seed_async,
    fetch_bilibili_profile_summary_async, fetch_bilibili_space_collection_info_fast_async,
    fetch_bilibili_space_preview_seed_async, probe_bilibili_collection_fast_async,
    resolve_bilibili_followed_collection_yt_dlp_target_url_async, should_use_bilibili_favorite_api,
    should_use_bilibili_favorite_yt_dlp, should_use_bilibili_space_api,
    should_use_bilibili_space_yt_dlp, stream_bilibili_favorite_collection_entries_async,
    stream_bilibili_space_collection_entries_async,
};
use bili_parse::{
    merge_bilibili_subtitle_maps, parse_bilibili_playurl_data, parse_bilibili_subtitle_data,
    parse_json_string, parse_json_u64, select_bilibili_audio_stream, select_bilibili_video_stream,
    synthesize_bilibili_video_info,
};
pub(super) use option_collect::*;
pub(super) use task_builders::*;
pub(super) use url_helpers::*;

const BILI_VIEW_API: &str = "https://api.bilibili.com/x/web-interface/view";
const BILI_PGC_VIEW_SEASON_API: &str = "https://api.bilibili.com/pgc/view/web/season";
const BILI_PUGV_VIEW_SEASON_API: &str = "https://api.bilibili.com/pugv/view/web/season/v2";
const BILI_PUGV_SPACE_PAGE_API: &str = "https://api.bilibili.com/pugv/app/web/season/page";
const BILI_PUGV_SPACE_LIST_API: &str = "https://api.bilibili.com/pugv/app/web/season/list";
const BILI_SPACE_BANGUMI_FOLLOW_LIST_API: &str =
    "https://api.bilibili.com/x/space/bangumi/follow/list";
const BILI_NAV_API: &str = "https://api.bilibili.com/x/web-interface/nav";
const BILI_PLAYURL_API: &str = "https://api.bilibili.com/x/player/wbi/playurl";
const BILI_GUEST_PLAYURL_API: &str = "https://api.bilibili.com/x/player/playurl";
const BILI_PGC_PLAYURL_API: &str = "https://api.bilibili.com/pgc/player/web/playurl";
const BILI_PUGV_PLAYURL_API: &str = "https://api.bilibili.com/pugv/player/web/playurl";
const BILI_PLAYER_V2_API: &str = "https://api.bilibili.com/x/player/wbi/v2";
const BILI_DANMAKU_XML_API: &str = "https://comment.bilibili.com";
const BILI_SPACE_ARC_SEARCH_API: &str = "https://api.bilibili.com/x/space/wbi/arc/search";
const BILI_SPACE_SEASONS_SERIES_LIST_API: &str =
    "https://api.bilibili.com/x/polymer/web-space/seasons_series_list";
const BILI_SPACE_HOME_SEASONS_SERIES_API: &str =
    "https://api.bilibili.com/x/polymer/web-space/home/seasons_series";
const BILI_SPACE_SEASONS_ARCHIVES_API: &str =
    "https://api.bilibili.com/x/polymer/web-space/seasons_archives_list";
const BILI_SPACE_SERIES_ARCHIVES_API: &str = "https://api.bilibili.com/x/series/archives";
const BILI_FAV_RESOURCE_LIST_API: &str = "https://api.bilibili.com/x/v3/fav/resource/list";
const BILI_FAV_FOLDER_LIST_ALL_API: &str =
    "https://api.bilibili.com/x/v3/fav/folder/created/list-all";
const BILI_FAV_FOLDER_COLLECTED_LIST_API: &str =
    "https://api.bilibili.com/x/v3/fav/folder/collected/list";
const BILI_FINGER_SPI_API: &str = "https://api.bilibili.com/x/frontend/finger/spi";
const BILI_BUVID_CACHE_TTL_SECONDS: u64 = 1800;
const BILI_SPACE_FAV_NAV_API: &str = "https://api.bilibili.com/x/space/fav/nav";
const BILI_SPACE_FAV_SEASON_LIST_API: &str = "https://api.bilibili.com/x/space/fav/season/list";
const BILI_SPACE_PAGE_SIZE: u64 = 50;
const BILI_FAV_PAGE_SIZE: u64 = 20;
const BILI_WBI_CACHE_TTL_SECONDS: u64 = 600;
const BILI_BANGUMI_SPACE_SEED_CACHE_TTL_SECONDS: u64 = 20;
const YOUTUBE_COLLECTION_INFO_CACHE_TTL_SECONDS: u64 = 20;
#[cfg_attr(not(target_os = "windows"), allow(dead_code))]
const YOUTUBE_CHANNEL_WINDOW_HINT_PREFIX: &str = "__YOUTUBE_CHANNEL_HINT__";
pub(super) const BILI_USER_AGENT: &str = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/134.0.0.0 Safari/537.36";
const BILI_WBI_MIXIN_KEY_ENC_TAB: [usize; 64] = [
    46, 47, 18, 2, 53, 8, 23, 32, 15, 50, 10, 31, 58, 3, 45, 35, 27, 43, 5, 49, 33, 9, 42, 19, 29,
    28, 14, 39, 12, 38, 41, 13, 37, 48, 7, 16, 24, 55, 40, 61, 26, 17, 0, 1, 60, 51, 30, 4, 22, 25,
    54, 21, 56, 59, 6, 63, 57, 62, 11, 36, 20, 34, 44, 52,
];

static BILI_WBI_MIXIN_KEY_CACHE: OnceLock<Mutex<Option<BiliWbiMixinKeyCacheEntry>>> =
    OnceLock::new();
static BILI_BANGUMI_SPACE_SEED_CACHE: OnceLock<
    Mutex<HashMap<String, BiliBangumiSpaceSeedCacheEntry>>,
> = OnceLock::new();
static YOUTUBE_COLLECTION_INFO_CACHE: OnceLock<
    Mutex<HashMap<String, YoutubeCollectionInfoCacheEntry>>,
> = OnceLock::new();

/// 返回 B 站 WBI mixin key 的全局缓存。
fn bili_wbi_mixin_key_cache() -> &'static Mutex<Option<BiliWbiMixinKeyCacheEntry>> {
    BILI_WBI_MIXIN_KEY_CACHE.get_or_init(|| Mutex::new(None))
}

/// 返回 B 站个人追番/追剧种子列表缓存。
fn bili_bangumi_space_seed_cache() -> &'static Mutex<HashMap<String, BiliBangumiSpaceSeedCacheEntry>>
{
    BILI_BANGUMI_SPACE_SEED_CACHE.get_or_init(|| Mutex::new(HashMap::new()))
}

/// 返回 YouTube 合集信息的全局缓存。
fn youtube_collection_info_cache(
) -> &'static Mutex<HashMap<String, YoutubeCollectionInfoCacheEntry>> {
    YOUTUBE_COLLECTION_INFO_CACHE.get_or_init(|| Mutex::new(HashMap::new()))
}

/// 判断当前链接是否需要输出 B 站番剧调试日志。
fn should_trace_bilibili_bangumi_debug(url: &str) -> bool {
    is_bilibili_bangumi_url(url) || is_bilibili_bangumi_space_url(url)
}

/// 生成预览请求的调试标识文本。
fn preview_request_trace(request: &DownloadRequest) -> String {
    let request_id = request
        .debug_request_id
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .unwrap_or("-");
    let request_source = request
        .debug_request_source
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .unwrap_or("-");
    format!("request_id={request_id} source={request_source}")
}

/// 按需输出 B 站番剧解析过程中的调试日志。
pub(crate) fn debug_log_bilibili_bangumi(url: &str, stage: &str, detail: impl AsRef<str>) {
    let _ = (url, stage, detail);
}

pub(crate) fn debug_log_bilibili_pugv(url: &str, stage: &str, detail: impl AsRef<str>) {
    let _ = (url, stage, detail);
}

/// 清空缓存的 B 站 WBI mixin key。
pub(super) fn clear_bilibili_wbi_mixin_key_cache() {
    if let Ok(mut cached) = bili_wbi_mixin_key_cache().lock() {
        *cached = None;
    }
}

/// 返回当前 Unix 时间戳秒数。
fn unix_timestamp_seconds() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|duration| duration.as_secs())
        .unwrap_or_default()
}

/// 快速获取预览弹窗所需的基础种子信息。
pub(super) async fn fetch_preview_seed_quick_for_session(
    app: &AppHandle,
    store: &DownloadStore,
    session_id: &str,
    request: &DownloadRequest,
) -> Result<PreviewSeed, String> {
    let request = resolve_bilibili_bangumi_yt_dlp_request_async(request).await?;

    if let Some(season) = fetch_bilibili_bangumi_season_async(&request).await? {
        return Ok(build_preview_seed_from_bilibili_bangumi_season(&season));
    }

    if should_use_bilibili_favorite_api(&request) {
        if let Ok(Some(seed)) = fetch_bilibili_favorite_preview_seed_async(&request).await {
            return Ok(seed);
        }
    }
    if should_use_bilibili_space_api(&request) {
        if let Ok(Some(seed)) = fetch_bilibili_space_preview_seed_async(&request).await {
            return Ok(seed);
        }
    }
    if should_use_bilibili_favorite_yt_dlp(&request) {
        if let Ok(Some(seed)) = fetch_bilibili_favorite_preview_seed_async(&request).await {
            return Ok(seed);
        }
        let collection_info =
            fetch_collection_info_for_session(store, session_id, &request).await?;
        let collection_title = collection_info.title.clone();
        return Ok(PreviewSeed {
            title: collection_info.title,
            collection_title,
            collection_id: None,
            entry_title: None,
            av_id: None,
            bv_id: None,
            cid: None,
            uploader: None,
            uploader_uid: None,
            category: None,
            published_at: None,
            thumbnail: collection_info.thumbnail,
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
    }
    if should_use_bilibili_space_yt_dlp(&request) {
        let collection_info =
            fetch_collection_info_for_session(store, session_id, &request).await?;
        let collection_title = collection_info.title.clone();
        return Ok(PreviewSeed {
            title: collection_info.title,
            collection_title,
            collection_id: None,
            entry_title: None,
            av_id: None,
            bv_id: None,
            cid: None,
            uploader: None,
            uploader_uid: None,
            category: None,
            published_at: None,
            thumbnail: collection_info.thumbnail,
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
    }
    if is_bilibili_pugv_space_url(&request.url) {
        let course_seeds = fetch_bilibili_pugv_space_course_seeds_async(&request).await?;
        let title = course_seeds
            .first()
            .and_then(|seed| seed.title.clone())
            .or_else(|| Some("个人课题".to_string()));
        debug_log_bilibili_pugv(
            &request.url,
            "seed:quick",
            format!("courses={} title={title:?}", course_seeds.len()),
        );
        return Ok(PreviewSeed {
            title: title.clone(),
            collection_title: title,
            collection_id: None,
            entry_title: None,
            av_id: None,
            bv_id: None,
            cid: None,
            uploader: None,
            uploader_uid: None,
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
    }
    if is_bilibili_bangumi_space_url(&request.url) {
        let locator = extract_bilibili_bangumi_space_locator(&request.url);
        let profile_summary = match locator.as_ref().map(|item| item.mid) {
            Some(mid) => fetch_bilibili_profile_summary_async(&request, mid).await.ok(),
            None => None,
        };
        let uploader = profile_summary
            .as_ref()
            .and_then(|summary| summary.name.clone());
        let uploader_uid = locator.as_ref().map(|item| item.mid.to_string());
        let thumbnail = profile_summary
            .as_ref()
            .and_then(|summary| summary.avatar.clone());
        let title = uploader
            .as_deref()
            .map(str::trim)
            .filter(|value| !value.is_empty())
            .map(|name| format!("{name} 的追番追剧"))
            .or_else(|| Some("个人追番追剧".to_string()));
        let hero_metrics = profile_summary
            .as_ref()
            .map(build_bilibili_profile_hero_metrics);
        debug_log_bilibili_bangumi(
            &request.url,
            "follow-seed:quick",
            format!(
                "mid={:?} title={title:?} has_avatar={} has_hero_metrics={}",
                locator.as_ref().map(|item| item.mid),
                thumbnail.is_some(),
                hero_metrics.is_some()
            ),
        );
        return Ok(PreviewSeed {
            title: title.clone(),
            collection_title: title,
            collection_id: None,
            entry_title: None,
            av_id: None,
            bv_id: None,
            cid: None,
            uploader,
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
            hero_metrics,
        });
    }
    if request.download_collection && is_youtube_url(&request.url) {
        let collection_info =
            fetch_collection_info_for_session(store, session_id, &request).await?;
        let is_youtube_channel_request = is_likely_youtube_channel_url(&request.url);
        let youtube_channel_parse_scope = resolve_youtube_channel_parse_scope(&request);
        let channel_profile_info = if is_youtube_channel_request {
            let about_target_url = resolve_youtube_channel_about_url(&request.url)
                .filter(|target_url| target_url != &request.url);
            let videos_target_url = resolve_youtube_channel_metrics_url(&request.url)
                .filter(|target_url| target_url != &request.url);
            let home_future = async {
                fetch_youtube_channel_profile_info_for_target_url_for_session(
                    store,
                    session_id,
                    &request,
                    &request.url,
                )
                .await
                .ok()
            };
            let about_future = async {
                if let Some(target_url) = about_target_url.as_deref() {
                    fetch_youtube_channel_profile_info_for_target_url_for_session(
                        store, session_id, &request, target_url,
                    )
                    .await
                    .ok()
                } else {
                    None
                }
            };
            let videos_future = async {
                if let Some(target_url) = videos_target_url.as_deref() {
                    fetch_youtube_channel_profile_info_for_target_url_for_session(
                        store, session_id, &request, target_url,
                    )
                    .await
                    .ok()
                } else {
                    None
                }
            };
            let (home_profile, about_profile, videos_profile) =
                tokio::join!(home_future, about_future, videos_future);
            let mut merged_profile = collection_info.clone();
            if let Some(profile) = videos_profile.as_ref() {
                merged_profile = merge_youtube_channel_profile_info(profile, &merged_profile);
            }
            if let Some(profile) = about_profile.as_ref() {
                merged_profile = merge_youtube_channel_profile_info(profile, &merged_profile);
            }
            if let Some(profile) = home_profile.as_ref() {
                merged_profile = merge_youtube_channel_profile_info(profile, &merged_profile);
            }
            Some(merged_profile)
        } else {
            None
        };
        #[cfg(not(target_os = "windows"))]
        let html_fallback = if is_youtube_channel_request {
            let mut html_targets = vec![request.url.clone()];
            if let Some(target_url) = resolve_youtube_channel_about_url(&request.url) {
                if !html_targets.iter().any(|value| value == &target_url) {
                    html_targets.push(target_url);
                }
            }
            if let Some(target_url) = resolve_youtube_channel_metrics_url(&request.url) {
                if !html_targets.iter().any(|value| value == &target_url) {
                    html_targets.push(target_url);
                }
            }

            let mut html_fallbacks = Vec::new();
            for html_target in html_targets {
                if let Ok(fallback) =
                    fetch_youtube_channel_html_fallback_async(&request, &html_target).await
                {
                    html_fallbacks.push(fallback);
                }
            }

            let preferred_name_fallback =
                pick_preferred_youtube_channel_html_fallback(&html_fallbacks).cloned();
            let merged_fallback = html_fallbacks.into_iter().fold(
                None,
                |acc: Option<YoutubeChannelHtmlFallback>, current| {
                    Some(match acc {
                        Some(previous) => merge_youtube_channel_html_fallback(current, previous),
                        None => current,
                    })
                },
            );
            match (preferred_name_fallback, merged_fallback) {
                (Some(preferred), Some(merged)) => {
                    Some(merge_youtube_channel_html_fallback(preferred, merged))
                }
                (Some(preferred), None) => Some(preferred),
                (None, some_merged) => some_merged,
            }
        } else {
            None
        };
        #[cfg(target_os = "windows")]
        let html_fallback = if is_youtube_channel_request {
            let webview_target_url = request.url.clone();
            let about_target_url = resolve_youtube_channel_about_url(&request.url)
                .filter(|target_url| target_url != &request.url);
            let videos_target_url = resolve_youtube_channel_metrics_url(&request.url)
                .filter(|target_url| target_url != &request.url);

            let webview_fallback =
                fetch_youtube_channel_fallback_via_webview_async(app, &webview_target_url).await;
            let home_html_future = async {
                fetch_youtube_channel_html_fallback_async(&request, &request.url)
                    .await
                    .ok()
            };
            let about_html_future = async {
                if let Some(target_url) = about_target_url.as_deref() {
                    fetch_youtube_channel_html_fallback_async(&request, target_url)
                        .await
                        .ok()
                } else {
                    None
                }
            };
            let videos_html_future = async {
                if let Some(target_url) = videos_target_url.as_deref() {
                    fetch_youtube_channel_html_fallback_async(&request, target_url)
                        .await
                        .ok()
                } else {
                    None
                }
            };
            let (home_html_fallback, about_html_fallback, videos_html_fallback) =
                tokio::join!(home_html_future, about_html_future, videos_html_future);

            let mut html_metric_fallbacks = Vec::new();
            for (_, fallback) in [
                (request.url.as_str(), home_html_fallback),
                (
                    about_target_url.as_deref().unwrap_or_default(),
                    about_html_fallback,
                ),
                (
                    videos_target_url.as_deref().unwrap_or_default(),
                    videos_html_fallback,
                ),
            ] {
                if let Some(fallback) = fallback {
                    html_metric_fallbacks.push(fallback);
                }
            }

            let merged_html_metrics = html_metric_fallbacks.into_iter().fold(
                None,
                |acc: Option<YoutubeChannelHtmlFallback>, current| {
                    Some(match acc {
                        Some(previous) => merge_youtube_channel_html_fallback(current, previous),
                        None => current,
                    })
                },
            );

            match (webview_fallback, merged_html_metrics) {
                (Some(webview), Some(html_metrics)) => Some(YoutubeChannelHtmlFallback {
                    avatar: webview.avatar.or(html_metrics.avatar),
                    channel_name: webview.channel_name.or(html_metrics.channel_name),
                    region: html_metrics.region.or(webview.region),
                    total_views: html_metrics.total_views.or(webview.total_views),
                    total_views_raw: html_metrics.total_views_raw.or(webview.total_views_raw),
                    joined_at: html_metrics.joined_at.or(webview.joined_at),
                }),
                (Some(webview), None) => Some(webview),
                (None, Some(html_metrics)) => Some(html_metrics),
                (None, None) => None,
            }
        } else {
            None
        };
        let uploader = channel_profile_info
            .as_ref()
            .and_then(preferred_video_uploader)
            .or_else(|| preferred_video_uploader(&collection_info));
        let uploader_uid = channel_profile_info
            .as_ref()
            .and_then(preferred_video_uploader_uid)
            .or_else(|| preferred_video_uploader_uid(&collection_info));
        let published_at = channel_profile_info
            .as_ref()
            .and_then(preferred_youtube_channel_created_at)
            .or_else(|| {
                html_fallback
                    .as_ref()
                    .and_then(|fallback| fallback.joined_at.clone())
            })
            .or_else(|| preferred_video_published_at(&collection_info));
        let thumbnail = channel_profile_info
            .as_ref()
            .and_then(|info| info.thumbnail.clone())
            .or_else(|| {
                html_fallback
                    .as_ref()
                    .and_then(|fallback| fallback.avatar.clone())
            })
            .or_else(|| collection_info.thumbnail.clone());
        let entry_display_name = preferred_youtube_channel_name_from_entries(&collection_info);
        let html_display_name = html_fallback
            .as_ref()
            .and_then(|fallback| fallback.channel_name.clone())
            .filter(|name| !is_handle_like_youtube_channel_name(name));
        let channel_display_name = html_fallback
            .as_ref()
            .and_then(|fallback| fallback.channel_name.clone())
            .filter(|name| !is_handle_like_youtube_channel_name(name))
            .or_else(|| html_display_name.clone())
            .or_else(|| entry_display_name.clone())
            .or_else(|| uploader.clone());
        let title = if is_youtube_channel_request {
            channel_display_name
                .as_ref()
                .map(|channel_name| {
                    build_youtube_channel_scope_title(channel_name, youtube_channel_parse_scope)
                })
                .or_else(|| collection_info.title.clone())
        } else {
            collection_info.title.clone()
        };
        let collection_title = title.clone();
        let hero_metrics = if is_youtube_channel_request {
            Some(build_youtube_channel_hero_metrics_from_sources(
                channel_profile_info.as_ref(),
                &collection_info,
                html_fallback.as_ref(),
            ))
        } else {
            None
        };
        return Ok(PreviewSeed {
            title,
            collection_title,
            collection_id: None,
            entry_title: None,
            av_id: None,
            bv_id: None,
            cid: None,
            uploader,
            uploader_uid,
            category: None,
            published_at,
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
            hero_metrics,
        });
    }
    if let Some(seed) = fetch_bilibili_preview_seed_fast_async(&request).await? {
        return Ok(seed);
    }

    let mut command = Command::new(resolve_yt_dlp_command());
    configure_background_command(&mut command);
    configure_yt_dlp_command(&mut command);
    command.arg("--ignore-config");
    append_bilibili_yt_dlp_compat_args(&mut command, &request.url);
    command
        .arg("--print")
        .arg("%(title)s\t%(thumbnail)s\t%(duration)s")
        .arg("--ignore-no-formats-error")
        .arg("--no-warnings")
        .arg("--skip-download")
        .arg("--encoding")
        .arg("utf-8");

    if request.download_collection {
        command.arg("--yes-playlist");
        append_youtube_collection_pacing_args(&mut command, &request.url, &request);
    } else {
        command.arg("--no-playlist");
    }

    append_proxy_args(&mut command, &request, "--proxy");

    let used_cookie_paths = append_yt_dlp_cookie_args(&mut command, &request).await;

    if let Some(extra_args) = request.extra_args.as_deref() {
        append_metadata_extra_args(&mut command, extra_args);
    }

    command.arg(&request.url);
    let debug_command =
        crate::app::runtime::sanitize_command_for_log(&render_command_for_debug(&command));
    emit_preview_debug_command(
        app,
        session_id,
        &request,
        16.0,
        &command,
        &used_cookie_paths,
    );
    let output = run_preview_command_with_timeout_async(
        store,
        session_id,
        command,
        "快速解析基础信息失败",
        "等待基础信息失败",
        std::time::Duration::from_secs(30),
    )
    .await?;

    if !output.status.success() {
        let error = String::from_utf8_lossy(&output.stderr).trim().to_string();
        return Err(if error.is_empty() {
            "快速解析基础信息失败".to_string()
        } else {
            format_preview_yt_dlp_failure("快速解析基础信息失败", &error, &debug_command)
        });
    }

    let output_text = String::from_utf8_lossy(&output.stdout);
    let line = output_text
        .lines()
        .find(|value| !value.trim().is_empty())
        .unwrap_or_default();
    let mut parts = line.splitn(3, '\t');
    let title = parts
        .next()
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(ToString::to_string);
    let thumbnail = parts
        .next()
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(ToString::to_string);
    let duration = parts
        .next()
        .map(str::trim)
        .filter(|value| !value.is_empty() && !value.eq_ignore_ascii_case("NA"))
        .and_then(|value| value.parse::<f64>().ok())
        .filter(|value| value.is_finite() && *value >= 0.0)
        .map(|value| value.round() as u64);

    Ok(PreviewSeed {
        title,
        collection_title: None,
        collection_id: None,
        entry_title: None,
        av_id: None,
        bv_id: None,
        cid: None,
        uploader: None,
        uploader_uid: None,
        category: None,
        published_at: None,
        thumbnail,
        thumbnail_format: None,
        resolution: None,
        container: None,
        audio_quality: None,
        codec: None,
        audio_codec: None,
        duration,
        total_bytes: None,
        video_total_bytes: None,
        view_count: None,
        hero_metrics: None,
    })
}

