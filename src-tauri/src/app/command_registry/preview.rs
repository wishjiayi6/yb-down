use tauri::{AppHandle, State};
use uuid::Uuid;

use crate::app::models::{CollectionProbeResult, DownloadRequest, VideoPreview};
use crate::app::runtime::kill_process_by_pid;
use crate::app::state::DownloadStore;
use crate::app::{
    build_video_preview, emit_collection_error, emit_preview_error,
    fetch_bilibili_preview_seed_fast_async, fetch_bilibili_video_preview_official_async,
    fetch_video_info_async, is_bilibili_url, kill_download_process, probe_collection_async,
    refresh_youtube_webview_cookie_file_for_request, set_control_action,
    should_use_bilibili_official_parser, spawn_preview_job, stream_collection_entries,
    stream_video_preview, validate_url,
};

/// 获取视频预览信息：B 站链接优先使用官方接口，其他链接使用 yt-dlp 解析。
#[tauri::command]
/// 返回单个视频链接的预览信息。
pub(super) async fn get_video_preview(
    app: AppHandle,
    mut request: DownloadRequest,
) -> Result<VideoPreview, String> {
    validate_url(&request.url)?;
    crate::app::preview::debug_log_bilibili_bangumi(
        &request.url,
        "get_video_preview.start",
        format!(
            "mode={} download_collection={}",
            request.bili_parse_mode.as_deref().unwrap_or("official"),
            request.download_collection
        ),
    );
    refresh_youtube_webview_cookie_file_for_request(&app, &mut request).await;
    let bili_preview_seed = if is_bilibili_url(&request.url) {
        fetch_bilibili_preview_seed_fast_async(&request)
            .await
            .ok()
            .flatten()
    } else {
        None
    };
    let bili_parse_mode = request.bili_parse_mode.as_deref().unwrap_or("official");
    if !request.download_collection
        && should_use_bilibili_official_parser(&request.url)
        && bili_parse_mode != "yt-dlp"
    {
        let official_preview = fetch_bilibili_video_preview_official_async(&request).await;
        match official_preview {
            Ok(Some(mut preview))
                if !preview.resolution_options.is_empty()
                    || !preview.container_options.is_empty()
                    || !preview.audio_quality_options.is_empty()
                    || !preview.codec_options.is_empty()
                    || !preview.audio_codec_options.is_empty()
                    || preview.resolution.is_some()
                    || preview.container.is_some()
                    || preview.audio_quality.is_some()
                    || preview.codec.is_some()
                    || preview.audio_codec.is_some()
                    || preview.access_status_label.is_some() =>
            {
                if preview.category.is_none() {
                    preview.category = bili_preview_seed
                        .as_ref()
                        .and_then(|seed| seed.category.clone());
                }
                return Ok(preview);
            }
            Ok(_) | Err(_) => {}
        }
    }

    let video_info = fetch_video_info_async(&request).await?;
    let mut preview = build_video_preview(&request, video_info);
    if let Some(seed) = bili_preview_seed {
        preview.title = preview.title.or(seed.title);
        preview.thumbnail = preview.thumbnail.or(seed.thumbnail);
        preview.duration = preview.duration.or(seed.duration);
        preview.collection_title = preview.collection_title.or(seed.collection_title);
        preview.entry_title = preview.entry_title.or(seed.entry_title);
        preview.av_id = preview.av_id.or(seed.av_id);
        preview.bv_id = preview.bv_id.or(seed.bv_id);
        preview.cid = preview.cid.or(seed.cid);
        preview.uploader = preview.uploader.or(seed.uploader);
        preview.uploader_uid = preview.uploader_uid.or(seed.uploader_uid);
        preview.category = preview.category.or(seed.category);
        preview.published_at = preview.published_at.or(seed.published_at);
    }
    crate::app::preview::debug_log_bilibili_bangumi(
        &request.url,
        "get_video_preview.done",
        format!(
            "resolution_options={} container_options={} audio_quality_options={} codec_options={} audio_codec_options={} subtitle_options={}",
            preview.resolution_options.len(),
            preview.container_options.len(),
            preview.audio_quality_options.len(),
            preview.codec_options.len(),
            preview.audio_codec_options.len(),
            preview.subtitle_options.len()
        ),
    );
    Ok(preview)
}

/// 探测链接是否为合集/播放列表，返回是否为合集及条目数量。
#[tauri::command]
/// 探测合集link。
pub(super) async fn probe_collection_link(
    request: DownloadRequest,
) -> Result<CollectionProbeResult, String> {
    validate_url(&request.url)?;
    probe_collection_async(&request).await
}

/// 启动视频预览会话：异步解析视频信息并通过事件流式推送进度，返回会话 ID。
#[tauri::command]
/// 启动video预览。
pub(super) async fn start_video_preview(
    app: AppHandle,
    state: State<'_, DownloadStore>,
    mut request: DownloadRequest,
) -> Result<String, String> {
    validate_url(&request.url)?;
    refresh_youtube_webview_cookie_file_for_request(&app, &mut request).await;
    let session_id = Uuid::new_v4().to_string();
    spawn_preview_job(
        app.clone(),
        state.inner().clone(),
        session_id.clone(),
        request,
        |app_handle, store, session_id, request| {
            let app_handle = app_handle.clone();
            let store = store.clone();
            let session_id = session_id.to_string();
            let request = request.clone();
            async move { stream_video_preview(&app_handle, &store, &session_id, &request).await }
        },
        |app_handle, session_id, request, error| {
            emit_preview_error(app_handle, session_id, &request.url, error);
        },
        "启动视频预览失败",
    );

    Ok(session_id)
}

/// 启动合集预览会话：异步解析合集条目并通过事件流式推送，返回会话 ID。
#[tauri::command]
/// 启动合集预览。
pub(super) fn start_collection_preview(
    app: AppHandle,
    state: State<'_, DownloadStore>,
    request: DownloadRequest,
    session_id: Option<String>,
) -> Result<String, String> {
    validate_url(&request.url)?;
    let session_id = session_id.unwrap_or_else(|| Uuid::new_v4().to_string());
    spawn_preview_job(
        app.clone(),
        state.inner().clone(),
        session_id.clone(),
        request,
        |app_handle, store, session_id, request| {
            let app_handle = app_handle.clone();
            let store = store.clone();
            let session_id = session_id.to_string();
            let request = request.clone();
            async move { stream_collection_entries(&app_handle, &store, &session_id, &request).await }
        },
        |app_handle, session_id, _request, error| {
            emit_collection_error(app_handle, session_id, error);
        },
        "启动合集预览失败",
    );

    Ok(session_id)
}

/// 取消指定预览会话：设置取消控制动作并终止正在运行的预览进程。
#[tauri::command]
/// 取消预览session。
pub(super) async fn cancel_preview_session(
    state: State<'_, DownloadStore>,
    session_id: String,
) -> Result<(), String> {
    set_control_action(state.inner(), &session_id, "cancelled").await?;
    let children = {
        let mut processes = state.proc_registry.preview_processes.lock().await;
        processes.remove(&session_id).unwrap_or_default()
    };

    for handle in children {
        if let Some(pid) = handle.pid {
            let _ = kill_process_by_pid(pid).await;
            continue;
        }

        let mut child = handle.child.lock().await;
        let _ = kill_download_process(&mut child).await;
    }

    Ok(())
}
