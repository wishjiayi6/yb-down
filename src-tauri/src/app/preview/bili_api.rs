use std::collections::HashMap;
use std::sync::{Mutex, OnceLock};

use crate::app::models::{
    DownloadRequest, DownloadTask, SubtitleTrack, VideoInfo, VideoPreview,
};
use crate::app::runtime::configure_bilibili_http_client_builder;
use crate::app::{
    normalize_container, resolve_bili_cookie_header_async, BiliDirectDownloadPlan, BILI_USER_AGENT,
};
use super::{
    bili_wbi_mixin_key_cache, build_bilibili_bangumi_view, build_video_preview,
    clear_bilibili_wbi_mixin_key_cache, extract_bilibili_video_locator, fetch_bilibili_bangumi_playurl_async,
    fetch_bilibili_bangumi_season_async, merge_bilibili_subtitle_maps,
    parse_bilibili_access_status_label_from_value, parse_bilibili_playurl_data,
    parse_bilibili_subtitle_data, parse_json_string, parse_json_u64,
    resolve_bilibili_bangumi_episode, select_bilibili_audio_stream, select_bilibili_video_stream,
    synthesize_bilibili_video_info, BiliApiEnvelope, BiliBangumiSeasonData, BiliNavDataForWbi,
    BiliPlayurlData, BiliUgcSeason, BiliUgcSeasonEpisode, BiliUgcSeasonEpisodeArc,
    BiliUgcSeasonSection, BiliVideoLocator, BiliViewData, BiliViewOwner, BiliViewPage,
    BiliViewStat, BiliWbiMixinKeyCacheEntry, BILI_BUVID_CACHE_TTL_SECONDS, BILI_DANMAKU_XML_API,
    BILI_FINGER_SPI_API, BILI_GUEST_PLAYURL_API, BILI_NAV_API, BILI_PLAYER_V2_API,
    BILI_PLAYURL_API, BILI_VIEW_API,
    BILI_WBI_CACHE_TTL_SECONDS, BILI_WBI_MIXIN_KEY_ENC_TAB,
};

/// 调用 B 站官方接口快速获取视频详情。
pub(in crate::app) async fn fetch_bilibili_view_fast_async(
    request: &DownloadRequest,
) -> Result<Option<BiliViewData>, String> {
    let Some(locator) = extract_bilibili_video_locator(&request.url) else {
        return Ok(None);
    };

    let client = build_bilibili_http_client_async(request).await?;
    let mut request_builder = client
        .get(BILI_VIEW_API)
        .header("Referer", "https://www.bilibili.com");
    if let Some(cookie_header) = resolve_bili_cookie_header_async(None).await {
        request_builder = request_builder.header(reqwest::header::COOKIE, cookie_header);
    }

    let response = if let Some(bvid) = locator.bvid.as_deref() {
        request_builder.query(&[("bvid", bvid)]).send().await
    } else if let Some(aid) = locator.aid {
        request_builder
            .query(&[("aid", &aid.to_string())])
            .send()
            .await
    } else {
        return Ok(None);
    }
    .map_err(|err| format!("调用 B 站视频信息接口失败: {err}"))?;

    let payload = response
        .json::<serde_json::Value>()
        .await
        .map_err(|err| format!("解析 B 站视频信息接口失败: {err}"))?;

    let code = payload
        .get("code")
        .and_then(|value| value.as_i64())
        .unwrap_or_default();
    if code != 0 {
        return Ok(None);
    }

    Ok(payload.get("data").map(parse_bilibili_view_data))
}

/// 解析 B 站视频详情接口中的视频主体数据。
pub(in crate::app) fn parse_bilibili_view_data(value: &serde_json::Value) -> BiliViewData {
    let tname = parse_bilibili_category_value(value.get("tname"))
        .or_else(|| parse_bilibili_category_value(value.get("typename")))
        .or_else(|| parse_bilibili_category_value(value.get("tname_v2")))
        .or_else(|| parse_bilibili_category_value(value.get("parent_tname")));
    BiliViewData {
        bvid: parse_json_string(value.get("bvid")),
        aid: parse_json_u64(value.get("aid")),
        title: parse_json_string(value.get("title")),
        tname,
        pic: parse_json_string(value.get("pic")),
        owner: value.get("owner").map(parse_bili_view_owner),
        pubdate: parse_json_u64(value.get("pubdate")),
        stat: value.get("stat").map(parse_bili_view_stat),
        duration: parse_json_u64(value.get("duration")),
        videos: parse_json_u64(value.get("videos")),
        pages: value.get("pages").and_then(parse_bili_view_pages),
        ugc_season: value.get("ugc_season").map(parse_bili_ugc_season),
        access_status_label: parse_bilibili_access_status_label_from_value(value),
    }
}

/// 从多个候选字段中提取 B 站分类名称。
pub(in crate::app) fn parse_bilibili_category_value(value: Option<&serde_json::Value>) -> Option<String> {
    match value? {
        serde_json::Value::String(text) => {
            let trimmed = text.trim();
            (!trimmed.is_empty()).then(|| trimmed.to_string())
        }
        serde_json::Value::Number(number) => Some(number.to_string()),
        serde_json::Value::Object(map) => parse_bilibili_category_value(map.get("name"))
            .or_else(|| parse_bilibili_category_value(map.get("title")))
            .or_else(|| parse_bilibili_category_value(map.get("text")))
            .or_else(|| parse_bilibili_category_value(map.get("label"))),
        serde_json::Value::Array(values) => values
            .iter()
            .find_map(|item| parse_bilibili_category_value(Some(item))),
        _ => None,
    }
}

/// 解析 B 站视频作者信息。
pub(in crate::app) fn parse_bili_view_owner(value: &serde_json::Value) -> BiliViewOwner {
    BiliViewOwner {
        name: parse_json_string(value.get("name")),
        mid: parse_json_u64(value.get("mid")),
    }
}

/// 解析 B 站视频统计信息。
pub(in crate::app) fn parse_bili_view_stat(value: &serde_json::Value) -> BiliViewStat {
    BiliViewStat {
        view: parse_json_u64(value.get("view")),
    }
}

