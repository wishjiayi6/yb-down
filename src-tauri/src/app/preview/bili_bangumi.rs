use std::collections::HashSet;

use crate::app::models::{DownloadRequest, PreviewSeed};
use crate::app::{resolve_bili_cookie_header_async, BILI_USER_AGENT};
use super::{
    build_bilibili_http_client_async, debug_log_bilibili_bangumi, is_bilibili_bangumi_url,
    parse_bilibili_playurl_data, parse_json_string, parse_json_u64, read_bilibili_json_response,
    resolve_bilibili_bangumi_collection_published_at, with_request_url, BiliBangumiEpisode,
    BiliBangumiKind, BiliBangumiLocator, BiliBangumiSeasonData, BiliPlayurlData, BiliViewData,
    BiliViewOwner, BiliViewPage, BiliViewStat, BILI_PGC_PLAYURL_API, BILI_PGC_VIEW_SEASON_API,
    BILI_PUGV_PLAYURL_API, BILI_PUGV_VIEW_SEASON_API,
};

/// 从番剧或课程链接中提取季 ID 与剧集 ID。
pub(super) fn extract_bilibili_bangumi_locator(url: &str) -> Option<BiliBangumiLocator> {
    if !is_bilibili_bangumi_url(url) {
        return None;
    }

    let trimmed = url.trim();
    let lower = trimmed.to_ascii_lowercase();
    let parse_numeric_suffix = |marker: &str| {
        lower.find(marker).and_then(|index| {
            let suffix = &trimmed[index + marker.len()..];
            suffix
                .split(['?', '#', '/', '&'])
                .next()
                .map(str::trim)
                .filter(|value| !value.is_empty())?
                .parse::<u64>()
                .ok()
        })
    };

    let ep_id = parse_numeric_suffix("/bangumi/play/ep");
    let season_id = parse_numeric_suffix("/bangumi/play/ss");
    if ep_id.is_some() || season_id.is_some() {
        return Some(BiliBangumiLocator {
            kind: BiliBangumiKind::Bangumi,
            ep_id,
            season_id,
        });
    }

    let ep_id = parse_numeric_suffix("/cheese/play/ep");
    let season_id = parse_numeric_suffix("/cheese/play/ss");
    (ep_id.is_some() || season_id.is_some()).then_some(BiliBangumiLocator {
        kind: BiliBangumiKind::Cheese,
        ep_id,
        season_id,
    })
}

/// 统一提取番剧剧集标题，兼容不同字段命名。
pub(super) fn normalize_bilibili_bangumi_episode_title(value: &serde_json::Value) -> Option<String> {
    parse_json_string(value.get("show_title"))
        .or_else(|| parse_json_string(value.get("long_title")))
        .or_else(|| parse_json_string(value.get("title")))
}

/// 规范化 B 站访问状态文案，输出统一标签。
pub(super) fn normalize_bilibili_access_status_label(value: &str) -> Option<String> {
    let normalized = value.trim();
    if normalized.is_empty() {
        return None;
    }

    if normalized.contains("充电") {
        return Some("充电专属".to_string());
    }
    if normalized.contains("免费") {
        return Some("免费视频".to_string());
    }
    if normalized.contains("试看") || normalized.contains("预览") {
        return Some("试看".to_string());
    }
    if normalized.contains("付费") || normalized.contains("购买") || normalized.contains("单点")
    {
        return Some("付费".to_string());
    }
    if normalized.contains("会员") || normalized.contains("大会员") || normalized.contains("VIP")
    {
        return Some("会员专享".to_string());
    }

    None
}

/// 判断 JSON 字段是否可视为真值。
pub(super) fn json_truthy(value: Option<&serde_json::Value>) -> bool {
    match value {
        Some(serde_json::Value::Bool(flag)) => *flag,
        Some(serde_json::Value::Number(number)) => number.as_i64().unwrap_or_default() != 0,
        Some(serde_json::Value::String(text)) => {
            let normalized = text.trim().to_ascii_lowercase();
            matches!(normalized.as_str(), "1" | "true" | "yes")
        }
        _ => false,
    }
}

