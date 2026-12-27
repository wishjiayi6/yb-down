use std::collections::HashMap;

use super::url_helpers::is_youtube_url;
use crate::app::models::{
    AudioTrack, DownloadRequest, FormatInfo, SubtitleOption, SubtitleTrack, ThumbnailInfo,
    VideoInfo, VideoOption, YtDlpAudioTrackInfo,
};

/// 规范化分辨率表示，优先使用原始字符串，否则根据宽高生成 "WxH" 或 "HP" 格式。
pub(in crate::app) fn normalize_resolution(
    resolution: Option<&str>,
    width: Option<u64>,
    height: Option<u64>,
) -> Option<String> {
    if let Some(value) = resolution.map(str::trim).filter(|value| !value.is_empty()) {
        if value != "audio only" && value != "unknown" {
            return Some(value.to_string());
        }
    }

    match (width, height) {
        (Some(w), Some(h)) if w > 0 && h > 0 => Some(format!("{w}x{h}")),
        (_, Some(h)) if h > 0 => Some(format!("{h}P")),
        _ => None,
    }
}

/// 规范化容器/扩展名，转为小写并过滤 none/unknown 等无效值。
pub(in crate::app) fn normalize_container(ext: Option<&str>) -> Option<String> {
    ext.map(str::trim)
        .filter(|value| !value.is_empty() && *value != "none" && *value != "unknown")
        .map(|value| value.to_ascii_lowercase())
}

/// 将目标值移到列表最前面，用于优先排序。
pub(in crate::app) fn prioritize_value(values: &mut Vec<String>, target: &str) {
    if let Some(index) = values.iter().position(|value| value == target) {
        let value = values.remove(index);
        values.insert(0, value);
    }
}

/// 根据音频码率、采样率或编码名生成音质标签（如 "128K"、"48kHz"、"AAC"）。
pub(in crate::app) fn normalize_audio_quality(
    abr: Option<u64>,
    asr: Option<u64>,
    acodec: Option<&str>,
) -> Option<String> {
    if let Some(abr) = abr.filter(|value| *value > 0) {
        return Some(format!("{abr}K"));
    }

    if let Some(asr) = asr.filter(|value| *value > 0) {
        return Some(format!("{}kHz", asr / 1000));
    }

    acodec
        .map(str::trim)
        .filter(|value| !value.is_empty() && *value != "none" && *value != "unknown")
        .map(map_audio_codec_label)
}

/// 规范化视频编码标识，过滤 none/unknown 后映射为用户友好标签。
pub(in crate::app) fn normalize_video_codec(vcodec: Option<&str>) -> Option<String> {
    vcodec
        .map(str::trim)
        .filter(|value| !value.is_empty() && *value != "none" && *value != "unknown")
        .map(map_video_codec_label)
}

/// 规范化音频编码标识，过滤 none/unknown 后映射为用户友好标签。
pub(in crate::app) fn normalize_audio_codec(acodec: Option<&str>) -> Option<String> {
    acodec
        .map(str::trim)
        .filter(|value| !value.is_empty() && *value != "none" && *value != "unknown")
        .map(map_audio_codec_label)
}

/// 将视频编码原始标识映射为用户友好的显示标签（如 avc1→H.264, hev1→H.265/HEVC）。
pub(in crate::app) fn map_video_codec_label(value: &str) -> String {
    let lower = value.to_ascii_lowercase();
    if lower.contains("av01") || lower == "av1" {
        "AV1".to_string()
    } else if lower.contains("hev1") || lower.contains("hvc1") || lower.contains("hevc") {
        "H.265 / HEVC".to_string()
    } else if lower.contains("avc1") || lower.contains("h264") {
        "H.264".to_string()
    } else if lower.contains("vp9") || lower.contains("vp09") {
        "VP9".to_string()
    } else {
        value.to_string()
    }
}

/// 将音频编码原始标识映射为用户友好的显示标签（如 mp4a→AAC, opus→Opus）。
pub(in crate::app) fn map_audio_codec_label(value: &str) -> String {
    let lower = value.to_ascii_lowercase();
    if lower.contains("aac") {
        "AAC".to_string()
    } else if lower.contains("mp4a") {
        "AAC".to_string()
    } else if lower.contains("opus") {
        "Opus".to_string()
    } else if lower.contains("vorbis") {
        "Vorbis".to_string()
    } else if lower.contains("mp3") {
        "MP3".to_string()
    } else if lower.contains("flac") {
        "FLAC".to_string()
    } else {
        value.to_string()
    }
}

/// 从格式列表中收集所有可用分辨率选项，按高度降序排列，并附带预估文件大小。
pub(in crate::app) fn collect_resolution_options(
    formats: Option<&[FormatInfo]>,
    duration: Option<u64>,
    media_mode: &str,
    container: Option<&str>,
    _codec: Option<&str>,
    _audio_codec: Option<&str>,
    _audio_quality: Option<&str>,
) -> Vec<VideoOption> {
    let mut pairs: Vec<(u64, String)> = Vec::new();
    for format in formats.unwrap_or(&[]) {
        if !matches_video_option_container(format, media_mode, container) {
            continue;
        }
        if let Some(label) =
            normalize_resolution(format.resolution.as_deref(), format.width, format.height)
        {
            let value = format.height.or(format.width).unwrap_or(0);
            if !pairs.iter().any(|(_, existing)| existing == &label) {
                pairs.push((value, label));
            }
        }
    }
    pairs.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.cmp(&b.1)));
    pairs
        .into_iter()
        .map(|(_, label)| {
            let value = extract_resolution_value(&label).unwrap_or_else(|| label.clone());
            let total_bytes = estimate_exact_selected_total_bytes(
                formats,
                duration,
                media_mode,
                Some(value.as_str()),
                container,
                None,
                None,
                None,
            );
            VideoOption {
                value,
                label,
                total_bytes,
            }
        })
        .collect()
}