/// 解析 B 站视频分 P 列表。
pub(in crate::app) fn parse_bili_view_pages(value: &serde_json::Value) -> Option<Vec<BiliViewPage>> {
    let pages = value.as_array()?;
    Some(pages.iter().map(parse_bili_view_page).collect())
}

/// 解析单个 B 站分 P 信息。
pub(in crate::app) fn parse_bili_view_page(value: &serde_json::Value) -> BiliViewPage {
    BiliViewPage {
        page: parse_json_u64(value.get("page")),
        cid: parse_json_u64(value.get("cid")),
        duration: parse_json_u64(value.get("duration")),
        part: parse_json_string(value.get("part")),
    }
}

/// 解析 B 站 UGC 合集主体信息。
pub(in crate::app) fn parse_bili_ugc_season(value: &serde_json::Value) -> BiliUgcSeason {
    BiliUgcSeason {
        id: parse_json_u64(value.get("id"))
            .or_else(|| parse_json_u64(value.get("season_id"))),
        title: parse_json_string(value.get("title"))
            .or_else(|| parse_json_string(value.get("season_title"))),
        sections: value
            .get("sections")
            .and_then(|sections| sections.as_array())
            .map(|sections| sections.iter().map(parse_bili_ugc_season_section).collect()),
    }
}

/// 解析 B 站 UGC 合集分组信息。
pub(in crate::app) fn parse_bili_ugc_season_section(value: &serde_json::Value) -> BiliUgcSeasonSection {
    BiliUgcSeasonSection {
        episodes: value
            .get("episodes")
            .and_then(|episodes| episodes.as_array())
            .map(|episodes| episodes.iter().map(parse_bili_ugc_season_episode).collect()),
    }
}

/// 解析 B 站 UGC 合集条目信息。
pub(in crate::app) fn parse_bili_ugc_season_episode(value: &serde_json::Value) -> BiliUgcSeasonEpisode {
    let is_charging_episode = parse_json_u64(value.get("attribute"))
        .is_some_and(|attribute| (attribute & (1 << 3)) != 0);
    let access_status_label = if is_charging_episode {
        Some("充电专属".to_string())
    } else {
        parse_bilibili_access_status_label_from_value(value).or_else(|| {
            value
                .get("arc")
                .and_then(parse_bilibili_access_status_label_from_value)
        })
    };
    BiliUgcSeasonEpisode {
        bvid: parse_json_string(value.get("bvid")),
        aid: parse_json_u64(value.get("aid")),
        cid: parse_json_u64(value.get("cid")),
        title: parse_json_string(value.get("title")),
        arc: value.get("arc").map(parse_bili_ugc_season_episode_arc),
        access_status_label,
    }
}


/// 解析 B 站 UGC 合集条目中的补充视频字段。
pub(in crate::app) fn parse_bili_ugc_season_episode_arc(value: &serde_json::Value) -> BiliUgcSeasonEpisodeArc {
    BiliUgcSeasonEpisodeArc {
        title: parse_json_string(value.get("title")),
        pic: parse_json_string(value.get("pic")),
        duration: parse_json_u64(value.get("duration")),
        is_charging_arc: value.get("is_charging_arc").cloned(),
        is_upower_exclusive: value
            .get("is_upower_exclusive")
            .cloned()
            .or_else(|| value.get("rights").and_then(|r| r.get("is_upower_exclusive")).cloned()),
        elec_arc_type: parse_json_u64(value.get("elec_arc_type")),
    }
}

/// 通过 B 站官方接口获取单视频预览（番剧只请求一次 season 接口，避免重复网络往返）。
pub(in crate::app) async fn fetch_bilibili_video_preview_official_async(
    request: &DownloadRequest,
) -> Result<Option<VideoPreview>, String> {
    if let Some(season) = fetch_bilibili_bangumi_season_async(request).await? {
        let Some(episode) = resolve_bilibili_bangumi_episode(&season) else {
            return Ok(None);
        };
        let view = build_bilibili_bangumi_view(&season, episode);
        let mut playurl = match fetch_bilibili_bangumi_playurl_async(request, &season, episode).await {
            Ok(data) => data,
            Err(err)
                if episode.access_status_label.is_some()
                    || err.contains("-10403")
                    || err.contains("会员")
                    || err.contains("购买") =>
            {
                BiliPlayurlData::default()
            }
            Err(err) => return Err(err),
        };
        if let Some(cid) = episode.cid {
            if let Ok(client) = build_bilibili_http_client_async(request).await {
                let locator = BiliVideoLocator {
                    bvid: episode.bvid.clone(),
                    aid: episode.aid,
                    page: None,
                };
                if let Ok((player_subtitles, player_automatic_captions)) =
                    fetch_bilibili_player_v2_subtitles_with_client_async(&client, &locator, &view, cid).await
                {
                    playurl.subtitles =
                        merge_bilibili_subtitle_maps(playurl.subtitles, player_subtitles);
                    playurl.automatic_captions = merge_bilibili_subtitle_maps(
                        playurl.automatic_captions,
                        player_automatic_captions,
                    );
                }
            }
        }
        let video_info = synthesize_bilibili_video_info(&view, &playurl);
        let mut preview = build_video_preview(request, video_info);
        preview.access_status_label = episode.access_status_label.clone();
        preview.entry_title = episode.title.clone();
        preview.collection_title = season.series_title.clone().or_else(|| season.title.clone());
        preview.collection_id = season.season_id.map(|value| value.to_string());
        preview.av_id = episode.aid.map(|value| value.to_string());
        preview.bv_id = episode.bvid.clone();
        preview.cid = episode.cid.map(|value| value.to_string());
        preview.uploader = season.uploader.clone();
        preview.uploader_uid = season.uploader_uid.clone();
        preview.category = preview.category.or(season.category.clone());
        preview.published_at = resolve_bilibili_bangumi_collection_published_at(&season)
            .map(|value| value.to_string());
        preview.thumbnail = preview
            .thumbnail
            .or_else(|| episode.cover.clone().or_else(|| season.cover.clone()));
        preview.duration = preview.duration.or(episode.duration);
        return Ok(Some(preview));
    }

    let Some((video_info, access_status_label, view, cid, locator_page)) =
        fetch_bilibili_regular_video_details_official_async(request).await?
    else {
        return Ok(None);
    };
    let mut preview = build_video_preview(request, video_info);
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
    preview.access_status_label = access_status_label;
    preview.collection_title = preview.collection_title.or_else(|| {
        view.ugc_season
            .as_ref()
            .and_then(|season| season.title.as_deref())
            .map(str::trim)
            .filter(|value| !value.is_empty())
            .map(ToString::to_string)
            .or(multi_page_collection_title)
    });
    preview.collection_id = preview.collection_id.or_else(|| {
        view.ugc_season
            .as_ref()
            .and_then(|season| season.id.map(|value| value.to_string()))
            .or(multi_page_collection_id)
    });
    preview.entry_title = preview.entry_title.or_else(|| {
        locator_page
            .and_then(|page| {
                view.pages
                    .as_ref()
                    .and_then(|pages| pages.get(page.saturating_sub(1)))
            })
            .and_then(|page| page.part.clone())
    });
    preview.av_id = preview
        .av_id
        .or_else(|| view.aid.map(|value| value.to_string()));
    preview.bv_id = preview.bv_id.or_else(|| view.bvid.clone());
    preview.cid = preview.cid.or_else(|| Some(cid.to_string()));
    preview.uploader = preview
        .uploader
        .or_else(|| view.owner.as_ref().and_then(|owner| owner.name.clone()));
    preview.uploader_uid = preview.uploader_uid.or_else(|| {
        view.owner
            .as_ref()
            .and_then(|owner| owner.mid.map(|value| value.to_string()))
    });
    preview.published_at = preview
        .published_at
        .or_else(|| view.pubdate.map(|value| value.to_string()));
    Ok(Some(preview))
}

