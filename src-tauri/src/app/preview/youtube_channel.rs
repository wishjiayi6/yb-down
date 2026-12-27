use std::collections::HashSet;
use std::process::Command;
use std::time::Duration;

use tauri::{AppHandle, Emitter};
#[cfg(target_os = "windows")]
use uuid::Uuid;

use crate::app::models::{
    CollectionDonePayload, CollectionEntryPayload, CollectionProgressPayload, DownloadRequest,
    HeroMetric, PlaylistEntry, PreviewSeed, SelectedEntry, VideoInfo,
};
use crate::app::runtime::{
    configure_background_command, configure_http_client_builder,
    ensure_youtube_po_token_provider_for_request, resolve_yt_dlp_command,
};
use crate::app::state::DownloadStore;
use crate::app::{
    append_proxy_args, configure_yt_dlp_command, normalize_published_at_text,
    preferred_playlist_uploader, preferred_video_published_at, preferred_video_uploader,
    preferred_video_uploader_uid, preferred_youtube_channel_created_at, split_shell_like,
    take_control_action,
};
#[cfg(target_os = "windows")]
use crate::app::{youtube_probe_webview_data_dir, BILI_USER_AGENT};
#[cfg(not(target_os = "windows"))]
use crate::app::BILI_USER_AGENT;
use super::{
    append_youtube_collection_pacing_args, append_yt_dlp_cookie_args,
    build_selected_entry_from_playlist_entry_with_collection_title,
    fetch_collection_info_for_session, fetch_collection_info_for_target_url_for_session,
    is_likely_youtube_channel_url, is_youtube_url, normalize_youtube_about_url,
    normalize_youtube_collection_url, normalize_youtube_playlists_url,
    normalize_youtube_shorts_url, resolve_bilibili_bangumi_yt_dlp_request_async,
    resolve_collection_entries_for_target_url, resolve_youtube_playlist_url,
    run_preview_command_with_output_async, YoutubeChannelHtmlFallback,
};
#[cfg(target_os = "windows")]
use super::YOUTUBE_CHANNEL_WINDOW_HINT_PREFIX;

/// 拉取 YouTube 频道页的基础预览种子信息。
pub(super) async fn fetch_youtube_channel_preview_seed_basic_for_session(
    #[cfg_attr(not(target_os = "windows"), allow(unused_variables))] app: &AppHandle,
    store: &DownloadStore,
    session_id: &str,
    request: &DownloadRequest,
) -> Result<PreviewSeed, String> {
    let request = resolve_bilibili_bangumi_yt_dlp_request_async(request).await?;
    let youtube_channel_parse_scope = resolve_youtube_channel_parse_scope(&request);
    let videos_url = normalize_youtube_collection_url(&request.url);
    let shorts_url = normalize_youtube_shorts_url(&request.url);
    let playlists_url = normalize_youtube_playlists_url(&request.url);
    let candidate_targets: Vec<(&str, String)> = match youtube_channel_parse_scope {
        YoutubeChannelParseScope::Videos => videos_url
            .into_iter()
            .map(|url| ("videos", url))
            .collect(),
        YoutubeChannelParseScope::Shorts => shorts_url
            .into_iter()
            .map(|url| ("shorts", url))
            .chain(videos_url.into_iter().map(|url| ("videos", url)))
            .collect(),
        YoutubeChannelParseScope::Playlists => playlists_url
            .into_iter()
            .map(|url| ("playlists", url))
            .chain(videos_url.into_iter().map(|url| ("videos", url)))
            .collect(),
        YoutubeChannelParseScope::All => videos_url
            .into_iter()
            .map(|url| ("videos", url))
            .chain(shorts_url.into_iter().map(|url| ("shorts", url)))
            .chain(playlists_url.into_iter().map(|url| ("playlists", url)))
            .collect(),
    };
    let collection_info = if candidate_targets.is_empty() {
        fetch_collection_info_for_session(store, session_id, &request).await?
    } else {
        let mut last_error: Option<String> = None;
        let mut fetched_info: Option<VideoInfo> = None;
        for (tab_name, target_url) in candidate_targets {
            match fetch_collection_info_for_target_url_for_session(
                store,
                session_id,
                &request,
                &target_url,
            )
            .await
            {
                Ok(info) => {
                    fetched_info = Some(info);
                    break;
                }
                Err(error) if is_missing_youtube_channel_tab_error(&error, tab_name) => {
                    last_error = Some(error);
                }
                Err(error) => return Err(error),
            }
        }
        match fetched_info {
            Some(info) => info,
            None => {
                return Err(last_error.unwrap_or_else(|| "获取频道信息失败".to_string()));
            }
        }
    };
    #[cfg(target_os = "windows")]
    let channel_identity = {
        let html_fallback = fetch_youtube_channel_html_fallback_async(&request, &request.url)
            .await
            .ok();
        let has_complete_html_identity = html_fallback.as_ref().is_some_and(|html| {
            html.avatar.is_some()
                && html
                    .channel_name
                    .as_deref()
                    .is_some_and(|name| !is_handle_like_youtube_channel_name(name))
        });
        let webview_fallback = if has_complete_html_identity {
            None
        } else {
            fetch_youtube_channel_fallback_via_webview_async(app, &request.url).await
        };
        match (webview_fallback, html_fallback) {
            (Some(webview), Some(html)) => Some(YoutubeChannelHtmlFallback {
                avatar: webview.avatar.or(html.avatar),
                channel_name: webview.channel_name.or(html.channel_name),
                region: None,
                total_views: None,
                total_views_raw: None,
                joined_at: None,
            }),
            (Some(webview), None) => Some(YoutubeChannelHtmlFallback {
                avatar: webview.avatar,
                channel_name: webview.channel_name,
                region: None,
                total_views: None,
                total_views_raw: None,
                joined_at: None,
            }),
            (None, Some(html)) => Some(YoutubeChannelHtmlFallback {
                avatar: html.avatar,
                channel_name: html.channel_name,
                region: None,
                total_views: None,
                total_views_raw: None,
                joined_at: None,
            }),
            (None, None) => None,
        }
    };
    #[cfg(not(target_os = "windows"))]
    let channel_identity = fetch_youtube_channel_html_fallback_async(&request, &request.url)
        .await
        .ok()
        .map(|fallback| YoutubeChannelHtmlFallback {
            avatar: fallback.avatar,
            channel_name: fallback.channel_name,
            region: None,
            total_views: None,
            total_views_raw: None,
            joined_at: None,
        });
    let uploader = preferred_video_uploader(&collection_info);
    let uploader_uid = preferred_video_uploader_uid(&collection_info);
    let published_at = preferred_video_published_at(&collection_info);
    let thumbnail = channel_identity
        .as_ref()
        .and_then(|identity| identity.avatar.clone())
        .or_else(|| collection_info.thumbnail.clone());
    let entry_display_name = preferred_youtube_channel_name_from_entries(&collection_info);
    let channel_display_name = channel_identity
        .as_ref()
        .and_then(|identity| identity.channel_name.clone())
        .filter(|name| !is_handle_like_youtube_channel_name(name))
        .or_else(|| entry_display_name.clone())
        .or_else(|| uploader.clone());
    let title = channel_display_name
        .as_ref()
        .map(|channel_name| {
            build_youtube_channel_scope_title(channel_name, youtube_channel_parse_scope)
        })
        .or_else(|| collection_info.title.clone());
    let collection_title = title.clone();
    Ok(PreviewSeed {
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
        hero_metrics: None,
    })
}

