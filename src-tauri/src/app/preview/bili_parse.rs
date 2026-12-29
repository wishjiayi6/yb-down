use std::collections::HashMap;

use super::bili_types::{
    BiliDashData, BiliDashStream, BiliDirectStream, BiliPlayurlData, BiliSubtitleData, BiliViewData,
};
use super::option_collect::{
    extract_audio_quality_value, extract_resolution_value, normalize_audio_codec,
    normalize_audio_quality, normalize_container, normalize_resolution, normalize_video_codec,
    parse_height_value,
};
use crate::app::models::{DownloadRequest, FormatInfo, SubtitleTrack, VideoInfo};

/// 解析 B 站 playurl 接口返回的 JSON，提取 DASH 流信息和字幕数据。
pub(super) fn parse_bilibili_playurl_data(value: &serde_json::Value) -> BiliPlayurlData {
    let dash = value.get("dash").map(parse_bilibili_dash_data);
    let (subtitles, automatic_captions) = value
        .get("subtitle")
        .map(parse_bilibili_subtitle_data)
        .unwrap_or_default();
    BiliPlayurlData {
        timelength: json_value_as_u64(value.get("timelength")),
        dash,
        subtitles,
        automatic_captions,
    }
}

/// 合并两组字幕映射表，将 fallback 中的条目补充到 primary 中。
pub(super) fn merge_bilibili_subtitle_maps(
    primary: Option<HashMap<String, Vec<SubtitleTrack>>>,
    fallback: Option<HashMap<String, Vec<SubtitleTrack>>>,
) -> Option<HashMap<String, Vec<SubtitleTrack>>> {
    let mut merged = primary.unwrap_or_default();
    for (language, tracks) in fallback.unwrap_or_default() {
        merged.entry(language).or_default().extend(tracks);
    }
    (!merged.is_empty()).then_some(merged)
}

/// 解析 B 站 DASH 数据，分别提取视频流和音频流列表。
fn parse_bilibili_dash_data(value: &serde_json::Value) -> BiliDashData {
    BiliDashData {
        video: json_value_as_array(value.get("video")).map(parse_bilibili_dash_streams),
        audio: json_value_as_array(value.get("audio")).map(parse_bilibili_dash_streams),
    }
}

/// 批量解析 B 站 DASH 流列表，将每个 JSON 对象转换为 `BiliDashStream`。
fn parse_bilibili_dash_streams(values: &[serde_json::Value]) -> Vec<BiliDashStream> {
    values.iter().map(parse_bilibili_dash_stream).collect()
}

/// 解析单个 B 站 DASH 流，提取 URL、编码、分辨率和码率等信息。
fn parse_bilibili_dash_stream(value: &serde_json::Value) -> BiliDashStream {
    BiliDashStream {
        base_url: json_value_as_string(value.get("base_url"))
            .or_else(|| json_value_as_string(value.get("baseUrl"))),
        backup_url: json_value_as_string_array(value.get("backup_url"))
            .or_else(|| json_value_as_string_array(value.get("backupUrl"))),
        codecs: json_value_as_string(value.get("codecs")),
        mime_type: json_value_as_string(value.get("mime_type"))
            .or_else(|| json_value_as_string(value.get("mimeType"))),
        width: json_value_as_u64(value.get("width")),
        height: json_value_as_u64(value.get("height")),
        bandwidth: json_value_as_u64(value.get("bandwidth")),
    }
}