/// 统一解析番剧/影视/课程合集级别的发布时间。
pub(in crate::app) fn resolve_bilibili_bangumi_collection_published_at(season: &BiliBangumiSeasonData) -> Option<u64> {
    season.published_at.or_else(|| {
        season
            .episodes
            .iter()
            .filter_map(|episode| episode.pub_time)
            .min()
    })
}

/// 复用同一个 HTTP 客户端并行获取 B 站普通视频的 playurl 与字幕信息，并返回原始 view 与 cid 供预览元数据回填。
async fn fetch_bilibili_regular_video_details_official_async(
    request: &DownloadRequest,
) -> Result<Option<(VideoInfo, Option<String>, BiliViewData, u64, Option<usize>)>, String> {
    let Some(locator) = extract_bilibili_video_locator(&request.url) else {
        return Ok(None);
    };
    let Some(view) = fetch_bilibili_view_fast_async(request).await? else {
        return Ok(None);
    };

    let cid = resolve_bilibili_cid(&view, locator.page)
        .ok_or_else(|| "未能从 B 站接口解析到 cid".to_string())?;
    let client = build_bilibili_http_client_async(request).await?;
    let (playurl_result, subtitles_result) = tokio::join!(
        fetch_bilibili_playurl_with_client_async(&client, request, &locator, &view, cid),
        fetch_bilibili_player_v2_subtitles_with_client_async(&client, &locator, &view, cid),
    );
    let mut access_status_label = view.access_status_label.clone();
    let mut playurl = match playurl_result {
        Ok(data) => data,
        Err(err)
            if access_status_label.is_some()
                || err.contains("-10403")
                || err.contains("87007")
                || err.contains("87008")
                || err.contains("充电")
                || err.contains("会员专享") =>
        {
            if access_status_label.is_none()
                && (err.contains("87007") || err.contains("87008") || err.contains("充电"))
            {
                access_status_label = Some("充电专属".to_string());
            } else if access_status_label.is_none() && err.contains("会员专享") {
                access_status_label = Some("会员专享".to_string());
            }
            BiliPlayurlData::default()
        }
        Err(err) => return Err(err),
    };
    let (player_subtitles, player_automatic_captions) = subtitles_result.unwrap_or_default();
    playurl.subtitles = merge_bilibili_subtitle_maps(playurl.subtitles, player_subtitles);
    playurl.automatic_captions =
        merge_bilibili_subtitle_maps(playurl.automatic_captions, player_automatic_captions);
    Ok(Some((
        synthesize_bilibili_video_info(&view, &playurl),
        access_status_label,
        view,
        cid,
        locator.page,
    )))
}

/// 复用同一个 HTTP 客户端并行获取 B 站普通视频的 playurl 与字幕信息。
/// 当视频为充电专属且当前账号未充电导致 playurl 返回权限错误时，保留视频元数据以便前端正常弹出参数窗口并展示提示。
pub(in crate::app) async fn fetch_bilibili_regular_video_info_with_access_official_async(
    request: &DownloadRequest,
) -> Result<Option<(VideoInfo, Option<String>)>, String> {
    Ok(
        fetch_bilibili_regular_video_details_official_async(request)
            .await?
            .map(|(info, access_status_label, _, _, _)| (info, access_status_label)),
    )
}

pub(in crate::app) async fn fetch_bilibili_regular_video_info_official_async(
    request: &DownloadRequest,
) -> Result<Option<VideoInfo>, String> {
    Ok(fetch_bilibili_regular_video_info_with_access_official_async(request)
        .await?
        .map(|(info, _)| info))
}

/// 获取对应远端接口的响应数据。
pub(in crate::app) async fn fetch_bilibili_video_info_official_async(
    request: &DownloadRequest,
) -> Result<Option<VideoInfo>, String> {
    if let Some(season) = fetch_bilibili_bangumi_season_async(request).await? {
        let Some(episode) = resolve_bilibili_bangumi_episode(&season) else {
            return Ok(None);
        };
        let view = build_bilibili_bangumi_view(&season, episode);
        let playurl = fetch_bilibili_bangumi_playurl_async(request, &season, episode).await?;
        return Ok(Some(synthesize_bilibili_video_info(&view, &playurl)));
    }

    fetch_bilibili_regular_video_info_official_async(request).await
}