/// 精确估算指定分辨率、编码和音质组合下的总文件大小。
pub(in crate::app) fn estimate_exact_selected_total_bytes(
    formats: Option<&[FormatInfo]>,
    duration: Option<u64>,
    media_mode: &str,
    resolution: Option<&str>,
    container: Option<&str>,
    codec: Option<&str>,
    audio_codec: Option<&str>,
    audio_quality: Option<&str>,
) -> Option<u64> {
    let formats = formats.unwrap_or(&[]);
    match media_mode {
        "audio" => estimate_best_audio_only_bytes(
            formats,
            duration,
            preferred_audio_ext(container),
            audio_codec,
            audio_quality,
        ),
        "video" => estimate_exact_video_total_bytes(
            formats,
            duration,
            resolution,
            preferred_video_ext(container),
            codec,
            None,
            None,
            false,
        ),
        _ => estimate_exact_video_total_bytes(
            formats,
            duration,
            resolution,
            preferred_video_ext(container),
            codec,
            audio_codec,
            audio_quality,
            true,
        ),
    }
}

/// 估算指定分辨率、编码和音质组合下的总文件大小，优先选择最佳匹配流。
pub(in crate::app) fn estimate_selected_total_bytes(
    formats: Option<&[FormatInfo]>,
    duration: Option<u64>,
    media_mode: &str,
    resolution: Option<&str>,
    container: Option<&str>,
    codec: Option<&str>,
    audio_codec: Option<&str>,
    audio_quality: Option<&str>,
) -> Option<u64> {
    let formats = formats.unwrap_or(&[]);

    match media_mode {
        "audio" => estimate_best_audio_only_bytes(
            formats,
            duration,
            preferred_audio_ext(container),
            audio_codec,
            audio_quality,
        ),
        "video" => estimate_best_video_total_bytes(
            formats,
            duration,
            resolution,
            preferred_video_ext(container),
            codec,
            audio_codec,
            audio_quality,
            false,
        ),
        _ => estimate_best_video_total_bytes(
            formats,
            duration,
            resolution,
            preferred_video_ext(container),
            codec,
            audio_codec,
            audio_quality,
            true,
        ),
    }
}

/// 解析用户选中的选项值，若为空则回退到选项列表的第一个值。
pub(in crate::app) fn resolve_selected_option_value(
    selected: Option<&str>,
    options: &[VideoOption],
) -> Option<String> {
    selected
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(|value| value.to_string())
        .or_else(|| options.first().map(|option| option.value.clone()))
}

/// 解析用户选中的选项值，仅在选项列表中存在匹配项时返回，否则返回 None。
pub(in crate::app) fn resolve_selected_option_value_preserve_empty(
    selected: Option<&str>,
    options: &[VideoOption],
) -> Option<String> {
    selected
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .filter(|value| options.iter().any(|option| option.value == *value))
        .map(|value| value.to_string())
}

/// 根据容器格式返回偏好的视频文件扩展名（如 mp4→mp4, webm→webm）。
pub(in crate::app) fn preferred_video_ext(container: Option<&str>) -> Option<&'static str> {
    match container.map(str::trim).filter(|value| !value.is_empty()) {
        Some("mp4") | Some("mov") => Some("mp4"),
        Some("webm") => Some("webm"),
        _ => None,
    }
}

/// 根据容器格式返回偏好的音频文件扩展名（如 mp4→m4a, webm→webm）。
pub(in crate::app) fn preferred_audio_ext(container: Option<&str>) -> Option<&'static str> {
    match container.map(str::trim).filter(|value| !value.is_empty()) {
        Some("mp4") | Some("mov") => Some("m4a"),
        Some("webm") => Some("webm"),
        _ => None,
    }
}

/// 估算最佳视频流的总字节数，可选包含对应音频流大小。
pub(in crate::app) fn estimate_best_video_total_bytes(
    formats: &[FormatInfo],
    duration: Option<u64>,
    resolution: Option<&str>,
    preferred_ext: Option<&str>,
    codec: Option<&str>,
    audio_codec: Option<&str>,
    audio_quality: Option<&str>,
    include_audio: bool,
) -> Option<u64> {
    let video_only =
        select_best_video_stream_bytes(formats, duration, resolution, preferred_ext, codec, false);
    let muxed =
        select_best_video_stream_bytes(formats, duration, resolution, preferred_ext, codec, true);

    if include_audio {
        let audio = estimate_best_audio_only_bytes(
            formats,
            duration,
            preferred_audio_ext(preferred_ext),
            audio_codec,
            audio_quality,
        );
        match (video_only, audio, muxed) {
            (Some(video), Some(audio), _) => Some(video.saturating_add(audio)),
            (_, _, Some(total)) => Some(total),
            (Some(video), None, _) => Some(video),
            _ => None,
        }
    } else {
        video_only.or(muxed)
    }
}

/// 精确估算指定分辨率的视频流总字节数，可选包含对应音频流大小。
pub(in crate::app) fn estimate_exact_video_total_bytes(
    formats: &[FormatInfo],
    duration: Option<u64>,
    resolution: Option<&str>,
    preferred_ext: Option<&str>,
    codec: Option<&str>,
    audio_codec: Option<&str>,
    audio_quality: Option<&str>,
    include_audio: bool,
) -> Option<u64> {
    let video_only =
        select_exact_video_stream_bytes(formats, duration, resolution, preferred_ext, codec, false);
    let muxed =
        select_exact_video_stream_bytes(formats, duration, resolution, preferred_ext, codec, true);

    if include_audio {
        let audio = estimate_best_audio_only_bytes(
            formats,
            duration,
            preferred_audio_ext(preferred_ext).or_else(|| match preferred_ext {
                Some("mp4") => Some("m4a"),
                Some("webm") => Some("webm"),
                _ => None,
            }),
            audio_codec,
            audio_quality,
        );
        match (video_only, audio, muxed) {
            (Some(video), Some(audio), _) => Some(video.saturating_add(audio)),
            (_, _, Some(total)) => Some(total),
            (Some(video), None, _) => Some(video),
            _ => None,
        }
    } else {
        video_only.or(muxed)
    }
}

