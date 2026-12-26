use std::path::PathBuf;
use std::time::Duration;

use tauri::AppHandle;

use super::{DirectDownloadFiles, DirectTransferProgressSpans};
use crate::app::download::{emit_download_progress, YtDlpNativeMergePlan};
use crate::app::models::{DownloadRequest, DownloadTask, FormatInfo, ProgressPayload};
use crate::app::preview::{
    estimate_format_total_bytes, extract_resolution_value, fetch_video_info_async, has_video_track,
    is_audio_only_format, is_bilibili_url, matches_audio_quality, normalize_audio_codec,
    normalize_container, normalize_resolution, normalize_video_codec, parse_height_value,
    should_use_bilibili_official_parser, BiliDirectDownloadPlan,
};
use crate::app::runtime::{
    compute_task_elapsed_seconds, configure_bilibili_http_client_builder, sanitize_output_title,
    update_history_metadata,
};
use crate::app::state::DownloadStore;
use crate::app::BILI_USER_AGENT;

/// 判断给定 URL 是否为 B 站课堂课程播放页（yt-dlp 上游对 pugv 课堂接口支持缺失，优先走官方直连）。
pub(super) fn is_bilibili_cheese_url(url: &str) -> bool {
    let lower = url.trim().to_ascii_lowercase();
    lower.contains("bilibili.com/cheese/play/")
}

/// 判断是否应使用 B 站直链下载：B 站链接且解析模式非 yt-dlp 时使用官方接口直链；
/// B 站课堂（/cheese/play/）因 yt-dlp 缺少有效解析器，始终优先走官方 pugv 直链。
pub(in crate::app::download) fn should_use_bilibili_direct_download(request: &DownloadRequest) -> bool {
    should_use_bilibili_official_parser(&request.url)
        && (!matches!(request.bili_parse_mode.as_deref(), Some("yt-dlp"))
            || is_bilibili_cheese_url(&request.url))
}

/// 在候选格式中按分辨率、编码和是否含音频精确选择最佳视频格式 ID。
pub(super) fn choose_best_exact_video_format_id(
    formats: &[FormatInfo],
    duration: Option<u64>,
    resolution: Option<&str>,
    codec: Option<&str>,
    require_audio: bool,
) -> Option<String> {
    let desired_height = parse_height_value(resolution);
    let selected_codec = codec.map(str::trim).filter(|value| !value.is_empty());

    formats
        .iter()
        .filter_map(|format| {
            let format_id = format
                .format_id
                .as_deref()
                .map(str::trim)
                .filter(|value| !value.is_empty())?;
            if !has_video_track(format) {
                return None;
            }

            let has_audio = format
                .acodec
                .as_deref()
                .map(str::trim)
                .is_some_and(|value| !value.is_empty() && value != "none" && value != "unknown");
            if has_audio != require_audio {
                return None;
            }

            if let Some(selected_codec) = selected_codec {
                let normalized_codec = normalize_video_codec(format.vcodec.as_deref());
                if normalized_codec.as_deref() != Some(selected_codec) {
                    return None;
                }
            }

            let current_height =
                normalize_resolution(format.resolution.as_deref(), format.width, format.height)
                    .and_then(|label| extract_resolution_value(&label))
                    .and_then(|value| parse_height_value(Some(value.as_str())));
            if let Some(desired_height) = desired_height {
                if current_height != Some(desired_height) {
                    return None;
                }
            }

            let estimated_size = estimate_format_total_bytes(format, duration)
                .or(format.filesize)
                .or(format.filesize_approx)
                .unwrap_or(0);
            let bitrate = (format.tbr.unwrap_or(0.0) * 1000.0) as u64;

            Some((
                current_height.unwrap_or(0),
                estimated_size,
                bitrate,
                format_id.to_string(),
            ))
        })
        .max_by(|left, right| {
            left.0
                .cmp(&right.0)
                .then_with(|| left.1.cmp(&right.1))
                .then_with(|| left.2.cmp(&right.2))
        })
        .map(|(_, _, _, format_id)| format_id)
}