/// 获取对应远端接口的响应数据。
pub(in crate::app) async fn fetch_bilibili_danmaku_xml_async(
    request: &DownloadRequest,
) -> Result<Option<String>, String> {
    if let Some(season) = fetch_bilibili_bangumi_season_async(request).await? {
        let Some(cid) = resolve_bilibili_bangumi_episode(&season).and_then(|episode| episode.cid)
        else {
            return Ok(None);
        };

        let client = build_bilibili_http_client_async(request).await?;
        let mut request_builder = client
            .get(format!("{BILI_DANMAKU_XML_API}/{cid}.xml"))
            .header("Referer", "https://www.bilibili.com")
            .header("User-Agent", BILI_USER_AGENT);
        if let Some(cookie_header) = resolve_bili_cookie_header_async(None).await {
            request_builder = request_builder.header(reqwest::header::COOKIE, cookie_header);
        }

        let content = request_builder
            .send()
            .await
            .map_err(|err| format!("调用 B 站弹幕接口失败: {err}"))?
            .error_for_status()
            .map_err(|err| format!("B 站弹幕接口返回错误: {err}"))?
            .bytes()
            .await
            .map_err(|err| format!("读取 B 站弹幕内容失败: {err}"))?;

        let content = decode_bilibili_xml_bytes(&content);
        return Ok((!content.trim().is_empty()).then_some(content));
    }

    let Some(locator) = extract_bilibili_video_locator(&request.url) else {
        return Ok(None);
    };
    let Some(view) = fetch_bilibili_view_fast_async(request).await? else {
        return Ok(None);
    };
    let Some(cid) = resolve_bilibili_cid(&view, locator.page) else {
        return Ok(None);
    };

    let client = build_bilibili_http_client_async(request).await?;
    let mut request_builder = client
        .get(format!("{BILI_DANMAKU_XML_API}/{cid}.xml"))
        .header("Referer", "https://www.bilibili.com")
        .header("User-Agent", BILI_USER_AGENT);
    if let Some(cookie_header) = resolve_bili_cookie_header_async(None).await {
        request_builder = request_builder.header(reqwest::header::COOKIE, cookie_header);
    }

    let content = request_builder
        .send()
        .await
        .map_err(|err| format!("调用 B 站弹幕接口失败: {err}"))?
        .error_for_status()
        .map_err(|err| format!("B 站弹幕接口返回错误: {err}"))?
        .bytes()
        .await
        .map_err(|err| format!("读取 B 站弹幕内容失败: {err}"))?;

    let content = decode_bilibili_xml_bytes(&content);

    Ok((!content.trim().is_empty()).then_some(content))
}

/// 解码 B 站弹幕 XML 字节流，必要时回退到 GB18030。
pub(in crate::app) fn decode_bilibili_xml_bytes(bytes: &[u8]) -> String {
    if let Ok(content) = String::from_utf8(bytes.to_vec()) {
        return content;
    }

    let (content, _, _) = encoding_rs::GB18030.decode(bytes);
    content.into_owned()
}

/// 解析当前请求对应的 B 站直链下载方案。
pub(in crate::app) async fn resolve_bilibili_direct_download_plan_async(
    request: &DownloadRequest,
    task: &DownloadTask,
) -> Result<Option<BiliDirectDownloadPlan>, String> {
    if let Some(season) = fetch_bilibili_bangumi_season_async(request).await? {
        let Some(episode) = resolve_bilibili_bangumi_episode(&season) else {
            return Ok(None);
        };
        let view = build_bilibili_bangumi_view(&season, episode);
        let playurl = fetch_bilibili_bangumi_playurl_async(request, &season, episode).await?;
        let duration = playurl
            .timelength
            .map(|value| (value / 1000).max(1))
            .or(task.duration)
            .or(view.duration)
            .or(episode.duration);
        let Some(dash) = playurl.dash.as_ref() else {
            return Ok(None);
        };

        let video_stream = if request.media_mode == "audio" {
            None
        } else {
            dash.video
                .as_deref()
                .and_then(|streams| select_bilibili_video_stream(streams, duration, request))
        };
        let audio_stream = if request.media_mode == "video" {
            None
        } else {
            dash.audio
                .as_deref()
                .and_then(|streams| select_bilibili_audio_stream(streams, duration, request))
        };

        if request.media_mode == "audio" && audio_stream.is_none() {
            return Ok(None);
        }
        if request.media_mode != "audio" && video_stream.is_none() {
            return Ok(None);
        }

        let output_container = request
            .selected_container
            .as_deref()
            .and_then(|value| normalize_container(Some(value)))
            .or_else(|| {
                video_stream
                    .as_ref()
                    .map(|stream| stream.container.clone())
                    .or_else(|| audio_stream.as_ref().map(|stream| stream.container.clone()))
            })
            .unwrap_or_else(|| "mp4".to_string());
        let total_bytes = video_stream
            .as_ref()
            .and_then(|stream| stream.total_bytes)
            .unwrap_or(0)
            .saturating_add(
                audio_stream
                    .as_ref()
                    .and_then(|stream| stream.total_bytes)
                    .unwrap_or(0),
            );

        return Ok(Some(BiliDirectDownloadPlan {
            title: task
                .title
                .clone()
                .or_else(|| view.title.clone())
                .or_else(|| episode.title.clone()),
            thumbnail: task
                .thumbnail
                .clone()
                .or_else(|| episode.cover.clone().or_else(|| season.cover.clone())),
            duration,
            total_bytes: (total_bytes > 0).then_some(total_bytes),
            output_container,
            video_stream,
            audio_stream,
            cookie_header: resolve_bili_cookie_header_async(None).await,
        }));
    }

    let Some(locator) = extract_bilibili_video_locator(&request.url) else {
        return Ok(None);
    };
    let Some(view) = fetch_bilibili_view_fast_async(request).await? else {
        return Ok(None);
    };

    let Some(cid) = resolve_bilibili_cid(&view, locator.page) else {
        return Ok(None);
    };
    let playurl = fetch_bilibili_playurl_async(request, &locator, &view, cid).await?;
    let duration = playurl
        .timelength
        .map(|value| (value / 1000).max(1))
        .or(task.duration)
        .or(view.duration);
    let Some(dash) = playurl.dash.as_ref() else {
        return Ok(None);
    };

    let video_stream = if request.media_mode == "audio" {
        None
    } else {
        dash.video
            .as_deref()
            .and_then(|streams| select_bilibili_video_stream(streams, duration, request))
    };
    let audio_stream = if request.media_mode == "video" {
        None
    } else {
        dash.audio
            .as_deref()
            .and_then(|streams| select_bilibili_audio_stream(streams, duration, request))
    };

    if request.media_mode == "audio" && audio_stream.is_none() {
        return Ok(None);
    }
    if request.media_mode != "audio" && video_stream.is_none() {
        return Ok(None);
    }

    let output_container = request
        .selected_container
        .as_deref()
        .and_then(|value| normalize_container(Some(value)))
        .or_else(|| {
            video_stream
                .as_ref()
                .map(|stream| stream.container.clone())
                .or_else(|| audio_stream.as_ref().map(|stream| stream.container.clone()))
        })
        .unwrap_or_else(|| "mp4".to_string());
    let total_bytes = video_stream
        .as_ref()
        .and_then(|stream| stream.total_bytes)
        .unwrap_or(0)
        .saturating_add(
            audio_stream
                .as_ref()
                .and_then(|stream| stream.total_bytes)
                .unwrap_or(0),
        );

    Ok(Some(BiliDirectDownloadPlan {
        title: task.title.clone().or(view.title),
        thumbnail: task.thumbnail.clone().or(view.pic),
        duration,
        total_bytes: (total_bytes > 0).then_some(total_bytes),
        output_container,
        video_stream,
        audio_stream,
        cookie_header: resolve_bili_cookie_header_async(None).await,
    }))
}