/// 从格式列表中选择最佳视频流的预估字节数，按分辨率匹配度和容器偏好排序。
pub(in crate::app) fn select_best_video_stream_bytes(
    formats: &[FormatInfo],
    duration: Option<u64>,
    resolution: Option<&str>,
    preferred_ext: Option<&str>,
    codec: Option<&str>,
    require_audio: bool,
) -> Option<u64> {
    let desired_height = parse_height_value(resolution);
    let mut exact_preferred = None::<u64>;
    let mut exact_generic = None::<u64>;
    let mut lte_preferred = None::<u64>;
    let mut lte_generic = None::<u64>;
    let mut any_preferred = None::<u64>;
    let mut any_generic = None::<u64>;

    for format in formats {
        let total_bytes = estimate_format_total_bytes(format, duration);
        let has_video = has_video_track(format);
        let has_audio = format
            .acodec
            .as_deref()
            .map(str::trim)
            .is_some_and(|value| !value.is_empty() && value != "none" && value != "unknown");

        if !has_video || has_audio != require_audio {
            continue;
        }

        if let Some(selected_codec) = codec.filter(|value| !value.is_empty()) {
            let normalized = normalize_video_codec(format.vcodec.as_deref());
            if normalized.as_deref() != Some(selected_codec) {
                continue;
            }
        }

        let matches_preferred_ext = preferred_ext.is_none()
            || normalize_container(format.ext.as_deref()).as_deref() == preferred_ext;
        let height =
            normalize_resolution(format.resolution.as_deref(), format.width, format.height)
                .and_then(|label| extract_resolution_value(&label))
                .and_then(|value| parse_height_value(Some(value.as_str())));

        let is_exact = desired_height
            .zip(height)
            .is_some_and(|(desired, current)| desired == current);
        let is_lte = desired_height
            .zip(height)
            .is_some_and(|(desired, current)| current <= desired);

        match (is_exact, is_lte, matches_preferred_ext) {
            (true, _, true) => {
                exact_preferred = choose_larger_estimate(exact_preferred, total_bytes)
            }
            (true, _, false) => exact_generic = choose_larger_estimate(exact_generic, total_bytes),
            (false, true, true) => {
                lte_preferred = choose_larger_estimate(lte_preferred, total_bytes)
            }
            (false, true, false) => lte_generic = choose_larger_estimate(lte_generic, total_bytes),
            (_, _, true) => any_preferred = choose_larger_estimate(any_preferred, total_bytes),
            _ => any_generic = choose_larger_estimate(any_generic, total_bytes),
        }
    }

    if desired_height.is_some() {
        exact_preferred
            .or(exact_generic)
            .or(lte_preferred)
            .or(lte_generic)
    } else {
        any_preferred.or(any_generic)
    }
}

/// 从格式列表中精确选择指定分辨率视频流的预估字节数。
pub(in crate::app) fn select_exact_video_stream_bytes(
    formats: &[FormatInfo],
    duration: Option<u64>,
    resolution: Option<&str>,
    preferred_ext: Option<&str>,
    codec: Option<&str>,
    require_audio: bool,
) -> Option<u64> {
    let desired_height = parse_height_value(resolution);
    let mut exact_preferred = None::<u64>;
    let mut exact_generic = None::<u64>;

    for format in formats {
        let total_bytes = estimate_format_total_bytes(format, duration);
        let has_video = has_video_track(format);
        let has_audio = format
            .acodec
            .as_deref()
            .map(str::trim)
            .is_some_and(|value| !value.is_empty() && value != "none" && value != "unknown");

        if !has_video || has_audio != require_audio {
            continue;
        }

        if let Some(selected_codec) = codec.filter(|value| !value.is_empty()) {
            let normalized = normalize_video_codec(format.vcodec.as_deref());
            if normalized.as_deref() != Some(selected_codec) {
                continue;
            }
        }

        let matches_preferred_ext = preferred_ext.is_none()
            || normalize_container(format.ext.as_deref()).as_deref() == preferred_ext;
        let height =
            normalize_resolution(format.resolution.as_deref(), format.width, format.height)
                .and_then(|label| extract_resolution_value(&label))
                .and_then(|value| parse_height_value(Some(value.as_str())));

        if desired_height
            .zip(height)
            .is_some_and(|(desired, current)| desired == current)
        {
            if matches_preferred_ext {
                exact_preferred = choose_larger_estimate(exact_preferred, total_bytes);
            } else {
                exact_generic = choose_larger_estimate(exact_generic, total_bytes);
            }
        }
    }

    exact_preferred.or(exact_generic)
}

/// 估算最佳纯音频流的字节数，按编码和音质偏好筛选。
pub(in crate::app) fn estimate_best_audio_only_bytes(
    formats: &[FormatInfo],
    duration: Option<u64>,
    preferred_ext: Option<&str>,
    audio_codec: Option<&str>,
    audio_quality: Option<&str>,
) -> Option<u64> {
    let mut preferred = None::<u64>;
    let mut generic = None::<u64>;

    for format in formats {
        if !is_audio_only_format(format) {
            continue;
        }

        if let Some(selected_codec) = audio_codec.filter(|value| !value.is_empty()) {
            let normalized = normalize_audio_codec(format.acodec.as_deref());
            if normalized.as_deref() != Some(selected_codec) {
                continue;
            }
        }

        if let Some(selected_quality) = audio_quality.filter(|value| !value.is_empty()) {
            if !matches_audio_quality(format, selected_quality) {
                continue;
            }
        }

        let total_bytes = estimate_format_total_bytes(format, duration);
        let matches_preferred_ext = preferred_ext.is_none()
            || normalize_container(format.ext.as_deref()).as_deref() == preferred_ext;

        if matches_preferred_ext {
            preferred = choose_larger_estimate(preferred, total_bytes);
        } else {
            generic = choose_larger_estimate(generic, total_bytes);
        }
    }

    preferred.or(generic)
}

