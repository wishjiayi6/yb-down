use uuid::Uuid;

use crate::app::models::{
    DownloadRequest, DownloadTask, PlaylistEntry, PreviewSeed, SelectedEntry, VideoInfo,
};
use crate::app::runtime::update_history_metadata_async;
use crate::app::state::DownloadStore;
use crate::app::{
    estimate_exact_video_total_bytes, extract_resolution_value, map_audio_codec_label,
    map_video_codec_label, naming_rules_require_hydration, normalize_audio_codec,
    normalize_audio_quality, normalize_container, normalize_resolution, normalize_video_codec,
    reapply_download_naming_after_hydration,
};
use super::{
    build_video_preview, extract_bilibili_video_locator, fetch_bilibili_view_fast_async,
    fetch_video_info_async, fetch_video_info_fast_async, is_bilibili_url,
    normalize_collection_entry_title, resolve_bilibili_cid, resolve_entry_url,
};

/// 根据任务类型推断视频部分的总字节数。
fn infer_video_total_bytes_from_task(task: &DownloadTask) -> Option<u64> {
    match task.media_mode.as_str() {
        "audio" => None,
        "video" => task.total_bytes,
        _ => None,
    }
}

/// 从主分类和分类列表中解析可用的视频分类名称。
fn normalize_video_category(
    category: Option<&str>,
    categories: Option<&[String]>,
) -> Option<String> {
    category
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(str::to_string)
        .or_else(|| {
            categories.and_then(|values| {
                values
                    .iter()
                    .map(|value| value.trim())
                    .find(|value| !value.is_empty())
                    .map(str::to_string)
            })
        })
}

/// 规范化发布日期文本，统一输出为可展示格式。
pub(in crate::app) fn normalize_published_at_text(value: Option<&str>) -> Option<String> {
    let trimmed = value.map(str::trim).filter(|item| !item.is_empty())?;
    if trimmed.len() == 8 && trimmed.chars().all(|ch| ch.is_ascii_digit()) {
        return Some(format!(
            "{}-{}-{}",
            &trimmed[0..4],
            &trimmed[4..6],
            &trimmed[6..8]
        ));
    }
    if let Some(rest) = trimmed.strip_prefix("Joined ") {
        let parsed = (|| -> Option<String> {
            let mut parts = rest.split_whitespace();
            let month = match parts.next()? {
                "Jan" => "01",
                "Feb" => "02",
                "Mar" => "03",
                "Apr" => "04",
                "May" => "05",
                "Jun" => "06",
                "Jul" => "07",
                "Aug" => "08",
                "Sep" => "09",
                "Oct" => "10",
                "Nov" => "11",
                "Dec" => "12",
                _ => return None,
            };
            let day = parts.next()?.trim_end_matches(',').parse::<u32>().ok()?;
            let year = parts.next()?.parse::<u32>().ok()?;
            Some(format!("{year}年{month}月{day}日"))
        })();
        return Some(parsed.unwrap_or_else(|| trimmed.to_string()));
    }
    Some(trimmed.to_string())
}

/// 从视频信息中优先解析上传者名称。
pub(in crate::app) fn preferred_video_uploader(video_info: &VideoInfo) -> Option<String> {
    video_info
        .uploader
        .clone()
        .or_else(|| video_info.channel.clone())
}

/// 从视频信息中优先解析上传者 UID。
pub(in crate::app) fn preferred_video_uploader_uid(video_info: &VideoInfo) -> Option<String> {
    video_info
        .uploader_uid
        .clone()
        .or_else(|| video_info.channel_id.clone())
}

/// 从视频信息中优先解析发布日期文本。
pub(in crate::app) fn preferred_video_published_at(video_info: &VideoInfo) -> Option<String> {
    normalize_published_at_text(
        video_info
            .upload_date
            .as_deref()
            .or(video_info.release_date.as_deref()),
    )
}

pub(in crate::app) fn preferred_youtube_channel_created_at(
    video_info: &VideoInfo,
) -> Option<String> {
    normalize_published_at_text(
        video_info
            .channel_creation_date
            .as_deref()
            .or(video_info.modified_date.as_deref()),
    )
}

/// 从合集条目中优先解析上传者名称。
pub(in crate::app) fn preferred_playlist_uploader(entry: &PlaylistEntry) -> Option<String> {
    entry.uploader.clone().or_else(|| entry.channel.clone())
}