/// 判断当前请求是否为需要聚合播放列表的 YouTube 频道入口。
pub(super) fn should_use_youtube_channel_grouping(request: &DownloadRequest) -> bool {
    is_youtube_url(&request.url) && is_likely_youtube_channel_url(&request.url)
}

/// 将频道统计数字格式化为更适合展示的文本。
pub(super) fn format_hero_count_value(value: Option<u64>) -> String {
    match value {
        Some(value) if value >= 100_000_000 => format!("{:.1}亿", value as f64 / 100_000_000f64),
        Some(value) if value >= 10_000 => format!("{:.1}万", value as f64 / 10_000f64),
        Some(value) => value.to_string(),
        None => "-".to_string(),
    }
}

/// 优先从多个字段中选出频道订阅数。
pub(super) fn preferred_youtube_channel_subscriber_count(video_info: &VideoInfo) -> Option<u64> {
    video_info
        .channel_follower_count
        .or(video_info.uploader_follower_count)
}

/// 综合频道主页与合集信息，选出更可靠的视频总数。
pub(super) fn preferred_youtube_channel_video_count(
    profile_info: Option<&VideoInfo>,
    collection_info: &VideoInfo,
) -> Option<u64> {
    let profile_count = profile_info
        .and_then(|info| info.playlist_count.or(info.n_entries))
        .filter(|value| *value > 0);
    let collection_count = collection_info
        .playlist_count
        .or(collection_info.n_entries)
        .filter(|value| *value > 0);
    match (profile_count, collection_count) {
        (Some(left), Some(right)) => Some(left.max(right)),
        (Some(left), None) => Some(left),
        (None, Some(right)) => Some(right),
        (None, None) => None,
    }
}

/// 汇总多个来源的频道信息，构建头部展示指标。
pub(super) fn build_youtube_channel_hero_metrics_from_sources(
    profile_info: Option<&VideoInfo>,
    collection_info: &VideoInfo,
    html_fallback: Option<&YoutubeChannelHtmlFallback>,
) -> Vec<HeroMetric> {
    let total_views = profile_info
        .and_then(|info| info.view_count)
        .or_else(|| html_fallback.and_then(|fallback| fallback.total_views));
    let created_at = profile_info
        .and_then(preferred_youtube_channel_created_at)
        .or_else(|| html_fallback.and_then(|fallback| fallback.joined_at.clone()));
    let region = html_fallback.and_then(|fallback| fallback.region.clone());
    let subscriber_count = profile_info.and_then(preferred_youtube_channel_subscriber_count);
    let video_count = preferred_youtube_channel_video_count(profile_info, collection_info);

    let mut metrics = vec![
        HeroMetric {
            label: "视频总数".to_string(),
            value: format_hero_count_value(video_count),
        },
        HeroMetric {
            label: "总播放量".to_string(),
            value: format_hero_count_value(total_views),
        },
        HeroMetric {
            label: "订阅数".to_string(),
            value: format_hero_count_value(subscriber_count),
        },
        HeroMetric {
            label: "创建时间".to_string(),
            value: created_at.unwrap_or_else(|| "-".to_string()),
        },
    ];
    if let Some(region) = region.filter(|value| !value.trim().is_empty()) {
        metrics.push(HeroMetric {
            label: "地区".to_string(),
            value: region,
        });
    }
    metrics
}

/// 判断频道名称是否更像 YouTube handle 而非展示名称。
pub(super) fn is_handle_like_youtube_channel_name(name: &str) -> bool {
    let trimmed = name.trim();
    if trimmed.is_empty() {
        return true;
    }

    if trimmed.starts_with('@') {
        return true;
    }

    let has_cjk = trimmed
        .chars()
        .any(|ch| ('\u{4e00}'..='\u{9fff}').contains(&ch));
    if has_cjk {
        return false;
    }

    let has_space = trimmed.contains(' ');
    let only_simple = trimmed
        .chars()
        .all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '_' | '-' | '.'));

    only_simple && !has_space && trimmed.len() <= 40
}

/// 为候选频道名称打分，优先选择更适合作为展示名称的文本。
pub(super) fn score_youtube_channel_name(name: &str) -> usize {
    let trimmed = name.trim();
    if trimmed.is_empty() {
        return 0;
    }

    let mut score = 1usize;
    if trimmed
        .chars()
        .any(|ch| ('\u{4e00}'..='\u{9fff}').contains(&ch))
    {
        score += 4;
    }
    if trimmed.contains(' ') {
        score += 2;
    }
    if !is_handle_like_youtube_channel_name(trimmed) {
        score += 3;
    }
    score
}

#[cfg_attr(target_os = "windows", allow(dead_code))]
/// 从多个 HTML 兜底结果中挑选信息最完整的一条。
pub(super) fn pick_preferred_youtube_channel_html_fallback<'a>(
    fallbacks: &'a [YoutubeChannelHtmlFallback],
) -> Option<&'a YoutubeChannelHtmlFallback> {
    fallbacks
        .iter()
        .filter(|fallback| {
            fallback
                .channel_name
                .as_deref()
                .map(str::trim)
                .filter(|value| !value.is_empty())
                .is_some()
        })
        .max_by_key(|fallback| {
            fallback
                .channel_name
                .as_deref()
                .map(score_youtube_channel_name)
                .unwrap_or(0)
        })
        .or_else(|| fallbacks.first())
}

/// 从合集条目中推断频道展示名称。
pub(super) fn preferred_youtube_channel_name_from_entries(collection_info: &VideoInfo) -> Option<String> {
    collection_info
        .entries
        .as_ref()
        .into_iter()
        .flatten()
        .filter_map(|entry| preferred_playlist_uploader(entry))
        .map(|value| value.trim().to_string())
        .filter(|value| !value.is_empty())
        .max_by_key(|value| score_youtube_channel_name(value))
}

/// 合并两份频道 HTML 兜底信息，优先保留主结果中的字段。
pub(super) fn merge_youtube_channel_html_fallback(
    primary: YoutubeChannelHtmlFallback,
    fallback: YoutubeChannelHtmlFallback,
) -> YoutubeChannelHtmlFallback {
    YoutubeChannelHtmlFallback {
        avatar: primary.avatar.or(fallback.avatar),
        channel_name: primary.channel_name.or(fallback.channel_name),
        region: primary.region.or(fallback.region),
        total_views: primary.total_views.or(fallback.total_views),
        total_views_raw: primary.total_views_raw.or(fallback.total_views_raw),
        joined_at: primary.joined_at.or(fallback.joined_at),
    }
}