/// 宽松匹配选择最佳视频格式 ID：按编码和分辨率惩罚排序，优先匹配目标参数。
pub(super) fn choose_best_fallback_video_format_id(
    formats: &[FormatInfo],
    duration: Option<u64>,
    resolution: Option<&str>,
    codec: Option<&str>,
    require_audio: bool,
) -> Option<String> {
    let desired_height = parse_height_value(resolution);
    let selected_codec = codec.map(str::trim).filter(|value| !value.is_empty());

    formats
        .iter()
        .filter_map(|format| {
            let format_id = format
                .format_id
                .as_deref()
                .map(str::trim)
                .filter(|value| !value.is_empty())?;
            if !has_video_track(format) {
                return None;
            }

            let has_audio = format
                .acodec
                .as_deref()
                .map(str::trim)
                .is_some_and(|value| !value.is_empty() && value != "none" && value != "unknown");
            if has_audio != require_audio {
                return None;
            }

            let normalized_codec = normalize_video_codec(format.vcodec.as_deref());
            let codec_penalty = match selected_codec {
                Some(selected_codec) if normalized_codec.as_deref() == Some(selected_codec) => {
                    0_u64
                }
                Some(_) => 1_000_000,
                None => 0_u64,
            };

            let current_height =
                normalize_resolution(format.resolution.as_deref(), format.width, format.height)
                    .and_then(|label| extract_resolution_value(&label))
                    .and_then(|value| parse_height_value(Some(value.as_str())));
            let resolution_penalty = match (desired_height, current_height) {
                (Some(desired), Some(current)) if current <= desired => desired - current,
                (Some(desired), Some(current)) => current - desired + 10_000,
                (Some(_), None) => 20_000,
                _ => 0,
            };

            let estimated_size = estimate_format_total_bytes(format, duration)
                .or(format.filesize)
                .or(format.filesize_approx)
                .unwrap_or(0);
            let bitrate = (format.tbr.unwrap_or(0.0) * 1000.0) as u64;

            Some((
                codec_penalty + resolution_penalty,
                std::cmp::Reverse(current_height.unwrap_or(0)),
                std::cmp::Reverse(estimated_size),
                std::cmp::Reverse(bitrate),
                format_id.to_string(),
            ))
        })
        .min_by_key(|(score, height, size, bitrate, _)| (*score, *height, *size, *bitrate))
        .map(|(_, _, _, _, format_id)| format_id)
}

/// 选择最佳视频格式 ID：先精确匹配，无结果时宽松匹配回退。
pub(super) fn choose_best_video_format_id(
    formats: &[FormatInfo],
    duration: Option<u64>,
    resolution: Option<&str>,
    codec: Option<&str>,
    require_audio: bool,
) -> Option<String> {
    choose_best_exact_video_format_id(formats, duration, resolution, codec, require_audio).or_else(
        || {
            choose_best_fallback_video_format_id(
                formats,
                duration,
                resolution,
                codec,
                require_audio,
            )
        },
    )
}

/// 选择最佳音频格式 ID：按编码和音质匹配，优先选择最大体积和码率。
pub(super) fn choose_best_audio_format_id(
    formats: &[FormatInfo],
    duration: Option<u64>,
    audio_codec: Option<&str>,
    audio_quality: Option<&str>,
) -> Option<String> {
    let selected_codec = audio_codec.map(str::trim).filter(|value| !value.is_empty());
    let selected_quality = audio_quality
        .map(str::trim)
        .filter(|value| !value.is_empty());

    formats
        .iter()
        .filter_map(|format| {
            let format_id = format
                .format_id
                .as_deref()
                .map(str::trim)
                .filter(|value| !value.is_empty())?;
            if !is_audio_only_format(format) {
                return None;
            }

            if let Some(selected_codec) = selected_codec {
                let normalized_codec = normalize_audio_codec(format.acodec.as_deref());
                if normalized_codec.as_deref() != Some(selected_codec) {
                    return None;
                }
            }

            if let Some(selected_quality) = selected_quality {
                if !matches_audio_quality(format, selected_quality) {
                    return None;
                }
            }

            let estimated_size = estimate_format_total_bytes(format, duration)
                .or(format.filesize)
                .or(format.filesize_approx)
                .unwrap_or(0);
            let bitrate = (format.tbr.unwrap_or(0.0) * 1000.0) as u64;

            Some((estimated_size, bitrate, format_id.to_string()))
        })
        .max_by(|left, right| left.0.cmp(&right.0).then_with(|| left.1.cmp(&right.1)))
        .map(|(_, _, format_id)| format_id)
}