/// 判断格式的音质是否匹配用户选择的音质（允许选择更高音质）。
pub(in crate::app) fn matches_audio_quality(format: &FormatInfo, selected_quality: &str) -> bool {
    let selected_value = extract_audio_quality_value(selected_quality).unwrap_or(0);
    let current = normalize_audio_quality(format.abr, format.asr, format.acodec.as_deref());
    let current_value = current
        .as_deref()
        .and_then(extract_audio_quality_value)
        .unwrap_or(0);

    if selected_value == 0 || current_value == 0 {
        return current.as_deref() == Some(selected_quality);
    }

    current_value <= selected_value
}

/// 估算单个格式的总字节数，优先使用已知文件大小，否则按时长和码率推算。
pub(in crate::app) fn estimate_format_total_bytes(
    format: &FormatInfo,
    duration: Option<u64>,
) -> Option<u64> {
    format.filesize.or(format.filesize_approx).or_else(|| {
        let duration_seconds = duration?;
        let total_bitrate_kbps = format.tbr?;
        if duration_seconds == 0 || total_bitrate_kbps <= 0.0 {
            return None;
        }

        Some(
            ((total_bitrate_kbps * 1000.0 / 8.0) * duration_seconds as f64)
                .round()
                .max(0.0) as u64,
        )
    })
}

/// 在两个预估值中选择较大的一个，任一为 None 时取另一个。
pub(in crate::app) fn choose_larger_estimate(
    current: Option<u64>,
    next: Option<u64>,
) -> Option<u64> {
    match (current, next) {
        (Some(current), Some(next)) => Some(current.max(next)),
        (Some(current), None) => Some(current),
        (None, Some(next)) => Some(next),
        (None, None) => None,
    }
}

/// 从分辨率字符串中提取高度像素值（纯数字部分）。
pub(in crate::app) fn parse_height_value(value: Option<&str>) -> Option<u64> {
    let raw = value?.trim();
    if raw.is_empty() {
        return None;
    }
    // 处理 "1920x1080" / "1920×1080" 分辨率文本：取高度（右侧数值），避免拼接成 19201080。
    let lower = raw.to_ascii_lowercase();
    if let Some((_, rhs)) = lower.split_once('x').or_else(|| lower.split_once('×')) {
        let digits: String = rhs.chars().take_while(|ch| ch.is_ascii_digit()).collect();
        if let Ok(height) = digits.parse::<u64>() {
            if height > 0 {
                return Some(height);
            }
        }
    }
    let digits: String = raw.chars().filter(|ch| ch.is_ascii_digit()).collect();
    digits.parse::<u64>().ok().filter(|height| *height > 0)
}

/// 从 yt-dlp 已请求下载的格式中估算总文件大小。
pub(in crate::app) fn estimate_requested_total_bytes(video_info: &VideoInfo) -> Option<u64> {
    video_info
        .requested_downloads
        .as_deref()
        .or(video_info.requested_formats.as_deref())
        .and_then(sum_known_format_bytes)
}

/// 对已知文件大小的格式列表求和，返回总字节数。
pub(in crate::app) fn sum_known_format_bytes(formats: &[FormatInfo]) -> Option<u64> {
    let mut total = 0u64;
    let mut has_known_size = false;

    for format in formats {
        let size = format.filesize.or(format.filesize_approx)?;
        total = total.saturating_add(size);
        has_known_size = true;
    }

    if has_known_size {
        Some(total)
    } else {
        None
    }
}

/// 从格式列表中收集所有可用容器格式选项，按字母排序，YouTube 链接优先 mp4；音频模式固定提供 M4A 和 MP3。
pub(in crate::app) fn collect_container_options(
    formats: Option<&[FormatInfo]>,
    request: &DownloadRequest,
) -> Vec<VideoOption> {
    if request.media_mode == "audio" {
        if formats.is_none_or(|items| items.is_empty()) {
            return Vec::new();
        }
        return ["m4a", "mp3"]
            .into_iter()
            .map(|label| VideoOption {
                value: label.to_string(),
                label: label.to_ascii_uppercase(),
                total_bytes: None,
            })
            .collect();
    }

    let mut values = Vec::<String>::new();

    for format in formats.unwrap_or(&[]) {
        if let Some(label) = normalize_container(format.ext.as_deref()) {
            if is_supported_container_for_mode(&label, &request.media_mode, format)
                && !values.iter().any(|existing| existing == &label)
            {
                values.push(label);
            }
        }
    }

    if request.media_mode != "audio"
        && is_youtube_url(&request.url)
        && !values.iter().any(|existing| existing == "mkv")
    {
        values.push("mkv".to_string());
    }

    values.sort();
    if is_youtube_url(&request.url) {
        prioritize_value(&mut values, "mp4");
    }
    values
        .into_iter()
        .map(|label| VideoOption {
            value: label.clone(),
            label: label.to_ascii_uppercase(),
            total_bytes: None,
        })
        .collect()
}

/// 从缩略图信息列表中收集所有可用缩略图格式选项。
pub(in crate::app) fn collect_thumbnail_options(
    thumbnails: Option<&[ThumbnailInfo]>,
    thumbnail_url: Option<&str>,
) -> Vec<VideoOption> {
    let mut values = Vec::<String>::new();

    for thumbnail in thumbnails.unwrap_or(&[]) {
        if let Some(label) = normalize_container(thumbnail.ext.as_deref()) {
            if !values.iter().any(|existing| existing == &label) {
                values.push(label);
            }
        }
    }

    if let Some(label) = detect_thumbnail_format(thumbnail_url) {
        if !values.iter().any(|existing| existing == &label) {
            values.push(label);
        }
    }

    values.sort();
    values
        .into_iter()
        .map(|label| VideoOption {
            value: label.clone(),
            label: label.to_ascii_uppercase(),
            total_bytes: None,
        })
        .collect()
}