/// 从合集条目中优先解析上传者 UID。
pub(in crate::app) fn preferred_playlist_uploader_uid(entry: &PlaylistEntry) -> Option<String> {
    entry
        .uploader_uid
        .clone()
        .or_else(|| entry.channel_id.clone())
}

/// 从合集条目中优先解析发布日期文本。
pub(in crate::app) fn preferred_playlist_published_at(entry: &PlaylistEntry) -> Option<String> {
    normalize_published_at_text(
        entry
            .upload_date
            .as_deref()
            .or(entry.release_date.as_deref()),
    )
}

/// 从 yt-dlp 视频信息构建下载任务，填充标题/缩略图/分辨率/编码等元数据。
pub(in crate::app) fn build_task_from_video_info(
    url: &str,
    output_dir: &str,
    video_info: &VideoInfo,
) -> DownloadTask {
    DownloadTask {
        id: Uuid::new_v4().to_string(),
        url: url.to_string(),
        output_dir: output_dir.to_string(),
        file_name: None,
        extra_args: None,
        cookies_from_browser: None,
        cookies_file: None,
        youtube_cookie_mode: None,
        proxy_mode: None,
        proxy_address: None,
        proxy_port: None,
        proxy_username: None,
        proxy_password: None,
        bili_parse_mode: None,
        bili_cdn_host: None,
        bili_collection_parse_mode: None,
        hardware_accel: None,
        speed_limit: None,
        concurrent_fragments: None,
        max_concurrent_downloads: None,
        youtube_collection_request_pacing_mode: None,
        media_mode: "av".to_string(),
        selected_subtitles: None,
        subtitle_format: None,
        embed_subtitles_mode: None,
        download_danmaku: false,
        download_thumbnail: false,
        download_subtitles: false,
        clip_enabled: false,
        clip_start: None,
        clip_end: None,
        clip_mode: None,
        clip_subtitle_danmaku_mode: None,
        naming_resolved: None,
        title: video_info.title.clone(),
        collection_title: None,
        collection_id: None,
        collection_group_id: None,
        collection_order: None,
        collection_total_count: None,
        entry_title: video_info.title.clone(),
        av_id: None,
        bv_id: None,
        cid: None,
        uploader: preferred_video_uploader(video_info),
        uploader_uid: preferred_video_uploader_uid(video_info),
        category: normalize_video_category(
            video_info.category.as_deref(),
            video_info.categories.as_deref(),
        ),
        published_at: preferred_video_published_at(video_info),
        thumbnail: video_info.thumbnail.clone(),
        resolution: normalize_resolution(
            video_info.resolution.as_deref(),
            video_info.width,
            video_info.height,
        ),
        container: normalize_container(video_info.ext.as_deref()),
        audio_quality: normalize_audio_quality(
            video_info.abr,
            video_info.asr,
            video_info.acodec.as_deref(),
        ),
        codec: normalize_video_codec(video_info.vcodec.as_deref()),
        audio_codec: normalize_audio_codec(video_info.acodec.as_deref()),
        selected_audio_track: None,
        duration: video_info.duration,
        total_bytes: video_info.filesize.or(video_info.filesize_approx),
        video_total_bytes: video_info.filesize.or(video_info.filesize_approx),
        downloaded_bytes: None,
        progress: 0.0,
        status: "running".to_string(),
        speed: None,
        max_speed: None,
        average_speed: None,
        eta: None,
        last_message: Some("正在开始下载".to_string()),
        last_error_message: None,
        started_at: None,
        elapsed_seconds: 0,
        download_elapsed_seconds: None,
        video_download_elapsed_seconds: None,
        finished_at: None,
        launch_config: None,
    }
}