/// 从通用番剧字段中解析访问状态标签。
pub(super) fn parse_bilibili_access_status_label_from_value(value: &serde_json::Value) -> Option<String> {
    let text_candidates = [
        value.get("badge"),
        value.get("badge_text"),
        value.get("label"),
        value.get("label_text"),
        value.get("status_text"),
        value.get("badge_info").and_then(|item| item.get("text")),
        value.get("badge_info").and_then(|item| item.get("title")),
        value.get("badge_info").and_then(|item| item.get("label")),
    ];
    for candidate in text_candidates.into_iter().flatten() {
        if let Some(label) = candidate
            .as_str()
            .and_then(normalize_bilibili_access_status_label)
        {
            return Some(label);
        }
    }

    if json_truthy(value.get("is_charging_arc"))
        || json_truthy(value.get("is_upower_exclusive"))
        || parse_json_u64(value.get("elec_arc_type")).is_some_and(|v| v > 0)
        || value
            .get("rights")
            .is_some_and(|rights| json_truthy(rights.get("is_upower_exclusive")))
    {
        return Some("充电专属".to_string());
    }

    if json_truthy(value.get("is_preview"))
        || json_truthy(value.get("allow_preview"))
        || json_truthy(value.get("watch_preview"))
    {
        return Some("试看".to_string());
    }

    if json_truthy(value.get("is_free"))
        || json_truthy(value.get("free_watch"))
        || json_truthy(value.get("allow_free_watch"))
    {
        return Some("免费视频".to_string());
    }

    if json_truthy(value.get("need_pay"))
        || json_truthy(value.get("is_pay"))
        || json_truthy(value.get("paid"))
        || json_truthy(value.get("allow_ticket"))
    {
        return Some("付费".to_string());
    }

    if json_truthy(value.get("need_vip"))
        || json_truthy(value.get("vip_only"))
        || json_truthy(value.get("for_vip"))
        || json_truthy(value.get("is_vip"))
    {
        return Some("会员专享".to_string());
    }

    None
}

/// 针对 B 站课堂课程补充解析访问状态标签。
pub(super) fn parse_bilibili_cheese_access_status_label(value: &serde_json::Value) -> Option<String> {
    if let Some(label) = parse_bilibili_access_status_label_from_value(value) {
        return Some(label);
    }

    let has_locked_flag = json_truthy(value.get("is_locked"))
        || json_truthy(value.get("locked"))
        || json_truthy(value.get("lock"))
        || json_truthy(value.get("need_pay"))
        || json_truthy(value.get("need_vip"))
        || json_truthy(value.get("is_forbid"))
        || json_truthy(value.get("forbid"))
        || json_truthy(value.get("is_need_pay"));
    if has_locked_flag {
        return Some("付费".to_string());
    }

    let cannot_view = matches!(value.get("can_view"), Some(serde_json::Value::Bool(false)))
        || matches!(value.get("can_play"), Some(serde_json::Value::Bool(false)))
        || matches!(value.get("playable"), Some(serde_json::Value::Bool(false)))
        || matches!(value.get("viewable"), Some(serde_json::Value::Bool(false)))
        || matches!(value.get("is_buy"), Some(serde_json::Value::Bool(false)))
        || matches!(value.get("is_paid"), Some(serde_json::Value::Bool(false)))
        || matches!(value.get("is_free"), Some(serde_json::Value::Bool(false)));
    let is_preview = json_truthy(value.get("is_preview"))
        || json_truthy(value.get("allow_preview"))
        || json_truthy(value.get("watch_preview"));
    if cannot_view && !is_preview {
        return Some("付费".to_string());
    }

    if let Some(status) = value.get("status").and_then(serde_json::Value::as_i64) {
        if status < 0 {
            return Some("付费".to_string());
        }
    }
    if let Some(status) = value.get("ep_status").and_then(serde_json::Value::as_i64) {
        if status < 0 {
            return Some("付费".to_string());
        }
    }

    None
}

/// 将原始 JSON 剧集对象解析为统一的番剧剧集结构。
pub(super) fn parse_bilibili_bangumi_episode(value: &serde_json::Value) -> Option<BiliBangumiEpisode> {
    let ep_id = parse_json_u64(value.get("ep_id").or_else(|| value.get("id")))?;
    Some(BiliBangumiEpisode {
        ep_id,
        aid: parse_json_u64(value.get("aid")),
        bvid: parse_json_string(value.get("bvid")),
        cid: parse_json_u64(value.get("cid")),
        title: normalize_bilibili_bangumi_episode_title(value),
        section_title: None,
        cover: parse_json_string(value.get("cover")),
        duration: parse_json_u64(value.get("duration")).map(|value| (value / 1000).max(1)),
        pub_time: parse_json_u64(value.get("pub_time")),
        access_status_label: parse_bilibili_access_status_label_from_value(value),
    })
}