#[cfg(target_os = "windows")]
/// 从隐藏 WebView 的 URL hash 中读取频道探测结果。
pub(super) fn parse_youtube_channel_hint_from_window<R: tauri::Runtime>(
    window: &tauri::WebviewWindow<R>,
) -> Option<YoutubeChannelHtmlFallback> {
    let current_url = window.url().ok()?.to_string();
    let payload = current_url
        .split('#')
        .nth(1)?
        .strip_prefix(YOUTUBE_CHANNEL_WINDOW_HINT_PREFIX)?;
    let decoded = urlencoding::decode(payload).ok()?;
    let value: serde_json::Value = serde_json::from_str(decoded.as_ref()).ok()?;
    let candidates = ["channelName", "ogTitle", "metaTitle", "title"]
        .into_iter()
        .filter_map(|key| {
            value
                .get(key)
                .and_then(serde_json::Value::as_str)
                .map(str::trim)
                .filter(|item| !item.is_empty())
                .map(ToString::to_string)
        })
        .collect::<Vec<_>>();

    let channel_name = candidates
        .iter()
        .find(|name| !is_handle_like_youtube_channel_name(name))
        .cloned()
        .or_else(|| candidates.first().cloned());
    let avatar = value
        .get("avatar")
        .and_then(serde_json::Value::as_str)
        .map(str::trim)
        .filter(|item| !item.is_empty())
        .and_then(normalize_youtube_avatar_url_preview);
    let total_views_raw = value
        .get("totalViewsRaw")
        .and_then(serde_json::Value::as_str)
        .map(str::trim)
        .filter(|item| !item.is_empty())
        .map(ToString::to_string);
    let total_views = total_views_raw.as_deref().and_then(parse_count_text_to_u64);
    let joined_at = value
        .get("joinedAt")
        .and_then(serde_json::Value::as_str)
        .map(str::trim)
        .filter(|item| !item.is_empty())
        .and_then(|item| normalize_published_at_text(Some(item)));
    let region = value
        .get("region")
        .and_then(serde_json::Value::as_str)
        .map(str::trim)
        .filter(|item| !item.is_empty())
        .map(ToString::to_string);

    if channel_name.is_none()
        && avatar.is_none()
        && total_views_raw.is_none()
        && joined_at.is_none()
        && region.is_none()
    {
        return None;
    }

    Some(YoutubeChannelHtmlFallback {
        avatar,
        channel_name,
        region,
        total_views,
        total_views_raw,
        joined_at,
    })
}

#[cfg(target_os = "windows")]
/// 使用隐藏 WebView 打开频道页面并提取 HTML 兜底信息。
pub(super) async fn fetch_youtube_channel_fallback_via_webview_async(
    app: &AppHandle,
    url: &str,
) -> Option<YoutubeChannelHtmlFallback> {
    let external_url = reqwest::Url::parse(url).ok()?;
    let label = format!("youtube-channel-probe-{}", Uuid::new_v4());
    let window =
        tauri::WebviewWindowBuilder::new(app, &label, tauri::WebviewUrl::External(external_url))
            .title("YouTube 频道探测")
            .data_directory(youtube_probe_webview_data_dir())
            .inner_size(980.0, 720.0)
            .visible(false)
            .focused(false)
            .skip_taskbar(true)
            .build()
            .ok()?;

    for _ in 0..20 {
        tokio::time::sleep(Duration::from_millis(300)).await;
        let script = format!(
            r##"
(() => {{
  try {{
    const html = document.documentElement?.outerHTML || "";
    const bodyText = document.body?.innerText || "";
    const read = (selector, attr = "content") => document.querySelector(selector)?.getAttribute(attr)?.trim() || "";
    const text = (selector) => document.querySelector(selector)?.textContent?.trim() || "";
    const pick = (...values) => values.find((value) => typeof value === "string" && value.trim()) || "";
    const queryAllText = (selector) => Array.from(document.querySelectorAll(selector)).map((node) => node.textContent?.trim() || "").filter(Boolean);
    const firstMatch = (values, regex) => {{
      for (const value of values) {{
        if (typeof value !== "string" || !value.trim()) continue;
        const matched = value.match(regex);
        if (matched?.[0]) return matched[0];
      }}
      return "";
    }};
    const extractAfter = (source, marker) => {{
      const start = source.indexOf(marker);
      if (start < 0) return "";
      const remainder = source.slice(start + marker.length);
      let raw = "";
      let escaped = false;
      for (const ch of remainder) {{
        if (escaped) {{
          raw += `\\${{ch}}`;
          escaped = false;
          continue;
        }}
        if (ch === "\\\\") {{
          escaped = true;
          continue;
        }}
        if (ch === "\"") break;
        raw += ch;
      }}
      try {{
        return JSON.parse(`"${{raw}}"`).trim();
      }} catch {{
        return raw.trim();
      }}
    }};
    const extractByMarkers = (source, markers) => pick(...markers.map((marker) => extractAfter(source, marker)));
    const viewCountFromHtml = extractByMarkers(html, [
      "\"viewCountText\":{{\"content\":\"",
      "\"viewCountText\":{{\"simpleText\":\"",
      "\"viewCountText\":\""
    ]);
    const joinedAtFromHtml = extractByMarkers(html, [
      "\"joinedDateText\":{{\"content\":\"",
      "\"joinedDateText\":{{\"simpleText\":\"",
      "\"joinedDateText\":\""
    ]);
    const regionFromHtml = extractByMarkers(html, [
      "\"country\":\"",
      "\"countryText\":{{\"content\":\"",
      "\"countryText\":{{\"simpleText\":\"",
      "\"location\":\""
    ]);
    const metricTexts = [
      ...queryAllText("yt-formatted-string"),
      ...queryAllText("#right-column yt-formatted-string"),
      ...queryAllText("#about-container yt-formatted-string"),
      ...queryAllText("span"),
      ...queryAllText("#right-column span"),
      ...queryAllText("#about-container span"),
      bodyText
    ];
    const payload = encodeURIComponent(JSON.stringify({{
      channelName: pick(
        read("meta[property='og:title']"),
        read("meta[name='title']"),
        read("meta[itemprop='name']"),
        text("yt-dynamic-text-view-model h1"),
        text("yt-formatted-string.ytd-channel-name"),
        text("#channel-name"),
        text("h1"),
        document.title || ""
      ),
      ogTitle: read("meta[property='og:title']"),
      metaTitle: read("meta[name='title']"),
      avatar: pick(
        read("meta[property='og:image']"),
        read("meta[name='twitter:image']"),
        document.querySelector("img[alt][src*='yt3.googleusercontent.com']")?.getAttribute("src")?.trim() || "",
        document.querySelector("img[src*='yt3.googleusercontent.com']")?.getAttribute("src")?.trim() || ""
      ),
      totalViewsRaw: pick(
        viewCountFromHtml,
        firstMatch(metricTexts, /[0-9][0-9,\\.\\s]*\\s+views/i)
      ),
      joinedAt: pick(
        joinedAtFromHtml,
        firstMatch(
          metricTexts,
          /(Joined\\s+[A-Za-z]{{3,9}}\\s+\\d{{1,2}},\\s+\\d{{4}}|加入日期[:：]?\\s*[^\\n]+|于\\s*\\d{{4}}年\\d{{1,2}}月\\d{{1,2}}日\\s*加入)/i
        )
      ),
      region: pick(
        regionFromHtml,
        text("#right-column yt-formatted-string:nth-of-type(4)"),
        text("#about-container yt-formatted-string:nth-of-type(4)"),
        read("meta[itemprop='region']")
      ),
      title: (document.title || "").trim(),
      url: location.href || null
    }}));
    history.replaceState(null, "", location.pathname + location.search + "#{}" + payload);
  }} catch (_) {{}}
}})();
"##,
            YOUTUBE_CHANNEL_WINDOW_HINT_PREFIX
        );
        let _ = window.eval(&script);
        tokio::time::sleep(Duration::from_millis(200)).await;
        if let Some(fallback) = parse_youtube_channel_hint_from_window(&window) {
            let _ = window.close();
            return Some(fallback);
        }
    }

    let fallback = parse_youtube_channel_hint_from_window(&window);
    let _ = window.close();
    fallback
}

