use std::process::Command;

use tauri::{AppHandle, Emitter};

use crate::app::models::{
    CollectionDonePayload, CollectionEntryPayload, CollectionProgressPayload, DownloadRequest,
    PlaylistEntry, SelectedEntry, VideoInfo,
};
use crate::app::runtime::{
    configure_background_command, ensure_youtube_po_token_provider_for_request,
    resolve_yt_dlp_command,
};
use crate::app::state::DownloadStore;
use crate::app::{
    append_bilibili_yt_dlp_compat_args, append_proxy_args, configure_yt_dlp_command,
    normalize_published_at_text, normalize_resolution, preferred_playlist_published_at,
    preferred_playlist_uploader, preferred_playlist_uploader_uid, split_shell_like,
    take_control_action,
};
use super::{
    append_youtube_collection_pacing_args, append_yt_dlp_cookie_args,
    extract_bilibili_space_locator, fetch_bilibili_collection_entries_fast_async,
    fetch_bilibili_space_collection_info_fast_async, is_bilibili_url, is_probable_bilibili_av_id,
    is_probable_youtube_id, is_youtube_url, load_cached_youtube_collection_info,
    normalize_bilibili_av_id, normalize_video_category,
    resolve_bilibili_followed_collection_yt_dlp_target_url_async, resolve_collection_entries,
    resolve_collection_source_url, resolve_youtube_access_status_label,
    run_preview_command_with_timeout_async, should_use_bilibili_favorite_yt_dlp,
    should_use_youtube_channel_grouping, store_cached_youtube_collection_info,
    stream_bilibili_bangumi_space_collection_entries_async,
    stream_bilibili_favorite_collection_entries_async,
    stream_bilibili_pugv_space_collection_entries_async,
    stream_bilibili_space_collection_entries_async, stream_youtube_channel_grouped_entries,
    youtube_url_has_list_param,
};