/// 按链接类型解析番剧或课程季数据。
pub(super) fn parse_bilibili_bangumi_season_data(
    result: &serde_json::Value,
    locator: &BiliBangumiLocator,
) -> Option<BiliBangumiSeasonData> {
    match locator.kind {
        BiliBangumiKind::Bangumi => parse_bilibili_pgc_season_data(result, locator),
        BiliBangumiKind::Cheese => parse_bilibili_cheese_season_data(result, locator),
    }
}

/// 解析番剧季接口返回的数据。
pub(super) fn parse_bilibili_pgc_season_data(
    result: &serde_json::Value,
    locator: &BiliBangumiLocator,
) -> Option<BiliBangumiSeasonData> {
    let mut seen = HashSet::<u64>::new();
    let mut episodes = Vec::<BiliBangumiEpisode>::new();
    let mut push_episodes = |values: Option<&Vec<serde_json::Value>>| {
        for value in values.into_iter().flatten() {
            let Some(episode) = parse_bilibili_bangumi_episode(value) else {
                continue;
            };
            if episode.cid.is_none()
                || (episode.bvid.as_deref().is_none() && episode.aid.is_none())
            {
                continue;
            }
            if seen.insert(episode.ep_id) {
                episodes.push(episode);
            }
        }
    };

    push_episodes(result.get("episodes").and_then(serde_json::Value::as_array));
    if let Some(sections) = result.get("section").and_then(serde_json::Value::as_array) {
        for section in sections {
            push_episodes(
                section
                    .get("episodes")
                    .and_then(serde_json::Value::as_array),
            );
        }
    }

    for episode in &mut episodes {
        if episode
            .access_status_label
            .as_deref()
            .map(str::trim)
            .unwrap_or_default()
            .is_empty()
        {
            episode.access_status_label = Some("免费视频".to_string());
        }
    }

    if episodes.is_empty() {
        return None;
    }

    Some(BiliBangumiSeasonData {
        kind: BiliBangumiKind::Bangumi,
        season_id: locator
            .season_id
            .or_else(|| parse_json_u64(result.get("season_id"))),
        title: parse_json_string(result.get("season_title"))
            .or_else(|| parse_json_string(result.get("title"))),
        series_title: result
            .get("series")
            .and_then(|value| parse_json_string(value.get("series_title"))),
        category: parse_json_string(result.get("season_type_name"))
            .or_else(|| parse_json_string(result.get("share_sub_title"))),
        cover: parse_json_string(result.get("cover")),
        view_count: result
            .get("stat")
            .and_then(|value| parse_json_u64(value.get("views").or_else(|| value.get("view")))),
        uploader: result
            .get("up_info")
            .and_then(|value| parse_json_string(value.get("uname"))),
        uploader_uid: result
            .get("up_info")
            .and_then(|value| parse_json_u64(value.get("mid")).map(|value| value.to_string())),
        published_at: result
            .get("publish")
            .and_then(|value| parse_json_u64(value.get("pub_time"))),
        current_ep_id: locator
            .ep_id
            .or_else(|| parse_json_u64(result.get("current_ep_id"))),
        episodes,
    })
}