/// 为 B 站 yt-dlp 模式构建精确格式选择器，并同步推导原生 FFmpeg 合并计划（避免再多起一次 yt-dlp -J 探测）。
pub(in crate::app::download) async fn build_precise_bilibili_yt_dlp_selector_async(
    request: &DownloadRequest,
) -> Option<(String, Option<YtDlpNativeMergePlan>)> {
    if !is_bilibili_url(&request.url)
        || !matches!(request.bili_parse_mode.as_deref(), Some("yt-dlp"))
    {
        return None;
    }

    let video_info = fetch_video_info_async(request).await.ok()?;
    let formats = video_info.formats.as_deref()?;
    let resolution = request
        .selected_resolution
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty());
    let codec = request
        .codec
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty());
    let audio_codec = request
        .audio_codec
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty());
    let audio_quality = request
        .audio_quality
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty());
    let duration = video_info.duration;

    match request.media_mode.as_str() {
        "audio" => choose_best_audio_format_id(formats, duration, audio_codec, audio_quality)
            .map(|id| (id, None)),
        "video" => choose_best_video_format_id(formats, duration, resolution, codec, false)
            .or_else(|| choose_best_video_format_id(formats, duration, resolution, codec, true))
            .map(|id| (id, None)),
        _ => {
            let video_only =
                choose_best_video_format_id(formats, duration, resolution, codec, false);
            let audio_only =
                choose_best_audio_format_id(formats, duration, audio_codec, audio_quality);
            let muxed = choose_best_video_format_id(formats, duration, resolution, codec, true);

            match (video_only, audio_only, muxed) {
                (Some(video), Some(audio), _) => {
                    let find_ext = |target_id: &str, fallback: &str| {
                        formats
                            .iter()
                            .find(|item| {
                                item.format_id.as_deref().map(str::trim) == Some(target_id)
                            })
                            .and_then(|item| normalize_container(item.ext.as_deref()))
                            .unwrap_or_else(|| fallback.to_string())
                    };
                    let merge_plan = YtDlpNativeMergePlan {
                        video_format_id: video.clone(),
                        audio_format_id: audio.clone(),
                        video_ext: find_ext(&video, "mp4"),
                        audio_ext: find_ext(&audio, "m4a"),
                    };
                    Some((format!("{video}+{audio}"), Some(merge_plan)))
                }
                (_, _, Some(muxed)) => Some((muxed, None)),
                (Some(video), None, _) => Some((video, None)),
                _ => None,
            }
        }
    }
}

/// 构建直链下载的文件路径：根据任务标题和下载计划确定最终输出文件及临时音视频文件路径。
pub(super) fn build_direct_download_files(
    task: &DownloadTask,
    plan: &BiliDirectDownloadPlan,
) -> DirectDownloadFiles {
    let title = task
        .file_name
        .as_deref()
        .or(task.title.as_deref())
        .or(plan.title.as_deref())
        .map(sanitize_output_title)
        .filter(|value| !value.is_empty())
        .unwrap_or_else(|| "video".to_string());
    let stem = title;
    let final_path =
        PathBuf::from(&task.output_dir).join(format!("{stem}.{}", plan.output_container));
    let video_path = plan.video_stream.as_ref().map(|stream| {
        PathBuf::from(&task.output_dir).join(format!("{stem}.video.{}", stream.container))
    });
    let audio_path = plan.audio_stream.as_ref().map(|stream| {
        PathBuf::from(&task.output_dir).join(format!("{stem}.audio.{}", stream.container))
    });

    DirectDownloadFiles {
        final_path,
        video_path,
        audio_path,
    }
}

