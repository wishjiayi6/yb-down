use std::process::Command;

use tauri::{AppHandle, Emitter};

use crate::app::models::{
    CollectionProbeResult, DownloadRequest, PlaylistEntry, PreviewDonePayload,
    PreviewProgressPayload, PreviewSeed, VideoInfo, VideoPreview,
};
use crate::app::runtime::{
    configure_background_command, ensure_youtube_po_token_provider_for_request,
    resolve_yt_dlp_command,
};
use crate::app::state::DownloadStore;
use crate::app::{
    append_proxy_args, configure_yt_dlp_command, detect_thumbnail_format,
    estimate_requested_total_bytes, estimate_selected_total_bytes, normalize_audio_codec,
    normalize_audio_quality, normalize_container, normalize_resolution, normalize_video_codec,
    preferred_video_published_at, preferred_video_uploader, preferred_video_uploader_uid,
    resolve_selected_option_value, resolve_selected_option_value_preserve_empty, split_shell_like,
};
use super::{
    append_youtube_collection_pacing_args, append_yt_dlp_cookie_args,
    candidate_collection_probe_urls, collect_audio_codec_options, collect_audio_quality_options,
    collect_audio_tracks, collect_codec_options, collect_container_options,
    collect_effective_preview_formats, collect_resolution_options, collect_subtitle_options,
    collect_thumbnail_options, debug_log_bilibili_bangumi, extract_bilibili_space_locator,
    fetch_bilibili_video_info_official_async, fetch_bilibili_video_preview_official_async,
    fetch_collection_info_async, fetch_preview_seed_quick_for_session, fetch_video_info_async,
    fetch_video_info_for_session, fetch_youtube_channel_preview_seed_basic_for_session,
    is_bilibili_bangumi_space_url, is_bilibili_bangumi_url, is_bilibili_url,
    is_likely_youtube_channel_url, is_youtube_members_only_error, is_youtube_url,
    normalize_video_category, probe_bilibili_collection_fast_async, probe_youtube_collection_fast,
    resolve_entry_url, resolve_youtube_access_status_label, should_use_bilibili_favorite_yt_dlp,
    should_use_bilibili_official_parser,
};

/// 探测当前链接是否指向合集并返回探测结果。
pub(in crate::app) async fn probe_collection_async(
    request: &DownloadRequest,
) -> Result<CollectionProbeResult, String> {
    if let Some(result) = probe_youtube_collection_fast(&request.url) {
        if result.is_collection {
            // YouTube URL 自身已经足够判断是播放列表/频道列表时，直接返回，
            // 避免在“仅弹出合集选择窗口”前阻塞跑完整 yt-dlp 探测。
            return Ok(result);
        }
        if result.entry_count.is_some() {
            return Ok(result);
        }
    }
    if let Ok(Some(result)) = probe_bilibili_collection_fast_async(request).await {
        return Ok(result);
    }

    let probe_urls = candidate_collection_probe_urls(&request.url);
    let mut last_error = None;

    for probe_url in probe_urls {
        let probe_request = DownloadRequest {
            url: probe_url,
            ..request.clone()
        };
        match probe_collection_once_async(&probe_request).await {
            Ok(result) if result.is_collection => return Ok(result),
            Ok(result) => {
                last_error = Some(result);
            }
            Err(error) => {
                if last_error.is_none() {
                    last_error = Some(CollectionProbeResult {
                        is_collection: false,
                        title: None,
                        entry_count: None,
                    });
                }
                let _ = error;
            }
        }
    }

    Ok(last_error.unwrap_or(CollectionProbeResult {
        is_collection: false,
        title: None,
        entry_count: None,
    }))
}