/// 解析 B 站字幕数据，区分手动字幕和自动生成字幕，按语言代码分组。
pub(super) fn parse_bilibili_subtitle_data(
    value: &serde_json::Value,
) -> (
    Option<HashMap<String, Vec<SubtitleTrack>>>,
    Option<HashMap<String, Vec<SubtitleTrack>>>,
) {
    let subtitle_data = serde_json::from_value::<BiliSubtitleData>(value.clone()).ok();
    let mut subtitles = HashMap::<String, Vec<SubtitleTrack>>::new();
    let mut automatic_captions = HashMap::<String, Vec<SubtitleTrack>>::new();

    for item in subtitle_data
        .and_then(|data| data.list)
        .unwrap_or_default()
        .into_iter()
    {
        let Some(language) = item
            .lan
            .as_deref()
            .map(str::trim)
            .filter(|value| !value.is_empty())
            .map(ToString::to_string)
        else {
            continue;
        };

        let ext = item
            .subtitle_url
            .as_deref()
            .and_then(extract_extension_from_url)
            .map(ToString::to_string)
            .or_else(|| Some("json".to_string()));
        let url = item
            .subtitle_url
            .as_deref()
            .map(normalize_bilibili_subtitle_url)
            .filter(|value| !value.is_empty());
        let track = SubtitleTrack { ext, url };

        let is_auto_caption = item.ai_type.unwrap_or_default() > 0
            || language.to_ascii_lowercase().starts_with("ai-")
            || item
                .lan_doc
                .as_deref()
                .map(str::trim)
                .is_some_and(|value| value.contains("自动"));
        let target = if is_auto_caption {
            &mut automatic_captions
        } else {
            &mut subtitles
        };
        target.entry(language).or_default().push(track);
    }

    (
        (!subtitles.is_empty()).then_some(subtitles),
        (!automatic_captions.is_empty()).then_some(automatic_captions),
    )
}

/// 从 URL 路径中提取文件扩展名，去除查询参数和片段标识符。
fn extract_extension_from_url(url: &str) -> Option<&str> {
    let trimmed = url.trim();
    if trimmed.is_empty() {
        return None;
    }

    let without_query = trimmed
        .split(['?', '#'])
        .next()
        .map(str::trim)
        .filter(|value| !value.is_empty())?;
    without_query
        .rsplit('/')
        .next()
        .and_then(|segment| segment.rsplit_once('.').map(|(_, ext)| ext))
        .map(str::trim)
        .filter(|value| !value.is_empty())
}

/// 规范化 B 站字幕 URL，将 `//` 开头的省略协议链接补全为 `https://`。
fn normalize_bilibili_subtitle_url(url: &str) -> String {
    let trimmed = url.trim();
    if let Some(stripped) = trimmed.strip_prefix("//") {
        return format!("https://{stripped}");
    }
    trimmed.to_string()
}

/// 尝试将 JSON 值引用为 JSON 数组切片，非数组时返回 `None`。
fn json_value_as_array<'a>(
    value: Option<&'a serde_json::Value>,
) -> Option<&'a [serde_json::Value]> {
    value?.as_array().map(Vec::as_slice)
}

/// 提取 JSON 字符串值，去除首尾空白；若为数字则转为字符串；其余类型返回 `None`。
fn json_value_as_string(value: Option<&serde_json::Value>) -> Option<String> {
    match value? {
        serde_json::Value::String(text) => {
            let trimmed = text.trim();
            (!trimmed.is_empty()).then(|| trimmed.to_string())
        }
        serde_json::Value::Number(number) => Some(number.to_string()),
        _ => None,
    }
}

/// 从 JSON 数组中的每个元素提取字符串，过滤空值后返回字符串列表。
fn json_value_as_string_array(value: Option<&serde_json::Value>) -> Option<Vec<String>> {
    let values = value?.as_array()?;
    let collected = values
        .iter()
        .filter_map(|item| json_value_as_string(Some(item)))
        .collect::<Vec<_>>();
    (!collected.is_empty()).then_some(collected)
}

/// 将 JSON 值解析为 `u64`，支持数字和数字字符串两种形式。
fn json_value_as_u64(value: Option<&serde_json::Value>) -> Option<u64> {
    match value? {
        serde_json::Value::Number(number) => number.as_u64(),
        serde_json::Value::String(text) => text.trim().parse::<u64>().ok(),
        _ => None,
    }
}

