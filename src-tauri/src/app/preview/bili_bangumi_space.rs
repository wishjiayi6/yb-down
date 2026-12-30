use std::collections::HashSet;

use tauri::{AppHandle, Emitter};

use crate::app::models::{
    CollectionDonePayload, CollectionEntryPayload, CollectionProgressPayload, DownloadRequest,
    SelectedEntry,
};
use crate::app::state::DownloadStore;
use crate::app::{resolve_bili_cookie_header_async, take_control_action};
use super::{
    bili_bangumi_space_seed_cache, build_bilibili_http_client_async,
    build_selected_entry_from_playlist_entry_with_collection_title, debug_log_bilibili_bangumi,
    debug_log_bilibili_pugv, fetch_bilibili_bangumi_all_entries_official_async,
    fetch_collection_info_for_target_url_for_session, is_bilibili_bangumi_space_url,
    is_bilibili_pugv_space_url, parse_json_string, parse_json_u64, preview_request_trace,
    read_bilibili_json_response, resolve_collection_entries, unix_timestamp_seconds,
    BiliBangumiSpaceSeedCacheEntry, BILI_BANGUMI_SPACE_SEED_CACHE_TTL_SECONDS,
    BILI_PUGV_SPACE_LIST_API, BILI_PUGV_SPACE_PAGE_API, BILI_SPACE_BANGUMI_FOLLOW_LIST_API,
};

pub(super) async fn stream_bilibili_pugv_space_collection_entries_async(
    app: &AppHandle,
    store: &DownloadStore,
    session_id: &str,
    request: &DownloadRequest,
) -> Result<bool, String> {
    if !is_bilibili_pugv_space_url(&request.url) {
        return Ok(false);
    }

    debug_log_bilibili_pugv(
        &request.url,
        "stream:start",
        format!("session_id={session_id} {}", preview_request_trace(request)),
    );

    let entries = fetch_bilibili_pugv_space_entries_async(app, store, session_id, request).await?;
    let total = entries.iter().filter(|entry| !entry.url.is_empty()).count();
    if total == 0 {
        return Err("未找到个人课题视频条目".to_string());
    }

    let mut current = 0usize;
    for entry in entries {
        if let Some(action) = take_control_action(store, session_id).await? {
            if action == "cancelled" {
                return Err("解析已取消".to_string());
            }
        }

        if entry.url.is_empty() {
            continue;
        }

        current += 1;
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
                current,
                total,
                progress: ((current as f64) / (total as f64) * 100.0).min(100.0),
                message: format!("当前已解析数量: {current}/{total}"),
            },
        );
    }

    let _ = app.emit(
        "collection://done",
        CollectionDonePayload {
            session_id: session_id.to_string(),
            total,
        },
    );
    Ok(true)
}

pub(super) async fn stream_bilibili_bangumi_space_collection_entries_async(
    app: &AppHandle,
    store: &DownloadStore,
    session_id: &str,
    request: &DownloadRequest,
) -> Result<bool, String> {
    if !is_bilibili_bangumi_space_url(&request.url) {
        return Ok(false);
    }

    debug_log_bilibili_bangumi(
        &request.url,
        "follow-stream:start",
        format!("session_id={session_id} {}", preview_request_trace(request)),
    );

    let total =
        fetch_and_stream_bilibili_bangumi_space_entries_async(app, store, session_id, request)
            .await?;
    if total == 0 {
        return Err("未找到个人追番追剧视频条目".to_string());
    }

    let _ = app.emit(
        "collection://done",
        CollectionDonePayload {
            session_id: session_id.to_string(),
            total,
        },
    );
    Ok(true)
}

#[derive(Debug, Clone)]
pub(super) struct BiliBangumiSpaceLocator {
    pub(super) mid: u64,
}

#[derive(Debug, Clone)]
pub(in crate::app) struct BiliBangumiSpaceSeed {
    pub(super) season_id: u64,
    pub(super) title: Option<String>,
    pub(super) url: String,
    pub(super) group_title: String,
}