/// 把 B 站直链下载方案中的元数据回填到任务记录并同步到前端。
pub(super) async fn apply_bilibili_direct_plan_metadata(
    app: &AppHandle,
    store: &DownloadStore,
    task: &DownloadTask,
    plan: &BiliDirectDownloadPlan,
) -> Result<DownloadTask, String> {
    let next_task = DownloadTask {
        title: task.title.clone().or(plan.title.clone()),
        thumbnail: task.thumbnail.clone().or(plan.thumbnail.clone()),
        resolution: plan
            .video_stream
            .as_ref()
            .and_then(|stream| stream.resolution.clone())
            .or_else(|| task.resolution.clone()),
        container: Some(plan.output_container.clone()),
        audio_quality: plan
            .audio_stream
            .as_ref()
            .and_then(|stream| stream.audio_quality.clone())
            .or_else(|| task.audio_quality.clone()),
        codec: plan
            .video_stream
            .as_ref()
            .and_then(|stream| stream.codec.clone())
            .or_else(|| task.codec.clone()),
        audio_codec: plan
            .audio_stream
            .as_ref()
            .and_then(|stream| stream.codec.clone())
            .or_else(|| task.audio_codec.clone()),
        duration: plan.duration.or(task.duration),
        total_bytes: plan.total_bytes.or(task.total_bytes),
        video_total_bytes: plan
            .video_stream
            .as_ref()
            .and_then(|stream| stream.total_bytes)
            .or_else(|| {
                if task.media_mode == "audio" {
                    None
                } else {
                    plan.total_bytes
                }
            })
            .or(task.video_total_bytes),
        ..task.clone()
    };
    update_history_metadata(store, &next_task).await?;
    let _ = emit_download_progress(
        app,
        store,
        ProgressPayload {
            id: next_task.id.clone(),
            url: Some(next_task.url.clone()),
            output_dir: Some(next_task.output_dir.clone()),
            title: next_task.title.clone(),
            thumbnail: next_task.thumbnail.clone(),
            resolution: next_task.resolution.clone(),
            container: next_task.container.clone(),
            audio_quality: next_task.audio_quality.clone(),
            codec: next_task.codec.clone(),
            audio_codec: next_task.audio_codec.clone(),
            duration: next_task.duration,
            total_bytes: next_task.total_bytes,
            downloaded_bytes: None,
            video_total_bytes: next_task.video_total_bytes,
            progress: Some(next_task.progress),
            speed: next_task.speed.clone(),
            max_speed: next_task.max_speed.clone(),
            average_speed: next_task.average_speed.clone(),
            eta: next_task.eta.clone(),
            message: Some("正在建立 B 站直链下载".to_string()),
            status: Some("running".to_string()),
            elapsed_seconds: Some(compute_task_elapsed_seconds(&next_task)),
            download_elapsed_seconds: None,
            video_download_elapsed_seconds: None,
            finished_at: None,
        },
        "bili_direct:init",
    );
    Ok(next_task)
}