/// 使用单次 yt-dlp 探测判断链接是否为合集。
pub(in crate::app) async fn probe_collection_once_async(
    request: &DownloadRequest,
) -> Result<CollectionProbeResult, String> {
    if is_youtube_url(&request.url) {
        let _ = ensure_youtube_po_token_provider_for_request(request, &request.url).await;
    }
    let mut command = Command::new(resolve_yt_dlp_command());
    configure_background_command(&mut command);
    configure_yt_dlp_command(&mut command);
    command
        .arg("--dump-single-json")
        .arg("--flat-playlist")
        .arg("--yes-playlist")
        .arg("--no-warnings")
        .arg("--skip-download")
        .arg("--encoding")
        .arg("utf-8");

    append_proxy_args(&mut command, request, "--proxy");
    append_youtube_collection_pacing_args(&mut command, &request.url, request);

    let _used_cookie_paths = append_yt_dlp_cookie_args(&mut command, request).await;

    if let Some(extra_args) = request.extra_args.as_deref() {
        for arg in split_shell_like(extra_args) {
            command.arg(arg);
        }
    }

    command.arg(&request.url);
    let output = tokio::process::Command::from(command)
        .output()
        .await
        .map_err(|err| format!("检测链接类型失败: {err}"))?;

    if !output.status.success() {
        let error = String::from_utf8_lossy(&output.stderr).trim().to_string();
        return Err(if error.is_empty() {
            "\u{63a2}\u{6d4b}\u{94fe}\u{63a5}\u{7c7b}\u{578b}\u{5931}\u{8d25}".to_string()
        } else {
            format!("\u{63a2}\u{6d4b}\u{94fe}\u{63a5}\u{7c7b}\u{578b}\u{5931}\u{8d25}: {error}")
        });
    }

    let video_info = serde_json::from_slice::<VideoInfo>(&output.stdout)
        .map_err(|err| format!("解析链接类型失败: {err}"))?;
    let entry_count = video_info
        .playlist_count
        .or(video_info.n_entries)
        .or_else(|| {
            video_info
                .entries
                .as_ref()
                .map(|entries| entries.len() as u64)
        })
        .filter(|count| *count > 0);
    let resolved_entry_count = resolve_collection_entries(request, &video_info)
        .await
        .ok()
        .map(|entries| entries.len() as u64)
        .filter(|count| *count > 0);
    let final_entry_count = resolved_entry_count.or(entry_count);
    let is_collection = final_entry_count.unwrap_or(0) > 1
        || video_info
            .entries
            .as_ref()
            .map(|entries| entries.len() > 1)
            .unwrap_or(false);

    Ok(CollectionProbeResult {
        is_collection,
        title: video_info.title,
        entry_count: final_entry_count,
    })
}