/// 从缩略图 URL 中检测文件格式扩展名。
pub(in crate::app) fn detect_thumbnail_format(url: Option<&str>) -> Option<String> {
    let url = url?.trim();
    let without_query = url
        .split(['?', '#'])
        .next()
        .unwrap_or(url);
    let last_segment = without_query.rsplit('/').next()?;
    let (_, ext) = last_segment.rsplit_once('.')?;
    normalize_container(Some(ext.trim()))
}

/// 判断容器格式是否受当前媒体模式支持（音频模式仅允许音频容器，视频模式仅允许视频容器）。
pub(in crate::app) fn is_supported_container_for_mode(
    container: &str,
    media_mode: &str,
    format: &FormatInfo,
) -> bool {
    match media_mode {
        "audio" => {
            is_audio_only_format(format)
                && matches!(
                    container,
                    "aac" | "alac" | "flac" | "m4a" | "mp3" | "ogg" | "opus" | "vorbis" | "wav"
                )
        }
        "video" | "av" => {
            has_video_track(format)
                && matches!(container, "avi" | "flv" | "mkv" | "mov" | "mp4" | "webm")
        }
        _ => false,
    }
}

/// 判断格式是否包含视频轨道（vcodec 非 none/unknown）。
pub(in crate::app) fn has_video_track(format: &FormatInfo) -> bool {
    format
        .vcodec
        .as_deref()
        .map(str::trim)
        .is_some_and(|value| !value.is_empty() && value != "none" && value != "unknown")
}

/// 判断格式是否为纯音频（有音频轨道且无视频轨道）。
pub(in crate::app) fn is_audio_only_format(format: &FormatInfo) -> bool {
    let has_audio = format
        .acodec
        .as_deref()
        .map(str::trim)
        .is_some_and(|value| !value.is_empty() && value != "none" && value != "unknown");
    has_audio && !has_video_track(format)
}

/// 从手动字幕和自动字幕映射中收集所有可用字幕选项，按语言排序。
pub(in crate::app) fn collect_subtitle_options(
    subtitles: Option<&HashMap<String, Vec<SubtitleTrack>>>,
    automatic_captions: Option<&HashMap<String, Vec<SubtitleTrack>>>,
) -> Vec<SubtitleOption> {
    let mut options = Vec::<SubtitleOption>::new();

    if let Some(items) = subtitles {
        for (language, tracks) in items {
            if tracks.is_empty() {
                continue;
            }
            let ext = tracks
                .iter()
                .find_map(|track| normalize_container(track.ext.as_deref()))
                .unwrap_or_else(|| "vtt".to_string());
            options.push(SubtitleOption {
                label: format!(
                    "{} ({})",
                    normalize_subtitle_language(language),
                    ext.to_ascii_uppercase()
                ),
                value: format!("manual:{language}"),
            });
        }
    }

    if let Some(items) = automatic_captions {
        for (language, tracks) in items {
            if tracks.is_empty() {
                continue;
            }
            let ext = tracks
                .iter()
                .find_map(|track| normalize_container(track.ext.as_deref()))
                .unwrap_or_else(|| "vtt".to_string());
            options.push(SubtitleOption {
                label: format!(
                    "{} 自动字幕 ({})",
                    normalize_subtitle_language(language),
                    ext.to_ascii_uppercase()
                ),
                value: format!("auto:{language}"),
            });
        }
    }

    options.sort_by(|a, b| a.label.cmp(&b.label));
    options
}

/// 规范化字幕语言代码，将连字符替换为下划线以匹配前端格式。
pub(in crate::app) fn normalize_subtitle_language(language: &str) -> String {
    language.trim().replace('-', "_")
}

/// 将 YouTube/yt-dlp 返回的语言代码映射为更友好的显示名称（兼容地区后缀如 en-US、es-419、pt-BR）。
pub(in crate::app) fn normalize_audio_track_name(language: &str) -> String {
    let trimmed = language.trim();
    if trimmed.is_empty() {
        return "默认音轨".to_string();
    }

    let normalized = trimmed.replace('_', "-").to_ascii_lowercase();
    match normalized.as_str() {
        "zh" => "中文".to_string(),
        "zh-hans" | "zh-cn" | "zh-sg" | "zh-hans-cn" => "中文（简体）".to_string(),
        "zh-hant" | "zh-tw" | "zh-hant-tw" => "中文（繁体）".to_string(),
        "zh-hk" | "zh-mo" | "zh-hant-hk" => "中文（香港）".to_string(),
        "yue" | "yue-hk" => "粤语".to_string(),
        "en-us" => "English (US)".to_string(),
        "en-gb" => "English (UK)".to_string(),
        "pt-br" => "Português (Brasil)".to_string(),
        "es-419" => "Español (Latinoamérica)".to_string(),
        _ => match normalized.split('-').next().unwrap_or(normalized.as_str()) {
            "ja" => "日本語".to_string(),
            "en" => "English".to_string(),
            "zh" => "中文".to_string(),
            "ko" => "한국어".to_string(),
            "fr" => "Français".to_string(),
            "de" => "Deutsch".to_string(),
            "es" => "Español".to_string(),
            "pt" => "Português".to_string(),
            "ru" => "Русский".to_string(),
            "ar" => "العربية".to_string(),
            "hi" => "हिन्दी".to_string(),
            "th" => "ไทย".to_string(),
            "vi" => "Tiếng Việt".to_string(),
            "id" => "Bahasa Indonesia".to_string(),
            "it" => "Italiano".to_string(),
            "nl" => "Nederlands".to_string(),
            "pl" => "Polski".to_string(),
            "tr" => "Türkçe".to_string(),
            "uk" => "Українська".to_string(),
            "ms" => "Bahasa Melayu".to_string(),
            "fil" | "tl" => "Filipino".to_string(),
            "sv" => "Svenska".to_string(),
            "cs" => "Čeština".to_string(),
            "ro" => "Română".to_string(),
            "hu" => "Magyar".to_string(),
            "el" => "Ελληνικά".to_string(),
            "he" | "iw" => "עברית".to_string(),
            "bn" => "বাংলা".to_string(),
            "ta" => "தமிழ்".to_string(),
            "te" => "తెలుగు".to_string(),
            _ => trimmed.to_string(),
        },
    }
}