/// 根据分 P 信息为当前 B 站视频解析可用的 CID。
pub(in crate::app) fn resolve_bilibili_cid(view: &BiliViewData, page: Option<usize>) -> Option<u64> {
    if let Some(index) = page.and_then(|value| value.checked_sub(1)) {
        if let Some(cid) = view
            .pages
            .as_ref()
            .and_then(|pages| pages.get(index))
            .and_then(|page| page.cid)
        {
            return Some(cid);
        }
    }

    view.pages
        .as_ref()
        .and_then(|pages| pages.first())
        .and_then(|page| page.cid)
}

/// 调用 B 站播放信息接口获取 DASH 流与字幕元数据（自动创建客户端）。
pub(in crate::app) async fn fetch_bilibili_playurl_async(
    request: &DownloadRequest,
    locator: &BiliVideoLocator,
    view: &BiliViewData,
    cid: u64,
) -> Result<BiliPlayurlData, String> {
    let client = build_bilibili_http_client_async(request).await?;
    fetch_bilibili_playurl_with_client_async(&client, request, locator, view, cid).await
}

/// 判断 Cookie 请求头中是否包含有效的 B 站登录态（非空 `SESSDATA`）。
fn has_bili_login_cookie(cookie_header: Option<&str>) -> bool {
    cookie_header
        .map(|header| {
            header.split(';').any(|part| {
                let Some((name, value)) = part.trim().split_once('=') else {
                    return false;
                };
                name.trim().eq_ignore_ascii_case("SESSDATA") && !value.trim().is_empty()
            })
        })
        .unwrap_or(false)
}

/// 使用已有 HTTP 客户端调用 B 站播放信息接口；若遇 WBI 失效（-403/-352）自动刷新 WBI 缓存重试一次。
pub(in crate::app) async fn fetch_bilibili_playurl_with_client_async(
    client: &reqwest::Client,
    request: &DownloadRequest,
    locator: &BiliVideoLocator,
    view: &BiliViewData,
    cid: u64,
) -> Result<BiliPlayurlData, String> {
    let raw_cookie_header = resolve_bili_cookie_header_async(None).await;
    let is_logged_in = has_bili_login_cookie(raw_cookie_header.as_deref());
    let mut base_params = vec![
        ("cid".to_string(), cid.to_string()),
        ("fnval".to_string(), "4048".to_string()),
        ("fourk".to_string(), "1".to_string()),
    ];
    // 未登录时附带 qn=80 / fnver=0 / try_look=1 及访客指纹 Cookie（buvid3/buvid4），
    // 以支持 B 站官方未登录高清试看（最高普通 1080P）；
    // 已登录账号不附带这些参数，完全沿用原有登录态/大会员画质解析逻辑。
    let cookie_header = if is_logged_in {
        raw_cookie_header
    } else {
        base_params.push(("qn".to_string(), "80".to_string()));
        base_params.push(("fnver".to_string(), "0".to_string()));
        base_params.push(("try_look".to_string(), "1".to_string()));
        build_bilibili_cookie_header_with_buvid_async(client, raw_cookie_header, false).await
    };

    if let Some(bvid) = locator.bvid.as_deref().or(view.bvid.as_deref()) {
        base_params.push(("bvid".to_string(), bvid.to_string()));
    } else if let Some(aid) = locator.aid.or(view.aid) {
        base_params.push(("avid".to_string(), aid.to_string()));
    } else {
        return Err("未能从 B 站链接解析到视频 ID".to_string());
    }

    let referer = if request.url.starts_with("https://www.bilibili.com/")
        || request.url.starts_with("https://m.bilibili.com/")
    {
        request.url.as_str()
    } else {
        "https://www.bilibili.com/"
    };

    let playurl_api = if is_logged_in {
        BILI_PLAYURL_API
    } else {
        BILI_GUEST_PLAYURL_API
    };

    for attempt in 0..2 {
        let query_params = if is_logged_in {
            sign_bilibili_wbi_params_async(client, base_params.clone()).await?
        } else {
            base_params.clone()
        };
        let mut request_builder = client.get(playurl_api).header("Referer", referer);
        if let Some(cookie) = cookie_header.as_deref() {
            request_builder = request_builder.header(reqwest::header::COOKIE, cookie);
        }

        let response = request_builder
            .query(&query_params)
            .send()
            .await
            .map_err(|err| format!("调用 B 站播放信息接口失败: {err}"))?;
        let payload = response
            .json::<serde_json::Value>()
            .await
            .map_err(|err| format!("解析 B 站播放信息接口失败: {err}"))?;

        let code = payload
            .get("code")
            .and_then(serde_json::Value::as_i64)
            .unwrap_or_default();
        if code != 0 {
            if attempt == 0 && matches!(code, -403 | -352) {
                clear_bilibili_wbi_mixin_key_cache();
                continue;
            }
            let message = payload
                .get("message")
                .or_else(|| payload.get("msg"))
                .and_then(serde_json::Value::as_str)
                .map(str::trim)
                .filter(|value| !value.is_empty())
                .unwrap_or_default();
            return match code {
                87007 | 87008 => Err(
                    "该视频为 B 站充电专属内容，请先为 UP 主充电并登录对应账号后再下载"
                        .to_string(),
                ),
                -10403 => {
                    if message.contains("充电") {
                        Err(
                            "该视频为 B 站充电专属内容，请先为 UP 主充电并登录对应账号后再下载"
                                .to_string(),
                        )
                    } else {
                        Err(
                            "该视频为 B 站大会员专享或受地区限制内容，请先开通大会员并登录账号后再下载"
                                .to_string(),
                        )
                    }
                }
                -101 => Err("该视频需要登录 B 站账号后才能下载".to_string()),
                -404 => Err("该视频不存在或已被删除".to_string()),
                _ => Err(format!("B 站播放信息接口返回失败: {code}")),
            };
        }

        let data = payload
            .get("data")
            .ok_or_else(|| "B 站播放信息接口未返回有效数据".to_string())?;

        return Ok(parse_bilibili_playurl_data(data));
    }

    Err("B 站播放信息接口返回失败".to_string())
}