/// 根据视频信息和当前请求构建前端预览对象。
pub(in crate::app) fn build_video_preview(
    request: &DownloadRequest,
    video_info: VideoInfo,
) -> VideoPreview {
    let effective_formats_owned = if is_youtube_url(&request.url) {
        video_info
            .formats
            .as_ref()
            .filter(|items| !items.is_empty())
            .cloned()
    } else {
        collect_effective_preview_formats(&video_info)
    };
    let effective_formats = effective_formats_owned.as_deref();
    let detected_entry_count = video_info
        .playlist_count
        .or(video_info.n_entries)
        .or_else(|| {
            video_info
                .entries
                .as_ref()
                .map(|entries| entries.len() as u64)
        })
        .filter(|count| *count > 0);
    let detected_is_collection = detected_entry_count.unwrap_or(0) > 1
        || video_info
            .entries
            .as_ref()
            .map(|entries| entries.len() > 1)
            .unwrap_or(false);
    let thumbnail_url = video_info.thumbnail.clone();
    let custom_hero_metrics = request
        .preview
        .as_ref()
        .and_then(|preview| preview.hero_metrics.clone());
    let container_options = collect_container_options(effective_formats, request);
    let thumbnail_options =
        collect_thumbnail_options(video_info.thumbnails.as_deref(), thumbnail_url.as_deref());
    let subtitle_options = collect_subtitle_options(
        video_info.subtitles.as_ref(),
        video_info.automatic_captions.as_ref(),
    );
    let audio_tracks = collect_audio_tracks(
        effective_formats,
        video_info.audio_tracks.as_deref(),
        &request.url,
    );
    let resolved_container = resolve_selected_option_value_preserve_empty(
        request.selected_container.as_deref(),
        &container_options,
    );
    let audio_quality_options = collect_audio_quality_options(
        effective_formats,
        video_info.duration,
        request.media_mode.as_str(),
        resolved_container.as_deref(),
    );
    let codec_options = collect_codec_options(
        effective_formats,
        request.media_mode.as_str(),
        resolved_container.as_deref(),
    );
    let audio_codec_options = collect_audio_codec_options(
        effective_formats,
        request.media_mode.as_str(),
        resolved_container.as_deref(),
    );
    let resolved_codec =
        resolve_selected_option_value_preserve_empty(request.codec.as_deref(), &codec_options);
    let resolved_audio_codec = resolve_selected_option_value_preserve_empty(
        request.audio_codec.as_deref(),
        &audio_codec_options,
    );
    let resolved_audio_quality = resolve_selected_option_value_preserve_empty(
        request.audio_quality.as_deref(),
        &audio_quality_options,
    );
    let resolution_container_filter = if is_youtube_url(&request.url) {
        None
    } else {
        resolved_container.as_deref()
    };
    let resolution_options = collect_resolution_options(
        effective_formats,
        video_info.duration,
        request.media_mode.as_str(),
        resolution_container_filter,
        resolved_codec.as_deref(),
        resolved_audio_codec.as_deref(),
        resolved_audio_quality.as_deref(),
    );
    let resolved_resolution =
        resolve_selected_option_value(request.selected_resolution.as_deref(), &resolution_options);
    let requested_total_bytes = estimate_requested_total_bytes(&video_info);
    let estimated_total_bytes = estimate_selected_total_bytes(
        effective_formats,
        video_info.duration,
        request.media_mode.as_str(),
        resolved_resolution.as_deref(),
        resolved_container.as_deref(),
        resolved_codec.as_deref(),
        resolved_audio_codec.as_deref(),
        resolved_audio_quality.as_deref(),
    )
    .or(requested_total_bytes)
    .or(video_info.filesize.or(video_info.filesize_approx))
    .or_else(|| None);
    let resolved_uploader = preferred_video_uploader(&video_info);
    let resolved_uploader_uid = preferred_video_uploader_uid(&video_info);
    let resolved_published_at = preferred_video_published_at(&video_info);

    let preview = VideoPreview {
        title: video_info.title,
        collection_title: request
            .preview
            .as_ref()
            .and_then(|preview| preview.collection_title.clone()),
        collection_id: request
            .preview
            .as_ref()
            .and_then(|preview| preview.collection_id.clone()),
        entry_title: request
            .preview
            .as_ref()
            .and_then(|preview| preview.entry_title.clone()),
        av_id: request
            .preview
            .as_ref()
            .and_then(|preview| preview.av_id.clone()),
        bv_id: request
            .preview
            .as_ref()
            .and_then(|preview| preview.bv_id.clone()),
        cid: request
            .preview
            .as_ref()
            .and_then(|preview| preview.cid.clone()),
        uploader: request
            .preview
            .as_ref()
            .and_then(|preview| preview.uploader.clone())
            .or(resolved_uploader),
        uploader_uid: request
            .preview
            .as_ref()
            .and_then(|preview| preview.uploader_uid.clone())
            .or(resolved_uploader_uid),
        category: request
            .preview
            .as_ref()
            .and_then(|preview| preview.category.clone())
            .or_else(|| {
                normalize_video_category(
                    video_info.category.as_deref(),
                    video_info.categories.as_deref(),
                )
            }),
        published_at: request
            .preview
            .as_ref()
            .and_then(|preview| preview.published_at.clone())
            .or(resolved_published_at),
        thumbnail: request
            .preview
            .as_ref()
            .and_then(|preview| {
                custom_hero_metrics
                    .as_ref()
                    .filter(|metrics| !metrics.is_empty())
                    .and(preview.thumbnail.clone())
            })
            .or(thumbnail_url.clone()),
        thumbnail_format: request
            .selected_thumbnail_format
            .clone()
            .or_else(|| detect_thumbnail_format(thumbnail_url.as_deref())),
        resolution: normalize_resolution(
            video_info.resolution.as_deref(),
            video_info.width,
            video_info.height,
        ),
        container: normalize_container(video_info.ext.as_deref()),
        audio_quality: resolved_audio_quality.or_else(|| {
            normalize_audio_quality(video_info.abr, video_info.asr, video_info.acodec.as_deref())
        }),
        codec: normalize_video_codec(video_info.vcodec.as_deref()),
        audio_codec: normalize_audio_codec(video_info.acodec.as_deref()),
        duration: video_info.duration,
        total_bytes: estimated_total_bytes,
        view_count: video_info.view_count,
        hero_metrics: custom_hero_metrics,
        resolution_options,
        container_options,
        thumbnail_options,
        subtitle_options,
        audio_quality_options,
        codec_options,
        audio_codec_options,
        audio_tracks,
        access_status_label: if is_youtube_url(&request.url) {
            resolve_youtube_access_status_label(video_info.availability.as_deref())
        } else {
            None
        },
        is_collection: detected_is_collection,
        entry_count: detected_entry_count,
        entries: Vec::new(),
    };
    debug_log_bilibili_bangumi(
        &request.url,
        "build_video_preview",
        format!(
            "title={:?} formats={} resolution_options={} container_options={} audio_quality_options={} codec_options={} audio_codec_options={} subtitle_options={} audio_tracks={} media_mode={} selected_container={:?}",
            preview.title,
            effective_formats.map(|items| items.len()).unwrap_or(0),
            preview.resolution_options.len(),
            preview.container_options.len(),
            preview.audio_quality_options.len(),
            preview.codec_options.len(),
            preview.audio_codec_options.len(),
            preview.subtitle_options.len(),
            preview.audio_tracks.len(),
            request.media_mode,
            request.selected_container
        ),
    );
    preview
}