pub(super) fn extract_bilibili_bangumi_space_locator(url: &str) -> Option<BiliBangumiSpaceLocator> {
    if !is_bilibili_bangumi_space_url(url) {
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

    Some(BiliBangumiSpaceLocator { mid })
}

pub(super) fn parse_bilibili_bangumi_space_seed_title(value: &serde_json::Value) -> Option<String> {
    parse_json_string(value.get("title"))
        .or_else(|| parse_json_string(value.get("season_title")))
        .map(|value| value.trim().to_string())
        .filter(|value| !value.is_empty())
}

pub(super) fn parse_bilibili_bangumi_space_seed_url(value: &serde_json::Value, season_id: u64) -> String {
    [
        value.get("url"),
        value.get("share_url"),
        value.get("link"),
        value.get("season_url"),
    ]
    .into_iter()
    .flatten()
    .find_map(|field| parse_json_string(Some(field)))
    .map(|value| value.trim().to_string())
    .filter(|value| value.contains("/bangumi/play/"))
    .unwrap_or_else(|| format!("https://www.bilibili.com/bangumi/play/ss{season_id}"))
}

pub(super) fn build_bilibili_bangumi_space_group_title(type_id: u64) -> String {
    if type_id == 1 {
        "追番".to_string()
    } else {
        "追剧".to_string()
    }
}

pub(super) fn build_bilibili_bangumi_space_entry_title(
    season_title: Option<&str>,
    entry_title: Option<&str>,
) -> Option<String> {
    let season_title = season_title
        .map(str::trim)
        .filter(|value| !value.is_empty());
    let entry_title = entry_title.map(str::trim).filter(|value| !value.is_empty());

    match (season_title, entry_title) {
        (Some(season_title), Some(entry_title)) => {
            if entry_title.contains(season_title) {
                Some(entry_title.to_string())
            } else {
                Some(format!("{season_title} · {entry_title}"))
            }
        }
        (Some(season_title), None) => Some(season_title.to_string()),
        (None, Some(entry_title)) => Some(entry_title.to_string()),
        (None, None) => None,
    }
}

pub(super) fn adapt_bilibili_bangumi_space_entry(
    mut entry: SelectedEntry,
    group_title: &str,
    season_title: Option<&str>,
) -> SelectedEntry {
    let normalized_season_title = season_title
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(str::to_string);
    let display_title = build_bilibili_bangumi_space_entry_title(
        season_title,
        entry.title.as_deref().or(entry.entry_title.as_deref()),
    );
    entry.favorite_folder_title = Some(group_title.to_string());
    entry.collection_title = normalized_season_title;
    entry.collection_kind = Some("bangumi".to_string());
    if let Some(display_title) = display_title {
        entry.title = Some(display_title);
    }
    entry
}

pub(super) async fn fetch_bilibili_bangumi_space_seeds_with_session_async(
    store: Option<&DownloadStore>,
    session_id: Option<&str>,
    request: &DownloadRequest,
) -> Result<Vec<BiliBangumiSpaceSeed>, String> {
    let Some(locator) = extract_bilibili_bangumi_space_locator(&request.url) else {
        return Ok(Vec::new());
    };

    let cache_key = format!("mid:{}", locator.mid);
    let now = unix_timestamp_seconds();
    if let Ok(mut cache) = bili_bangumi_space_seed_cache().lock() {
        cache.retain(|_, entry| entry.expires_at > now);
        if let Some(entry) = cache.get(&cache_key) {
            debug_log_bilibili_bangumi(
                &request.url,
                "follow-list:cache-hit",
                format!("mid={} total={}", locator.mid, entry.seeds.len()),
            );
            return Ok(entry.seeds.clone());
        }
    }

    let client = build_bilibili_http_client_async(request).await?;
    let mut seen = HashSet::<u64>::new();
    let mut seeds = Vec::<BiliBangumiSpaceSeed>::new();
    let mut last_api_error: Option<String> = None;

    for type_id in [1u64, 2u64] {
        let group_title = build_bilibili_bangumi_space_group_title(type_id);
        let mut page = 1u64;
        let mut group_total = 0usize;

        loop {
            if let (Some(store), Some(session_id)) = (store, session_id) {
                if let Some(action) = take_control_action(store, session_id).await? {
                    if action == "cancelled" {
                        return Err("解析已取消".to_string());
                    }
                }
            }
            let mut request_builder = client
                .get(BILI_SPACE_BANGUMI_FOLLOW_LIST_API)
                .header("Accept", "application/json, text/plain, */*")
                .header("Origin", "https://space.bilibili.com")
                .header(
                    "Referer",
                    format!("https://space.bilibili.com/{}/bangumi", locator.mid),
                );
            if let Some(cookie_header) = resolve_bili_cookie_header_async(None).await {
                request_builder = request_builder.header(reqwest::header::COOKIE, cookie_header);
            }

            let response = request_builder
                .query(&[
                    ("vmid", locator.mid.to_string()),
                    ("type", type_id.to_string()),
                    ("follow_status", "0".to_string()),
                    ("pn", page.to_string()),
                    ("ps", "20".to_string()),
                ])
                .send()
                .await
                .map_err(|err| format!("调用 B 站个人追番列表接口失败: {err}"))?;
            let status = response.status();
            let payload =
                read_bilibili_json_response::<serde_json::Value>(response, "B站个人追番列表接口")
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
                debug_log_bilibili_bangumi(
                    &request.url,
                    "follow-list:api-error",
                    format!(
                        "type={type_id} page={page} status={} code={code} message={message}",
                        status
                    ),
                );
                last_api_error = Some(match code {
                    -101 => "查看个人追番/追剧列表需要先登录 B 站账号 (-101)".to_string(),
                    53013 => "该用户已设置追番/追剧列表隐私不可见 (53013)".to_string(),
                    _ => format!("B 站个人追番列表接口返回失败: {message} ({code})"),
                });
                break;
            }

            let data = payload
                .get("data")
                .cloned()
                .unwrap_or(serde_json::Value::Null);
            let total = data
                .get("total")
                .and_then(|value| parse_json_u64(Some(value)))
                .unwrap_or_default();
            let list = data
                .get("list")
                .and_then(serde_json::Value::as_array)
                .cloned()
                .unwrap_or_default();
            let before = seeds.len();

            for item in list.iter() {
                let Some(season_id) = parse_json_u64(item.get("season_id")) else {
                    continue;
                };
                if !seen.insert(season_id) {
                    continue;
                }
                seeds.push(BiliBangumiSpaceSeed {
                    season_id,
                    title: parse_bilibili_bangumi_space_seed_title(item),
                    url: parse_bilibili_bangumi_space_seed_url(item, season_id),
                    group_title: group_title.clone(),
                });
            }

            let discovered = seeds.len().saturating_sub(before);
            group_total += discovered;
            debug_log_bilibili_bangumi(
                &request.url,
                "follow-list:page",
                format!(
                    "type={type_id} group={} page={page} status={} discovered={} total={}",
                    group_title, status, discovered, group_total
                ),
            );

            let resolved = page.saturating_mul(20);
            if list.is_empty() || (total > 0 && resolved >= total) || page >= 50 {
                break;
            }
            page = page.saturating_add(1);
        }
    }

    debug_log_bilibili_bangumi(
        &request.url,
        "follow-list:done",
        format!("mid={} total={}", locator.mid, seeds.len()),
    );

    if seeds.is_empty() {
        if let Some(error) = last_api_error {
            return Err(error);
        }
        return Ok(seeds);
    }

    if let Ok(mut cache) = bili_bangumi_space_seed_cache().lock() {
        cache.insert(
            cache_key,
            BiliBangumiSpaceSeedCacheEntry {
                seeds: seeds.clone(),
                expires_at: now.saturating_add(BILI_BANGUMI_SPACE_SEED_CACHE_TTL_SECONDS),
            },
        );
    }

    Ok(seeds)
}