/// 生成 YouTube 频道统计页链接。
pub(super) fn resolve_youtube_channel_metrics_url(url: &str) -> Option<String> {
    normalize_youtube_collection_url(url)
}

/// 生成 YouTube 频道 About 页链接。
pub(super) fn resolve_youtube_channel_about_url(url: &str) -> Option<String> {
    normalize_youtube_about_url(url)
}

/// 根据解析范围生成频道合集标题。
pub(super) fn build_youtube_channel_scope_title(
    channel_name: &str,
    scope: YoutubeChannelParseScope,
) -> String {
    match scope {
        YoutubeChannelParseScope::All => format!("{channel_name}频道全部视频"),
        YoutubeChannelParseScope::Videos => format!("{channel_name}频道全部单条视频"),
        YoutubeChannelParseScope::Shorts => format!("{channel_name}频道全部Shorts"),
        YoutubeChannelParseScope::Playlists => format!("{channel_name}频道全部播放列表"),
    }
}

/// 从指定标记后提取 JSON 字符串值。
pub(super) fn extract_json_string_after_preview(body: &str, marker: &str) -> Option<String> {
    let start = body.find(marker)? + marker.len();
    let remainder = body.get(start..)?;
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

    if raw.is_empty() {
        return None;
    }

    serde_json::from_str::<String>(&format!("\"{raw}\"")).ok()
}

/// 从 HTML 标签文本中提取指定属性值。
pub(super) fn extract_html_tag_attribute_preview<'a>(tag: &'a str, attribute: &str) -> Option<&'a str> {
    let lower = tag.to_ascii_lowercase();
    let pattern = format!("{}=", attribute.to_ascii_lowercase());
    let start = lower.find(&pattern)? + pattern.len();
    let remainder = tag.get(start..)?.trim_start();
    let first = remainder.chars().next()?;
    if first == '"' || first == '\'' {
        let end = remainder.get(1..)?.find(first)? + 1;
        return remainder.get(1..end);
    }

    let end = remainder
        .find(|ch: char| ch.is_ascii_whitespace() || ch == '>')
        .unwrap_or(remainder.len());
    remainder.get(..end)
}

/// 从指定 meta 标签中提取 content 内容。
pub(super) fn extract_html_meta_content_by_attr_preview(
    body: &str,
    attribute: &str,
    expected_value: &str,
) -> Option<String> {
    let expected = expected_value.trim().to_ascii_lowercase();
    let mut search_start = 0usize;

    while let Some(relative_start) = body.get(search_start..)?.find("<meta") {
        let tag_start = search_start + relative_start;
        let remainder = body.get(tag_start..)?;
        let tag_end = remainder.find('>')?;
        let tag = remainder.get(..=tag_end)?;

        let attr_value = extract_html_tag_attribute_preview(tag, attribute)
            .map(str::trim)
            .map(str::to_ascii_lowercase);
        if attr_value.as_deref() == Some(expected.as_str()) {
            if let Some(content) = extract_html_tag_attribute_preview(tag, "content")
                .map(str::trim)
                .filter(|value| !value.is_empty())
            {
                return Some(content.to_string());
            }
        }

        search_start = tag_start + tag_end + 1;
    }

    None
}

/// 从指定标记后提取完整的 JSON 对象文本。
pub(super) fn extract_json_object_after_preview(body: &str, marker: &str) -> Option<String> {
    let start = body.find(marker)? + marker.len();
    let remainder = body.get(start..)?;
    let mut chars = remainder.char_indices();
    let (first_index, first_char) = chars.find(|(_, ch)| !ch.is_ascii_whitespace())?;
    if first_char != '{' {
        return None;
    }

    let mut depth = 0usize;
    let mut in_string = false;
    let mut escaped = false;

    for (offset, ch) in remainder.get(first_index..)?.char_indices() {
        if in_string {
            if escaped {
                escaped = false;
                continue;
            }
            match ch {
                '\\' => escaped = true,
                '"' => in_string = false,
                _ => {}
            }
            continue;
        }

        match ch {
            '"' => in_string = true,
            '{' => depth += 1,
            '}' => {
                depth = depth.saturating_sub(1);
                if depth == 0 {
                    let end = first_index + offset + ch.len_utf8();
                    return remainder.get(first_index..end).map(ToString::to_string);
                }
            }
            _ => {}
        }
    }

    None
}

/// 规范化 YouTube 头像链接，补齐协议头。
pub(super) fn normalize_youtube_avatar_url_preview(value: &str) -> Option<String> {
    let trimmed = value.trim();
    if trimmed.is_empty() {
        return None;
    }

    Some(if trimmed.starts_with("//") {
        format!("https:{trimmed}")
    } else {
        trimmed.to_string()
    })
}