/// 从 B 站 DASH 视频流列表中，按用户请求的分辨率、编码和容器偏好选择最佳视频流。
pub(super) fn select_bilibili_video_stream(
    streams: &[BiliDashStream],
    duration: Option<u64>,
    request: &DownloadRequest,
) -> Option<BiliDirectStream> {
    let desired_height = request
        .selected_resolution
        .as_deref()
        .and_then(|value| parse_height_value(Some(value)));
    let selected_codec = request
        .codec
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty());
    let selected_container = request
        .selected_container
        .as_deref()
        .and_then(|value| normalize_container(Some(value)));

    streams
        .iter()
        .filter_map(|stream| {
            let candidate_urls = apply_preferred_bili_cdn_host(
                prioritize_bili_cdn_urls(&collect_bilibili_stream_urls(stream)),
                request.bili_cdn_host.as_deref(),
            );
            let primary_url = candidate_urls.first()?.clone();
            let backup_urls = candidate_urls.into_iter().skip(1).collect();
            let container = extract_container_from_mime_type(stream.mime_type.as_deref())
                .unwrap_or_else(|| "mp4".to_string());
            let codec = normalize_video_codec(stream.codecs.as_deref());
            let codec_penalty = match selected_codec {
                Some(expected_codec) if codec.as_deref() == Some(expected_codec) => 0_u64,
                Some(_) => 1_000_000,
                None => 0_u64,
            };

            let resolution = normalize_resolution(None, stream.width, stream.height);
            let height = resolution
                .as_deref()
                .and_then(extract_resolution_value)
                .and_then(|value| parse_height_value(Some(value.as_str())));
            let resolution_delta = match (desired_height, height) {
                (Some(desired), Some(current)) if current <= desired => desired - current,
                (Some(desired), Some(current)) => current - desired + 10_000,
                (Some(_), None) => 20_000,
                _ => 0,
            };
            let container_penalty = match selected_container.as_deref() {
                Some(expected) if expected != container => 500_000,
                _ => 0,
            };

            Some((
                codec_penalty + container_penalty + resolution_delta,
                std::cmp::Reverse(height.unwrap_or(0)),
                std::cmp::Reverse(stream.bandwidth.unwrap_or(0)),
                BiliDirectStream {
                    url: primary_url,
                    backup_urls,
                    container,
                    codec,
                    resolution,
                    audio_quality: None,
                    total_bytes: estimate_size_from_bandwidth(duration, stream.bandwidth),
                },
            ))
        })
        .min_by_key(|(score, height, bitrate, _)| (*score, *height, *bitrate))
        .map(|(_, _, _, stream)| stream)
}

/// 从 B 站 DASH 音频流列表中，按用户请求的编码、音质和容器偏好选择最佳音频流。
pub(super) fn select_bilibili_audio_stream(
    streams: &[BiliDashStream],
    duration: Option<u64>,
    request: &DownloadRequest,
) -> Option<BiliDirectStream> {
    let selected_codec = request
        .audio_codec
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty());
    let selected_quality = request
        .audio_quality
        .as_deref()
        .and_then(extract_audio_quality_value);
    let selected_container = request
        .selected_container
        .as_deref()
        .and_then(|value| normalize_container(Some(value)));

    streams
        .iter()
        .filter_map(|stream| {
            let candidate_urls = apply_preferred_bili_cdn_host(
                prioritize_bili_cdn_urls(&collect_bilibili_stream_urls(stream)),
                request.bili_cdn_host.as_deref(),
            );
            let primary_url = candidate_urls.first()?.clone();
            let backup_urls = candidate_urls.into_iter().skip(1).collect();
            let container = extract_container_from_mime_type(stream.mime_type.as_deref())
                .map(|value| if value == "mp4" { "m4a".to_string() } else { value })
                .unwrap_or_else(|| "m4a".to_string());
            let codec = normalize_audio_codec(stream.codecs.as_deref());
            let codec_penalty = match selected_codec {
                Some(expected_codec) if codec.as_deref() == Some(expected_codec) => 0_u64,
                Some(_) => 1_000_000,
                None => 0_u64,
            };

            let quality = normalize_audio_quality(
                stream.bandwidth.map(|value| value / 1000),
                None,
                stream.codecs.as_deref(),
            );
            let quality_delta = match (
                selected_quality,
                quality.as_deref().and_then(extract_audio_quality_value),
            ) {
                (Some(desired), Some(current)) if current <= desired => desired - current,
                (Some(desired), Some(current)) => current - desired + 10_000,
                (Some(_), None) => 20_000,
                _ => 0,
            };
            let container_penalty = match selected_container.as_deref() {
                Some(expected) if expected != container => 500_000,
                _ => 0,
            };

            Some((
                codec_penalty + container_penalty + quality_delta,
                std::cmp::Reverse(stream.bandwidth.unwrap_or(0)),
                BiliDirectStream {
                    url: primary_url,
                    backup_urls,
                    container,
                    codec,
                    resolution: None,
                    audio_quality: quality,
                    total_bytes: estimate_size_from_bandwidth(duration, stream.bandwidth),
                },
            ))
        })
        .min_by_key(|(score, bitrate, _)| (*score, *bitrate))
        .map(|(_, _, stream)| stream)
}