/// 解析 B 站课堂课程季接口返回的数据。
pub(super) fn parse_bilibili_cheese_season_data(
    result: &serde_json::Value,
    locator: &BiliBangumiLocator,
) -> Option<BiliBangumiSeasonData> {
    let mut seen = HashSet::<u64>::new();
    let mut episodes = Vec::<BiliBangumiEpisode>::new();

    let mut push_cheese_episodes =
        |items: &[serde_json::Value], section_title: Option<String>| {
            for value in items {
                let Some(ep_id) = parse_json_u64(value.get("id").or_else(|| value.get("ep_id")))
                else {
                    continue;
                };
                let episode = BiliBangumiEpisode {
                    ep_id,
                    aid: parse_json_u64(value.get("aid")),
                    bvid: parse_json_string(value.get("bvid")),
                    cid: parse_json_u64(value.get("cid")),
                    title: parse_json_string(value.get("title"))
                        .or_else(|| parse_json_string(value.get("subtitle"))),
                    section_title: section_title.clone(),
                    cover: parse_json_string(value.get("cover")),
                    duration: parse_json_u64(value.get("duration")),
                    pub_time: parse_json_u64(value.get("release_date")),
                    access_status_label: parse_bilibili_cheese_access_status_label(value),
                };
                if episode.cid.is_none() || episode.aid.is_none() {
                    continue;
                }
                if seen.insert(episode.ep_id) {
                    episodes.push(episode);
                }
            }
        };

    if let Some(sections) = result.get("sections").and_then(serde_json::Value::as_array) {
        for section in sections {
            let section_title = parse_json_string(section.get("title"));
            let Some(items) = section
                .get("episodes")
                .and_then(serde_json::Value::as_array)
            else {
                continue;
            };
            push_cheese_episodes(items, section_title);
        }
    }

    if let Some(top_episodes) = result.get("episodes").and_then(serde_json::Value::as_array) {
        push_cheese_episodes(top_episodes, None);
    }

    if episodes.is_empty() {
        return None;
    }

    Some(BiliBangumiSeasonData {
        kind: BiliBangumiKind::Cheese,
        season_id: locator
            .season_id
            .or_else(|| parse_json_u64(result.get("season_id")))
            .or_else(|| parse_json_u64(result.get("id"))),
        title: parse_json_string(result.get("title")),
        series_title: parse_json_string(result.get("title")),
        category: parse_json_string(result.get("subtitle")).or_else(|| {
            result
                .get("styles")
                .and_then(serde_json::Value::as_array)
                .and_then(|values| {
                    values.iter().find_map(|value| {
                        value
                            .as_str()
                            .map(str::trim)
                            .filter(|item| !item.is_empty())
                            .map(str::to_string)
                    })
                })
        }),
        cover: parse_json_string(result.get("cover")),
        view_count: None,
        uploader: result
            .get("up_info")
            .and_then(|value| parse_json_string(value.get("uname"))),
        uploader_uid: result
            .get("up_info")
            .and_then(|value| parse_json_u64(value.get("mid")).map(|value| value.to_string())),
        published_at: episodes.iter().filter_map(|episode| episode.pub_time).min(),
        current_ep_id: locator
            .ep_id
            .or_else(|| parse_json_u64(result.get("current_ep_id"))),
        episodes,
    })
}

/// 调用官方接口获取番剧或课程季信息。
pub(super) async fn fetch_bilibili_bangumi_season_async(
    request: &DownloadRequest,
) -> Result<Option<BiliBangumiSeasonData>, String> {
    let Some(locator) = extract_bilibili_bangumi_locator(&request.url) else {
        return Ok(None);
    };

    let client = build_bilibili_http_client_async(request).await?;
    let season_api = match locator.kind {
        BiliBangumiKind::Bangumi => BILI_PGC_VIEW_SEASON_API,
        BiliBangumiKind::Cheese => BILI_PUGV_VIEW_SEASON_API,
    };
    let referer = match locator.kind {
        BiliBangumiKind::Bangumi => {
            if let Some(ep_id) = locator.ep_id {
                format!("https://www.bilibili.com/bangumi/play/ep{ep_id}")
            } else if let Some(season_id) = locator.season_id {
                format!("https://www.bilibili.com/bangumi/play/ss{season_id}")
            } else {
                "https://www.bilibili.com".to_string()
            }
        }
        BiliBangumiKind::Cheese => {
            if let Some(ep_id) = locator.ep_id {
                format!("https://www.bilibili.com/cheese/play/ep{ep_id}")
            } else if let Some(season_id) = locator.season_id {
                format!("https://www.bilibili.com/cheese/play/ss{season_id}")
            } else {
                "https://www.bilibili.com".to_string()
            }
        }
    };
    let mut request_builder = client
        .get(season_api)
        .header("Referer", referer)
        .header("User-Agent", BILI_USER_AGENT);
    if let Some(cookie_header) = resolve_bili_cookie_header_async(None).await {
        request_builder = request_builder.header(reqwest::header::COOKIE, cookie_header);
    }

    let response = if let Some(ep_id) = locator.ep_id {
        request_builder
            .query(&[("ep_id", ep_id.to_string())])
            .send()
            .await
    } else if let Some(season_id) = locator.season_id {
        request_builder
            .query(&[("season_id", season_id.to_string())])
            .send()
            .await
    } else {
        return Ok(None);
    }
    .map_err(|err| format!("调用 B 站番剧/课程信息接口失败: {err}"))?;

    let payload = read_bilibili_json_response::<serde_json::Value>(
        response,
        match locator.kind {
            BiliBangumiKind::Bangumi => "B 站番剧信息接口",
            BiliBangumiKind::Cheese => "B 站课堂课程信息接口",
        },
    )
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
        let label = match locator.kind {
            BiliBangumiKind::Bangumi => "番剧",
            BiliBangumiKind::Cheese => "课堂课程",
        };
        return match code {
            -404 => Err(format!("B 站{label}不存在或已下架 (-404)")),
            -101 => Err(format!("访问该 B 站{label}需要先登录 B 站账号 (-101)")),
            -10403 => Err(format!(
                "该 B 站{label}受地区限制或需要相应会员/购买权限 (-10403): {message}"
            )),
            -403 => Err(format!("无权访问该 B 站{label} (-403): {message}")),
            _ => Ok(None),
        };
    }

    let result = match locator.kind {
        BiliBangumiKind::Bangumi => payload.get("result"),
        BiliBangumiKind::Cheese => payload.get("data"),
    };
    Ok(result.and_then(|value| parse_bilibili_bangumi_season_data(value, &locator)))
}