/// 调用 B 站播放器 WBI 接口补充字幕与自动字幕信息（复用客户端，自动补齐 buvid3/buvid4 指纹与 WBI 签名，遇风控自动刷新重试）。
pub(in crate::app) async fn fetch_bilibili_player_v2_subtitles_with_client_async(
    client: &reqwest::Client,
    locator: &BiliVideoLocator,
    view: &BiliViewData,
    cid: u64,
) -> Result<
    (
        Option<HashMap<String, Vec<SubtitleTrack>>>,
        Option<HashMap<String, Vec<SubtitleTrack>>>,
    ),
    String,
> {
    let raw_cookie_header = resolve_bili_cookie_header_async(None).await;
    let bvid = locator.bvid.as_deref().or(view.bvid.as_deref());
    let aid = locator.aid.or(view.aid);

    let mut base_query = vec![("cid".to_string(), cid.to_string())];
    if let Some(bvid) = bvid {
        base_query.push(("bvid".to_string(), bvid.to_string()));
    } else if let Some(aid) = aid {
        base_query.push(("aid".to_string(), aid.to_string()));
    }

    let referer = bvid
        .map(|id| format!("https://www.bilibili.com/video/{id}/"))
        .unwrap_or_else(|| "https://www.bilibili.com/".to_string());

    for attempt in 0..2 {
        let force_refresh_buvid = attempt > 0;
        let cookie_header = build_bilibili_cookie_header_with_buvid_async(
            client,
            raw_cookie_header.clone(),
            force_refresh_buvid,
        )
        .await;
        let signed_query = sign_bilibili_wbi_params_async(client, base_query.clone())
            .await
            .unwrap_or_else(|_| base_query.clone());

        let mut request_builder = client
            .get(BILI_PLAYER_V2_API)
            .header("Accept", "application/json, text/plain, */*")
            .header("Origin", "https://www.bilibili.com")
            .header("Referer", referer.as_str());
        if let Some(cookie) = cookie_header.as_deref() {
            request_builder = request_builder.header(reqwest::header::COOKIE, cookie);
        }

        let response = request_builder
            .query(&signed_query)
            .send()
            .await
            .map_err(|err| format!("调用 B 站字幕接口失败: {err}"))?;
        let status = response.status();
        if status.as_u16() == 412 && attempt == 0 {
            clear_bilibili_wbi_mixin_key_cache();
            continue;
        }
        if !status.is_success() {
            break;
        }

        let Ok(payload) = response.json::<serde_json::Value>().await else {
            if attempt == 0 {
                clear_bilibili_wbi_mixin_key_cache();
                continue;
            }
            break;
        };

        let code = payload
            .get("code")
            .and_then(serde_json::Value::as_i64)
            .unwrap_or_default();
        if matches!(code, -352 | -403) && attempt == 0 {
            clear_bilibili_wbi_mixin_key_cache();
            continue;
        }
        if code == 0 {
            let parsed = payload
                .get("data")
                .and_then(|data| data.get("subtitle"))
                .map(parse_bilibili_subtitle_data)
                .unwrap_or_default();
            if parsed.0.is_some() || parsed.1.is_some() {
                return Ok(parsed);
            }
            return Ok(parsed);
        }
        break;
    }

    // 兜底：若 WBI 接口受限，再尝试非 WBI 的 x/player/v2 接口
    let cookie_header =
        build_bilibili_cookie_header_with_buvid_async(client, raw_cookie_header, false).await;
    let mut fallback_req = client
        .get("https://api.bilibili.com/x/player/v2")
        .header("Accept", "application/json, text/plain, */*")
        .header("Origin", "https://www.bilibili.com")
        .header("Referer", referer.as_str());
    if let Some(cookie) = cookie_header.as_deref() {
        fallback_req = fallback_req.header(reqwest::header::COOKIE, cookie);
    }
    if let Ok(resp) = fallback_req.query(&base_query).send().await {
        if resp.status().is_success() {
            if let Ok(payload) = resp.json::<serde_json::Value>().await {
                let code = payload
                    .get("code")
                    .and_then(serde_json::Value::as_i64)
                    .unwrap_or(-1);
                if code == 0 {
                    return Ok(payload
                        .get("data")
                        .and_then(|data| data.get("subtitle"))
                        .map(parse_bilibili_subtitle_data)
                        .unwrap_or_default());
                }
            }
        }
    }

    Ok((None, None))
}