/// 从传输进度文本中解析各阶段对应的进度区间。
pub(super) fn resolve_direct_transfer_progress_spans(
    plan: &BiliDirectDownloadPlan,
) -> DirectTransferProgressSpans {
    const TRANSFER_PROGRESS_END: f64 = 98.0;
    const DEFAULT_VIDEO_SPAN: f64 = 78.0;
    const DEFAULT_AUDIO_SPAN: f64 = 20.0;

    let video_bytes = plan
        .video_stream
        .as_ref()
        .and_then(|stream| stream.total_bytes)
        .unwrap_or(0);
    let audio_bytes = plan
        .audio_stream
        .as_ref()
        .and_then(|stream| stream.total_bytes)
        .unwrap_or(0);
    let total_bytes = video_bytes.saturating_add(audio_bytes);

    let (video_span, audio_span) = if video_bytes > 0 && audio_bytes > 0 && total_bytes > 0 {
        let video_ratio = video_bytes as f64 / total_bytes as f64;
        let mut computed_video_span =
            (TRANSFER_PROGRESS_END * video_ratio).clamp(1.0, TRANSFER_PROGRESS_END - 1.0);
        let mut computed_audio_span =
            (TRANSFER_PROGRESS_END - computed_video_span).clamp(1.0, TRANSFER_PROGRESS_END - 1.0);
        let sum = computed_video_span + computed_audio_span;
        if sum > 0.0 {
            computed_video_span = computed_video_span / sum * TRANSFER_PROGRESS_END;
            computed_audio_span = TRANSFER_PROGRESS_END - computed_video_span;
        }
        (computed_video_span, computed_audio_span)
    } else {
        (DEFAULT_VIDEO_SPAN, DEFAULT_AUDIO_SPAN)
    };

    DirectTransferProgressSpans {
        video_offset: 0.0,
        video_span,
        audio_offset: video_span,
        audio_span,
    }
}