/// 从季信息中选出当前目标剧集，缺失时回退到首集。
pub(super) fn resolve_bilibili_bangumi_episode<'a>(
    season: &'a BiliBangumiSeasonData,
) -> Option<&'a BiliBangumiEpisode> {
    season
        .current_ep_id
        .and_then(|ep_id| {
            season
                .episodes
                .iter()
                .find(|episode| episode.ep_id == ep_id)
        })
        .or_else(|| season.episodes.first())
}

/// 根据当前季和剧集生成对应的 B 站播放页链接。
pub(super) fn resolve_bilibili_bangumi_episode_url(season: &BiliBangumiSeasonData) -> Option<String> {
    let episode = resolve_bilibili_bangumi_episode(season)?;
    Some(match season.kind {
        BiliBangumiKind::Bangumi => {
            format!("https://www.bilibili.com/bangumi/play/ep{}", episode.ep_id)
        }
        BiliBangumiKind::Cheese => {
            format!("https://www.bilibili.com/cheese/play/ep{}", episode.ep_id)
        }
    })
}

/// 在单集预览场景下把番剧季链接转换为具体剧集链接。
pub(super) async fn resolve_bilibili_bangumi_yt_dlp_request_async(
    request: &DownloadRequest,
) -> Result<DownloadRequest, String> {
    if request.download_collection
        || !matches!(request.bili_parse_mode.as_deref(), Some("yt-dlp"))
        || !is_bilibili_bangumi_url(&request.url)
    {
        return Ok(request.clone());
    }

    let Some(locator) = extract_bilibili_bangumi_locator(&request.url) else {
        return Ok(request.clone());
    };
    if locator.ep_id.is_some() {
        return Ok(request.clone());
    }

    let Some(season) = fetch_bilibili_bangumi_season_async(request).await? else {
        return Ok(request.clone());
    };
    let Some(episode_url) = resolve_bilibili_bangumi_episode_url(&season) else {
        return Ok(request.clone());
    };
    debug_log_bilibili_bangumi(
        &request.url,
        "yt_dlp_single.resolve_episode",
        format!("resolved_url={episode_url}"),
    );
    Ok(with_request_url(request, &episode_url))
}