/// 构建用于 B 站官方接口请求的 HTTP 客户端（复用进程级连接池）。
pub(in crate::app) async fn build_bilibili_http_client_async(
    request: &DownloadRequest,
) -> Result<reqwest::Client, String> {
    static BILI_API_CLIENT: OnceLock<Result<reqwest::Client, String>> = OnceLock::new();
    BILI_API_CLIENT
        .get_or_init(|| {
            let mut default_headers = reqwest::header::HeaderMap::new();
            default_headers.insert(
                reqwest::header::ACCEPT_ENCODING,
                reqwest::header::HeaderValue::from_static("identity"),
            );

            configure_bilibili_http_client_builder(
                reqwest::Client::builder()
                    .default_headers(default_headers)
                    .user_agent(BILI_USER_AGENT)
                    .timeout(std::time::Duration::from_secs(10)),
                request,
            )?
            .build()
            .map_err(|err| format!("创建 B 站解析客户端失败: {err}"))
        })
        .clone()
}

pub(in crate::app) static BILI_BUVID_COOKIE_CACHE: OnceLock<Mutex<Option<(String, u64)>>> = OnceLock::new();

/// 获取并缓存 B 站访客指纹 Cookie（buvid3 / buvid4），避免收藏夹等接口未带指纹时触发 HTTP 412。
pub(in crate::app) async fn resolve_bilibili_buvid_cookie_async(
    client: &reqwest::Client,
    force_refresh: bool,
) -> Option<String> {
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|duration| duration.as_secs())
        .unwrap_or_default();

    if !force_refresh {
        if let Ok(guard) = BILI_BUVID_COOKIE_CACHE.get_or_init(|| Mutex::new(None)).lock() {
            if let Some((cached, fetched_at)) = guard.as_ref() {
                if now.saturating_sub(*fetched_at) < BILI_BUVID_CACHE_TTL_SECONDS {
                    return Some(cached.clone());
                }
            }
        }
    }

    let response = client
        .get(BILI_FINGER_SPI_API)
        .header("Accept", "application/json, text/plain, */*")
        .header("Origin", "https://www.bilibili.com")
        .header("Referer", "https://www.bilibili.com/")
        .send()
        .await
        .ok()?;
    if !response.status().is_success() {
        return None;
    }
    let payload = response.json::<serde_json::Value>().await.ok()?;
    let b3 = payload
        .get("data")
        .and_then(|data| data.get("b_3"))
        .and_then(serde_json::Value::as_str)
        .map(str::trim)
        .filter(|value| !value.is_empty())?;
    let b4 = payload
        .get("data")
        .and_then(|data| data.get("b_4"))
        .and_then(serde_json::Value::as_str)
        .map(str::trim)
        .filter(|value| !value.is_empty());

    let cookie = match b4 {
        Some(b4_val) => format!("buvid3={b3}; buvid4={b4_val}"),
        None => format!("buvid3={b3}"),
    };

    if let Ok(mut guard) = BILI_BUVID_COOKIE_CACHE.get_or_init(|| Mutex::new(None)).lock() {
        *guard = Some((cookie.clone(), now));
    }

    Some(cookie)
}

/// 将用户已有 B 站 Cookie 与访客指纹（buvid3 / buvid4）合并，避免缺失 buvid3 导致 412 风控拦截。
pub(in crate::app) async fn build_bilibili_cookie_header_with_buvid_async(
    client: &reqwest::Client,
    base_cookie: Option<String>,
    force_refresh_buvid: bool,
) -> Option<String> {
    let trimmed_base = base_cookie
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(str::to_string);

    if let Some(ref existing) = trimmed_base {
        if !force_refresh_buvid && existing.to_ascii_lowercase().contains("buvid3=") {
            return Some(existing.clone());
        }
    }

    let buvid = resolve_bilibili_buvid_cookie_async(client, force_refresh_buvid).await;
    match (trimmed_base, buvid) {
        (Some(existing), Some(buvid_cookie)) => {
            let cleaned: Vec<&str> = existing
                .split(';')
                .map(str::trim)
                .filter(|part| {
                    if part.is_empty() {
                        return false;
                    }
                    let key = part.split_once('=').map(|(k, _)| k.trim()).unwrap_or(part);
                    !key.eq_ignore_ascii_case("buvid3") && !key.eq_ignore_ascii_case("buvid4")
                })
                .collect();
            if cleaned.is_empty() {
                Some(buvid_cookie)
            } else {
                Some(format!("{}; {buvid_cookie}", cleaned.join("; ")))
            }
        }
        (Some(existing), None) => Some(existing),
        (None, Some(buvid_cookie)) => Some(buvid_cookie),
        (None, None) => None,
    }
}

/// 读取 B 站接口响应并反序列化为目标类型。
pub(in crate::app) async fn read_bilibili_json_response<T>(
    response: reqwest::Response,
    context: &str,
) -> Result<T, String>
where
    T: serde::de::DeserializeOwned,
{
    let status = response.status();
    let body = response
        .bytes()
        .await
        .map_err(|err| format!("读取 {context} 响应失败: {err}"))?;

    if let Ok(value) = serde_json::from_slice::<T>(&body) {
        return Ok(value);
    }

    let text = String::from_utf8_lossy(&body);
    serde_json::from_str::<T>(&text).map_err(|err| {
        if status == reqwest::StatusCode::PRECONDITION_FAILED {
            return format!(
                "{context}触发风控拦截 (HTTP 412)，请先登录 B 站账号或导入浏览器 Cookie 后重试"
            );
        }
        if !status.is_success() {
            return format!("{context}请求异常 (HTTP {})", status.as_u16());
        }
        let preview = text.trim().chars().take(200).collect::<String>();
        if preview.is_empty() {
            format!("解析 {context} 失败: {err}")
        } else {
            format!("解析 {context} 失败: {err}; 响应前缀: {preview}")
        }
    })
}