/// 创建供 B 站直连探测与下载复用的 HTTP 客户端（去掉 120s 总超时，仅保留连接超时和读空闲超时）。
pub(super) fn build_bilibili_direct_http_client(request: &DownloadRequest) -> Result<reqwest::Client, String> {
    let mut default_headers = reqwest::header::HeaderMap::new();
    default_headers.insert(
        reqwest::header::ACCEPT_ENCODING,
        reqwest::header::HeaderValue::from_static("identity"),
    );

    configure_bilibili_http_client_builder(
        reqwest::Client::builder()
            .http1_only()
            .tcp_nodelay(true)
            .pool_max_idle_per_host(16)
            .pool_idle_timeout(Duration::from_secs(60))
            .connect_timeout(Duration::from_secs(15))
            .read_timeout(Duration::from_secs(30))
            .default_headers(default_headers)
            .no_gzip()
            .no_brotli()
            .no_deflate()
            .no_zstd()
            .user_agent(BILI_USER_AGENT),
        request,
    )?
    .build()
    .map_err(|err| format!("创建 B 站直连下载客户端失败: {err}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn make_format(
        id: &str,
        width: Option<u64>,
        height: Option<u64>,
        vcodec: Option<&str>,
        acodec: Option<&str>,
        tbr: Option<f64>,
        abr: Option<u64>,
        filesize: Option<u64>,
    ) -> FormatInfo {
        FormatInfo {
            format_id: Some(id.to_string()),
            resolution: match (width, height) {
                (Some(w), Some(h)) => Some(format!("{w}x{h}")),
                _ => Some("audio only".to_string()),
            },
            ext: Some("mp4".to_string()),
            vcodec: vcodec.map(str::to_string),
            acodec: acodec.map(str::to_string),
            url: None,
            protocol: None,
            language: None,
            format_note: None,
            language_preference: None,
            http_headers: None,
            tbr,
            abr,
            asr: None,
            width,
            height,
            filesize,
            filesize_approx: None,
        }
    }

    #[test]
    fn should_use_bilibili_direct_download_handles_official_yt_dlp_and_cheese() {
        assert!(is_bilibili_cheese_url("https://www.bilibili.com/cheese/play/ep12345"));
        assert!(!is_bilibili_cheese_url("https://www.bilibili.com/video/BV1xx411c7mD"));

        let official_req = DownloadRequest {
            url: "https://www.bilibili.com/video/BV1xx411c7mD".to_string(),
            bili_parse_mode: Some("official".to_string()),
            ..Default::default()
        };
        assert!(should_use_bilibili_direct_download(&official_req));

        let yt_dlp_req = DownloadRequest {
            url: "https://www.bilibili.com/video/BV1xx411c7mD".to_string(),
            bili_parse_mode: Some("yt-dlp".to_string()),
            ..Default::default()
        };
        assert!(!should_use_bilibili_direct_download(&yt_dlp_req));

        // Cheese URLs always prefer official direct download even when bili_parse_mode is yt-dlp
        let cheese_yt_dlp_req = DownloadRequest {
            url: "https://www.bilibili.com/cheese/play/ep12345".to_string(),
            bili_parse_mode: Some("yt-dlp".to_string()),
            ..Default::default()
        };
        assert!(should_use_bilibili_direct_download(&cheese_yt_dlp_req));

        let yt_req = DownloadRequest {
            url: "https://www.youtube.com/watch?v=dQw4w9WgXcQ".to_string(),
            ..Default::default()
        };
        assert!(!should_use_bilibili_direct_download(&yt_req));
    }

    #[test]
    fn choose_best_video_format_id_exact_and_fallback_selection() {
        let formats = vec![
            make_format("30080_avc", Some(1920), Some(1080), Some("avc1.640032"), Some("none"), Some(3000.0), None, Some(50_000_000)),
            make_format("30080_hevc", Some(1920), Some(1080), Some("hev1.1.6.L120"), Some("none"), Some(2500.0), None, Some(40_000_000)),
            make_format("30064_avc", Some(1280), Some(720), Some("avc1.64001f"), Some("none"), Some(1500.0), None, Some(25_000_000)),
            make_format("30280_audio", None, None, Some("none"), Some("mp4a.40.2"), Some(192.0), Some(192), Some(3_000_000)),
        ];

        // Exact match 1080p H.265 / HEVC
        assert_eq!(
            choose_best_video_format_id(&formats, Some(120), Some("1080p"), Some("H.265 / HEVC"), false).as_deref(),
            Some("30080_hevc")
        );
        // Exact match 1080p H.264
        assert_eq!(
            choose_best_video_format_id(&formats, Some(120), Some("1080p"), Some("H.264"), false).as_deref(),
            Some("30080_avc")
        );
        // Fallback when 4K is requested: picks highest <= 4K (1080p) matching codec
        assert_eq!(
            choose_best_video_format_id(&formats, Some(120), Some("2160p"), Some("H.264"), false).as_deref(),
            Some("30080_avc")
        );
        // Fallback when AV1 is requested (not available): picks closest resolution
        assert_eq!(
            choose_best_video_format_id(&formats, Some(120), Some("720p"), Some("AV1"), false).as_deref(),
            Some("30064_avc")
        );
        // Require audio=true returns None when only DASH video-only formats exist
        assert_eq!(
            choose_best_video_format_id(&formats, Some(120), Some("1080p"), None, true),
            None
        );
    }

    #[test]
    fn choose_best_audio_format_id_filters_by_codec_and_picks_largest() {
        let formats = vec![
            make_format("30216", None, None, Some("none"), Some("mp4a.40.2"), Some(64.0), Some(64), Some(1_000_000)),
            make_format("30280", None, None, Some("none"), Some("mp4a.40.2"), Some(192.0), Some(192), Some(3_000_000)),
            make_format("30251", None, None, Some("none"), Some("fLaC"), Some(900.0), Some(900), Some(15_000_000)),
            make_format("30080_v", Some(1920), Some(1080), Some("avc1"), Some("none"), Some(3000.0), None, Some(50_000_000)),
        ];

        assert_eq!(
            choose_best_audio_format_id(&formats, Some(120), None, None).as_deref(),
            Some("30251")
        );
        assert_eq!(
            choose_best_audio_format_id(&formats, Some(120), Some("AAC"), None).as_deref(),
            Some("30280")
        );
        assert_eq!(
            choose_best_audio_format_id(&formats, Some(120), Some("Opus"), None),
            None
        );
    }
}