/// 使用显式目标链接获取合集信息。
pub(in crate::app) async fn fetch_collection_info_for_target_url_async(
    request: &DownloadRequest,
    target_url: &str,
) -> Result<VideoInfo, String> {
    if let Err(err) = ensure_youtube_po_token_provider_for_request(request, target_url).await {
        eprintln!("[pot-provider] 预览前启动失败，已降级继续执行: {err}");
    }
    if is_youtube_url(target_url) {
        if let Some(info) = load_cached_youtube_collection_info(target_url) {
            return Ok(info);
        }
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
    append_youtube_collection_pacing_args(&mut command, target_url, request);

    let _used_cookie_paths = append_yt_dlp_cookie_args(&mut command, request).await;

    if let Some(extra_args) = request.extra_args.as_deref() {
        for arg in split_shell_like(extra_args) {
            command.arg(arg);
        }
    }

    command.arg(target_url);
    let output = tokio::time::timeout(
        std::time::Duration::from_secs(150),
        tokio::process::Command::from(command)
            .kill_on_drop(true)
            .output(),
    )
    .await
    .map_err(|_| "获取合集信息超时（150秒）".to_string())?
    .map_err(|err| format!("获取合集信息失败: {err}"))?;

    if !output.status.success() {
        let error = String::from_utf8_lossy(&output.stderr).trim().to_string();
        return Err(if error.is_empty() {
            "获取合集信息失败".to_string()
        } else {
            format!("获取合集信息失败: {error}")
        });
    }

    let info = serde_json::from_slice::<VideoInfo>(&output.stdout)
        .map_err(|err| format!("解析合集信息失败: {err}"))?;
    if is_youtube_url(target_url) {
        store_cached_youtube_collection_info(target_url, &info);
    }
    Ok(info)
}

/// 使用显式目标链接获取合集信息（会话版）。
pub(in crate::app) async fn fetch_collection_info_for_target_url_for_session(
    store: &DownloadStore,
    session_id: &str,
    request: &DownloadRequest,
    target_url: &str,
) -> Result<VideoInfo, String> {
    if let Err(err) = ensure_youtube_po_token_provider_for_request(request, target_url).await {
        eprintln!("[pot-provider] 预览前启动失败，已降级继续执行: {err}");
    }
    if is_youtube_url(target_url) {
        if let Some(info) = load_cached_youtube_collection_info(target_url) {
            return Ok(info);
        }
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
    append_youtube_collection_pacing_args(&mut command, target_url, request);

    let _used_cookie_paths = append_yt_dlp_cookie_args(&mut command, request).await;

    if let Some(extra_args) = request.extra_args.as_deref() {
        for arg in split_shell_like(extra_args) {
            command.arg(arg);
        }
    }

    let output = run_preview_command_with_timeout_async(
        store,
        session_id,
        {
            command.arg(target_url);
            command
        },
        "获取合集信息失败",
        "等待合集信息失败",
        std::time::Duration::from_secs(150),
    )
    .await?;

    if !output.status.success() {
        let error = String::from_utf8_lossy(&output.stderr).trim().to_string();
        return Err(if error.is_empty() {
            "获取合集信息失败".to_string()
        } else {
            format!("获取合集信息失败: {error}")
        });
    }

    let info = serde_json::from_slice::<VideoInfo>(&output.stdout)
        .map_err(|err| format!("解析合集信息失败: {err}"))?;
    if is_youtube_url(target_url) {
        store_cached_youtube_collection_info(target_url, &info);
    }
    Ok(info)
}

/// 获取对应远端接口的响应数据。
pub(in crate::app) async fn fetch_collection_info_async(
    request: &DownloadRequest,
) -> Result<VideoInfo, String> {
    if let Ok(Some(info)) = fetch_bilibili_space_collection_info_fast_async(request).await {
        return Ok(info);
    }

    let target_url = if should_use_bilibili_favorite_yt_dlp(request) {
        resolve_bilibili_followed_collection_yt_dlp_target_url_async(request)
            .await
            .unwrap_or_else(|| resolve_collection_source_url(&request.url))
    } else {
        resolve_collection_source_url(&request.url)
    };
    match fetch_collection_info_for_target_url_async(request, &target_url).await {
        Ok(info) => Ok(info),
        Err(error)
            if extract_bilibili_space_locator(&request.url).is_some()
                && error.contains("Request is blocked by server (412)") =>
        {
            Err(
                "B 站 UP 主空间页面请求被服务端拦截 (412)，请先在 B 站完成验证或导入有效 Cookie 后再试"
                    .to_string(),
            )
        }
        Err(error) => Err(error),
    }
}

/// 获取对应远端接口的响应数据。
pub(in crate::app) async fn fetch_collection_info_for_session(
    store: &DownloadStore,
    session_id: &str,
    request: &DownloadRequest,
) -> Result<VideoInfo, String> {
    if let Ok(Some(info)) = fetch_bilibili_space_collection_info_fast_async(request).await {
        return Ok(info);
    }

    let target_url = if should_use_bilibili_favorite_yt_dlp(request) {
        resolve_bilibili_followed_collection_yt_dlp_target_url_async(request)
            .await
            .unwrap_or_else(|| resolve_collection_source_url(&request.url))
    } else {
        resolve_collection_source_url(&request.url)
    };
    match fetch_collection_info_for_target_url_for_session(store, session_id, request, &target_url)
        .await
    {
        Ok(info) => Ok(info),
        Err(error)
            if extract_bilibili_space_locator(&request.url).is_some()
                && error.contains("Request is blocked by server (412)") =>
        {
            Err(
                "B 站 UP 主空间页面请求被服务端拦截 (412)，请先在 B 站完成验证或导入有效 Cookie 后再试"
                    .to_string(),
            )
        }
        Err(error) => Err(error),
    }
}

/// 流式推送合集条目解析结果与进度事件。
pub(in crate::app) async fn stream_collection_entries(
    app: &AppHandle,
    store: &DownloadStore,
    session_id: &str,
    request: &DownloadRequest,
) -> Result<(), String> {
    if stream_bilibili_favorite_collection_entries_async(app, store, session_id, request).await? {
        return Ok(());
    }

    if stream_bilibili_bangumi_space_collection_entries_async(app, store, session_id, request)
        .await?
    {
        return Ok(());
    }

    if stream_bilibili_pugv_space_collection_entries_async(app, store, session_id, request).await? {
        return Ok(());
    }

    if stream_bilibili_space_collection_entries_async(app, store, session_id, request).await? {
        return Ok(());
    }

    if should_use_youtube_channel_grouping(request) {
        return stream_youtube_channel_grouped_entries(app, store, session_id, request).await;
    }

    if should_use_bilibili_favorite_yt_dlp(request) {
        if let Some(target_url) =
            resolve_bilibili_followed_collection_yt_dlp_target_url_async(request).await
        {
            let target_request = with_request_url(request, &target_url);
            if let Ok(Some(entries)) =
                fetch_bilibili_collection_entries_fast_async(&target_request).await
            {
                let total = entries.iter().filter(|entry| !entry.url.is_empty()).count();
                if total > 0 {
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
                    return Ok(());
                }
            }
        }
    }

    if let Ok(Some(entries)) = fetch_bilibili_collection_entries_fast_async(request).await {
        let total = entries.iter().filter(|entry| !entry.url.is_empty()).count();
        let mut current = 0usize;
        for entry in entries {
            if let Some(action) = take_control_action(store, session_id).await? {
                if action == "cancelled" {
                    return Err("\u{89e3}\u{6790}\u{5df2}\u{53d6}\u{6d88}".to_string());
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
                    message: format!(
                        "\u{5f53}\u{524d}\u{5df2}\u{89e3}\u{6790}\u{6570} {current}/{total}"
                    ),
                },
            );
        }

        if total == 0 {
            return Err(
                "\u{672a}\u{627e}\u{5230}\u{5408}\u{96c6}\u{89c6}\u{9891}\u{6761}\u{76ee}"
                    .to_string(),
            );
        }

        let _ = app.emit(
            "collection://done",
            CollectionDonePayload {
                session_id: session_id.to_string(),
                total,
            },
        );
        return Ok(());
    }

    let collection_info = fetch_collection_info_for_session(store, session_id, request).await?;
    let fallback_collection_title = collection_info
        .title
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(ToString::to_string);
    let entries = resolve_collection_entries(request, &collection_info).await?;
    let total = entries
        .iter()
        .filter_map(|playlist_entry| {
            let entry = build_selected_entry_from_playlist_entry(playlist_entry);
            (!entry.url.is_empty()).then_some(())
        })
        .count();
    let mut current = 0usize;
    for playlist_entry in entries {
        if let Some(action) = take_control_action(store, session_id).await? {
            if action == "cancelled" {
                return Err("\u{89e3}\u{6790}\u{5df2}\u{53d6}\u{6d88}".to_string());
            }
        }

        let resolved_collection_title = playlist_entry
            .playlist_title
            .as_deref()
            .map(str::trim)
            .filter(|value| !value.is_empty())
            .map(ToString::to_string)
            .or_else(|| fallback_collection_title.clone());
        let entry = build_selected_entry_from_playlist_entry_with_collection_title(
            &playlist_entry,
            resolved_collection_title,
        );
        if entry.url.is_empty() {
            continue;
        }

        let should_refine = should_refine_collection_entry_for_request(request, &entry);
        if should_use_bilibili_favorite_yt_dlp(request) {}

        current += 1;
        let quick_entry = if should_refine {
            refine_collection_entry_async(request, &entry)
                .await
                .unwrap_or(entry.clone())
        } else {
            entry
        };
        let payload = CollectionEntryPayload {
            session_id: session_id.to_string(),
            url: quick_entry.url.clone(),
            entry: quick_entry,
        };
        let _ = app.emit("collection://entry", payload);
        let _ = app.emit(
            "collection://progress",
            CollectionProgressPayload {
                session_id: session_id.to_string(),
                current,
                total,
                progress: ((current as f64) / (total as f64) * 100.0).min(100.0),
                message: format!(
                    "\u{5f53}\u{524d}\u{5df2}\u{89e3}\u{6790}\u{6570} {current}/{total}"
                ),
            },
        );
    }

    if total == 0 {
        return Err(
            "\u{672a}\u{627e}\u{5230}\u{5408}\u{96c6}\u{89c6}\u{9891}\u{6761}\u{76ee}".to_string(),
        );
    }

    let _ = app.emit(
        "collection://done",
        CollectionDonePayload {
            session_id: session_id.to_string(),
            total,
        },
    );
    Ok(())
}

/// 基于指定目标链接解析合集条目，避免频道聚合时重复走默认链接归一化。
pub(in crate::app) async fn resolve_collection_entries_for_target_url(
    request: &DownloadRequest,
    video_info: &VideoInfo,
    target_url: &str,
) -> Result<Vec<PlaylistEntry>, String> {
    let mut entries = video_info
        .entries
        .clone()
        .unwrap_or_default()
        .into_iter()
        .filter(|entry| !resolve_entry_url(entry).is_empty())
        .collect::<Vec<_>>();

    if entries.is_empty() {
        let target_request = with_request_url(request, target_url);
        let playlist_info =
            fetch_collection_info_for_target_url_async(&target_request, target_url).await?;
        entries = playlist_info
            .entries
            .unwrap_or_default()
            .into_iter()
            .filter(|entry| !resolve_entry_url(entry).is_empty())
            .collect::<Vec<_>>();
    }

    Ok(entries)
}

/// 复制请求并替换 URL，供频道子资源继续复用。
pub(in crate::app) fn with_request_url(request: &DownloadRequest, url: &str) -> DownloadRequest {
    let mut cloned = request.clone();
    cloned.url = url.to_string();
    cloned
}

/// 为频道 `/playlists` 页面条目补全播放列表链接。
pub(in crate::app) fn resolve_youtube_playlist_url(entry: &PlaylistEntry) -> String {
    let candidate = entry
        .webpage_url
        .clone()
        .or_else(|| entry.original_url.clone())
        .or_else(|| entry.url.clone())
        .unwrap_or_default();

    if youtube_url_has_list_param(&candidate) || candidate.contains("/playlist") {
        return candidate;
    }

    entry
        .id
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty() && !is_probable_youtube_id(value))
        .map(|value| format!("https://www.youtube.com/playlist?list={value}"))
        .unwrap_or_default()
}

/// 根据播放列表条目构建前端选中项。
pub(in crate::app) fn build_selected_entry_from_playlist_entry(entry: &PlaylistEntry) -> SelectedEntry {
    build_selected_entry_from_playlist_entry_with_collection_title(
        entry,
        entry.playlist_title.clone(),
    )
}

/// 基于播放列表条目构建统一下载条目，可选覆盖所属合集标题。
pub(in crate::app) fn build_selected_entry_from_playlist_entry_with_collection_title(
    entry: &PlaylistEntry,
    collection_title: Option<String>,
) -> SelectedEntry {
    SelectedEntry {
        title: entry
            .title
            .as_deref()
            .and_then(normalize_collection_entry_title),
        favorite_folder_title: None,
        collection_title,
        collection_id: None,
        collection_kind: None,
        entry_title: entry
            .title
            .as_deref()
            .and_then(normalize_collection_entry_title),
        av_id: None,
        bv_id: None,
        cid: None,
        uploader: preferred_playlist_uploader(entry),
        uploader_uid: preferred_playlist_uploader_uid(entry),
        category: normalize_video_category(entry.category.as_deref(), entry.categories.as_deref()),
        published_at: preferred_playlist_published_at(entry),
        access_status_label: resolve_youtube_access_status_label(entry.availability.as_deref()),
        thumbnail: entry.thumbnail.clone(),
        duration: entry.duration.filter(|&seconds| seconds > 0),
        resolution: normalize_resolution(entry.resolution.as_deref(), entry.width, entry.height),
        container: None,
        audio_quality: None,
        codec: None,
        audio_codec: None,
        total_bytes: entry.filesize.or(entry.filesize_approx),
        url: resolve_entry_url(entry),
    }
}

/// 解析时长字符串，输出秒数。
pub(in crate::app) fn parse_duration_value(value: &str) -> Option<u64> {
    if value.contains(':') {
        let mut total = 0u64;
        let mut parsed_any = false;
        for part in value.split(':') {
            let number = part.trim().parse::<u64>().ok()?;
            total = total.saturating_mul(60).saturating_add(number);
            parsed_any = true;
        }
        return parsed_any.then_some(total);
    }

    value
        .trim()
        .parse::<f64>()
        .ok()
        .map(|number| number.round().max(0.0) as u64)
}

/// 判断当前合集条目是否值得进一步精修。
pub(in crate::app) fn should_refine_collection_entry(entry: &SelectedEntry) -> bool {
    let missing_duration = entry.duration.is_none();
    let suspicious_title = entry
        .title
        .as_deref()
        .map(is_placeholder_collection_title)
        .unwrap_or(true);
    missing_duration || suspicious_title
}

/// 结合请求上下文判断当前合集条目是否需要继续精修。
pub(in crate::app) fn should_refine_collection_entry_for_request(
    request: &DownloadRequest,
    entry: &SelectedEntry,
) -> bool {
    if is_bilibili_url(&entry.url) && matches!(request.bili_parse_mode.as_deref(), Some("yt-dlp")) {
        if matches!(
            request.bili_collection_parse_mode.as_deref(),
            None | Some("fast")
        ) {
            let missing_or_placeholder_title = entry
                .title
                .as_deref()
                .map(str::trim)
                .map(is_placeholder_collection_title)
                .unwrap_or(true);
            if should_use_bilibili_favorite_yt_dlp(request) {
                return missing_or_placeholder_title || entry.duration.is_none();
            }
            return missing_or_placeholder_title;
        }

        return entry
            .title
            .as_deref()
            .map(str::trim)
            .map(is_placeholder_collection_title)
            .unwrap_or(true)
            || entry.duration.is_none();
    }

    if extract_bilibili_space_locator(&request.url).is_some() && is_bilibili_url(&entry.url) {
        return false;
    }

    if request.download_collection && is_youtube_url(&request.url) && is_youtube_url(&entry.url) {
        return false;
    }

    if is_youtube_url(&entry.url)
        && entry
            .published_at
            .as_deref()
            .map(str::trim)
            .unwrap_or_default()
            .is_empty()
    {
        return true;
    }

    should_refine_collection_entry(entry)
}

/// 判断当前合集标题是否只是占位文本。
pub(in crate::app) fn is_placeholder_collection_title(title: &str) -> bool {
    let trimmed = title.trim();
    if trimmed.is_empty() {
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

    only_simple && !has_space && trimmed.len() <= 20
}

/// 进一步补全合集条目的标题、时长与发布时间等信息。
pub(in crate::app) async fn refine_collection_entry_async(
    request: &DownloadRequest,
    entry: &SelectedEntry,
) -> Option<SelectedEntry> {
    if should_use_bilibili_favorite_yt_dlp(request) {}

    let (title, duration, published_at) =
        match fetch_entry_title_duration_and_published_at_async(request, &entry.url).await {
            Ok(values) => values,
            Err(_) => return None,
        };
    let normalized_title = title
        .as_deref()
        .and_then(normalize_collection_entry_title)
        .or_else(|| entry.title.clone());

    if should_use_bilibili_favorite_yt_dlp(request) {}

    Some(SelectedEntry {
        title: normalized_title.clone(),
        favorite_folder_title: None,
        collection_title: entry.collection_title.clone(),
        collection_id: entry.collection_id.clone(),
        collection_kind: entry.collection_kind.clone(),
        entry_title: normalized_title
            .or_else(|| entry.entry_title.clone())
            .or_else(|| entry.title.clone()),
        av_id: entry.av_id.clone(),
        bv_id: entry.bv_id.clone(),
        cid: entry.cid.clone(),
        uploader: entry.uploader.clone(),
        uploader_uid: entry.uploader_uid.clone(),
        category: entry.category.clone(),
        published_at: published_at.or_else(|| entry.published_at.clone()),
        access_status_label: entry.access_status_label.clone(),
        thumbnail: None,
        duration: duration.or(entry.duration),
        resolution: None,
        container: None,
        audio_quality: None,
        codec: None,
        audio_codec: None,
        total_bytes: None,
        url: entry.url.clone(),
    })
}

/// 获取单个合集条目的标题、时长与发布时间。
pub(in crate::app) async fn fetch_entry_title_duration_and_published_at_async(
    request: &DownloadRequest,
    url: &str,
) -> Result<(Option<String>, Option<u64>, Option<String>), String> {
    let mut command = Command::new(resolve_yt_dlp_command());
    configure_background_command(&mut command);
    configure_yt_dlp_command(&mut command);
    append_bilibili_yt_dlp_compat_args(&mut command, url);
    command
        .arg("--print")
        .arg("%(title)s\t%(duration_string)s\t%(upload_date)s\t%(release_date)s")
        .arg("--no-playlist")
        .arg("--no-warnings")
        .arg("--skip-download")
        .arg("--encoding")
        .arg("utf-8");

    append_proxy_args(&mut command, request, "--proxy");
    append_youtube_collection_pacing_args(&mut command, url, request);

    let _used_cookie_paths = append_yt_dlp_cookie_args(&mut command, request).await;

    if let Some(extra_args) = request.extra_args.as_deref() {
        for arg in split_shell_like(extra_args) {
            command.arg(arg);
        }
    }

    command.arg(url);
    let output = tokio::process::Command::from(command)
        .output()
        .await
        .map_err(|err| format!("获取条目信息失败: {err}"))?;

    if !output.status.success() {
        let error = String::from_utf8_lossy(&output.stderr).trim().to_string();
        return Err(if error.is_empty() {
            "获取条目信息失败".to_string()
        } else {
            format!("获取条目信息失败: {error}")
        });
    }

    let line = String::from_utf8_lossy(&output.stdout)
        .lines()
        .find(|value| !value.trim().is_empty())
        .unwrap_or_default()
        .trim()
        .to_string();

    let mut parts = line.splitn(4, '\t');
    let title = parts
        .next()
        .map(str::trim)
        .filter(|value| !value.is_empty() && *value != "NA")
        .map(str::to_string);
    let duration = parts
        .next()
        .map(str::trim)
        .filter(|value| !value.is_empty() && *value != "NA")
        .and_then(parse_duration_value);
    let upload_date = parts
        .next()
        .map(str::trim)
        .filter(|value| !value.is_empty() && *value != "NA");
    let release_date = parts
        .next()
        .map(str::trim)
        .filter(|value| !value.is_empty() && *value != "NA");
    let published_at = normalize_published_at_text(upload_date.or(release_date));

    Ok((title, duration, published_at))
}

/// 规范化合集条目标题，清理空值与无意义占位文案。
pub(in crate::app) fn normalize_collection_entry_title(title: &str) -> Option<String> {
    let trimmed = title.trim();
    if trimmed.is_empty() {
        return None;
    }

    if let Some(index) = find_page_marker_index(trimmed) {
        let suffix = trimmed[index..]
            .trim_start_matches(|ch: char| {
                ch.is_whitespace() || matches!(ch, '-' | '_' | ':' | ',' | '|')
            })
            .trim();
        if !suffix.is_empty() {
            return Some(suffix.to_string());
        }
    }

    Some(trimmed.to_string())
}

/// 在标题中查找常见的分 P 标记位置。
pub(in crate::app) fn find_page_marker_index(title: &str) -> Option<usize> {
    let chars: Vec<(usize, char)> = title.char_indices().collect();

    for (position, (_, ch)) in chars.iter().enumerate() {
        if !matches!(ch, 'p' | 'P') {
            continue;
        }

        let has_boundary_before = if position == 0 {
            true
        } else {
            chars[position - 1].1.is_whitespace()
        };
        if !has_boundary_before {
            continue;
        }

        let mut next = position + 1;
        let mut has_digit = false;
        while next < chars.len() && chars[next].1.is_ascii_digit() {
            has_digit = true;
            next += 1;
        }
        if !has_digit {
            continue;
        }

        let has_boundary_after = next >= chars.len()
            || chars[next].1.is_whitespace()
            || matches!(chars[next].1, '-' | '_' | ':' | ',' | '|');
        if !has_boundary_after {
            continue;
        }

        let start = if next < chars.len() {
            chars[next].0
        } else {
            title.len()
        };
        return Some(start);
    }

    None
}

/// 从播放列表条目中解析最终视频链接。
pub(in crate::app) fn resolve_entry_url(entry: &PlaylistEntry) -> String {
    entry
        .webpage_url
        .clone()
        .or_else(|| entry.original_url.clone())
        .or_else(|| {
            entry.url.as_ref().map(|value| {
                if value.starts_with("http://") || value.starts_with("https://") {
                    value.clone()
                } else if value.starts_with("BV") || value.starts_with("bv") {
                    format!("https://www.bilibili.com/video/{value}")
                } else if is_probable_bilibili_av_id(value) {
                    format!(
                        "https://www.bilibili.com/video/{}",
                        normalize_bilibili_av_id(value)
                    )
                } else if is_probable_youtube_id(value) {
                    format!("https://www.youtube.com/watch?v={value}")
                } else {
                    value.clone()
                }
            })
        })
        .or_else(|| {
            entry.id.as_ref().and_then(|id| {
                if id.starts_with("BV") || id.starts_with("bv") {
                    Some(format!("https://www.bilibili.com/video/{id}"))
                } else if is_probable_bilibili_av_id(id) {
                    Some(format!(
                        "https://www.bilibili.com/video/{}",
                        normalize_bilibili_av_id(id)
                    ))
                } else if is_probable_youtube_id(id) {
                    Some(format!("https://www.youtube.com/watch?v={id}"))
                } else {
                    None
                }
            })
        })
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn make_entry(val: serde_json::Value) -> PlaylistEntry {
        serde_json::from_value(val).expect("deserialize PlaylistEntry")
    }

    #[test]
    fn resolve_entry_url_prioritizes_webpage_original_url_and_expands_ids() {
        let full = make_entry(serde_json::json!({
            "webpage_url": "https://www.bilibili.com/video/BV1full",
            "original_url": "https://www.bilibili.com/video/BV1orig",
            "url": "BV1url",
            "id": "BV1id"
        }));
        assert_eq!(resolve_entry_url(&full), "https://www.bilibili.com/video/BV1full");

        let bv_id = make_entry(serde_json::json!({ "id": "BV1xx411c7mD" }));
        assert_eq!(
            resolve_entry_url(&bv_id),
            "https://www.bilibili.com/video/BV1xx411c7mD"
        );

        let av_id = make_entry(serde_json::json!({ "id": "av170001" }));
        assert_eq!(
            resolve_entry_url(&av_id),
            "https://www.bilibili.com/video/av170001"
        );

        let yt_id = make_entry(serde_json::json!({ "id": "dQw4w9WgXcQ" }));
        assert_eq!(
            resolve_entry_url(&yt_id),
            "https://www.youtube.com/watch?v=dQw4w9WgXcQ"
        );
    }

    #[test]
    fn parse_duration_value_and_page_marker_index() {
        assert_eq!(parse_duration_value("1:02:30"), Some(3750));
        assert_eq!(parse_duration_value("03:45"), Some(225));
        assert_eq!(parse_duration_value("125.6"), Some(126));
        assert_eq!(parse_duration_value("invalid"), None);
        assert_eq!(parse_duration_value(""), None);

        assert!(find_page_marker_index("P1 - Intro").is_some());
        assert!(find_page_marker_index("p12_Chapter").is_some());
        assert!(find_page_marker_index("Regular Title").is_none());
    }

    #[test]
    fn normalize_collection_entry_title_and_placeholder_detection() {
        let normalized = normalize_collection_entry_title("P1 - Demo Part").expect("normalized");
        assert!(normalized.contains("Demo Part"));
        assert!(is_placeholder_collection_title("BV1xx411c7mD"));
    }
}