#[derive(Clone, Debug)]
struct AudioTrackCandidate {
    language: String,
    format_id: String,
    abr: u64,
    non_drc: bool,
    is_original: bool,
    is_default: bool,
    is_dubbed: bool,
    language_preference: i64,
}

fn collect_audio_track_candidates(
    formats: &[FormatInfo],
    predicate: impl Fn(&FormatInfo) -> bool,
) -> HashMap<String, AudioTrackCandidate> {
    let mut best_by_lang = HashMap::<String, AudioTrackCandidate>::new();

    for format in formats {
        if !predicate(format) {
            continue;
        }
        let Some(language) = format
            .language
            .as_deref()
            .map(str::trim)
            .filter(|value| !value.is_empty())
        else {
            continue;
        };
        let Some(format_id) = format
            .format_id
            .as_deref()
            .map(str::trim)
            .filter(|value| !value.is_empty())
        else {
            continue;
        };

        let note_lower = format
            .format_note
            .as_deref()
            .map(|value| value.to_ascii_lowercase())
            .unwrap_or_default();
        let format_id_lower = format_id.to_ascii_lowercase();
        let language_preference = format.language_preference.unwrap_or(0);
        let is_original = note_lower.contains("original") || language_preference >= 10;
        let is_default = is_original || note_lower.contains("default") || language_preference > 0;
        let is_dubbed = !is_original && note_lower.contains("dubbed");
        let non_drc = !format_id_lower.ends_with("-drc") && !note_lower.contains("drc");
        let abr = format.abr.unwrap_or(0);

        let key = language.to_ascii_lowercase();
        match best_by_lang.get_mut(&key) {
            Some(existing) => {
                existing.is_original |= is_original;
                existing.is_default |= is_default;
                if existing.is_original {
                    existing.is_dubbed = false;
                } else if is_dubbed {
                    existing.is_dubbed = true;
                }
                existing.language_preference = existing.language_preference.max(language_preference);
                if (non_drc, abr) > (existing.non_drc, existing.abr) {
                    existing.format_id = format_id.to_string();
                    existing.non_drc = non_drc;
                    existing.abr = abr;
                }
            }
            None => {
                best_by_lang.insert(
                    key,
                    AudioTrackCandidate {
                        language: language.to_string(),
                        format_id: format_id.to_string(),
                        abr,
                        non_drc,
                        is_original,
                        is_default,
                        is_dubbed,
                        language_preference,
                    },
                );
            }
        }
    }

    best_by_lang
}

/// 从 yt-dlp 返回的格式列表和原始音轨元数据中提取可供用户选择的音轨。
///
/// 策略：
/// 1. 优先从标准 DASH 纯音频流（非 m3u8）提取多语言音轨，同语言优先非 DRC 且更高码率的流；
/// 2. 若不足两条，再尝试所有纯音频流（含 m3u8 纯音频），最后才回退到含音频的 m3u8 流；
/// 3. 按「原声 > 默认 > language_preference > 语言代码」排序，仅在检测到 2 条及以上音轨时返回。
pub(in crate::app) fn collect_audio_tracks(
    formats: Option<&[FormatInfo]>,
    audio_tracks: Option<&[YtDlpAudioTrackInfo]>,
    url: &str,
) -> Vec<AudioTrack> {
    if !is_youtube_url(url) {
        return Vec::new();
    }

    let format_slice = formats.unwrap_or(&[]);
    let mut candidates = collect_audio_track_candidates(format_slice, |format| {
        let protocol = format
            .protocol
            .as_deref()
            .map(str::trim)
            .unwrap_or_default()
            .to_ascii_lowercase();
        is_audio_only_format(format) && !protocol.contains("m3u8")
    });

    if candidates.len() <= 1 {
        let all_audio_only =
            collect_audio_track_candidates(format_slice, |format| is_audio_only_format(format));
        if all_audio_only.len() > candidates.len() {
            candidates = all_audio_only;
        }
    }

    if candidates.len() <= 1 {
        let m3u8_with_audio = collect_audio_track_candidates(format_slice, |format| {
            let protocol = format
                .protocol
                .as_deref()
                .map(str::trim)
                .unwrap_or_default()
                .to_ascii_lowercase();
            let audio_explicitly_none = format
                .acodec
                .as_deref()
                .map(str::trim)
                .is_some_and(|value| value.eq_ignore_ascii_case("none"));
            protocol.contains("m3u8") && !audio_explicitly_none
        });
        if m3u8_with_audio.len() > candidates.len() {
            candidates = m3u8_with_audio;
        }
    }

    if candidates.is_empty() {
        return Vec::new();
    }

    let mut ordered = candidates.into_values().collect::<Vec<_>>();
    ordered.sort_by(|left, right| {
        right
            .is_original
            .cmp(&left.is_original)
            .then_with(|| right.is_default.cmp(&left.is_default))
            .then_with(|| right.language_preference.cmp(&left.language_preference))
            .then_with(|| {
                left.language
                    .to_ascii_lowercase()
                    .cmp(&right.language.to_ascii_lowercase())
            })
    });

    let tracks = ordered
        .into_iter()
        .map(|candidate| {
            let mut display_name = normalize_audio_track_name(&candidate.language);
            if let Some(raw_tracks) = audio_tracks {
                if let Some(raw_name) = raw_tracks
                    .iter()
                    .find(|raw| {
                        raw.language
                            .as_deref()
                            .map(str::trim)
                            .is_some_and(|lang| lang.eq_ignore_ascii_case(&candidate.language))
                    })
                    .and_then(|raw| raw.name.as_deref())
                    .map(str::trim)
                    .filter(|value| !value.is_empty())
                {
                    display_name = raw_name.to_string();
                }
            }

            let lower_name = display_name.to_ascii_lowercase();
            if candidate.is_original
                && !display_name.contains("原声")
                && !lower_name.contains("original")
            {
                display_name = format!("{display_name} · 原声");
            } else if candidate.is_dubbed
                && !display_name.contains("配音")
                && !lower_name.contains("dubbed")
            {
                display_name = format!("{display_name} · 配音");
            }

            AudioTrack {
                id: candidate.language.clone(),
                name: display_name,
                language: candidate.language,
                format_id: candidate.format_id,
            }
        })
        .collect::<Vec<_>>();

    tracks
}