/// 判断 B 站 CDN 主机名是否属于高 403 / 易限流的 PCDN / MCDN 劣质节点。
pub(super) fn is_deprioritized_bili_cdn_host(url: &str) -> bool {
    let Ok(parsed) = reqwest::Url::parse(url) else {
        return false;
    };
    let Some(host) = parsed.host_str() else {
        return false;
    };
    let lower = host.to_ascii_lowercase();
    const BLACKLIST: [&str; 7] = [
        "mcdn",
        "pcdn",
        "szbdyd.com",
        "mountaintoys.cn",
        "upos-sz-mirror14b.bilivideo.com",
        "nexusedgeio.com",
        "ahdohpiechei.com",
    ];
    BLACKLIST.iter().any(|pattern| lower.contains(pattern))
}

/// 收集 B 站流的全部候选 URL（`base_url` + `backup_url`），去重保序。
fn collect_bilibili_stream_urls(stream: &BiliDashStream) -> Vec<String> {
    let mut urls = Vec::new();
    let mut push_unique = |raw: &str| {
        let trimmed = raw.trim();
        if !trimmed.is_empty() && !urls.iter().any(|existing| existing == trimmed) {
            urls.push(trimmed.to_string());
        }
    };

    if let Some(base_url) = stream.base_url.as_deref() {
        push_unique(base_url);
    }
    if let Some(backups) = stream.backup_url.as_ref() {
        for backup in backups {
            push_unique(backup);
        }
    }
    urls
}

/// 对 B 站候选 CDN URL 排序：优先保留健康的官方镜像（upos 等），将 mcdn/pcdn 等劣质节点降权到末尾兜底。
pub(super) fn prioritize_bili_cdn_urls(urls: &[String]) -> Vec<String> {
    let mut preferred = Vec::new();
    let mut deprioritized = Vec::new();
    for url in urls {
        let trimmed = url.trim();
        if trimmed.is_empty() {
            continue;
        }
        if is_deprioritized_bili_cdn_host(trimmed) {
            if !deprioritized.iter().any(|item| item == trimmed) {
                deprioritized.push(trimmed.to_string());
            }
        } else if !preferred.iter().any(|item| item == trimmed) {
            preferred.push(trimmed.to_string());
        }
    }
    preferred.extend(deprioritized);
    preferred
}

/// 规范化用户配置的 B 站优先 CDN 域名，兼容纯域名、`host:port` 或带 `https://` 前缀的输入。
pub(in crate::app) fn normalize_bili_cdn_host(raw: Option<&str>) -> Option<(String, Option<u16>)> {
    let trimmed = raw?.trim();
    if trimmed.is_empty() {
        return None;
    }
    let with_scheme = if trimmed.contains("://") {
        trimmed.to_string()
    } else {
        format!("https://{trimmed}")
    };
    let parsed = reqwest::Url::parse(&with_scheme).ok()?;
    let host = parsed.host_str()?.trim().to_ascii_lowercase();
    if host.is_empty() || host.contains(' ') {
        return None;
    }
    Some((host, parsed.port()))
}

/// 判断是否为不适合跨节点改写 Host 的链接（如会员购商城课程、MCDN/PCDN 专用路径与节点）。
fn is_non_rewritable_bili_cdn_url(url: &str) -> bool {
    if url.contains("/mallxcodeboss/")
        || url.contains("gen=playurlv2_itemsvideo")
        || url.contains("/v1/resource/")
    {
        return true;
    }
    let Ok(parsed) = reqwest::Url::parse(url) else {
        return true;
    };
    let Some(host) = parsed.host_str() else {
        return true;
    };
    let lower = host.to_ascii_lowercase();
    const NON_REWRITABLE_HOSTS: [&str; 6] = [
        "mcdn",
        "pcdn",
        "szbdyd.com",
        "mountaintoys.cn",
        "nexusedgeio.com",
        "ahdohpiechei.com",
    ];
    NON_REWRITABLE_HOSTS
        .iter()
        .any(|pattern| lower.contains(pattern))
}