/// 将页面中的播放量或订阅数字符串解析为整数。
pub(super) fn parse_count_text_to_u64(value: &str) -> Option<u64> {
    let trimmed = value.trim();
    if trimmed.is_empty() {
        return None;
    }

    let normalized = trimmed.replace(',', "").replace('，', "");
    let first_num_start = normalized.find(|ch: char| ch.is_ascii_digit())?;
    let tail = &normalized[first_num_start..];
    let number_str = tail
        .chars()
        .take_while(|ch| ch.is_ascii_digit() || *ch == '.')
        .collect::<String>();
    let after_number = tail[number_str.len()..].trim_start();
    let number = number_str.parse::<f64>().ok()?;
    let multiplier = if after_number.starts_with('亿') {
        100_000_000f64
    } else if after_number.starts_with('万') {
        10_000f64
    } else {
        let mut chars = after_number.chars();
        let unit = chars.next().map(|ch| ch.to_ascii_lowercase());
        let next_is_alpha = chars.next().is_some_and(|ch| ch.is_ascii_alphabetic());
        if next_is_alpha {
            1f64
        } else {
            match unit {
                Some('b') => 1_000_000_000f64,
                Some('m') => 1_000_000f64,
                Some('k') => 1_000f64,
                _ => 1f64,
            }
        }
    };
    if !number.is_finite() || number < 0.0 {
        return None;
    }
    Some((number * multiplier).round() as u64)
}

/// 优先在局部 JSON 片段中提取字段，失败后再回退到全文搜索。
pub(super) fn extract_json_string_scoped_or_global_preview(
    scoped_body: &str,
    body: &str,
    markers: &[&str],
) -> Option<String> {
    markers
        .iter()
        .find_map(|marker| extract_json_string_after_preview(scoped_body, marker))
        .or_else(|| {
            markers
                .iter()
                .find_map(|marker| extract_json_string_after_preview(body, marker))
        })
}

/// 从 YouTube 频道 HTML 中提取兜底频道资料。
pub(super) fn extract_youtube_channel_html_fallback(body: &str) -> YoutubeChannelHtmlFallback {
    let channel_name = [
        extract_html_meta_content_by_attr_preview(body, "property", "og:title"),
        extract_html_meta_content_by_attr_preview(body, "name", "title"),
    ]
    .into_iter()
    .flatten()
    .chain(
        [
            "\"channelMetadataRenderer\":{\"title\":\"",
            "\"channelName\":\"",
            "\"title\":\"",
            "\"ownerChannelName\":\"",
            "\"ownerChannelName\":{\"runs\":[{\"text\":\"",
            "\"displayName\":\"",
        ]
        .into_iter()
        .filter_map(|marker| extract_json_string_after_preview(body, marker)),
    )
    .find(|value| !value.trim().is_empty())
    .filter(|value| !value.trim().is_empty())
    .filter(|value| {
        !matches!(
            value.trim(),
            "Home"
                | "Videos"
                | "Shorts"
                | "Playlists"
                | "Posts"
                | "Channels"
                | "About"
                | "主页"
                | "视频"
                | "播放列表"
                | "帖子"
                | "频道"
                | "简介"
        )
    })
    .filter(|value| !value.trim().ends_with(" - Videos"))
    .filter(|value| !value.trim().ends_with(" - Home"))
    .filter(|value| !value.trim().ends_with(" - Shorts"));
    let avatar = [
        "\"avatar\":{\"thumbnails\":[{\"url\":\"",
        "\"channelMetadataRenderer\":{\"avatar\":{\"thumbnails\":[{\"url\":\"",
        "\"avatar\":{\"thumbnails\":[{\"url\":\"https://",
        "\"image\":{\"thumbnails\":[{\"url\":\"",
    ]
    .into_iter()
    .find_map(|marker| extract_json_string_after_preview(body, marker))
    .and_then(|value| normalize_youtube_avatar_url_preview(&value));
    let about_scope = [
        "\"aboutChannelViewModel\":",
        "\"channelAboutFullMetadataRenderer\":",
    ]
    .into_iter()
    .find_map(|marker| extract_json_object_after_preview(body, marker));
    let scoped_body = about_scope.as_deref().unwrap_or(body);
    let total_views_markers = [
        "\"viewCountText\":{\"content\":\"",
        "\"viewCountText\":{\"simpleText\":\"",
        "\"viewCountText\":\"",
    ];
    let total_views_raw =
        extract_json_string_scoped_or_global_preview(scoped_body, body, &total_views_markers);
    let total_views = total_views_raw.as_deref().and_then(parse_count_text_to_u64);
    let joined_at_markers = [
        "\"joinedDateText\":{\"content\":\"",
        "\"joinedDateText\":{\"simpleText\":\"",
        "\"joinedDateText\":\"",
    ];
    let joined_at =
        extract_json_string_scoped_or_global_preview(scoped_body, body, &joined_at_markers)
            .and_then(|value| normalize_published_at_text(Some(&value)));
    let region_markers = [
        "\"country\":\"",
        "\"countryText\":{\"content\":\"",
        "\"countryText\":{\"simpleText\":\"",
        "\"location\":\"",
    ];
    let region = extract_json_string_scoped_or_global_preview(scoped_body, body, &region_markers);

    YoutubeChannelHtmlFallback {
        avatar,
        channel_name,
        region,
        total_views,
        total_views_raw,
        joined_at,
    }
}

/// 构建用于抓取 YouTube 页面信息的 HTTP 客户端。
pub(super) async fn build_youtube_http_client_async(
    request: &DownloadRequest,
) -> Result<reqwest::Client, String> {
    configure_http_client_builder(
        reqwest::Client::builder()
            .user_agent(BILI_USER_AGENT)
            .timeout(std::time::Duration::from_secs(10)),
        request,
    )
    .await?
    .build()
    .map_err(|err| format!("创建 YouTube 页面解析客户端失败: {err}"))
}

/// 直接抓取 YouTube 频道页面并解析 HTML 兜底资料。
pub(super) async fn fetch_youtube_channel_html_fallback_async(
    request: &DownloadRequest,
    url: &str,
) -> Result<YoutubeChannelHtmlFallback, String> {
    let client = build_youtube_http_client_async(request).await?;
    let response = client
        .get(url)
        .header(
            reqwest::header::ACCEPT_LANGUAGE,
            "en-US,en;q=0.9,zh-CN;q=0.8",
        )
        .send()
        .await
        .map_err(|err| format!("获取 YouTube 页面失败: {err}"))?;
    let body = response
        .text()
        .await
        .map_err(|err| format!("读取 YouTube 页面失败: {err}"))?;
    Ok(extract_youtube_channel_html_fallback(&body))
}