/// 从格式列表中收集所有可用音频质量选项，按码率降序排列。
pub(in crate::app) fn collect_audio_quality_options(
    formats: Option<&[FormatInfo]>,
    duration: Option<u64>,
    media_mode: &str,
    container: Option<&str>,
) -> Vec<VideoOption> {
    let mut pairs: Vec<(u64, String, Option<u64>)> = Vec::new();
    for format in formats.unwrap_or(&[]) {
        if !matches_audio_option_container(format, media_mode, container) {
            continue;
        }
        if let Some(label) =
            normalize_audio_quality(format.abr, format.asr, format.acodec.as_deref())
        {
            let value = extract_audio_quality_value(&label).unwrap_or(0);
            let total_bytes = estimate_format_total_bytes(format, duration);
            if let Some(existing) = pairs.iter_mut().find(|(_, existing, _)| existing == &label) {
                existing.2 = choose_larger_estimate(existing.2, total_bytes);
            } else {
                pairs.push((value, label, total_bytes));
            }
        }
    }
    pairs.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.cmp(&b.1)));
    pairs
        .into_iter()
        .map(|(_, label, total_bytes)| VideoOption {
            value: label.clone(),
            label,
            total_bytes,
        })
        .collect()
}

/// 从格式列表中收集所有可用视频编码选项。
pub(in crate::app) fn collect_codec_options(
    formats: Option<&[FormatInfo]>,
    media_mode: &str,
    container: Option<&str>,
) -> Vec<VideoOption> {
    let mut values = Vec::<String>::new();
    for format in formats.unwrap_or(&[]) {
        if !matches_video_option_container(format, media_mode, container) {
            continue;
        }
        if let Some(label) = normalize_video_codec(format.vcodec.as_deref()) {
            if !values.iter().any(|existing| existing == &label) {
                values.push(label);
            }
        }
    }
    values
        .into_iter()
        .map(|label| VideoOption {
            value: label.clone(),
            label,
            total_bytes: None,
        })
        .collect()
}

/// 从格式列表中收集所有可用音频编码选项。
pub(in crate::app) fn collect_audio_codec_options(
    formats: Option<&[FormatInfo]>,
    media_mode: &str,
    container: Option<&str>,
) -> Vec<VideoOption> {
    let mut values = Vec::<String>::new();
    for format in formats.unwrap_or(&[]) {
        if !matches_audio_option_container(format, media_mode, container) {
            continue;
        }
        if let Some(label) = normalize_audio_codec(format.acodec.as_deref()) {
            if !values.iter().any(|existing| existing == &label) {
                values.push(label);
            }
        }
    }
    values
        .into_iter()
        .map(|label| VideoOption {
            value: label.clone(),
            label,
            total_bytes: None,
        })
        .collect()
}

/// 判断格式是否匹配视频选项的容器偏好（仅含视频轨道且扩展名匹配）。
fn matches_video_option_container(
    format: &FormatInfo,
    media_mode: &str,
    container: Option<&str>,
) -> bool {
    if media_mode == "audio" || !has_video_track(format) {
        return false;
    }

    match preferred_video_ext(container) {
        Some(preferred_ext) => {
            normalize_container(format.ext.as_deref()).as_deref() == Some(preferred_ext)
        }
        None => true,
    }
}

/// 判断格式是否匹配音频选项的容器偏好（含音频轨道且扩展名匹配）。
fn matches_audio_option_container(
    format: &FormatInfo,
    media_mode: &str,
    container: Option<&str>,
) -> bool {
    let has_audio = format
        .acodec
        .as_deref()
        .map(str::trim)
        .is_some_and(|value| !value.is_empty() && value != "none" && value != "unknown");
    if !has_audio {
        return false;
    }

    if media_mode == "video" && has_video_track(format) {
        return false;
    }

    match preferred_audio_ext(container) {
        Some(preferred_ext) => {
            let ext = normalize_container(format.ext.as_deref());
            ext.as_deref() == Some(preferred_ext)
                || (preferred_ext == "m4a" && ext.as_deref() == Some("mp4"))
        }
        None => true,
    }
}

/// 从分辨率标签中提取数值部分（如 "1920x1080"→"1080"，"720P"→"720"）。
pub(in crate::app) fn extract_resolution_value(label: &str) -> Option<String> {
    if let Some((_, height)) = label.split_once('x').or_else(|| label.split_once('X')) {
        let digits: String = height.chars().filter(|ch| ch.is_ascii_digit()).collect();
        if !digits.is_empty() {
            return Some(digits);
        }
    }

    let digits: String = label.chars().filter(|ch| ch.is_ascii_digit()).collect();
    if digits.is_empty() {
        None
    } else {
        Some(digits)
    }
}