/// 使用 yt-dlp 结果补充 B 站预览分类信息。
pub(super) async fn enrich_bilibili_preview_category_from_yt_dlp_async(
    request: &DownloadRequest,
    preview: &mut VideoPreview,
) -> Result<(), String> {
    if !is_bilibili_url(&request.url)
        || is_bilibili_bangumi_url(&request.url)
        || preview
            .category
            .as_deref()
            .map(str::trim)
            .is_some_and(|value| !value.is_empty())
    {
        return Ok(());
    }

    let video_info = fetch_video_info_async(request).await?;
    preview.category = normalize_video_category(
        video_info.category.as_deref(),
        video_info.categories.as_deref(),
    );
    Ok(())
}

/// 根据预览种子构建快速预览对象。
pub(in crate::app) fn build_quick_preview_from_seed(
    request: &DownloadRequest,
    seed: &PreviewSeed,
) -> VideoPreview {
    let is_collection = request.download_collection;

    VideoPreview {
        title: seed.title.clone(),
        collection_title: seed.collection_title.clone(),
        collection_id: seed.collection_id.clone(),
        entry_title: seed.entry_title.clone(),
        av_id: seed.av_id.clone(),
        bv_id: seed.bv_id.clone(),
        cid: seed.cid.clone(),
        uploader: seed.uploader.clone(),
        uploader_uid: seed.uploader_uid.clone(),
        category: seed.category.clone(),
        published_at: seed.published_at.clone(),
        thumbnail: seed.thumbnail.clone(),
        thumbnail_format: seed.thumbnail_format.clone(),
        resolution: seed.resolution.clone(),
        container: seed.container.clone(),
        audio_quality: seed.audio_quality.clone(),
        codec: seed.codec.clone(),
        audio_codec: seed.audio_codec.clone(),
        duration: seed.duration,
        total_bytes: seed.total_bytes,
        view_count: seed.view_count,
        hero_metrics: seed.hero_metrics.clone(),
        resolution_options: Vec::new(),
        container_options: Vec::new(),
        thumbnail_options: Vec::new(),
        subtitle_options: Vec::new(),
        audio_quality_options: Vec::new(),
        codec_options: Vec::new(),
        audio_codec_options: Vec::new(),
        audio_tracks: Vec::new(),
        access_status_label: None,
        is_collection,
        entry_count: None,
        entries: Vec::new(),
    }
}