/// 从快速预览种子构建下载任务，仅填充基础元数据（标题/缩略图/分辨率等）。
pub(in crate::app) fn build_task_from_preview(
    url: &str,
    output_dir: &str,
    preview: Option<&PreviewSeed>,
) -> DownloadTask {
    let preview_total_bytes = preview.and_then(|item| item.total_bytes);
    DownloadTask {
        id: Uuid::new_v4().to_string(),
        url: url.to_string(),
        output_dir: output_dir.to_string(),
        file_name: None,
        extra_args: None,
        cookies_from_browser: None,
        cookies_file: None,
        youtube_cookie_mode: None,
        proxy_mode: None,
        proxy_address: None,
        proxy_port: None,
        proxy_username: None,
        proxy_password: None,
        bili_parse_mode: None,
        bili_cdn_host: None,
        bili_collection_parse_mode: None,
        hardware_accel: None,
        speed_limit: None,
        concurrent_fragments: None,
        max_concurrent_downloads: None,
        youtube_collection_request_pacing_mode: None,
        media_mode: "av".to_string(),
        selected_subtitles: None,
        subtitle_format: None,
        embed_subtitles_mode: None,
        download_danmaku: false,
        download_thumbnail: false,
        download_subtitles: false,
        clip_enabled: false,
        clip_start: None,
        clip_end: None,
        clip_mode: None,
        clip_subtitle_danmaku_mode: None,
        naming_resolved: None,
        title: preview.and_then(|item| item.title.clone()),
        collection_title: preview.and_then(|item| item.collection_title.clone()),
        collection_id: preview.and_then(|item| item.collection_id.clone()),
        collection_group_id: None,
        collection_order: None,
        collection_total_count: None,
        entry_title: preview.and_then(|item| item.entry_title.clone()),
        av_id: preview.and_then(|item| item.av_id.clone()),
        bv_id: preview.and_then(|item| item.bv_id.clone()),
        cid: preview.and_then(|item| item.cid.clone()),
        uploader: preview.and_then(|item| item.uploader.clone()),
        uploader_uid: preview.and_then(|item| item.uploader_uid.clone()),
        category: preview.and_then(|item| item.category.clone()),
        published_at: preview.and_then(|item| item.published_at.clone()),
        thumbnail: preview.and_then(|item| item.thumbnail.clone()),
        resolution: preview.and_then(|item| item.resolution.clone()),
        container: preview.and_then(|item| item.container.clone()),
        audio_quality: preview.and_then(|item| item.audio_quality.clone()),
        codec: preview.and_then(|item| item.codec.clone()),
        audio_codec: preview.and_then(|item| item.audio_codec.clone()),
        selected_audio_track: None,
        duration: preview.and_then(|item| item.duration),
        total_bytes: preview_total_bytes,
        video_total_bytes: preview_total_bytes,
        downloaded_bytes: None,
        progress: 0.0,
        status: "running".to_string(),
        speed: None,
        max_speed: None,
        average_speed: None,
        eta: None,
        last_message: Some("等待解析".to_string()),
        last_error_message: None,
        started_at: None,
        elapsed_seconds: 0,
        download_elapsed_seconds: None,
        video_download_elapsed_seconds: None,
        finished_at: None,
        launch_config: None,
    }
}

/// 从播放列表条目构建下载任务，自动解析条目 URL 并填充可用元数据。
pub(in crate::app) fn build_task_from_entry(
    entry: &PlaylistEntry,
    output_dir: &str,
) -> DownloadTask {
    DownloadTask {
        id: Uuid::new_v4().to_string(),
        url: resolve_entry_url(entry),
        output_dir: output_dir.to_string(),
        file_name: None,
        extra_args: None,
        cookies_from_browser: None,
        cookies_file: None,
        youtube_cookie_mode: None,
        proxy_mode: None,
        proxy_address: None,
        proxy_port: None,
        proxy_username: None,
        proxy_password: None,
        bili_parse_mode: None,
        bili_cdn_host: None,
        bili_collection_parse_mode: None,
        hardware_accel: None,
        speed_limit: None,
        concurrent_fragments: None,
        max_concurrent_downloads: None,
        youtube_collection_request_pacing_mode: None,
        media_mode: "av".to_string(),
        selected_subtitles: None,
        subtitle_format: None,
        embed_subtitles_mode: None,
        download_danmaku: false,
        download_thumbnail: false,
        download_subtitles: false,
        clip_enabled: false,
        clip_start: None,
        clip_end: None,
        clip_mode: None,
        clip_subtitle_danmaku_mode: None,
        naming_resolved: None,
        title: entry.title.clone(),
        collection_title: None,
        collection_id: None,
        collection_group_id: None,
        collection_order: None,
        collection_total_count: None,
        entry_title: entry.title.clone(),
        av_id: None,
        bv_id: None,
        cid: None,
        uploader: preferred_playlist_uploader(entry),
        uploader_uid: preferred_playlist_uploader_uid(entry),
        category: normalize_video_category(entry.category.as_deref(), entry.categories.as_deref()),
        published_at: preferred_playlist_published_at(entry),
        thumbnail: entry.thumbnail.clone(),
        resolution: normalize_resolution(entry.resolution.as_deref(), entry.width, entry.height),
        container: None,
        audio_quality: None,
        codec: None,
        audio_codec: None,
        selected_audio_track: None,
        duration: entry.duration,
        total_bytes: entry.filesize.or(entry.filesize_approx),
        video_total_bytes: entry.filesize.or(entry.filesize_approx),
        downloaded_bytes: None,
        progress: 0.0,
        status: "running".to_string(),
        speed: None,
        max_speed: None,
        average_speed: None,
        eta: None,
        last_message: Some("正在开始下载".to_string()),
        last_error_message: None,
        started_at: None,
        elapsed_seconds: 0,
        download_elapsed_seconds: None,
        video_download_elapsed_seconds: None,
        finished_at: None,
        launch_config: None,
    }
}