/// 把番剧季与剧集信息组装成统一的 B 站视频详情结构。
pub(super) fn build_bilibili_bangumi_view(
    season: &BiliBangumiSeasonData,
    episode: &BiliBangumiEpisode,
) -> BiliViewData {
    BiliViewData {
        bvid: episode.bvid.clone(),
        aid: episode.aid,
        title: season.title.clone().or_else(|| episode.title.clone()),
        tname: season.category.clone(),
        pic: episode.cover.clone().or_else(|| season.cover.clone()),
        owner: season.uploader.as_ref().map(|name| BiliViewOwner {
            name: Some(name.clone()),
            mid: season
                .uploader_uid
                .as_deref()
                .and_then(|value| value.parse::<u64>().ok()),
        }),
        pubdate: resolve_bilibili_bangumi_collection_published_at(season),
        stat: Some(BiliViewStat {
            view: season.view_count,
        }),
        duration: episode.duration,
        videos: Some(season.episodes.len() as u64),
        pages: Some(vec![BiliViewPage {
            page: Some(1),
            cid: episode.cid,
            duration: episode.duration,
            part: episode.title.clone(),
        }]),
        ugc_season: None,
        access_status_label: episode.access_status_label.clone(),
    }
}

/// 根据番剧季信息构建快速预览种子。
pub(super) fn build_preview_seed_from_bilibili_bangumi_season(season: &BiliBangumiSeasonData) -> PreviewSeed {
    let episode = resolve_bilibili_bangumi_episode(season);
    PreviewSeed {
        title: season
            .title
            .clone()
            .or_else(|| episode.and_then(|item| item.title.clone())),
        collection_title: season.series_title.clone().or_else(|| season.title.clone()),
        collection_id: season.season_id.map(|value| value.to_string()),
        entry_title: episode.and_then(|item| item.title.clone()),
        av_id: episode.and_then(|item| item.aid.map(|value| value.to_string())),
        bv_id: episode.and_then(|item| item.bvid.clone()),
        cid: episode.and_then(|item| item.cid.map(|value| value.to_string())),
        uploader: season.uploader.clone(),
        uploader_uid: season.uploader_uid.clone(),
        category: season.category.clone(),
        published_at: resolve_bilibili_bangumi_collection_published_at(season)
            .map(|value| value.to_string()),
        thumbnail: episode
            .and_then(|item| item.cover.clone())
            .or_else(|| season.cover.clone()),
        thumbnail_format: None,
        resolution: None,
        container: None,
        audio_quality: None,
        codec: None,
        audio_codec: None,
        duration: episode.and_then(|item| item.duration),
        total_bytes: None,
        video_total_bytes: None,
        view_count: season.view_count,
        hero_metrics: None,
    }
}