/// 若用户配置了优先 CDN（商业或自定义 CDN），基于候选中的健康官方链接生成替换 Host 后的直链并置顶，
/// 同时保留原有全部候选链接作为故障转移兜底。
pub(super) fn apply_preferred_bili_cdn_host(
    urls: Vec<String>,
    preferred_cdn_host: Option<&str>,
) -> Vec<String> {
    let Some((target_host, target_port)) = normalize_bili_cdn_host(preferred_cdn_host) else {
        return urls;
    };
    let Some(template_url) = urls
        .iter()
        .find(|url| !is_non_rewritable_bili_cdn_url(url) && !is_deprioritized_bili_cdn_host(url))
        .or_else(|| urls.iter().find(|url| !is_non_rewritable_bili_cdn_url(url)))
    else {
        return urls;
    };
    let Ok(mut rewritten) = reqwest::Url::parse(template_url) else {
        return urls;
    };
    if rewritten.set_host(Some(&target_host)).is_err() {
        return urls;
    }
    let _ = rewritten.set_port(target_port);
    let rewritten_str = rewritten.to_string();

    let mut result = Vec::with_capacity(urls.len() + 1);
    result.push(rewritten_str.clone());
    for url in urls {
        if url != rewritten_str {
            result.push(url);
        }
    }
    result
}

/// 将 B 站 view 接口的视频元数据与 playurl 接口的流信息合并为统一的 `VideoInfo` 结构。
pub(super) fn synthesize_bilibili_video_info(
    view: &BiliViewData,
    playurl: &BiliPlayurlData,
) -> VideoInfo {
    let duration = playurl
        .timelength
        .map(|value| (value / 1000).max(1))
        .or(view.duration);
    let dash = playurl.dash.as_ref();
    let mut formats = Vec::new();

    if let Some(video_streams) = dash.and_then(|item| item.video.as_ref()) {
        for stream in video_streams {
            formats.push(convert_bilibili_stream_to_format(stream, duration, false));
        }
    }

    if let Some(audio_streams) = dash.and_then(|item| item.audio.as_ref()) {
        for stream in audio_streams {
            formats.push(convert_bilibili_stream_to_format(stream, duration, true));
        }
    }

    VideoInfo {
        title: view.title.clone(),
        uploader: None,
        channel: None,
        uploader_uid: None,
        channel_id: None,
        upload_date: None,
        release_date: None,
        category: view.tname.clone(),
        categories: view.tname.clone().map(|value| vec![value]),
        thumbnail: view.pic.clone(),
        thumbnails: None,
        resolution: None,
        ext: None,
        vcodec: None,
        acodec: None,
        abr: None,
        asr: None,
        width: None,
        height: None,
        duration,
        filesize: None,
        filesize_approx: None,
        view_count: view.stat.as_ref().and_then(|stat| stat.view),
        channel_follower_count: None,
        uploader_follower_count: None,
        channel_creation_date: None,
        modified_date: None,
        playlist_count: None,
        availability: None,
        n_entries: None,
        subtitles: playurl.subtitles.clone(),
        automatic_captions: playurl.automatic_captions.clone(),
        formats: (!formats.is_empty()).then_some(formats),
        requested_downloads: None,
        requested_formats: None,
        audio_tracks: None,
        entries: None,
    }
}

/// 将 B 站 DASH 流信息转换为统一的 `FormatInfo` 结构，用于预览选项展示和大小估算。
fn convert_bilibili_stream_to_format(
    stream: &BiliDashStream,
    duration: Option<u64>,
    audio_only: bool,
) -> FormatInfo {
    let ext = stream
        .mime_type
        .as_deref()
        .and_then(|value| extract_container_from_mime_type(Some(value)))
        .map(|value| {
            if audio_only && value == "mp4" {
                "m4a".to_string()
            } else {
                value
            }
        });
    let bandwidth = stream.bandwidth;
    let estimated_size = estimate_size_from_bandwidth(duration, bandwidth);
    let codecs = stream.codecs.clone();

    FormatInfo {
        format_id: None,
        resolution: if audio_only {
            Some("audio only".to_string())
        } else {
            normalize_resolution(None, stream.width, stream.height)
        },
        ext,
        vcodec: if audio_only {
            Some("none".to_string())
        } else {
            codecs.clone()
        },
        acodec: if audio_only {
            codecs
        } else {
            Some("none".to_string())
        },
        url: stream.base_url.clone().or_else(|| {
            stream
                .backup_url
                .as_ref()
                .and_then(|items| items.first().cloned())
        }),
        protocol: Some("https".to_string()),
        language: None,
        format_note: None,
        language_preference: None,
        http_headers: None,
        tbr: bandwidth.map(|value| value as f64 / 1000.0),
        abr: if audio_only {
            bandwidth.map(|value| value / 1000)
        } else {
            None
        },
        asr: None,
        width: stream.width,
        height: stream.height,
        filesize: estimated_size,
        filesize_approx: estimated_size,
    }
}