/// 从用户选中的合集条目构建下载任务，直接使用条目中的 URL 和元数据。
pub(in crate::app) fn build_task_from_selected_entry(
    entry: &SelectedEntry,
    output_dir: &str,
) -> DownloadTask {
    DownloadTask {
        id: Uuid::new_v4().to_string(),
        url: entry.url.clone(),
        output_dir: output_dir.to_string(),
        file_name: None,
        extra_args: None,
        cookies_from_browser: None,
        cookies_file: None,
        youtube_cookie_mode: None,
        proxy_mode: None,
        proxy_address: None,
        proxy_port: None,
        proxy_username: None,
        proxy_password: None,
        bili_parse_mode: None,
        bili_cdn_host: None,
        bili_collection_parse_mode: None,
        hardware_accel: None,
        speed_limit: None,
        concurrent_fragments: None,
        max_concurrent_downloads: None,
        youtube_collection_request_pacing_mode: None,
        media_mode: "av".to_string(),
        selected_subtitles: None,
        subtitle_format: None,
        embed_subtitles_mode: None,
        download_danmaku: false,
        download_thumbnail: false,
        download_subtitles: false,
        clip_enabled: false,
        clip_start: None,
        clip_end: None,
        clip_mode: None,
        clip_subtitle_danmaku_mode: None,
        naming_resolved: None,
        title: entry.title.clone(),
        collection_title: entry.collection_title.clone(),
        collection_id: entry.collection_id.clone(),
        collection_group_id: None,
        collection_order: None,
        collection_total_count: None,
        entry_title: entry.entry_title.clone().or_else(|| entry.title.clone()),
        av_id: entry.av_id.clone(),
        bv_id: entry.bv_id.clone(),
        cid: entry.cid.clone(),
        uploader: entry.uploader.clone(),
        uploader_uid: entry.uploader_uid.clone(),
        category: entry.category.clone(),
        published_at: entry.published_at.clone(),
        thumbnail: entry.thumbnail.clone(),
        resolution: entry.resolution.clone(),
        container: entry.container.clone(),
        audio_quality: entry.audio_quality.clone(),
        codec: entry.codec.clone(),
        audio_codec: entry.audio_codec.clone(),
        selected_audio_track: None,
        duration: entry.duration,
        total_bytes: entry.total_bytes,
        video_total_bytes: entry.total_bytes,
        downloaded_bytes: None,
        progress: 0.0,
        status: "running".to_string(),
        speed: None,
        max_speed: None,
        average_speed: None,
        eta: None,
        last_message: Some("正在开始下载".to_string()),
        last_error_message: None,
        started_at: None,
        elapsed_seconds: 0,
        download_elapsed_seconds: None,
        video_download_elapsed_seconds: None,
        finished_at: None,
        launch_config: None,
    }
}