/// 合并频道详情结果与合集结果，尽量补全频道资料。
pub(super) fn merge_youtube_channel_profile_info(
    profile_info: &VideoInfo,
    collection_info: &VideoInfo,
) -> VideoInfo {
    let mut merged = profile_info.clone();
    merged.title = merged.title.or_else(|| collection_info.title.clone());
    merged.uploader = merged.uploader.or_else(|| collection_info.uploader.clone());
    merged.channel = merged.channel.or_else(|| collection_info.channel.clone());
    merged.uploader_uid = merged
        .uploader_uid
        .or_else(|| collection_info.uploader_uid.clone());
    merged.channel_id = merged
        .channel_id
        .or_else(|| collection_info.channel_id.clone());
    merged.upload_date = merged
        .upload_date
        .or_else(|| collection_info.upload_date.clone());
    merged.release_date = merged
        .release_date
        .or_else(|| collection_info.release_date.clone());
    merged.thumbnail = merged
        .thumbnail
        .or_else(|| collection_info.thumbnail.clone());
    merged.thumbnails = merged
        .thumbnails
        .clone()
        .or_else(|| collection_info.thumbnails.clone());
    merged.view_count = merged.view_count.or(collection_info.view_count);
    merged.channel_follower_count = merged
        .channel_follower_count
        .or(collection_info.channel_follower_count);
    merged.uploader_follower_count = merged
        .uploader_follower_count
        .or(collection_info.uploader_follower_count);
    merged.channel_creation_date = merged
        .channel_creation_date
        .or_else(|| collection_info.channel_creation_date.clone());
    merged.modified_date = merged
        .modified_date
        .or_else(|| collection_info.modified_date.clone());
    merged.playlist_count = merged.playlist_count.or(collection_info.playlist_count);
    merged.n_entries = merged.n_entries.or(collection_info.n_entries);
    merged
}