/// 从音质标签中提取数值部分（如 "128K"→128）。
pub(in crate::app) fn extract_audio_quality_value(label: &str) -> Option<u64> {
    let digits: String = label.chars().filter(|ch| ch.is_ascii_digit()).collect();
    digits.parse::<u64>().ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn make_audio_format(
        format_id: &str,
        language: &str,
        format_note: Option<&str>,
        language_preference: Option<i64>,
        abr: u64,
        protocol: &str,
    ) -> FormatInfo {
        FormatInfo {
            format_id: Some(format_id.to_string()),
            resolution: Some("audio only".to_string()),
            ext: Some("m4a".to_string()),
            vcodec: Some("none".to_string()),
            acodec: Some("mp4a.40.2".to_string()),
            url: None,
            protocol: Some(protocol.to_string()),
            language: Some(language.to_string()),
            format_note: format_note.map(str::to_string),
            language_preference,
            http_headers: None,
            tbr: Some(abr as f64),
            abr: Some(abr),
            asr: Some(44100),
            width: None,
            height: None,
            filesize: None,
            filesize_approx: None,
        }
    }

    #[test]
    fn collect_audio_tracks_prioritizes_original_dash_non_drc_and_keeps_single_track() {
        let url = "https://www.youtube.com/watch?v=dQw4w9WgXcQ";
        let single = vec![make_audio_format(
            "140",
            "en-US",
            Some("English (US) original (default)"),
            Some(10),
            128,
            "https",
        )];
        let single_tracks = collect_audio_tracks(Some(&single), None, url);
        assert_eq!(single_tracks.len(), 1);
        assert_eq!(single_tracks[0].language, "en-US");
        assert!(single_tracks[0].name.contains("原声"));

        let no_language = vec![FormatInfo {
            language: None,
            ..make_audio_format("140", "", None, None, 128, "https")
        }];
        assert!(collect_audio_tracks(Some(&no_language), None, url).is_empty());

        let multi = vec![
            make_audio_format("233-0", "ar", Some("Arabic dubbed"), Some(-1), 64, "m3u8_native"),
            make_audio_format("233-1", "en-US", Some("English original"), Some(10), 64, "m3u8_native"),
            make_audio_format("140-0", "ar", Some("Arabic dubbed"), Some(-1), 128, "https"),
            make_audio_format("140-drc", "en-US", Some("English (US) original, DRC"), Some(10), 130, "https"),
            make_audio_format("140-1", "en-US", Some("English (US) original (default)"), Some(10), 128, "https"),
            make_audio_format("251-2", "zh-Hans", Some("Chinese (Simplified) dubbed"), Some(-1), 140, "https"),
        ];

        let tracks = collect_audio_tracks(Some(&multi), None, url);
        assert_eq!(tracks.len(), 3);
        assert_eq!(tracks[0].language, "en-US");
        assert_eq!(tracks[0].format_id, "140-1");
        assert!(tracks[0].name.contains("原声"));
        assert_eq!(tracks[1].language, "ar");
        assert!(tracks[1].name.contains("配音"));
        assert_eq!(tracks[2].language, "zh-Hans");
        assert_eq!(tracks[2].name, "中文（简体） · 配音");
    }

    #[test]
    fn map_video_codec_label_maps_av1_hevc_h264_and_vp9_variants() {
        assert_eq!(map_video_codec_label("av01.0.08M.08"), "AV1");
        assert_eq!(map_video_codec_label("hev1.1.6.L120"), "H.265 / HEVC");
        assert_eq!(map_video_codec_label("avc1.640032"), "H.264");
        assert_eq!(map_video_codec_label("vp9"), "VP9");
        assert_eq!(map_video_codec_label("vp09.00.41.08"), "VP9");
    }

    #[test]
    fn option_normalizers_and_resolution_extraction() {
        assert_eq!(normalize_resolution(Some("1080p"), None, None).as_deref(), Some("1080p"));
        assert_eq!(normalize_resolution(None, Some(1920), Some(1080)).as_deref(), Some("1920x1080"));
        assert_eq!(normalize_resolution(Some("  "), None, None), None);
        assert_eq!(normalize_container(Some("MP4")).as_deref(), Some("mp4"));
        assert_eq!(normalize_container(Some("none")), None);
        assert_eq!(normalize_audio_quality(Some(192), None, None).as_deref(), Some("192K"));
        assert_eq!(map_audio_codec_label("mp4a.40.2"), "AAC");
        assert_eq!(map_audio_codec_label("opus"), "Opus");
        assert_eq!(map_audio_codec_label("fLaC"), "FLAC");

        assert_eq!(extract_resolution_value("1080P").as_deref(), Some("1080"));
        assert_eq!(extract_resolution_value("audio only"), None);

        let formats = vec![
            FormatInfo {
                format_id: Some("137".to_string()),
                ext: Some("mp4".to_string()),
                width: Some(1920),
                height: Some(1080),
                vcodec: Some("avc1.640028".to_string()),
                acodec: Some("none".to_string()),
                abr: None,
                language: None,
                format_note: None,
                language_preference: None,
                filesize: Some(50_000_000),
                ..make_audio_format("137", "", None, None, 0, "https")
            },
            make_audio_format("140", "en", None, None, 128, "https"),
        ];
        let res_opts =
            collect_resolution_options(Some(&formats), Some(120), "av", None, None, None, None);
        assert!(!res_opts.is_empty());

        let audio_req = DownloadRequest {
            url: "https://www.youtube.com/watch?v=dQw4w9WgXcQ".to_string(),
            media_mode: "audio".to_string(),
            ..Default::default()
        };
        let audio_containers = collect_container_options(Some(&formats), &audio_req);
        assert!(audio_containers.iter().any(|opt| opt.value == "m4a" || opt.value == "mp3"));

        let av_req = DownloadRequest {
            url: "https://www.youtube.com/watch?v=dQw4w9WgXcQ".to_string(),
            media_mode: "av".to_string(),
            ..Default::default()
        };
        let av_containers = collect_container_options(Some(&formats), &av_req);
        assert_eq!(av_containers.first().map(|o| o.value.as_str()), Some("mp4"));
        assert!(av_containers.iter().any(|o| o.value == "mkv"));
    }

    #[test]
    fn parse_height_value_and_thumbnail_format_handle_dimensions_and_query_strings() {
        assert_eq!(parse_height_value(Some("1920x1080")), Some(1080));
        assert_eq!(parse_height_value(Some("1920×1080")), Some(1080));
        assert_eq!(
            detect_thumbnail_format(Some("https://i.ytimg.com/vi/abc/maxres.webp?format=jpg")),
            Some("webp".to_string())
        );
    }
}