/// 构建空白预览种子，作为失败或兜底场景的默认值。
pub(super) fn empty_preview_seed() -> PreviewSeed {
    PreviewSeed {
        title: None,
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
    }
}

/// 流式推送单视频预览结果与进度事件。
pub(in crate::app) async fn stream_video_preview(
    app: &AppHandle,
    store: &DownloadStore,
    session_id: &str,
    request: &DownloadRequest,
) -> Result<(), String> {
    let preview_request = if request.download_collection {
        DownloadRequest {
            download_collection: false,
            selected_resolution: None,
            selected_container: None,
            selected_thumbnail_format: None,
            selected_subtitles: None,
            subtitle_format: None,
            embed_subtitles_mode: None,
            audio_quality: None,
            codec: None,
            audio_codec: None,
            selected_entries: None,
            preview: None,
            ..request.clone()
        }
    } else {
        request.clone()
    };

    let emit_progress = |progress: f64, message: &str| {
        let _ = app.emit(
            "preview://progress",
            PreviewProgressPayload {
                session_id: session_id.to_string(),
                url: request.url.clone(),
                progress,
                message: message.to_string(),
            },
        );
    };

    emit_progress(
        8.0,
        "\u{5df2}\u{63d0}\u{4ea4}\u{89e3}\u{6790}\u{8bf7}\u{6c42}",
    );

    let bili_parse_mode = request.bili_parse_mode.as_deref().unwrap_or("official");
    debug_log_bilibili_bangumi(
        &request.url,
        "start_video_preview.mode",
        format!(
            "mode={} use_official_parser={} download_collection={}",
            bili_parse_mode,
            should_use_bilibili_official_parser(&request.url),
            request.download_collection
        ),
    );
    let skip_quick_seed = should_use_bilibili_official_parser(&request.url)
        && bili_parse_mode != "yt-dlp"
        && !is_bilibili_bangumi_url(&request.url)
        && !request.download_collection;
    let is_youtube_channel_collection_request = request.download_collection
        && is_youtube_url(&request.url)
        && is_likely_youtube_channel_url(&request.url);
    if !skip_quick_seed {
        emit_progress(16.0, "正在获取视频基础信息...");
    }
    let quick_seed = if skip_quick_seed {
        empty_preview_seed()
    } else if is_youtube_channel_collection_request {
        fetch_youtube_channel_preview_seed_basic_for_session(app, store, session_id, request)
            .await
            .unwrap_or_else(|_| empty_preview_seed())
    } else if is_youtube_url(&request.url) {
        fetch_preview_seed_quick_for_session(app, store, session_id, request)
            .await
            .unwrap_or_else(|_| empty_preview_seed())
    } else {
        fetch_preview_seed_quick_for_session(app, store, session_id, request).await?
    };
    if !skip_quick_seed {
        emit_progress(
            28.0,
            "\u{5df2}\u{83b7}\u{53d6}\u{57fa}\u{7840}\u{4fe1}\u{606f}",
        );
    }
    debug_log_bilibili_bangumi(
        &request.url,
        "start_video_preview.quick_seed",
        format!(
            "download_collection={} title={:?} thumbnail={:?} hero_metrics={:?}",
            request.download_collection,
            quick_seed.title,
            quick_seed.thumbnail,
            quick_seed.hero_metrics
        ),
    );
    if request.download_collection && is_youtube_url(&request.url) {
        let quick_preview = build_quick_preview_from_seed(request, &quick_seed);
        let _ = app.emit(
            "preview://done",
            PreviewDonePayload {
                session_id: session_id.to_string(),
                url: request.url.clone(),
                preview: quick_preview,
            },
        );

        if is_youtube_channel_collection_request {
            let _ = app.emit(
                "preview://progress",
                PreviewProgressPayload {
                    session_id: session_id.to_string(),
                    url: request.url.clone(),
                    progress: 84.0,
                    message: "已打开预览，正在解析合集列表".to_string(),
                },
            );
            return Ok(());
        }
    }

    if request.download_collection
        && (extract_bilibili_space_locator(&request.url).is_some()
            || is_bilibili_bangumi_space_url(&request.url))
    {
        let preview = build_quick_preview_from_seed(request, &quick_seed);
        let _ = app.emit(
            "preview://progress",
            PreviewProgressPayload {
                session_id: session_id.to_string(),
                url: request.url.clone(),
                progress: 84.0,
                message: "\u{5df2}\u{6253}\u{5f00}\u{9884}\u{89c8}\u{ff0c}\u{6b63}\u{5728}\u{89e3}\u{6790}\u{5408}\u{96c6}\u{5217}\u{8868}".to_string(),
            },
        );
        let _ = app.emit(
            "preview://done",
            PreviewDonePayload {
                session_id: session_id.to_string(),
                url: request.url.clone(),
                preview,
            },
        );
        return Ok(());
    }

    if request.download_collection && should_use_bilibili_favorite_yt_dlp(&request) {
        let preview = build_quick_preview_from_seed(request, &quick_seed);
        let _ = app.emit(
            "preview://progress",
            PreviewProgressPayload {
                session_id: session_id.to_string(),
                url: request.url.clone(),
                progress: 84.0,
                message: "已打开预览，正在解析收藏夹列表".to_string(),
            },
        );
        let _ = app.emit(
            "preview://done",
            PreviewDonePayload {
                session_id: session_id.to_string(),
                url: request.url.clone(),
                preview,
            },
        );
        return Ok(());
    }

    if should_use_bilibili_official_parser(&request.url) && bili_parse_mode != "yt-dlp" {
        emit_progress(
            72.0,
            "\u{5df2}\u{83b7}\u{53d6}\u{683c}\u{5f0f}\u{4e0e}\u{5a92}\u{4f53}\u{4fe1}\u{606f}",
        );
        if let Some(mut preview) =
            fetch_bilibili_video_preview_official_async(&preview_request).await?
        {
            preview.title = preview.title.or(quick_seed.title.clone());
            preview.thumbnail = preview.thumbnail.or(quick_seed.thumbnail.clone());
            preview.duration = preview.duration.or(quick_seed.duration);

            let _ = app.emit(
                "preview://progress",
                PreviewProgressPayload {
                    session_id: session_id.to_string(),
                    url: request.url.clone(),
                    progress: 100.0,
                    message: "\u{89e3}\u{6790}\u{5b8c}\u{6210}".to_string(),
                },
            );
            let _ = app.emit(
                "preview://done",
                PreviewDonePayload {
                    session_id: session_id.to_string(),
                    url: request.url.clone(),
                    preview,
                },
            );
            return Ok(());
        }

        if skip_quick_seed {
            return Err("调用 B 站接口预览失败，未获取到有效视频信息".to_string());
        }

        let preview = build_quick_preview_from_seed(request, &quick_seed);
        let _ = app.emit(
            "preview://progress",
            PreviewProgressPayload {
                session_id: session_id.to_string(),
                url: request.url.clone(),
                progress: 100.0,
                message: "\u{5df2}\u{6253}\u{5f00}\u{9884}\u{89c8}\u{ff0c}\u{6b63}\u{5728}\u{6309}\u{9700}\u{8865}\u{5168}\u{4e0b}\u{8f7d}\u{9009}\u{9879}".to_string(),
            },
        );
        let _ = app.emit(
            "preview://done",
            PreviewDonePayload {
                session_id: session_id.to_string(),
                url: request.url.clone(),
                preview,
            },
        );
        return Ok(());
    }

    struct AbortOnDrop(tokio::task::JoinHandle<()>);
    impl Drop for AbortOnDrop {
        fn drop(&mut self) {
            self.0.abort();
        }
    }

    emit_progress(36.0, "正在解析视频格式与清晰度...");
    let mut progress_ticker = Some({
        let app_handle = app.clone();
        let sid = session_id.to_string();
        let url = request.url.clone();
        AbortOnDrop(tokio::spawn(async move {
            let steps: &[(u64, f64, &str)] = &[
                (700, 44.0, "正在解析视频格式与清晰度..."),
                (900, 52.0, "正在提取音视频流信息..."),
                (1100, 60.0, "正在提取音视频流与字幕信息..."),
                (1400, 66.0, "正在汇总可用清晰度与编码..."),
                (1800, 70.0, "正在等待媒体流元数据返回..."),
            ];
            for &(delay_ms, progress, message) in steps {
                tokio::time::sleep(std::time::Duration::from_millis(delay_ms)).await;
                let _ = app_handle.emit(
                    "preview://progress",
                    PreviewProgressPayload {
                        session_id: sid.clone(),
                        url: url.clone(),
                        progress,
                        message: message.to_string(),
                    },
                );
            }
        }))
    });

    let video_info = match fetch_video_info_for_session(app, store, session_id, &preview_request)
        .await
    {
        Ok(video_info) => video_info,
        Err(session_error) => match fetch_video_info_async(&preview_request).await {
            Ok(video_info) => {
                debug_log_bilibili_bangumi(
                    &request.url,
                    "start_video_preview.session_fallback",
                    format!("session_error={session_error}"),
                );
                progress_ticker.take();
                emit_progress(84.0, "已回退到直接解析视频信息");
                video_info
            }
            Err(direct_error) => {
                progress_ticker.take();
                debug_log_bilibili_bangumi(
                    &request.url,
                    "start_video_preview.final_error",
                    format!(
                        "session_error={} direct_error={}",
                        session_error, direct_error
                    ),
                );
                let mut preview = build_quick_preview_from_seed(request, &quick_seed);
                let is_youtube_members_only = is_youtube_url(&request.url)
                    && (is_youtube_members_only_error(&session_error)
                        || is_youtube_members_only_error(&direct_error));
                if is_youtube_members_only {
                    preview.access_status_label = Some("会员专享".to_string());
                }
                let fallback_message = if is_youtube_members_only {
                    "该视频为 YouTube 频道会员专享内容，请先加入频道会员并登录账号后再下载"
                        .to_string()
                } else {
                    format!(
                        "详细解析失败，已使用基础信息打开下载选项。会话解析失败: {session_error}；直接解析失败: {direct_error}"
                    )
                };
                let _ = app.emit(
                    "preview://progress",
                    PreviewProgressPayload {
                        session_id: session_id.to_string(),
                        url: request.url.clone(),
                        progress: 100.0,
                        message: fallback_message,
                    },
                );
                tokio::time::sleep(std::time::Duration::from_millis(160)).await;
                let _ = app.emit(
                    "preview://done",
                    PreviewDonePayload {
                        session_id: session_id.to_string(),
                        url: request.url.clone(),
                        preview,
                    },
                );
                return Ok(());
            }
        },
    };
    progress_ticker.take();
    emit_progress(
        72.0,
        "\u{5df2}\u{83b7}\u{53d6}\u{683c}\u{5f0f}\u{4e0e}\u{5a92}\u{4f53}\u{4fe1}\u{606f}",
    );

    let mut preview = build_video_preview(request, video_info);
    if request.download_collection && is_likely_youtube_channel_url(&request.url) {
        preview.title = quick_seed.title.or(preview.title);
        preview.collection_title = quick_seed.collection_title.or(preview.collection_title);
    } else {
        preview.title = preview.title.or(quick_seed.title);
        preview.collection_title = preview.collection_title.or(quick_seed.collection_title);
    }
    preview.thumbnail = preview.thumbnail.or(quick_seed.thumbnail);
    preview.duration = preview.duration.or(quick_seed.duration);
    preview.collection_id = preview.collection_id.or(quick_seed.collection_id);
    preview.entry_title = preview.entry_title.or(quick_seed.entry_title);
    preview.av_id = preview.av_id.or(quick_seed.av_id);
    preview.bv_id = preview.bv_id.or(quick_seed.bv_id);
    preview.cid = preview.cid.or(quick_seed.cid);
    preview.uploader = preview.uploader.or(quick_seed.uploader);
    preview.uploader_uid = preview.uploader_uid.or(quick_seed.uploader_uid);
    preview.category = preview.category.or(quick_seed.category);
    preview.published_at = preview.published_at.or(quick_seed.published_at);
    preview.hero_metrics = preview.hero_metrics.or(quick_seed.hero_metrics);
    debug_log_bilibili_bangumi(
        &request.url,
        "start_video_preview.final_preview_before_emit",
        format!(
            "title={:?} thumbnail={:?} hero_metrics={:?} is_collection={:?} entry_count={:?}",
            preview.title,
            preview.thumbnail,
            preview.hero_metrics,
            preview.is_collection,
            preview.entry_count
        ),
    );
    let _ = enrich_bilibili_preview_category_from_yt_dlp_async(request, &mut preview).await;
    if should_use_bilibili_official_parser(&request.url)
        && matches!(request.bili_parse_mode.as_deref(), Some("yt-dlp"))
        && preview.subtitle_options.is_empty()
    {
        if let Some(official_video_info) =
            fetch_bilibili_video_info_official_async(&preview_request).await?
        {
            let official_subtitle_options = collect_subtitle_options(
                official_video_info.subtitles.as_ref(),
                official_video_info.automatic_captions.as_ref(),
            );
            if !official_subtitle_options.is_empty() {
                preview.subtitle_options = official_subtitle_options;
            }
        }
    }

    emit_progress(
        if request.download_collection {
            84.0
        } else {
            92.0
        },
        if request.download_collection {
            "\u{5df2}\u{751f}\u{6210}\u{9884}\u{89c8}\u{ff0c}\u{6b63}\u{5728}\u{7b49}\u{5f85}\u{5408}\u{96c6}\u{5217}\u{8868}"
        } else {
            "\u{5df2}\u{751f}\u{6210}\u{4e0b}\u{8f7d}\u{9009}\u{9879}"
        },
    );

    if !request.download_collection {
        let _ = app.emit(
            "preview://progress",
            PreviewProgressPayload {
                session_id: session_id.to_string(),
                url: request.url.clone(),
                progress: 100.0,
                message: "\u{89e3}\u{6790}\u{5b8c}\u{6210}".to_string(),
            },
        );
        tokio::time::sleep(std::time::Duration::from_millis(160)).await;
    }
    let _ = app.emit(
        "preview://done",
        PreviewDonePayload {
            session_id: session_id.to_string(),
            url: request.url.clone(),
            preview,
        },
    );

    Ok(())
}

/// 解析并返回合集entries。
pub(in crate::app) async fn resolve_collection_entries(
    request: &DownloadRequest,
    video_info: &VideoInfo,
) -> Result<Vec<PlaylistEntry>, String> {
    let mut entries = video_info
        .entries
        .clone()
        .unwrap_or_default()
        .into_iter()
        .filter(|entry| !resolve_entry_url(entry).is_empty())
        .collect::<Vec<_>>();

    if entries.is_empty() {
        let playlist_info = fetch_collection_info_async(request).await?;
        entries = playlist_info
            .entries
            .unwrap_or_default()
            .into_iter()
            .filter(|entry| !resolve_entry_url(entry).is_empty())
            .collect::<Vec<_>>();
    }

    if !entries.is_empty() {
        return Ok(entries);
    }

    if video_info.playlist_count.unwrap_or_default() > 1
        || video_info.n_entries.unwrap_or_default() > 1
    {
        return Err(format!("获取合集视频条目失败: {}", request.url));
    }

    Ok(Vec::new())
}