/// 调用番剧或课程播放地址接口获取 DASH 与字幕信息。
pub(super) async fn fetch_bilibili_bangumi_playurl_async(
    request: &DownloadRequest,
    season: &BiliBangumiSeasonData,
    episode: &BiliBangumiEpisode,
) -> Result<BiliPlayurlData, String> {
    let Some(cid) = episode.cid else {
        return Err("未能从剧集信息中解析到 cid".to_string());
    };

    let client = build_bilibili_http_client_async(request).await?;
    let playurl_api = match season.kind {
        BiliBangumiKind::Bangumi => BILI_PGC_PLAYURL_API,
        BiliBangumiKind::Cheese => BILI_PUGV_PLAYURL_API,
    };
    let referer = match season.kind {
        BiliBangumiKind::Bangumi => {
            format!("https://www.bilibili.com/bangumi/play/ep{}", episode.ep_id)
        }
        BiliBangumiKind::Cheese => {
            format!("https://www.bilibili.com/cheese/play/ep{}", episode.ep_id)
        }
    };
    let mut request_builder = client
        .get(playurl_api)
        .header("Referer", referer)
        .header("User-Agent", BILI_USER_AGENT);
    if let Some(cookie_header) = resolve_bili_cookie_header_async(None).await {
        request_builder = request_builder.header(reqwest::header::COOKIE, cookie_header);
    }

    let response = match season.kind {
        BiliBangumiKind::Bangumi => {
            let mut query_params = vec![
                ("ep_id", episode.ep_id.to_string()),
                ("cid", cid.to_string()),
                ("qn", "120".to_string()),
                ("fnver", "0".to_string()),
                ("fnval", "12240".to_string()),
                ("fourk", "1".to_string()),
            ];
            if let Some(bvid) = episode
                .bvid
                .as_deref()
                .map(str::trim)
                .filter(|value| !value.is_empty())
            {
                query_params.push(("bvid", bvid.to_string()));
            } else if let Some(aid) = episode.aid {
                query_params.push(("avid", aid.to_string()));
            } else {
                return Err("未能从番剧信息中解析到 bvid 或 aid".to_string());
            }
            request_builder
                .query(&query_params)
                .send()
                .await
                .map_err(|err| format!("调用 B 站番剧播放信息接口失败: {err}"))?
        }
        BiliBangumiKind::Cheese => {
            let Some(aid) = episode.aid else {
                return Err("未能从课程信息中解析到 aid".to_string());
            };
            request_builder
                .query(&[
                    ("avid", aid.to_string()),
                    ("cid", cid.to_string()),
                    ("qn", "120".to_string()),
                    ("fnver", "0".to_string()),
                    ("fnval", "4048".to_string()),
                    ("fourk", "1".to_string()),
                    ("ep_id", episode.ep_id.to_string()),
                ])
                .send()
                .await
                .map_err(|err| format!("调用 B 站课程播放信息接口失败: {err}"))?
        }
    };
    let payload = read_bilibili_json_response::<serde_json::Value>(
        response,
        match season.kind {
            BiliBangumiKind::Bangumi => "B 站番剧播放信息接口",
            BiliBangumiKind::Cheese => "B 站课程播放信息接口",
        },
    )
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
        return match (season.kind, code) {
            (BiliBangumiKind::Cheese, -10403 | -403) => Err(
                "该视频为 B 站付费课程内容，请先购买课程并登录对应账号后再下载".to_string(),
            ),
            (BiliBangumiKind::Bangumi, -10403 | -403) => Err(
                "该视频为 B 站大会员专享或受地区限制内容，请先开通大会员并登录账号后再下载"
                    .to_string(),
            ),
            (_, -101) => Err("获取该 B 站剧集播放信息需要先登录 B 站账号 (-101)".to_string()),
            (_, -404) => Err("该 B 站剧集不存在或已下架 (-404)".to_string()),
            _ => Err(format!("B 站剧集播放信息接口返回失败: {message} ({code})")),
        };
    }

    let result = match season.kind {
        BiliBangumiKind::Bangumi => payload.get("result"),
        BiliBangumiKind::Cheese => payload.get("data"),
    }
    .ok_or_else(|| "B 站剧集播放信息接口未返回有效数据".to_string())?;
    Ok(parse_bilibili_playurl_data(result))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extract_bilibili_bangumi_locator_parses_ep_ss_and_cheese() {
        let ep = extract_bilibili_bangumi_locator("https://www.bilibili.com/bangumi/play/ep12345")
            .expect("ep locator");
        assert!(matches!(ep.kind, BiliBangumiKind::Bangumi));
        assert_eq!(ep.ep_id, Some(12345));

        let ss = extract_bilibili_bangumi_locator("https://www.bilibili.com/bangumi/play/ss67890")
            .expect("ss locator");
        assert!(matches!(ss.kind, BiliBangumiKind::Bangumi));
        assert_eq!(ss.season_id, Some(67890));

        let cheese = extract_bilibili_bangumi_locator("https://www.bilibili.com/cheese/play/ep999")
            .expect("cheese locator");
        assert!(matches!(cheese.kind, BiliBangumiKind::Cheese));
        assert_eq!(cheese.ep_id, Some(999));

        assert!(extract_bilibili_bangumi_locator("https://www.bilibili.com/video/BV1xx411c7mD").is_none());
    }

    #[test]
    fn normalize_bilibili_access_status_label_and_parse_pgc_season() {
        assert_eq!(
            normalize_bilibili_access_status_label("大会员"),
            Some("会员专享".to_string())
        );
        assert_eq!(normalize_bilibili_access_status_label("  "), None);

        let payload = serde_json::json!({
            "season_id": 100,
            "title": "Test Season",
            "episodes": [
                {
                    "id": 200,
                    "aid": 300,
                    "cid": 400,
                    "title": "1",
                    "long_title": "First Ep",
                    "duration": 180000
                }
            ]
        });
        let locator = BiliBangumiLocator {
            kind: BiliBangumiKind::Bangumi,
            ep_id: Some(200),
            season_id: Some(100),
        };
        let season = parse_bilibili_pgc_season_data(&payload, &locator).expect("parse season");
        assert_eq!(season.season_id, Some(100));
        assert_eq!(season.episodes.len(), 1);
        assert_eq!(season.episodes[0].ep_id, 200);
    }
}