/// 为 B 站请求参数补齐 WBI 签名字段。
pub(in crate::app) async fn sign_bilibili_wbi_params_async(
    client: &reqwest::Client,
    mut params: Vec<(String, String)>,
) -> Result<Vec<(String, String)>, String> {
    let mixin_key = resolve_bilibili_wbi_mixin_key_async(client).await?;
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|duration| duration.as_secs())
        .unwrap_or_default();
    params.push(("wts".to_string(), now.to_string()));
    params.sort_by(|left, right| left.0.cmp(&right.0));

    let query = build_wbi_query_string(&params);
    let rid = format!("{:x}", md5::compute(format!("{query}{mixin_key}")));
    params.push(("w_rid".to_string(), rid));
    Ok(params)
}

/// 解析并缓存当前可用的 B 站 WBI mixin key。
pub(in crate::app) async fn resolve_bilibili_wbi_mixin_key_async(client: &reqwest::Client) -> Result<String, String> {
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|duration| duration.as_secs())
        .unwrap_or_default();
    if let Ok(cached) = bili_wbi_mixin_key_cache().lock() {
        if let Some(entry) = cached.as_ref().filter(|entry| entry.expires_at > now) {
            return Ok(entry.mixin_key.clone());
        }
    }

    let response = client
        .get(BILI_NAV_API)
        .header("Referer", "https://www.bilibili.com")
        .send()
        .await
        .map_err(|err| format!("获取 B 站 WBI 签名信息失败: {err}"))?;
    let payload = read_bilibili_json_response::<BiliApiEnvelope<BiliNavDataForWbi>>(
        response,
        "B 站 WBI 签名信息",
    )
    .await?;
    let data = payload
        .data
        .ok_or_else(|| "B 站 WBI 签名信息为空".to_string())?;
    let wbi = data
        .wbi_img
        .ok_or_else(|| "B 站 WBI 签名图片信息为空".to_string())?;

    let img_key = extract_bilibili_wbi_key(wbi.img_url.as_deref())?;
    let sub_key = extract_bilibili_wbi_key(wbi.sub_url.as_deref())?;
    let mixin_key = build_bilibili_mixin_key(&(img_key + &sub_key));
    if let Ok(mut cached) = bili_wbi_mixin_key_cache().lock() {
        *cached = Some(BiliWbiMixinKeyCacheEntry {
            mixin_key: mixin_key.clone(),
            expires_at: now.saturating_add(BILI_WBI_CACHE_TTL_SECONDS),
        });
    }
    Ok(mixin_key)
}

/// 提取对应内容中的关键字段。
pub(in crate::app) fn extract_bilibili_wbi_key(url: Option<&str>) -> Result<String, String> {
    let raw = url
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .ok_or_else(|| "B 站 WBI 签名图片地址为空".to_string())?;
    let file_name = raw
        .rsplit('/')
        .next()
        .and_then(|value| value.split('.').next())
        .filter(|value| !value.is_empty())
        .ok_or_else(|| "B 站 WBI 签名图片 key 解析失败".to_string())?;
    Ok(file_name.to_string())
}

/// 按 B 站规则从原始 key 派生 mixin key。
pub(in crate::app) fn build_bilibili_mixin_key(raw: &str) -> String {
    BILI_WBI_MIXIN_KEY_ENC_TAB
        .iter()
        .filter_map(|index| raw.chars().nth(*index))
        .take(32)
        .collect()
}

/// 按 WBI 签名规则拼接待哈希的查询字符串。
pub(in crate::app) fn build_wbi_query_string(params: &[(String, String)]) -> String {
    params
        .iter()
        .map(|(key, value)| {
            let filtered = value
                .chars()
                .filter(|ch| !matches!(ch, '!' | '\'' | '(' | ')' | '*'))
                .collect::<String>();
            format!(
                "{}={}",
                percent_encode_query_component(key),
                percent_encode_query_component(&filtered)
            )
        })
        .collect::<Vec<_>>()
        .join("&")
}

/// 对查询参数片段执行百分号编码。
pub(in crate::app) fn percent_encode_query_component(value: &str) -> String {
    let mut encoded = String::new();
    for byte in value.as_bytes() {
        match *byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                encoded.push(*byte as char)
            }
            _ => encoded.push_str(&format!("%{:02X}", byte)),
        }
    }
    encoded
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wbi_key_mixin_and_query_encoding() {
        let key = extract_bilibili_wbi_key(Some(
            "https://i0.hdslb.com/bfs/wbi/7cd084941338484aae1ad9425b84077c.png",
        ))
        .expect("extract key");
        assert_eq!(key, "7cd084941338484aae1ad9425b84077c");
        assert!(extract_bilibili_wbi_key(None).is_err());

        let mixed = build_bilibili_mixin_key("7cd084941338484aae1ad9425b84077c4932caff0ff746eab6f01bf08b70ac45");
        assert_eq!(mixed.len(), 32);

        let qs = build_wbi_query_string(&[
            ("a".to_string(), "hello!'()* world".to_string()),
            ("b".to_string(), "123".to_string()),
        ]);
        assert_eq!(qs, "a=hello%20world&b=123");
    }

    #[test]
    fn decode_bilibili_xml_bytes_handles_utf8_and_gb18030() {
        let utf8 = "<i>测试弹幕</i>".as_bytes();
        assert!(decode_bilibili_xml_bytes(utf8).contains("测试弹幕"));

        let (gbk, _, _) = encoding_rs::GB18030.encode("<i>中文弹幕</i>");
        assert!(decode_bilibili_xml_bytes(&gbk).contains("中文弹幕"));
    }

    #[test]
    fn has_bili_login_cookie_detects_sessdata() {
        assert!(!has_bili_login_cookie(None));
        assert!(!has_bili_login_cookie(Some("")));
        assert!(!has_bili_login_cookie(Some("buvid3=abc; b_nut=123")));
        assert!(!has_bili_login_cookie(Some("SESSDATA=; buvid3=abc")));
        assert!(has_bili_login_cookie(Some("buvid3=abc; SESSDATA=token123; bili_jct=xyz")));
        assert!(has_bili_login_cookie(Some("sessdata=token123")));
    }
}