/// 在指定会话中获取 YouTube 频道主页资料。
pub(super) async fn fetch_youtube_channel_profile_info_for_target_url_for_session(
    store: &DownloadStore,
    session_id: &str,
    request: &DownloadRequest,
    target_url: &str,
) -> Result<VideoInfo, String> {
    if let Err(err) = ensure_youtube_po_token_provider_for_request(request, target_url).await {
        eprintln!("[pot-provider] 预览前启动失败，已降级继续执行: {err}");
    }

    let mut command = Command::new(resolve_yt_dlp_command());
    configure_background_command(&mut command);
    configure_yt_dlp_command(&mut command);
    command
        .arg("--dump-single-json")
        .arg("--yes-playlist")
        .arg("--playlist-end")
        .arg("1")
        .arg("--no-warnings")
        .arg("--skip-download")
        .arg("--encoding")
        .arg("utf-8");

    append_proxy_args(&mut command, request, "--proxy");
    append_youtube_collection_pacing_args(&mut command, target_url, request);

    let _used_cookie_paths = append_yt_dlp_cookie_args(&mut command, request).await;

    if let Some(extra_args) = request.extra_args.as_deref() {
        for arg in split_shell_like(extra_args) {
            command.arg(arg);
        }
    }

    let output = run_preview_command_with_output_async(
        store,
        session_id,
        {
            command.arg(target_url);
            command
        },
        "获取 YouTube 频道资料失败",
        "等待 YouTube 频道资料失败",
    )
    .await?;

    if !output.status.success() {
        let error = String::from_utf8_lossy(&output.stderr).trim().to_string();
        return Err(if error.is_empty() {
            "获取 YouTube 频道资料失败".to_string()
        } else {
            format!("获取 YouTube 频道资料失败: {error}")
        });
    }

    serde_json::from_slice::<VideoInfo>(&output.stdout)
        .map_err(|err| format!("解析 YouTube 频道资料失败: {err}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extract_youtube_channel_html_fallback_prefers_og_title_for_channel_name() {
        let body = r#"
<!doctype html>
<html>
  <head>
    <meta property="og:title" content="小小白到此一吃">
    <meta name="title" content="小小白到此一吃">
    <script>
      var ytInitialData = {"title":"Videos","displayName":"错误频道名"};
    </script>
  </head>
</html>
"#;

        let fallback = extract_youtube_channel_html_fallback(body);

        assert_eq!(fallback.channel_name.as_deref(), Some("小小白到此一吃"));
    }

    #[test]
    fn extract_youtube_channel_html_fallback_reads_og_title_when_meta_attribute_order_varies() {
        let body = r#"
<!doctype html>
<html>
  <head>
    <meta content='真实频道名' property='og:title'>
    <meta content='备用标题' name='title'>
    <script>
      var ytInitialData = {"title":"rollrolltravel","channelName":"rollrolltravel"};
    </script>
  </head>
</html>
"#;

        let fallback = extract_youtube_channel_html_fallback(body);

        assert_eq!(fallback.channel_name.as_deref(), Some("真实频道名"));
    }

    #[test]
    fn pick_preferred_youtube_channel_html_fallback_prefers_display_name_over_handle_like_name() {
        let handle_like = YoutubeChannelHtmlFallback {
            channel_name: Some("rollrolltravel".to_string()),
            ..YoutubeChannelHtmlFallback::default()
        };
        let display_name = YoutubeChannelHtmlFallback {
            channel_name: Some("小小白到此一吃".to_string()),
            ..YoutubeChannelHtmlFallback::default()
        };
        let fallbacks = vec![handle_like, display_name];

        let picked = pick_preferred_youtube_channel_html_fallback(&fallbacks)
            .and_then(|fallback| fallback.channel_name.as_deref());

        assert_eq!(picked, Some("小小白到此一吃"));
    }

    #[test]
    fn youtube_channel_dedupe_key_and_count_helpers() {
        assert_eq!(
            youtube_channel_video_dedupe_key("https://www.youtube.com/watch?v=dQw4w9WgXcQ&t=5s"),
            youtube_channel_video_dedupe_key("https://youtu.be/dQw4w9WgXcQ")
        );
        assert_eq!(
            youtube_channel_video_dedupe_key("https://www.youtube.com/shorts/dQw4w9WgXcQ"),
            youtube_channel_video_dedupe_key("https://www.youtube.com/live/dQw4w9WgXcQ")
        );
        assert_eq!(parse_count_text_to_u64("1,234"), Some(1234));
        assert_eq!(parse_count_text_to_u64("2.5万"), Some(25_000));
        assert_eq!(parse_count_text_to_u64("播放量：2.5万"), Some(25_000));
        assert_eq!(parse_count_text_to_u64("1.2M views"), Some(1_200_000));
        assert_eq!(parse_count_text_to_u64("3.4K"), Some(3_400));
        assert_eq!(parse_count_text_to_u64("10 minutes"), Some(10));
        assert!(format_hero_count_value(Some(12_345)).len() > 0);
        assert!(is_handle_like_youtube_channel_name("@OpenAI"));
    }
}

/// 提取 YouTube 链接对应的去重键（优先使用视频 ID，统一 watch?v=、/shorts/、/live/、youtu.be/）。
pub(super) fn youtube_channel_video_dedupe_key(url: &str) -> String {
    let trimmed = url.trim();
    if trimmed.is_empty() {
        return String::new();
    }
    if let Ok(parsed) = reqwest::Url::parse(trimmed) {
        for (key, value) in parsed.query_pairs() {
            if (key == "v" || key == "vi") && !value.trim().is_empty() {
                return format!("yt:{}", value.trim());
            }
        }
        let host = parsed.host_str().unwrap_or_default().to_ascii_lowercase();
        let segments: Vec<&str> = parsed
            .path_segments()
            .map(|items| items.filter(|s| !s.trim().is_empty()).collect())
            .unwrap_or_default();
        if host == "youtu.be" {
            if let Some(id) = segments.first().copied() {
                return format!("yt:{id}");
            }
        }
        if segments.len() >= 2 && matches!(segments[0], "shorts" | "embed" | "live") {
            return format!("yt:{}", segments[1]);
        }
    }
    trimmed.to_string()
}

/// 解析 YouTube 频道：将普通视频、Shorts 与各播放列表条目按节奏拉取、按视频 ID 去重并流式推送。
pub(super) async fn stream_youtube_channel_grouped_entries(
    app: &AppHandle,
    store: &DownloadStore,
    session_id: &str,
    request: &DownloadRequest,
) -> Result<(), String> {
    let parse_scope = resolve_youtube_channel_parse_scope(request);
    let videos_url = normalize_youtube_collection_url(&request.url)
        .ok_or_else(|| "未能解析 YouTube 频道视频页链接".to_string())?;
    let playlists_url = normalize_youtube_playlists_url(&request.url)
        .ok_or_else(|| "未能解析 YouTube 频道播放列表页链接".to_string())?;
    let shorts_url = normalize_youtube_shorts_url(&request.url)
        .ok_or_else(|| "未能解析 YouTube 频道 Shorts 页链接".to_string())?;

    let pacing_mode = request
        .youtube_collection_request_pacing_mode
        .as_deref()
        .unwrap_or("steady");

    let fetch_videos = || async {
        if !matches!(
            parse_scope,
            YoutubeChannelParseScope::All | YoutubeChannelParseScope::Videos
        ) {
            return Ok(Vec::new());
        }
        match fetch_collection_info_for_target_url_for_session(
            store,
            session_id,
            request,
            &videos_url,
        )
        .await
        {
            Ok(videos_info) => {
                resolve_collection_entries_for_target_url(request, &videos_info, &videos_url).await
            }
            Err(error) if is_missing_youtube_channel_tab_error(&error, "videos") => {
                if matches!(parse_scope, YoutubeChannelParseScope::Videos) {
                    Err("该频道没有视频标签页".to_string())
                } else {
                    Ok(Vec::new())
                }
            }
            Err(error) => Err(error),
        }
    };
    let fetch_playlists = || async {
        if !matches!(
            parse_scope,
            YoutubeChannelParseScope::All | YoutubeChannelParseScope::Playlists
        ) {
            return Ok(Vec::new());
        }
        match fetch_collection_info_for_target_url_for_session(
            store,
            session_id,
            request,
            &playlists_url,
        )
        .await
        {
            Ok(playlists_info) => {
                resolve_collection_entries_for_target_url(request, &playlists_info, &playlists_url)
                    .await
            }
            Err(error) if is_missing_youtube_channel_tab_error(&error, "playlists") => {
                Ok(Vec::new())
            }
            Err(error) => Err(error),
        }
    };
    let fetch_shorts = || async {
        if !matches!(
            parse_scope,
            YoutubeChannelParseScope::All | YoutubeChannelParseScope::Shorts
        ) {
            return Ok(Vec::new());
        }
        match fetch_collection_info_for_target_url_for_session(
            store,
            session_id,
            request,
            &shorts_url,
        )
        .await
        {
            Ok(shorts_info) => {
                resolve_collection_entries_for_target_url(request, &shorts_info, &shorts_url).await
            }
            Err(error) if is_missing_youtube_channel_tab_error(&error, "shorts") => Ok(Vec::new()),
            Err(error) => Err(error),
        }
    };

    let (video_res, playlist_res, shorts_res) = if matches!(parse_scope, YoutubeChannelParseScope::All) {
        match pacing_mode {
            "steady" => {
                let v = fetch_videos().await;
                if let Some(action) = take_control_action(store, session_id).await? {
                    if action == "cancelled" {
                        return Err("解析已取消".to_string());
                    }
                }
                tokio::time::sleep(Duration::from_millis(400)).await;
                let p = fetch_playlists().await;
                if let Some(action) = take_control_action(store, session_id).await? {
                    if action == "cancelled" {
                        return Err("解析已取消".to_string());
                    }
                }
                tokio::time::sleep(Duration::from_millis(400)).await;
                let s = fetch_shorts().await;
                (v, p, s)
            }
            "balanced" => {
                let (v, p) = tokio::join!(fetch_videos(), fetch_playlists());
                if let Some(action) = take_control_action(store, session_id).await? {
                    if action == "cancelled" {
                        return Err("解析已取消".to_string());
                    }
                }
                tokio::time::sleep(Duration::from_millis(250)).await;
                let s = fetch_shorts().await;
                (v, p, s)
            }
            _ => tokio::join!(fetch_videos(), fetch_playlists(), fetch_shorts()),
        }
    } else {
        tokio::join!(fetch_videos(), fetch_playlists(), fetch_shorts())
    };

    let mut first_tab_error: Option<String> = None;
    let mut unwrap_tab = |res: Result<Vec<PlaylistEntry>, String>| -> Result<Vec<PlaylistEntry>, String> {
        match res {
            Ok(items) => Ok(items),
            Err(error) if error.contains("解析已取消") => Err("解析已取消".to_string()),
            Err(error) => {
                if matches!(parse_scope, YoutubeChannelParseScope::All) {
                    if first_tab_error.is_none() {
                        first_tab_error = Some(error);
                    }
                    Ok(Vec::new())
                } else {
                    Err(error)
                }
            }
        }
    };

    let video_entries = unwrap_tab(video_res)?;
    let playlist_entries = unwrap_tab(playlist_res)?;
    let shorts_entries = unwrap_tab(shorts_res)?;

    let mut emitted_total = 0usize;
    let mut playlist_video_keys = HashSet::<String>::new();
    let mut shorts_video_keys = HashSet::<String>::new();
    let mut seen_ordinary_keys = HashSet::<String>::new();

    // 1) 优先流式推送 Shorts，减少大频道等待空白期。
    for entry in shorts_entries {
        if let Some(action) = take_control_action(store, session_id).await? {
            if action == "cancelled" {
                return Err("解析已取消".to_string());
            }
        }
        let selected = build_selected_entry_from_playlist_entry_with_collection_title(
            &entry,
            Some("Shorts".to_string()),
        );
        if selected.url.is_empty() {
            continue;
        }
        let key = youtube_channel_video_dedupe_key(&selected.url);
        if !shorts_video_keys.insert(key) {
            continue;
        }
        emitted_total += 1;
        let _ = app.emit(
            "collection://entry",
            CollectionEntryPayload {
                session_id: session_id.to_string(),
                url: selected.url.clone(),
                entry: selected,
            },
        );
    }

    // 2) 分批展开播放列表，每完成一批立即流式推送条目。
    let total_playlists = playlist_entries.len();
    let mut expanded_playlists = 0usize;
    let (playlist_chunk_size, playlist_batch_delay_ms) = match pacing_mode {
        "burst" => (3usize, 0u64),
        "balanced" => (2usize, 300u64),
        _ => (1usize, 600u64),
    };

    for playlist_batch in playlist_entries.chunks(playlist_chunk_size) {
        if let Some(action) = take_control_action(store, session_id).await? {
            if action == "cancelled" {
                return Err("解析已取消".to_string());
            }
        }

        let batch_results = match playlist_batch {
            [first] => {
                vec![expand_youtube_playlist_entry_async(store, session_id, request, first).await]
            }
            [first, second] => {
                let (first_result, second_result) = tokio::join!(
                    expand_youtube_playlist_entry_async(store, session_id, request, first),
                    expand_youtube_playlist_entry_async(store, session_id, request, second)
                );
                vec![first_result, second_result]
            }
            [first, second, third] => {
                let (first_result, second_result, third_result) = tokio::join!(
                    expand_youtube_playlist_entry_async(store, session_id, request, first),
                    expand_youtube_playlist_entry_async(store, session_id, request, second),
                    expand_youtube_playlist_entry_async(store, session_id, request, third)
                );
                vec![first_result, second_result, third_result]
            }
            _ => Vec::new(),
        };

        for result in batch_results {
            expanded_playlists += 1;
            match result {
                Ok(items) => {
                    let mut seen_in_playlist = HashSet::<String>::new();
                    for selected in items {
                        if selected.url.is_empty() {
                            continue;
                        }
                        let key = youtube_channel_video_dedupe_key(&selected.url);
                        if !seen_in_playlist.insert(key.clone()) {
                            continue;
                        }
                        playlist_video_keys.insert(key);
                        emitted_total += 1;
                        let _ = app.emit(
                            "collection://entry",
                            CollectionEntryPayload {
                                session_id: session_id.to_string(),
                                url: selected.url.clone(),
                                entry: selected,
                            },
                        );
                    }
                }
                Err(error) if error.contains("解析已取消") => {
                    return Err("解析已取消".to_string());
                }
                Err(_) => {
                    // 单个播放列表可能是私密/会员专属/已删除或临时超时，跳过该列表以免打断整个频道解析。
                }
            }
        }

        if total_playlists > 0 {
            let estimated_total = emitted_total.saturating_add(video_entries.len());
            let _ = app.emit(
                "collection://progress",
                CollectionProgressPayload {
                    session_id: session_id.to_string(),
                    current: emitted_total,
                    total: estimated_total.max(emitted_total).max(1),
                    progress: ((expanded_playlists as f64) / (total_playlists as f64) * 75.0)
                        .min(75.0),
                    message: format!(
                        "正在展开频道播放列表 ({expanded_playlists}/{total_playlists}) · 已获取 {emitted_total} 个视频"
                    ),
                },
            );
        }

        if playlist_batch_delay_ms > 0 && expanded_playlists < total_playlists {
            tokio::time::sleep(Duration::from_millis(playlist_batch_delay_ms)).await;
        }
    }

    // 3) 按视频 ID 过滤已在播放列表或 Shorts 中出现的条目，再流式推送普通视频。
    let ordinary_entries = video_entries
        .into_iter()
        .map(|entry| build_selected_entry_from_playlist_entry_with_collection_title(&entry, None))
        .filter(|entry| {
            if entry.url.is_empty() {
                return false;
            }
            let key = youtube_channel_video_dedupe_key(&entry.url);
            !playlist_video_keys.contains(&key)
                && !shorts_video_keys.contains(&key)
                && seen_ordinary_keys.insert(key)
        })
        .collect::<Vec<_>>();

    let final_total = emitted_total.saturating_add(ordinary_entries.len());
    for entry in ordinary_entries {
        if let Some(action) = take_control_action(store, session_id).await? {
            if action == "cancelled" {
                return Err("解析已取消".to_string());
            }
        }
        emitted_total += 1;
        let _ = app.emit(
            "collection://entry",
            CollectionEntryPayload {
                session_id: session_id.to_string(),
                url: entry.url.clone(),
                entry,
            },
        );
        let _ = app.emit(
            "collection://progress",
            CollectionProgressPayload {
                session_id: session_id.to_string(),
                current: emitted_total,
                total: final_total.max(emitted_total),
                progress: ((emitted_total as f64) / (final_total.max(1) as f64) * 100.0)
                    .min(100.0),
                message: format!("当前已解析数量: {emitted_total}/{final_total}"),
            },
        );
    }

    if emitted_total == 0 {
        return Err(first_tab_error.unwrap_or_else(|| "未找到合集视频条目".to_string()));
    }

    let _ = app.emit(
        "collection://done",
        CollectionDonePayload {
            session_id: session_id.to_string(),
            total: emitted_total,
        },
    );

    Ok(())
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
/// 标识当前 YouTube 频道解析要覆盖的内容范围。
pub(super) enum YoutubeChannelParseScope {
    All,
    Videos,
    Shorts,
    Playlists,
}

/// 根据请求参数判断当前 YouTube 频道解析范围。
pub(super) fn resolve_youtube_channel_parse_scope(request: &DownloadRequest) -> YoutubeChannelParseScope {
    match request
        .youtube_channel_parse_scope
        .as_deref()
        .map(str::trim)
        .unwrap_or_default()
    {
        "videos" => YoutubeChannelParseScope::Videos,
        "shorts" => YoutubeChannelParseScope::Shorts,
        "playlists" => YoutubeChannelParseScope::Playlists,
        _ => YoutubeChannelParseScope::All,
    }
}

/// 针对频道播放列表条目补拉详情，完善标题与封面等信息。
pub(super) async fn expand_youtube_playlist_entry_async(
    store: &DownloadStore,
    session_id: &str,
    request: &DownloadRequest,
    playlist_entry: &PlaylistEntry,
) -> Result<Vec<SelectedEntry>, String> {
    let playlist_url = resolve_youtube_playlist_url(playlist_entry);
    if playlist_url.is_empty() {
        return Ok(Vec::new());
    }

    let playlist_info =
        fetch_collection_info_for_target_url_for_session(store, session_id, request, &playlist_url)
            .await?;
    let playlist_title = playlist_info
        .title
        .clone()
        .or_else(|| playlist_entry.title.clone());
    let playlist_items =
        resolve_collection_entries_for_target_url(request, &playlist_info, &playlist_url).await?;

    Ok(playlist_items
        .into_iter()
        .map(|item| {
            build_selected_entry_from_playlist_entry_with_collection_title(
                &item,
                playlist_title.clone(),
            )
        })
        .filter(|selected| !selected.url.is_empty())
        .collect::<Vec<_>>())
}

/// 判断当前错误是否属于频道缺少某个标签页的可忽略情况。
pub(super) fn is_missing_youtube_channel_tab_error(message: &str, tab_name: &str) -> bool {
    let normalized = message.trim().to_ascii_lowercase();
    normalized.contains("this channel does not have")
        && normalized.contains(tab_name)
        && normalized.contains("tab")
}