/// 将下载请求中的用户偏好设置（代理/Cookie/解析模式/格式选择等）应用到下载任务。
pub(in crate::app) fn with_task_preferences(
    mut task: DownloadTask,
    request: &DownloadRequest,
) -> DownloadTask {
    task.extra_args = request.extra_args.clone();
    task.cookies_from_browser = request.cookies_from_browser.clone();
    task.cookies_file = request.cookies_file.clone();
    task.youtube_cookie_mode = request.youtube_cookie_mode.clone();
    task.proxy_mode = request.proxy_mode.clone();
    task.proxy_address = request.proxy_address.clone();
    task.proxy_port = request.proxy_port.clone();
    task.proxy_username = request.proxy_username.clone();
    task.proxy_password = request.proxy_password.clone();
    task.bili_parse_mode = request.bili_parse_mode.clone();
    task.bili_cdn_host = request.bili_cdn_host.clone();
    task.bili_collection_parse_mode = request.bili_collection_parse_mode.clone();
    task.hardware_accel = request.hardware_accel.clone();
    task.speed_limit = request.speed_limit.clone();
    task.concurrent_fragments = request.concurrent_fragments;
    task.max_concurrent_downloads = request.max_concurrent_downloads;
    task.youtube_collection_request_pacing_mode =
        request.youtube_collection_request_pacing_mode.clone();
    task.media_mode = request.media_mode.clone();
    task.selected_subtitles = request.selected_subtitles.clone();
    task.subtitle_format = request.subtitle_format.clone();
    task.embed_subtitles_mode = request.embed_subtitles_mode.clone();
    task.selected_audio_track = request.selected_audio_track.clone();
    task.download_danmaku = request.download_danmaku;
    task.download_thumbnail = request.download_thumbnail;
    task.download_subtitles = request.download_subtitles;
    task.clip_enabled = request.clip_enabled && !request.download_collection;
    task.clip_start = request.clip_start;
    task.clip_end = request.clip_end;
    task.clip_mode = request.clip_mode.clone();
    task.clip_subtitle_danmaku_mode = request.clip_subtitle_danmaku_mode.clone();
    if request.download_collection && task.collection_title.is_none() {
        task.collection_title = request
            .preview
            .as_ref()
            .and_then(|preview| preview.collection_title.clone());
    }
    if task.entry_title.is_none() {
        task.entry_title = task.title.clone();
    }
    if task.file_name.is_none() {
        task.file_name = task.title.clone();
    }
    if let Some(selected_resolution) = request
        .selected_resolution
        .clone()
        .map(|value| value.trim().to_string())
        .filter(|value| !value.is_empty())
    {
        let existing_resolution = task
            .resolution
            .clone()
            .map(|value| value.trim().to_string())
            .filter(|value| !value.is_empty());
        let existing_matches_selected = existing_resolution
            .as_deref()
            .and_then(extract_resolution_value)
            .as_deref()
            == Some(selected_resolution.as_str());

        if !existing_matches_selected
            || existing_resolution.as_deref() == Some(selected_resolution.as_str())
        {
            task.resolution = Some(selected_resolution);
        }
    }
    if let Some(container) = request
        .selected_container
        .clone()
        .map(|value| value.trim().to_ascii_lowercase())
        .filter(|value| !value.is_empty())
    {
        task.container = Some(container);
    } else if task.container.is_none() {
        task.container = None;
    }
    if let Some(audio_quality) = request
        .audio_quality
        .clone()
        .filter(|value| value != "best")
    {
        task.audio_quality = Some(audio_quality);
    }
    if let Some(codec) = request
        .codec
        .clone()
        .filter(|value| value != "default")
        .map(|value| map_video_codec_label(&value))
    {
        task.codec = Some(codec);
    }
    if let Some(audio_codec) = request
        .audio_codec
        .clone()
        .filter(|value| value != "default")
        .map(|value| map_audio_codec_label(&value))
    {
        task.audio_codec = Some(audio_codec);
    }
    task.video_total_bytes = infer_video_total_bytes_from_task(&task);
    task
}