pub(super) async fn fetch_and_stream_bilibili_bangumi_space_entries_async(
    app: &AppHandle,
    store: &DownloadStore,
    session_id: &str,
    request: &DownloadRequest,
) -> Result<usize, String> {
    let seeds =
        fetch_bilibili_bangumi_space_seeds_with_session_async(Some(store), Some(session_id), request)
            .await?;
    if seeds.is_empty() {
        return Err("未找到个人追番追剧条目".to_string());
    }

    let total_seeds = seeds.len();
    let mut emitted_total = 0usize;
    for (seed_index, seed) in seeds.into_iter().enumerate() {
        if let Some(action) = take_control_action(store, session_id).await? {
            if action == "cancelled" {
                return Err("解析已取消".to_string());
            }
        }
        let current_seed = seed_index + 1;
        let _ = app.emit(
            "collection://progress",
            CollectionProgressPayload {
                session_id: session_id.to_string(),
                current: current_seed.saturating_sub(1),
                total: total_seeds,
                progress: (((current_seed.saturating_sub(1)) as f64) / (total_seeds as f64) * 100.0)
                    .min(99.0),
                message: format!(
                    "正在展开个人追番追剧 ({current_seed}/{total_seeds} 部) · 已获取 {emitted_total} 集"
                ),
            },
        );
        let entry_request = DownloadRequest {
            url: seed.url.clone(),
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
            download_collection: true,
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
        let prefer_ytdlp = matches!(request.bili_parse_mode.as_deref(), Some("yt-dlp"));
        debug_log_bilibili_bangumi(
            &request.url,
            "follow-expand:mode",
            format!(
                "season_id={} group={} url={} title={:?} prefer_ytdlp={}",
                seed.season_id, seed.group_title, seed.url, seed.title, prefer_ytdlp
            ),
        );

        let try_official = || async {
            let entries = fetch_bilibili_bangumi_all_entries_official_async(&entry_request)
                .await
                .ok()
                .flatten()
                .unwrap_or_default()
                .into_iter()
                .map(|entry| {
                    adapt_bilibili_bangumi_space_entry(
                        entry,
                        &seed.group_title,
                        seed.title.as_deref(),
                    )
                })
                .collect::<Vec<_>>();
            debug_log_bilibili_bangumi(
                &request.url,
                "follow-expand:official",
                format!(
                    "season_id={} group={} url={} entries={}",
                    seed.season_id,
                    seed.group_title,
                    seed.url,
                    entries.len()
                ),
            );
            entries
        };

        let try_ytdlp = || async {
            match fetch_collection_info_for_target_url_for_session(
                store,
                session_id,
                &entry_request,
                &seed.url,
            )
            .await
            {
                Ok(collection_info) => {
                    match resolve_collection_entries(&entry_request, &collection_info).await {
                        Ok(playlist_entries) => {
                            let entries = playlist_entries
                                .into_iter()
                                .map(|item| {
                                    adapt_bilibili_bangumi_space_entry(
                                    build_selected_entry_from_playlist_entry_with_collection_title(
                                        &item,
                                        None,
                                    ),
                                    &seed.group_title,
                                    seed.title.as_deref(),
                                )
                                })
                                .filter(|entry| !entry.url.is_empty())
                                .collect::<Vec<_>>();
                            debug_log_bilibili_bangumi(
                                &request.url,
                                "follow-expand:ytdlp",
                                format!(
                                    "season_id={} group={} url={} entries={}",
                                    seed.season_id,
                                    seed.group_title,
                                    seed.url,
                                    entries.len()
                                ),
                            );
                            Ok(entries)
                        }
                        Err(error) if error.contains("解析已取消") => {
                            Err("解析已取消".to_string())
                        }
                        Err(error) => {
                            debug_log_bilibili_bangumi(
                                &request.url,
                                "follow-expand:ytdlp-resolve-error",
                                format!(
                                    "season_id={} url={} error={error}",
                                    seed.season_id, seed.url
                                ),
                            );
                            Ok(Vec::new())
                        }
                    }
                }
                Err(error) if error.contains("解析已取消") => Err("解析已取消".to_string()),
                Err(error) => {
                    debug_log_bilibili_bangumi(
                        &request.url,
                        "follow-expand:ytdlp-info-error",
                        format!(
                            "season_id={} url={} error={error}",
                            seed.season_id, seed.url
                        ),
                    );
                    Ok(Vec::new())
                }
            }
        };

        let resolved_entries = if prefer_ytdlp {
            let ytdlp_entries = try_ytdlp().await?;
            if !ytdlp_entries.is_empty() {
                ytdlp_entries
            } else {
                try_official().await
            }
        } else {
            let official_entries = try_official().await;
            if !official_entries.is_empty() {
                official_entries
            } else {
                try_ytdlp().await?
            }
        };

        for entry in resolved_entries {
            if entry.url.is_empty() {
                continue;
            }
            emitted_total += 1;
            let payload = CollectionEntryPayload {
                session_id: session_id.to_string(),
                url: entry.url.clone(),
                entry,
            };
            let _ = app.emit("collection://entry", payload);
        }

        let _ = app.emit(
            "collection://progress",
            CollectionProgressPayload {
                session_id: session_id.to_string(),
                current: current_seed,
                total: total_seeds,
                progress: ((current_seed as f64) / (total_seeds as f64) * 100.0).min(100.0),
                message: format!(
                    "已解析番剧/追剧 {current_seed}/{total_seeds} 部 · 共 {emitted_total} 集"
                ),
            },
        );
    }

    if emitted_total == 0 {
        return Err("未找到个人追番追剧视频条目".to_string());
    }

    Ok(emitted_total)
}

#[derive(Debug, Clone)]
pub(super) struct BiliPugvSpaceLocator {
    pub(super) mid: u64,
}

#[derive(Debug, Clone)]
pub(super) struct BiliPugvCourseSeed {
    pub(super) season_id: u64,
    pub(super) title: Option<String>,
    pub(super) url: String,
}

pub(super) fn extract_bilibili_pugv_space_locator(url: &str) -> Option<BiliPugvSpaceLocator> {
    if !is_bilibili_pugv_space_url(url) {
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

    Some(BiliPugvSpaceLocator { mid })
}

pub(super) fn parse_bilibili_pugv_seed_title(value: &serde_json::Value) -> Option<String> {
    parse_json_string(value.get("title"))
        .or_else(|| parse_json_string(value.get("season_title")))
        .or_else(|| parse_json_string(value.get("name")))
        .map(|value| value.trim().to_string())
        .filter(|value| !value.is_empty())
}

pub(super) fn parse_bilibili_pugv_seed_url(value: &serde_json::Value) -> Option<String> {
    [
        value.get("url"),
        value.get("link"),
        value.get("share_url"),
        value.get("season_url"),
    ]
    .into_iter()
    .flatten()
    .find_map(|field| parse_json_string(Some(field)))
    .map(|value| value.trim().to_string())
    .filter(|value| value.contains("/cheese/play/"))
}

pub(super) fn collect_bilibili_pugv_course_seeds_from_value(
    value: &serde_json::Value,
    seen: &mut HashSet<u64>,
    output: &mut Vec<BiliPugvCourseSeed>,
) {
    match value {
        serde_json::Value::Array(items) => {
            for item in items {
                collect_bilibili_pugv_course_seeds_from_value(item, seen, output);
            }
        }
        serde_json::Value::Object(map) => {
            let season_id = parse_json_u64(map.get("season_id"))
                .or_else(|| parse_json_u64(map.get("seasonId")));
            let season_url = parse_bilibili_pugv_seed_url(value);
            let season_id_from_url = season_url.as_deref().and_then(|url| {
                let lower = url.to_ascii_lowercase();
                let marker = "/cheese/play/ss";
                let start = lower.find(marker)? + marker.len();
                lower[start..]
                    .split(['?', '#', '/', '&'])
                    .next()
                    .and_then(|part| part.parse::<u64>().ok())
            });
            let resolved_season_id = season_id.or(season_id_from_url);
            if let Some(season_id) = resolved_season_id.filter(|season_id| seen.insert(*season_id))
            {
                output.push(BiliPugvCourseSeed {
                    season_id,
                    title: parse_bilibili_pugv_seed_title(value),
                    url: season_url.unwrap_or_else(|| {
                        format!("https://www.bilibili.com/cheese/play/ss{season_id}")
                    }),
                });
            }

            for child in map.values() {
                collect_bilibili_pugv_course_seeds_from_value(child, seen, output);
            }
        }
        _ => {}
    }
}

pub(super) async fn fetch_bilibili_pugv_space_course_seeds_async(
    request: &DownloadRequest,
) -> Result<Vec<BiliPugvCourseSeed>, String> {
    fetch_bilibili_pugv_space_course_seeds_with_session_async(None, None, request).await
}

pub(super) async fn fetch_bilibili_pugv_space_course_seeds_with_session_async(
    store: Option<&DownloadStore>,
    session_id: Option<&str>,
    request: &DownloadRequest,
) -> Result<Vec<BiliPugvCourseSeed>, String> {
    let Some(locator) = extract_bilibili_pugv_space_locator(&request.url) else {
        return Ok(Vec::new());
    };

    let client = build_bilibili_http_client_async(request).await?;
    let candidate_specs: [(&str, &[&str]); 6] = [
        (BILI_PUGV_SPACE_PAGE_API, &["mid", "page_num", "page_size"]),
        (BILI_PUGV_SPACE_PAGE_API, &["mid", "pn", "ps"]),
        (
            BILI_PUGV_SPACE_PAGE_API,
            &["up_mid", "page_num", "page_size"],
        ),
        (BILI_PUGV_SPACE_LIST_API, &["mid", "page_num", "page_size"]),
        (BILI_PUGV_SPACE_LIST_API, &["mid", "pn", "ps"]),
        (
            BILI_PUGV_SPACE_LIST_API,
            &["up_mid", "page_num", "page_size"],
        ),
    ];
    let mut all_seeds = Vec::<BiliPugvCourseSeed>::new();
    let mut seen = HashSet::<u64>::new();

    for (endpoint, keys) in candidate_specs {
        let mut page = 1u64;
        let mut endpoint_total = 0usize;
        loop {
            if let (Some(store), Some(session_id)) = (store, session_id) {
                if let Some(action) = take_control_action(store, session_id).await? {
                    if action == "cancelled" {
                        return Err("解析已取消".to_string());
                    }
                }
            }
            let page_key = keys[1];
            let size_key = keys[2];
            let mut request_builder = client
                .get(endpoint)
                .header("Accept", "application/json, text/plain, */*")
                .header("Origin", "https://space.bilibili.com")
                .header(
                    "Referer",
                    format!("https://space.bilibili.com/{}/pugv", locator.mid),
                );
            if let Some(cookie_header) = resolve_bili_cookie_header_async(None).await {
                request_builder = request_builder.header(reqwest::header::COOKIE, cookie_header);
            }

            let response = request_builder
                .query(&[
                    (keys[0], locator.mid.to_string()),
                    (page_key, page.to_string()),
                    (size_key, "20".to_string()),
                ])
                .send()
                .await;
            let response = match response {
                Ok(response) => response,
                Err(error) => {
                    debug_log_bilibili_pugv(
                        &request.url,
                        "course-list:request-error",
                        format!("endpoint={endpoint} keys={keys:?} page={page} error={error}"),
                    );
                    break;
                }
            };

            let status = response.status();
            let payload = match read_bilibili_json_response::<serde_json::Value>(
                response,
                "B站个人课题列表接口",
            )
            .await
            {
                Ok(payload) => payload,
                Err(error) => {
                    debug_log_bilibili_pugv(
                        &request.url,
                        "course-list:parse-error",
                        format!(
                            "endpoint={endpoint} keys={keys:?} page={page} status={} error={error}",
                            status
                        ),
                    );
                    break;
                }
            };

            let code = payload
                .get("code")
                .and_then(serde_json::Value::as_i64)
                .unwrap_or_default();
            if code != 0 {
                debug_log_bilibili_pugv(
                    &request.url,
                    "course-list:api-error",
                    format!(
                        "endpoint={endpoint} keys={keys:?} page={page} status={} code={code}",
                        status
                    ),
                );
                break;
            }

            let before = all_seeds.len();
            collect_bilibili_pugv_course_seeds_from_value(&payload, &mut seen, &mut all_seeds);
            let discovered = all_seeds.len().saturating_sub(before);
            endpoint_total += discovered;
            debug_log_bilibili_pugv(
                &request.url,
                "course-list:page",
                format!(
                    "endpoint={endpoint} keys={keys:?} page={page} status={} discovered={} total={}",
                    status,
                    discovered,
                    endpoint_total
                ),
            );

            let should_continue = discovered > 0 && page < 50;
            if !should_continue {
                break;
            }
            page = page.saturating_add(1);
        }

        if !all_seeds.is_empty() {
            break;
        }
    }

    debug_log_bilibili_pugv(
        &request.url,
        "course-list:done",
        format!("mid={} total={}", locator.mid, all_seeds.len()),
    );
    Ok(all_seeds)
}

pub(super) async fn fetch_bilibili_pugv_space_entries_async(
    app: &AppHandle,
    store: &DownloadStore,
    session_id: &str,
    request: &DownloadRequest,
) -> Result<Vec<SelectedEntry>, String> {
    let course_seeds = fetch_bilibili_pugv_space_course_seeds_with_session_async(
        Some(store),
        Some(session_id),
        request,
    )
    .await?;
    if course_seeds.is_empty() {
        debug_log_bilibili_pugv(&request.url, "expand:no-courses", "course_seeds=0");
        return Err("未找到个人课题条目".to_string());
    }

    let total_courses = course_seeds.len();
    let mut entries = Vec::<SelectedEntry>::new();
    for (course_index, seed) in course_seeds.into_iter().enumerate() {
        if let Some(action) = take_control_action(store, session_id).await? {
            if action == "cancelled" {
                return Err("解析已取消".to_string());
            }
        }
        let current_course = course_index + 1;
        let _ = app.emit(
            "collection://progress",
            CollectionProgressPayload {
                session_id: session_id.to_string(),
                current: current_course,
                total: total_courses,
                progress: ((current_course as f64) / (total_courses as f64) * 50.0).min(50.0),
                message: format!("正在展开个人课堂课程: {current_course}/{total_courses}"),
            },
        );
        let course_title = seed
            .title
            .clone()
            .or_else(|| Some(format!("课题·{}", seed.season_id)));
        let entry_request = DownloadRequest {
            url: seed.url.clone(),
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
            download_collection: true,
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
        let prefer_ytdlp = matches!(request.bili_parse_mode.as_deref(), Some("yt-dlp"));
        debug_log_bilibili_pugv(
            &request.url,
            "expand:mode",
            format!(
                "season_id={} url={} title={:?} prefer_ytdlp={}",
                seed.season_id, seed.url, course_title, prefer_ytdlp
            ),
        );

        let try_official = || async {
            let entries = fetch_bilibili_bangumi_all_entries_official_async(&entry_request)
                .await
                .ok()
                .flatten()
                .unwrap_or_default()
                .into_iter()
                .map(|mut entry| {
                    entry.favorite_folder_title = course_title.clone();
                    entry
                })
                .collect::<Vec<_>>();
            debug_log_bilibili_pugv(
                &request.url,
                "expand:official",
                format!(
                    "season_id={} url={} title={:?} entries={}",
                    seed.season_id,
                    seed.url,
                    course_title,
                    entries.len()
                ),
            );
            entries
        };

        let try_ytdlp = || async {
            match fetch_collection_info_for_target_url_for_session(
                store,
                session_id,
                &entry_request,
                &seed.url,
            )
            .await
            {
                Ok(collection_info) => {
                    match resolve_collection_entries(&entry_request, &collection_info).await {
                        Ok(playlist_entries) => {
                            let entries = playlist_entries
                            .into_iter()
                            .map(|item| {
                                let mut entry = build_selected_entry_from_playlist_entry_with_collection_title(
                                    &item,
                                    course_title.clone(),
                                );
                                entry.favorite_folder_title = course_title.clone();
                                entry.collection_kind = Some("collection".to_string());
                                entry
                            })
                            .filter(|entry| !entry.url.is_empty())
                            .collect::<Vec<_>>();
                            debug_log_bilibili_pugv(
                                &request.url,
                                "expand:ytdlp",
                                format!(
                                    "season_id={} url={} title={:?} entries={}",
                                    seed.season_id,
                                    seed.url,
                                    course_title,
                                    entries.len()
                                ),
                            );
                            Ok(entries)
                        }
                        Err(error) if error.contains("解析已取消") => {
                            Err("解析已取消".to_string())
                        }
                        Err(error) => {
                            debug_log_bilibili_pugv(
                                &request.url,
                                "expand:ytdlp-resolve-error",
                                format!(
                                    "season_id={} url={} error={error}",
                                    seed.season_id, seed.url
                                ),
                            );
                            Ok(Vec::new())
                        }
                    }
                }
                Err(error) if error.contains("解析已取消") => Err("解析已取消".to_string()),
                Err(error) => {
                    debug_log_bilibili_pugv(
                        &request.url,
                        "expand:ytdlp-info-error",
                        format!(
                            "season_id={} url={} error={error}",
                            seed.season_id, seed.url
                        ),
                    );
                    Ok(Vec::new())
                }
            }
        };

        let mut resolved_entries = if prefer_ytdlp {
            let ytdlp_entries = try_ytdlp().await?;
            if !ytdlp_entries.is_empty() {
                ytdlp_entries
            } else {
                try_official().await
            }
        } else {
            let official_entries = try_official().await;
            if !official_entries.is_empty() {
                official_entries
            } else {
                try_ytdlp().await?
            }
        };
        entries.append(&mut resolved_entries);
    }

    if entries.is_empty() {
        return Err("未找到个人课题视频条目".to_string());
    }

    Ok(entries)
}