/// 根据时长（秒）和码率（bps）估算文件大小（字节）。
fn estimate_size_from_bandwidth(duration: Option<u64>, bandwidth: Option<u64>) -> Option<u64> {
    let seconds = duration?;
    let bits_per_second = bandwidth?;
    Some(bits_per_second.saturating_mul(seconds) / 8)
}

/// 从 MIME 类型字符串中提取容器格式，如 `video/mp4 -> mp4`、`video/webm -> webm`。
fn extract_container_from_mime_type(mime_type: Option<&str>) -> Option<String> {
    let mime = mime_type?.trim().to_ascii_lowercase();
    if mime.contains("mp4") {
        return Some("mp4".to_string());
    }
    if mime.contains("webm") {
        return Some("webm".to_string());
    }
    if mime.contains("flv") {
        return Some("flv".to_string());
    }
    None
}

/// 从 JSON 值中提取非空字符串，数字类型转为字符串表示。
pub(super) fn parse_json_string(value: Option<&serde_json::Value>) -> Option<String> {
    match value {
        Some(serde_json::Value::String(text)) => {
            let trimmed = text.trim();
            (!trimmed.is_empty()).then(|| trimmed.to_string())
        }
        Some(serde_json::Value::Number(number)) => Some(number.to_string()),
        _ => None,
    }
}