/// 补全下载任务缺失的元数据：若任务缺少缩略图/分辨率/时长等信息，则通过 yt-dlp 重新获取。
pub(in crate::app) async fn hydrate_download_task(
    store: &DownloadStore,
    task: &DownloadTask,
    request: &DownloadRequest,
) -> Result<DownloadTask, String> {
    let needs_naming_metadata = naming_rules_require_hydration(task, request);
    let needs_metadata = task.thumbnail.is_none()
        || task.resolution.is_none()
        || task.total_bytes.is_none()
        || task.duration.is_none()
        || task
            .title
            .as_deref()
            .map(str::trim)
            .unwrap_or_default()
            .is_empty()
        || needs_naming_metadata;

    if !needs_metadata {
        return Ok(task.clone());
    }
    let entry_request = DownloadRequest {
        url: task.url.clone(),
        output_dir: Some(task.output_dir.clone()),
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
        download_collection: false,
        selected_entries: None,
        preview: None,
        download_danmaku: request.download_danmaku,
        download_thumbnail: request.download_thumbnail,
        download_subtitles: request.download_subtitles,
        clip_enabled: request.clip_enabled && !request.download_collection,
        clip_start: request.clip_start,
        clip_end: request.clip_end,
        clip_mode: request.clip_mode.clone(),
        clip_subtitle_danmaku_mode: request.clip_subtitle_danmaku_mode.clone(),
        naming_templates: request.naming_templates.clone(),
    };
    let bili_view_supplement = if is_bilibili_url(&task.url)
        && (task.cid.is_none()
            || task.collection_id.is_none()
            || task.published_at.is_none()
            || task.uploader.is_none()
            || task.uploader_uid.is_none())
    {
        fetch_bilibili_view_fast_async(&entry_request)
            .await
            .ok()
            .flatten()
    } else {
        None
    };
    let bili_locator_page = extract_bilibili_video_locator(&task.url).and_then(|item| item.page);
    let bili_cid = bili_view_supplement
        .as_ref()
        .and_then(|view| resolve_bilibili_cid(view, bili_locator_page))
        .map(|value| value.to_string());
    let bili_collection_id = bili_view_supplement.as_ref().and_then(|view| {
        view.ugc_season
            .as_ref()
            .and_then(|season| season.id.map(|value| value.to_string()))
            .or_else(|| {
                view.pages
                    .as_ref()
                    .filter(|pages| pages.len() > 1)
                    .and_then(|_| {
                        view.bvid
                            .clone()
                            .or_else(|| view.aid.map(|value| format!("av{value}")))
                    })
            })
    });
    let bili_av_id = bili_view_supplement
        .as_ref()
        .and_then(|view| view.aid.map(|value| value.to_string()));
    let bili_bv_id = bili_view_supplement
        .as_ref()
        .and_then(|view| view.bvid.clone());
    let bili_uploader = bili_view_supplement
        .as_ref()
        .and_then(|view| view.owner.as_ref().and_then(|owner| owner.name.clone()));
    let bili_uploader_uid = bili_view_supplement.as_ref().and_then(|view| {
        view.owner
            .as_ref()
            .and_then(|owner| owner.mid.map(|value| value.to_string()))
    });
    let bili_published_at = bili_view_supplement
        .as_ref()
        .and_then(|view| view.pubdate.map(|value| value.to_string()));

    let video_info = match fetch_video_info_fast_async(&entry_request).await {
        Ok(value) => match value {
            Some(info) => info,
            None => match fetch_video_info_async(&entry_request).await {
                Ok(info) => info,
                Err(error) => {
                    return Err(error);
                }
            },
        },
        Err(error) => {
            return Err(error);
        }
    };
    let preview = build_video_preview(&entry_request, video_info.clone());

    let title = task
        .title
        .as_deref()
        .and_then(normalize_collection_entry_title)
        .or_else(|| {
            video_info
                .title
                .as_deref()
                .and_then(normalize_collection_entry_title)
        });
    let normalized_video_container = normalize_container(video_info.ext.as_deref());
    let normalized_video_codec = normalize_video_codec(video_info.vcodec.as_deref());
    let normalized_video_audio_codec = normalize_audio_codec(video_info.acodec.as_deref());
    let normalized_video_audio_quality =
        normalize_audio_quality(video_info.abr, video_info.asr, video_info.acodec.as_deref());
    let video_info_thumbnail = video_info.thumbnail.clone();
    let next_task = DownloadTask {
        id: task.id.clone(),
        url: task.url.clone(),
        output_dir: task.output_dir.clone(),
        file_name: task.file_name.clone(),
        extra_args: task.extra_args.clone(),
        cookies_from_browser: task.cookies_from_browser.clone(),
        cookies_file: task.cookies_file.clone(),
        youtube_cookie_mode: task.youtube_cookie_mode.clone(),
        proxy_mode: task.proxy_mode.clone(),
        proxy_address: task.proxy_address.clone(),
        proxy_port: task.proxy_port.clone(),
        proxy_username: task.proxy_username.clone(),
        proxy_password: task.proxy_password.clone(),
        bili_parse_mode: task.bili_parse_mode.clone(),
        bili_cdn_host: task.bili_cdn_host.clone(),
        bili_collection_parse_mode: task.bili_collection_parse_mode.clone(),
        hardware_accel: task.hardware_accel.clone(),
        speed_limit: task.speed_limit.clone(),
        concurrent_fragments: task.concurrent_fragments,
        max_concurrent_downloads: task.max_concurrent_downloads,
        youtube_collection_request_pacing_mode: task.youtube_collection_request_pacing_mode.clone(),
        media_mode: task.media_mode.clone(),
        selected_subtitles: task.selected_subtitles.clone(),
        subtitle_format: task.subtitle_format.clone(),
        embed_subtitles_mode: task.embed_subtitles_mode.clone(),
        download_danmaku: task.download_danmaku,
        download_thumbnail: task.download_thumbnail,
        download_subtitles: task.download_subtitles,
        clip_enabled: task.clip_enabled,
        clip_start: task.clip_start,
        clip_end: task.clip_end,
        clip_mode: task.clip_mode.clone(),
        clip_subtitle_danmaku_mode: task.clip_subtitle_danmaku_mode.clone(),
        naming_resolved: task.naming_resolved.clone(),
        title,
        collection_title: task.collection_title.clone(),
        collection_id: task.collection_id.clone().or(bili_collection_id),
        collection_group_id: task.collection_group_id.clone(),
        collection_order: task.collection_order,
        collection_total_count: task.collection_total_count,
        entry_title: task.entry_title.clone(),
        av_id: task.av_id.clone().or(bili_av_id),
        bv_id: task.bv_id.clone().or(bili_bv_id),
        cid: task.cid.clone().or(bili_cid),
        uploader: task
            .uploader
            .clone()
            .or(bili_uploader)
            .or_else(|| preferred_video_uploader(&video_info)),
        uploader_uid: task
            .uploader_uid
            .clone()
            .or(bili_uploader_uid)
            .or_else(|| preferred_video_uploader_uid(&video_info)),
        category: task.category.clone(),
        published_at: task
            .published_at
            .clone()
            .or(bili_published_at)
            .or_else(|| preferred_video_published_at(&video_info)),
        thumbnail: video_info_thumbnail
            .clone()
            .or_else(|| task.thumbnail.clone()),
        resolution: task
            .resolution
            .clone()
            .or(preview.resolution.clone())
            .or_else(|| {
                normalize_resolution(
                    video_info.resolution.as_deref(),
                    video_info.width,
                    video_info.height,
                )
            }),
        container: task.container.clone().or_else(|| {
            request
                .selected_container
                .clone()
                .map(|value| value.to_ascii_lowercase())
                .or_else(|| preview.container.clone())
                .or_else(|| normalize_container(video_info.ext.as_deref()))
        }),
        audio_quality: task
            .audio_quality
            .clone()
            .or(preview.audio_quality.clone())
            .or_else(|| {
                normalize_audio_quality(
                    video_info.abr,
                    video_info.asr,
                    video_info.acodec.as_deref(),
                )
            }),
        codec: task
            .codec
            .clone()
            .or(preview.codec.clone())
            .or_else(|| normalize_video_codec(video_info.vcodec.as_deref())),
        audio_codec: task
            .audio_codec
            .clone()
            .or(preview.audio_codec.clone())
            .or_else(|| normalize_audio_codec(video_info.acodec.as_deref())),
        selected_audio_track: task.selected_audio_track.clone(),
        duration: video_info.duration.or(task.duration),
        total_bytes: task
            .total_bytes
            .or(preview.total_bytes)
            .or(video_info.filesize.or(video_info.filesize_approx)),
        video_total_bytes: task
            .video_total_bytes
            .or_else(|| match task.media_mode.as_str() {
                "audio" => None,
                "video" => task
                    .total_bytes
                    .or(preview.total_bytes)
                    .or(video_info.filesize.or(video_info.filesize_approx)),
                _ => estimate_exact_video_total_bytes(
                    video_info.formats.as_deref().unwrap_or(&[]),
                    video_info.duration.or(task.duration),
                    task.resolution
                        .as_deref()
                        .or(preview.resolution.as_deref())
                        .or_else(|| video_info.resolution.as_deref()),
                    task.container
                        .as_deref()
                        .or(request.selected_container.as_deref())
                        .or(preview.container.as_deref())
                        .or(normalized_video_container.as_deref()),
                    task.codec
                        .as_deref()
                        .or(preview.codec.as_deref())
                        .or(normalized_video_codec.as_deref()),
                    task.audio_codec
                        .as_deref()
                        .or(preview.audio_codec.as_deref())
                        .or(normalized_video_audio_codec.as_deref()),
                    task.audio_quality
                        .as_deref()
                        .or(preview.audio_quality.as_deref())
                        .or(normalized_video_audio_quality.as_deref()),
                    false,
                ),
            }),
        downloaded_bytes: task.downloaded_bytes,
        progress: task.progress,
        status: task.status.clone(),
        speed: task.speed.clone(),
        max_speed: task.max_speed.clone(),
        average_speed: task.average_speed.clone(),
        eta: task.eta.clone(),
        last_message: Some("正在补全视频信息".to_string()),
        last_error_message: task.last_error_message.clone(),
        started_at: task.started_at,
        elapsed_seconds: task.elapsed_seconds,
        download_elapsed_seconds: task.download_elapsed_seconds,
        video_download_elapsed_seconds: task.video_download_elapsed_seconds,
        finished_at: task.finished_at.clone(),
        launch_config: task.launch_config.clone(),
    };
    let next_task = reapply_download_naming_after_hydration(request, next_task);
    update_history_metadata_async(store, &next_task).await?;
    Ok(next_task)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalize_published_at_text_handles_yyyymmdd_joined_and_blank() {
        assert_eq!(normalize_published_at_text(None), None);
        assert_eq!(normalize_published_at_text(Some("   ")), None);
        assert_eq!(
            normalize_published_at_text(Some("20250418")),
            Some("2025-04-18".to_string())
        );
        assert_eq!(
            normalize_published_at_text(Some("Joined Jan 5, 2020")),
            Some("2020年01月5日".to_string())
        );
        assert_eq!(
            normalize_published_at_text(Some("2025-04-18")),
            Some("2025-04-18".to_string())
        );
    }

    #[test]
    fn normalize_video_category_and_preferred_metadata_fallbacks() {
        assert_eq!(
            normalize_video_category(Some("  科技  "), Some(&["游戏".to_string()])),
            Some("科技".to_string())
        );
        assert_eq!(
            normalize_video_category(Some(" "), Some(&[" ".to_string(), "音乐".to_string()])),
            Some("音乐".to_string())
        );
        assert_eq!(normalize_video_category(None, None), None);

        let info: VideoInfo = serde_json::from_str(
            r#"{
                "title": "Demo Video",
                "channel": "Fallback Channel",
                "channel_id": "UC12345",
                "release_date": "20241201",
                "modified_date": "20210102",
                "duration": 180,
                "resolution": "1920x1080",
                "ext": "mp4"
            }"#,
        )
        .expect("deserialize VideoInfo");

        assert_eq!(
            preferred_video_uploader(&info).as_deref(),
            Some("Fallback Channel")
        );
        assert_eq!(
            preferred_video_uploader_uid(&info).as_deref(),
            Some("UC12345")
        );
        assert_eq!(
            preferred_video_published_at(&info).as_deref(),
            Some("2024-12-01")
        );
        assert_eq!(
            preferred_youtube_channel_created_at(&info).as_deref(),
            Some("2021-01-02")
        );

        let task = build_task_from_video_info(
            "https://www.youtube.com/watch?v=dQw4w9WgXcQ",
            "/tmp/out",
            &info,
        );
        assert_eq!(task.title.as_deref(), Some("Demo Video"));
        assert_eq!(task.uploader.as_deref(), Some("Fallback Channel"));
        assert_eq!(task.duration, Some(180));
        assert_eq!(task.media_mode, "av");
        assert_eq!(task.output_dir, "/tmp/out");
    }
}