/// 从 JSON 值中解析 `u64`，支持整数、浮点数（四舍五入）和数字字符串。
pub(super) fn parse_json_u64(value: Option<&serde_json::Value>) -> Option<u64> {
    match value {
        Some(serde_json::Value::Number(number)) => {
            if let Some(unsigned) = number.as_u64() {
                Some(unsigned)
            } else {
                number.as_f64().map(|float| float.round().max(0.0) as u64)
            }
        }
        Some(serde_json::Value::String(text)) => text
            .trim()
            .parse::<f64>()
            .ok()
            .map(|float| float.round().max(0.0) as u64),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn prioritize_bili_cdn_urls_deprioritizes_mcdn_and_pcdn_hosts() {
        let mcdn = "https://xy123.mcdn.bilivideo.cn:4483/video.m4s".to_string();
        let mirror14b = "https://upos-sz-mirror14b.bilivideo.com/video.m4s".to_string();
        let upos = "https://upos-sz-mirror08c.bilivideo.com/video.m4s".to_string();
        let ordered = prioritize_bili_cdn_urls(&[mcdn.clone(), mirror14b.clone(), upos.clone()]);
        assert_eq!(ordered, vec![upos, mcdn, mirror14b]);
    }

    #[test]
    fn apply_preferred_bili_cdn_host_prepends_rewritten_url_and_keeps_fallbacks() {
        let upos = "https://upos-sz-mirror08c.bilivideo.com/upgcxcode/video.m4s?e=123".to_string();
        let mcdn = "https://xy123.mcdn.bilivideo.cn:4483/video.m4s?e=123".to_string();
        let ordered = apply_preferred_bili_cdn_host(
            vec![upos.clone(), mcdn.clone()],
            Some("https://upos-sz-mirrorcos.bilivideo.com/"),
        );
        assert_eq!(
            ordered,
            vec![
                "https://upos-sz-mirrorcos.bilivideo.com/upgcxcode/video.m4s?e=123".to_string(),
                upos,
                mcdn,
            ]
        );

        let mall = "https://upos-sz-mirror08c.bilivideo.com/mallxcodeboss/video.m4s".to_string();
        assert_eq!(
            apply_preferred_bili_cdn_host(
                vec![mall.clone()],
                Some("upos-sz-mirrorcos.bilivideo.com")
            ),
            vec![mall]
        );

        let mcdn_only = "https://xy123.mcdn.bilivideo.cn:4483/v1/resource/123-1-30080.m4s".to_string();
        assert_eq!(
            apply_preferred_bili_cdn_host(
                vec![mcdn_only.clone()],
                Some("upos-sz-mirrorcos.bilivideo.com")
            ),
            vec![mcdn_only]
        );

        let mirror14b = "https://upos-sz-mirror14b.bilivideo.com/upgcxcode/video.m4s?e=123".to_string();
        assert_eq!(
            apply_preferred_bili_cdn_host(
                vec![mirror14b.clone()],
                Some("upos-sz-mirrorcos.bilivideo.com")
            ),
            vec![
                "https://upos-sz-mirrorcos.bilivideo.com/upgcxcode/video.m4s?e=123".to_string(),
                mirror14b,
            ]
        );
    }

    #[test]
    fn normalize_bili_cdn_host_supports_plain_port_scheme_and_rejects_empty() {
        assert_eq!(
            normalize_bili_cdn_host(Some("  UPOS-SZ-MIRRORCOS.BILIVIDEO.COM  ")),
            Some(("upos-sz-mirrorcos.bilivideo.com".to_string(), None))
        );
        assert_eq!(
            normalize_bili_cdn_host(Some("https://upos-sz-mirrorhw.bilivideo.com:8443/path")),
            Some(("upos-sz-mirrorhw.bilivideo.com".to_string(), Some(8443)))
        );
        assert_eq!(
            normalize_bili_cdn_host(Some("upos-sz-mirrorali.bilivideo.com:443")),
            Some(("upos-sz-mirrorali.bilivideo.com".to_string(), None))
        );
        assert_eq!(normalize_bili_cdn_host(Some("   ")), None);
        assert_eq!(normalize_bili_cdn_host(None), None);
    }

    #[test]
    fn parse_bilibili_playurl_and_subtitle_data() {
        let playurl = serde_json::json!({
            "dash": {
                "duration": 120,
                "video": [
                    {
                        "id": 80,
                        "baseUrl": "https://upos-sz-mirrorcos.bilivideo.com/v.m4s",
                        "backupUrl": ["https://upos-sz-mirrorhw.bilivideo.com/v.m4s"],
                        "bandwidth": 3000000,
                        "mimeType": "video/mp4",
                        "codecs": "avc1.640032",
                        "width": 1920,
                        "height": 1080
                    }
                ],
                "audio": [
                    {
                        "id": 30280,
                        "baseUrl": "https://upos-sz-mirrorcos.bilivideo.com/a.m4s",
                        "bandwidth": 192000,
                        "mimeType": "audio/mp4",
                        "codecs": "mp4a.40.2"
                    }
                ]
            }
        });
        let parsed: BiliPlayurlData = serde_json::from_value(playurl).expect("deserialize playurl");
        let dash = parsed.dash.expect("dash");
        assert_eq!(dash.video.as_ref().unwrap().len(), 1);
        assert_eq!(dash.audio.as_ref().unwrap().len(), 1);
        assert_eq!(dash.video.as_ref().unwrap()[0].height, Some(1080));

        let sub_data = serde_json::json!({
            "subtitles": [
                {
                    "lan": "zh-CN",
                    "subtitle_url": "//aisubtitle.hdslb.com/zh.json"
                },
                {
                    "lan": "ai-zh",
                    "ai_type": 1,
                    "subtitle_url": "https://aisubtitle.hdslb.com/ai-zh.json"
                }
            ]
        });
        let (manual, auto) = parse_bilibili_subtitle_data(&sub_data);
        let manual = manual.unwrap_or_default();
        let auto = auto.unwrap_or_default();
        assert!(manual.contains_key("zh-CN") || auto.contains_key("zh-CN"));
        assert!(auto.contains_key("ai-zh"));
        assert_eq!(
            manual
                .get("zh-CN")
                .or_else(|| auto.get("zh-CN"))
                .and_then(|v| v.first())
                .and_then(|t| t.url.as_deref()),
            Some("https://aisubtitle.hdslb.com/zh.json")
        );
    }
}
