use std::collections::HashSet;
use std::process::{Command, Stdio};
use std::sync::Arc;

use tauri::{AppHandle, Emitter};
use tokio::process::Child;
use tokio::sync::Mutex as AsyncMutex;

use crate::app::models::{DownloadRequest, FormatInfo, PreviewProgressPayload, VideoInfo};
use crate::app::runtime::{
    configure_background_command, ensure_youtube_po_token_provider_for_request,
    kill_process_by_pid, resolve_yt_dlp_command,
};
use crate::app::state::{DownloadStore, PreviewProcessHandle};
use crate::app::{
    append_bilibili_yt_dlp_compat_args, append_proxy_args, bili_cookie_path,
    configure_yt_dlp_command, has_video_track, is_audio_only_format,
    prepare_bilibili_cookies_file_for_yt_dlp, prepare_youtube_cookies_file_for_yt_dlp,
    render_command_for_debug, sanitize_command_for_log, split_shell_like, take_control_action,
};
use super::{
    debug_log_bilibili_bangumi, fetch_bilibili_video_info_official_async, is_bilibili_url,
    is_youtube_url, resolve_bilibili_bangumi_yt_dlp_request_async, resolve_entry_url,
    should_trace_bilibili_bangumi_debug, unix_timestamp_seconds, with_request_url,
    youtube_collection_info_cache, YoutubeCollectionInfoCacheEntry,
    YOUTUBE_COLLECTION_INFO_CACHE_TTL_SECONDS,
};

/// 判断当前番剧预览结果是否需要回退到条目级数据。
pub(super) fn should_fallback_bilibili_bangumi_entry(video_info: &VideoInfo) -> bool {
    video_info
        .formats
        .as_ref()
        .map(|items| items.is_empty())
        .unwrap_or(true)
        && video_info.duration.is_none()
        && video_info
            .entries
            .as_ref()
            .map(|items| !items.is_empty())
            .unwrap_or(false)
}

/// 统计 YouTube 预览结果里可用格式的数量，用于比较重试结果优劣。
pub(super) fn youtube_preview_format_score(video_info: &VideoInfo) -> usize {
    video_info
        .formats
        .as_ref()
        .map(|items| {
            items
                .iter()
                .filter(|format| has_video_track(format) || is_audio_only_format(format))
                .count()
        })
        .unwrap_or(0)
}

pub(super) fn request_has_youtube_cookies(request: &DownloadRequest) -> bool {
    request
        .cookies_file
        .as_deref()
        .map(str::trim)
        .is_some_and(|value| !value.is_empty())
        || request
            .cookies_from_browser
            .as_deref()
            .map(str::trim)
            .is_some_and(|value| !value.is_empty())
}

pub(super) fn without_youtube_cookies(request: &DownloadRequest) -> DownloadRequest {
    let mut cloned = request.clone();
    cloned.cookies_file = None;
    cloned.cookies_from_browser = None;
    cloned
}

/// 判断报错文本是否表示 YouTube 频道会员专享内容。
pub(super) fn is_youtube_members_only_error(error: &str) -> bool {
    let lower = error.to_ascii_lowercase();
    lower.contains("members-only") || lower.contains("join this channel")
}

/// 根据 yt-dlp 返回的 `availability` 字段解析 YouTube 会员专享访问标签。
pub(super) fn resolve_youtube_access_status_label(availability: Option<&str>) -> Option<String> {
    let normalized = availability?.trim().to_ascii_lowercase();
    if normalized == "subscriber_only" || normalized == "premium_only" {
        Some("会员专享".to_string())
    } else {
        None
    }
}

pub(super) fn should_retry_youtube_without_cookies_after_error(
    request: &DownloadRequest,
    error: &str,
) -> bool {
    if !is_youtube_url(&request.url) || !request_has_youtube_cookies(request) {
        return false;
    }

    let lower = error.to_ascii_lowercase();
    if lower.contains("members-only")
        || lower.contains("join this channel")
        || lower.contains("private video")
        || lower.contains("sign in to confirm your age")
        || lower.contains("age-restricted")
    {
        return false;
    }

    lower.contains("cookies are no longer valid")
        || lower.contains("rotated in the browser")
        || lower.contains("the page needs to be reloaded")
        || lower.contains("requested format is not available")
        || lower.contains("no video formats found")
        || lower.contains("only images are available for download")
        || lower.contains("sign in to confirm you're not a bot")
        || lower.contains("sign in to confirm you’re not a bot")
}

/// 为 YouTube 预览构造一组可选的重试请求参数。
pub(super) fn build_youtube_retry_requests(request: &DownloadRequest) -> Vec<DownloadRequest> {
    if !is_youtube_url(&request.url) {
        return Vec::new();
    }

    let current_args = request.extra_args.as_deref().unwrap_or("").trim();
    let has_cookies = request_has_youtube_cookies(request);
    let mut retries = Vec::new();
    let mut seen_keys = HashSet::new();

    let mut push_retry = |extra: Option<&str>, strip_cookies: bool| {
        let normalized = match extra {
            Some(extra) if !current_args.is_empty() => format!("{current_args} {extra}"),
            Some(extra) => extra.to_string(),
            None => current_args.to_string(),
        };
        let dedupe_key = format!("{strip_cookies}|{normalized}");
        if !seen_keys.insert(dedupe_key) {
            return;
        }
        let mut retry_request = if strip_cookies {
            without_youtube_cookies(request)
        } else {
            request.clone()
        };
        retry_request.extra_args = if normalized.is_empty() {
            None
        } else {
            Some(normalized)
        };
        retries.push(retry_request);
    };

    if !current_args.contains("youtube:formats=missing_pot") {
        push_retry(Some("--extractor-args youtube:formats=missing_pot"), false);
    }
    if has_cookies {
        // 携带 Cookie 在未启用 PO Token 或 Cookie 轮换时经常返回 0 格式；
        // 对普通公开视频，去掉 Cookie 走 yt-dlp 默认免登录客户端即可正常解析。
        push_retry(None, true);
    }
    if !current_args.contains("youtube:player_client=android") {
        // yt-dlp 的 android 客户端不支持 Cookie，携带 Cookie 会被直接跳过。
        push_retry(Some("--extractor-args youtube:player_client=android"), true);
    }
    if !current_args.contains("youtube:player_client=android,formats=missing_pot") {
        push_retry(
            Some("--extractor-args youtube:player_client=android,formats=missing_pot"),
            true,
        );
    }
    if !current_args.contains("youtube:player_client=web_creator") {
        push_retry(Some("--extractor-args youtube:player_client=web_creator"), false);
    }
    if !current_args.contains("youtube:player_client=web_creator,formats=missing_pot") {
        push_retry(
            Some("--extractor-args youtube:player_client=web_creator,formats=missing_pot"),
            false,
        );
    }

    retries
}

/// 汇总当前预览结果中真正可用的格式列表。
pub(super) fn collect_effective_preview_formats(video_info: &VideoInfo) -> Option<Vec<FormatInfo>> {
    let mut combined = Vec::<FormatInfo>::new();

    if let Some(formats) = video_info
        .formats
        .as_ref()
        .filter(|items| !items.is_empty())
    {
        combined.extend(formats.iter().cloned());
    }

    if combined.is_empty() {
        if let Some(items) = video_info
            .requested_downloads
            .as_ref()
            .filter(|items| !items.is_empty())
        {
            combined.extend(items.iter().cloned());
        }
    }

    if combined.is_empty() {
        if let Some(items) = video_info
            .requested_formats
            .as_ref()
            .filter(|items| !items.is_empty())
        {
            combined.extend(items.iter().cloned());
        }
    }

    if combined.is_empty() {
        None
    } else {
        Some(combined)
    }
}

/// 读取未过期的 YouTube 合集信息缓存。
pub(super) fn load_cached_youtube_collection_info(target_url: &str) -> Option<VideoInfo> {
    let mut cache = youtube_collection_info_cache().lock().ok()?;
    let now = unix_timestamp_seconds();
    cache.retain(|_, entry| entry.expires_at > now);
    cache.get(target_url).map(|entry| entry.info.clone())
}

/// 将 YouTube 合集信息写入本地缓存并设置过期时间。
pub(super) fn store_cached_youtube_collection_info(target_url: &str, info: &VideoInfo) {
    let Ok(mut cache) = youtube_collection_info_cache().lock() else {
        return;
    };
    cache.insert(
        target_url.to_string(),
        YoutubeCollectionInfoCacheEntry {
            info: info.clone(),
            expires_at: unix_timestamp_seconds() + YOUTUBE_COLLECTION_INFO_CACHE_TTL_SECONDS,
        },
    );
}

/// 按当前站点和请求配置为 yt-dlp 命令追加 Cookie 参数。
pub(super) async fn append_yt_dlp_cookie_args(
    command: &mut Command,
    request: &DownloadRequest,
) -> Vec<String> {
    let mut used_cookie_paths = Vec::new();

    if is_bilibili_url(&request.url) {
        let cookie_path = bili_cookie_path();
        let cookie_exists = cookie_path.exists();
        let cookie_path_str = cookie_path.to_string_lossy().to_string();
        let mut prepared_cookie_path = None::<String>;
        let mut prepare_error = None::<String>;

        if cookie_exists {
            match prepare_bilibili_cookies_file_for_yt_dlp(&cookie_path_str).await {
                Ok(prepared) => {
                    let prepared = prepared.trim().to_string();
                    if !prepared.is_empty() {
                        command.args(["--cookies", &prepared]);
                        used_cookie_paths.push(prepared.clone());
                        prepared_cookie_path = Some(prepared);
                    }
                }
                Err(error) => {
                    prepare_error = Some(error);
                }
            }
        }

        debug_log_bilibili_bangumi(
            &request.url,
            "yt_dlp.cookies.preview",
            format!(
                "local_cookie_path={} exists={} appended={} prepared_cookie_path={:?} prepare_error={:?}",
                cookie_path_str,
                cookie_exists,
                !used_cookie_paths.is_empty(),
                prepared_cookie_path,
                prepare_error
            ),
        );
        // B 站链接只使用 B 站 Cookie，避免继续追加 YouTube cookies_file 导致双 --cookies 参数冲突。
        return used_cookie_paths;
    }

    if let Some(cookies_file) = request.cookies_file.as_deref().map(str::trim) {
        if !cookies_file.is_empty() {
            if let Ok(prepared) = prepare_youtube_cookies_file_for_yt_dlp(cookies_file).await {
                if !prepared.trim().is_empty() {
                    command.args(["--cookies", &prepared]);
                    used_cookie_paths.push(prepared);
                }
            }
        }
    }

    used_cookie_paths
}

/// 提炼 yt-dlp 预览错误文本，输出更适合展示的提示信息。
pub(super) fn summarize_preview_yt_dlp_error(error: &str) -> String {
    let trimmed = error.trim();
    if trimmed.is_empty() {
        return String::new();
    }

    let lower = trimmed.to_ascii_lowercase();
    if lower.contains("could not copy chrome cookie database") {
        return "yt-dlp \u{65e0}\u{6cd5}\u{590d}\u{5236} Chrome/Edge \u{7684} Cookie \u{6570}\u{636e}\u{5e93}\u{3002}\u{8bf7}\u{5148}\u{5b8c}\u{5168}\u{5173}\u{95ed} Chrome/Edge \u{53ca}\u{5176}\u{540e}\u{53f0}\u{8fdb}\u{7a0b}\u{540e}\u{91cd}\u{8bd5}\u{ff1b}\u{5982}\u{679c}\u{4ecd}\u{5931}\u{8d25}\u{ff0c}\u{8bf7}\u{6539}\u{7528} Firefox\u{3001}\u{5e94}\u{7528}\u{5185} YouTube \u{767b}\u{5f55}\u{7a97}\u{53e3}\u{540c}\u{6b65} Cookie\u{ff0c}\u{6216}\u{624b}\u{52a8}\u{5bfc}\u{5165} cookies.txt\u{3002}".to_string();
    }
    if lower.contains("failed to decrypt with dpapi") {
        return "yt-dlp \u{65e0}\u{6cd5}\u{89e3}\u{5bc6}\u{5f53}\u{524d} Windows \u{73af}\u{5883}\u{4e0b}\u{7684} Chrome/Edge Cookie\u{ff0c}\u{901a}\u{5e38}\u{662f}\u{6d4f}\u{89c8}\u{5668}\u{5df2}\u{4f7f}\u{7528} v20 / App-Bound Encryption\u{3002}\u{82e5} Chrome \u{4ecd}\u{53ef}\u{5bfc}\u{51fa}\u{ff0c}\u{901a}\u{5e38}\u{8bf4}\u{660e} Chrome \u{8fd8}\u{662f}\u{65e7}\u{7248} v10 Cookie\u{3002}\u{8bf7}\u{6539}\u{7528} Firefox\u{3001}\u{5e94}\u{7528}\u{5185} YouTube \u{767b}\u{5f55}\u{7a97}\u{53e3}\u{540c}\u{6b65} Cookie\u{ff0c}\u{6216}\u{624b}\u{52a8}\u{5bfc}\u{5165} cookies.txt\u{3002}".to_string();
    }
    if lower.contains("keychain")
        || lower.contains("safe storage")
        || lower.contains("user interaction is not allowed")
    {
        return "yt-dlp 无法读取 macOS 钥匙串中的浏览器 Cookie 密钥。请在系统弹窗中点击“始终允许/允许”授权访问钥匙串后重试；若仍失败，请改用 Firefox、应用内 YouTube 登录窗口同步 Cookie，或手动导入 cookies.txt。".to_string();
    }
    if (lower.contains("operation not permitted") || lower.contains("permission denied"))
        && (lower.contains("safari") || lower.contains("cookies.binarycookies"))
    {
        return "macOS 阻止了读取 Safari Cookie。请前往“系统设置 -> 隐私与安全性 -> 完全磁盘访问权限”为本应用开启权限后重试，或改用 Chrome/Firefox/应用内 YouTube 登录窗口/手动导入 cookies.txt。".to_string();
    }

    trimmed.to_string()
}

/// 从主分类和分类列表中解析可用的视频分类名称。
pub(super) fn normalize_video_category(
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

/// 组合预览失败上下文、错误摘要和调试命令文本。
pub(super) fn format_preview_yt_dlp_failure(context: &str, error: &str, debug_command: &str) -> String {
    let summary = summarize_preview_yt_dlp_error(error);
    if summary.is_empty() {
        return context.to_string();
    }
    if summary != error.trim() {
        return format!("{context}: {summary}");
    }
    format!("{context}: {summary} | yt-dlp 命令: {debug_command}")
}

/// 将预览子进程登记到会话进程表中。
pub(super) async fn insert_preview_process(
    store: &DownloadStore,
    session_id: &str,
    handle: PreviewProcessHandle,
) -> Result<(), String> {
    let mut processes = store.proc_registry.preview_processes.lock().await;
    processes
        .entry(session_id.to_string())
        .or_default()
        .push(handle);
    Ok(())
}

/// 从会话进程表中移除指定预览子进程。
pub(super) async fn remove_preview_process(
    store: &DownloadStore,
    session_id: &str,
    child: &Arc<AsyncMutex<Child>>,
) -> Result<(), String> {
    let mut processes = store.proc_registry.preview_processes.lock().await;
    if let Some(entries) = processes.get_mut(session_id) {
        entries.retain(|current| !Arc::ptr_eq(&current.child, child));
        if entries.is_empty() {
            processes.remove(session_id);
        }
    }
    Ok(())
}

/// 启动预览命令并在会话内等待完整输出结果（默认 90 秒超时）。
pub(super) async fn run_preview_command_with_output_async(
    store: &DownloadStore,
    session_id: &str,
    command: Command,
    spawn_error: &str,
    wait_error: &str,
) -> Result<std::process::Output, String> {
    run_preview_command_with_timeout_async(
        store,
        session_id,
        command,
        spawn_error,
        wait_error,
        std::time::Duration::from_secs(90),
    )
    .await
}

/// 启动预览命令并在会话内带超时等待完整输出结果，超时自动终止子进程防止永久挂死。
pub(super) async fn run_preview_command_with_timeout_async(
    store: &DownloadStore,
    session_id: &str,
    mut command: Command,
    spawn_error: &str,
    wait_error: &str,
    timeout: std::time::Duration,
) -> Result<std::process::Output, String> {
    use tokio::io::AsyncReadExt;

    if store
        .proc_registry
        .control_actions
        .lock()
        .await
        .get(session_id)
        .map(String::as_str)
        == Some("cancelled")
    {
        return Err("解析已取消".to_string());
    }

    command.stdout(Stdio::piped()).stderr(Stdio::piped());

    let child = tokio::process::Command::from(command)
        .spawn()
        .map_err(|err| format!("{spawn_error}: {err}"))?;
    let pid = child.id();
    let child = Arc::new(AsyncMutex::new(child));
    insert_preview_process(
        store,
        session_id,
        PreviewProcessHandle {
            child: child.clone(),
            pid,
        },
    )
    .await?;

    let (mut stdout, mut stderr) = {
        let mut child = child.lock().await;
        let stdout = child
            .stdout
            .take()
            .ok_or_else(|| format!("{wait_error}: 无法读取标准输出"))?;
        let stderr = child
            .stderr
            .take()
            .ok_or_else(|| format!("{wait_error}: 无法读取错误输出"))?;
        (stdout, stderr)
    };

    let stdout_handle = tokio::spawn(async move {
        let mut bytes = Vec::new();
        stdout.read_to_end(&mut bytes).await.map(|_| bytes)
    });
    let stderr_handle = tokio::spawn(async move {
        let mut bytes = Vec::new();
        stderr.read_to_end(&mut bytes).await.map(|_| bytes)
    });

    let wait_child = child.clone();
    let wait_error_message = wait_error.to_string();
    let wait_handle = tokio::spawn(async move {
        let mut child = wait_child.lock().await;
        child
            .wait()
            .await
            .map_err(|err| format!("{}: {err}", wait_error_message))
    });

    let stdout_handle_abort = stdout_handle.abort_handle();
    let stderr_handle_abort = stderr_handle.abort_handle();
    let wait_handle_abort = wait_handle.abort_handle();

    let wait_result = tokio::time::timeout(timeout, async {
        let (stdout_res, stderr_res, status_res) =
            tokio::join!(stdout_handle, stderr_handle, wait_handle);
        let stdout_bytes = stdout_res
            .map_err(|err| format!("{wait_error}: 读取标准输出任务失败: {err}"))?
            .map_err(|err| format!("{wait_error}: {err}"))?;
        let stderr_bytes = stderr_res
            .map_err(|err| format!("{wait_error}: 读取错误输出任务失败: {err}"))?
            .map_err(|err| format!("{wait_error}: {err}"))?;
        let status = status_res
            .map_err(|err| format!("{wait_error}: 等待进程任务失败: {err}"))??;
        Ok::<_, String>((status, stdout_bytes, stderr_bytes))
    })
    .await;

    let (status, stdout_bytes, stderr_bytes) = match wait_result {
        Ok(inner) => inner?,
        Err(_) => {
            wait_handle_abort.abort();
            stdout_handle_abort.abort();
            stderr_handle_abort.abort();
            if let Some(pid) = pid {
                let _ = kill_process_by_pid(pid).await;
            }
            tokio::task::yield_now().await;
            if let Ok(mut guard) = child.try_lock() {
                let _ = guard.kill().await;
                let _ = guard.wait().await;
            }
            let _ = remove_preview_process(store, session_id, &child).await;
            if let Some(action) = take_control_action(store, session_id).await? {
                if action == "cancelled" {
                    return Err("\u{89e3}\u{6790}\u{5df2}\u{53d6}\u{6d88}".to_string());
                }
            }
            return Err(format!(
                "{wait_error}: 解析超时（超过 {} 秒），请检查网络或代理设置",
                timeout.as_secs()
            ));
        }
    };

    let _ = remove_preview_process(store, session_id, &child).await;
    if let Some(action) = take_control_action(store, session_id).await? {
        if action == "cancelled" {
            return Err("\u{89e3}\u{6790}\u{5df2}\u{53d6}\u{6d88}".to_string());
        }
    }

    Ok(std::process::Output {
        status,
        stdout: stdout_bytes,
        stderr: stderr_bytes,
    })
}

/// 向预览命令追加不影响格式选择的额外参数。
pub(super) fn append_metadata_extra_args(command: &mut Command, extra_args: &str) {
    let args = split_shell_like(extra_args);
    let mut skip_next = false;
    for arg in args {
        if skip_next {
            skip_next = false;
            continue;
        }
        if matches!(arg.as_str(), "-f" | "--format" | "-S" | "--format-sort") {
            skip_next = true;
            continue;
        }
        if arg.starts_with("--format=") || arg.starts_with("--format-sort=") {
            continue;
        }
        command.arg(arg);
    }
}

/// 向前端发送当前预览命令的调试信息。
pub(super) fn emit_preview_debug_command(
    app: &AppHandle,
    session_id: &str,
    request: &DownloadRequest,
    progress: f64,
    command: &Command,
    used_cookie_paths: &[String],
) {
    let cookie_log_suffix = if used_cookie_paths.is_empty() {
        " | cookies: <none>".to_string()
    } else {
        format!(" | cookies: {}", used_cookie_paths.join(", "))
    };
    let _ = app.emit(
        "preview://progress",
        PreviewProgressPayload {
            session_id: session_id.to_string(),
            url: request.url.clone(),
            progress,
            message: format!(
                "yt-dlp 命令: {}{}",
                sanitize_command_for_log(&render_command_for_debug(command)),
                cookie_log_suffix
            ),
        },
    );
}

/// 为 YouTube 播放列表/频道相关预览命令按请求流档位追加 `--sleep-requests`。
pub(super) fn append_youtube_collection_pacing_args(
    command: &mut Command,
    target_url: &str,
    request: &DownloadRequest,
) {
    if !is_youtube_url(target_url) && !is_youtube_url(&request.url) {
        return;
    }
    let has_custom_sleep_requests = request
        .extra_args
        .as_deref()
        .map(split_shell_like)
        .unwrap_or_default()
        .iter()
        .any(|arg| arg == "--sleep-requests" || arg.starts_with("--sleep-requests="));
    if has_custom_sleep_requests {
        return;
    }
    match request
        .youtube_collection_request_pacing_mode
        .as_deref()
        .unwrap_or("steady")
    {
        "burst" => {}
        "balanced" => {
            command.args(["--sleep-requests", "0.5"]);
        }
        _ => {
            command.args(["--sleep-requests", "1.5"]);
        }
    }
}

/// 调用 yt-dlp 获取链接对应的视频信息。
pub(super) async fn fetch_video_info_raw_async(request: &DownloadRequest) -> Result<VideoInfo, String> {
    let request = resolve_bilibili_bangumi_yt_dlp_request_async(request).await?;
    if let Err(err) = ensure_youtube_po_token_provider_for_request(&request, &request.url).await {
        eprintln!("[pot-provider] 预览前启动失败，已降级继续执行: {err}");
    }
    let mut command = Command::new(resolve_yt_dlp_command());
    configure_background_command(&mut command);
    configure_yt_dlp_command(&mut command);
    command.arg("--ignore-config");
    append_bilibili_yt_dlp_compat_args(&mut command, &request.url);
    command
        .arg("--dump-single-json")
        .arg("--ignore-no-formats-error")
        .arg("--no-warnings")
        .arg("--skip-download")
        .arg("--encoding")
        .arg("utf-8");

    if request.download_collection {
        command.arg("--yes-playlist");
        append_youtube_collection_pacing_args(&mut command, &request.url, &request);
    } else {
        command.arg("--no-playlist");
    }

    append_proxy_args(&mut command, &request, "--proxy");

    let _used_cookie_paths = append_yt_dlp_cookie_args(&mut command, &request).await;

    if let Some(extra_args) = request.extra_args.as_deref() {
        append_metadata_extra_args(&mut command, extra_args);
    }

    command.arg(&request.url);
    let debug_command = sanitize_command_for_log(&render_command_for_debug(&command));
    let output = tokio::time::timeout(
        std::time::Duration::from_secs(90),
        tokio::process::Command::from(command)
            .kill_on_drop(true)
            .output(),
    )
    .await
    .map_err(|_| "获取视频信息超时（90秒）".to_string())?
    .map_err(|err| format!("获取视频信息失败: {err}"))?;

    if !output.status.success() {
        let error = String::from_utf8_lossy(&output.stderr).trim().to_string();
        debug_log_bilibili_bangumi(
            &request.url,
            "fetch_video_info_async.error",
            format!(
                "status={} stderr={}",
                output.status,
                error.chars().take(400).collect::<String>()
            ),
        );
        return Err(if error.is_empty() {
            "获取视频信息失败".to_string()
        } else {
            format_preview_yt_dlp_failure("获取视频信息失败", &error, &debug_command)
        });
    }

    serde_json::from_slice::<VideoInfo>(&output.stdout)
        .map_err(|err| format!("解析视频信息失败: {err}"))
}

/// 在指定预览会话中获取视频信息并保留可取消能力。
pub(super) async fn fetch_video_info_for_session_raw(
    app: &AppHandle,
    store: &DownloadStore,
    session_id: &str,
    request: &DownloadRequest,
) -> Result<VideoInfo, String> {
    let request = resolve_bilibili_bangumi_yt_dlp_request_async(request).await?;
    if let Err(err) = ensure_youtube_po_token_provider_for_request(&request, &request.url).await {
        eprintln!("[pot-provider] 预览前启动失败，已降级继续执行: {err}");
    }
    let mut command = Command::new(resolve_yt_dlp_command());
    configure_background_command(&mut command);
    configure_yt_dlp_command(&mut command);
    command.arg("--ignore-config");
    append_bilibili_yt_dlp_compat_args(&mut command, &request.url);
    command
        .arg("--dump-single-json")
        .arg("--ignore-no-formats-error")
        .arg("--no-warnings")
        .arg("--skip-download")
        .arg("--encoding")
        .arg("utf-8");

    if request.download_collection {
        command.arg("--yes-playlist");
        append_youtube_collection_pacing_args(&mut command, &request.url, &request);
    } else {
        command.arg("--no-playlist");
    }

    append_proxy_args(&mut command, &request, "--proxy");

    let used_cookie_paths = append_yt_dlp_cookie_args(&mut command, &request).await;

    if let Some(extra_args) = request.extra_args.as_deref() {
        append_metadata_extra_args(&mut command, extra_args);
    }

    command.arg(&request.url);
    let debug_command = sanitize_command_for_log(&render_command_for_debug(&command));
    emit_preview_debug_command(
        app,
        session_id,
        &request,
        36.0,
        &command,
        &used_cookie_paths,
    );
    let output = run_preview_command_with_output_async(
        store,
        session_id,
        command,
        "获取视频信息失败",
        "等待视频信息失败",
    )
    .await?;

    if !output.status.success() {
        let error = String::from_utf8_lossy(&output.stderr).trim().to_string();
        debug_log_bilibili_bangumi(
            &request.url,
            "fetch_video_info_for_session.error",
            format!(
                "status={} stderr={}",
                output.status,
                error.chars().take(400).collect::<String>()
            ),
        );
        return Err(if error.is_empty() {
            "获取视频信息失败".to_string()
        } else {
            format_preview_yt_dlp_failure("获取视频信息失败", &error, &debug_command)
        });
    }

    serde_json::from_slice::<VideoInfo>(&output.stdout)
        .map_err(|err| format!("解析视频信息失败: {err}"))
}

/// 调用 yt-dlp 获取链接对应的视频信息。
pub(in crate::app) async fn fetch_video_info_async(request: &DownloadRequest) -> Result<VideoInfo, String> {
    debug_log_bilibili_bangumi(
        &request.url,
        "fetch_video_info_async.start",
        format!(
            "mode={} collection={}",
            request.bili_parse_mode.as_deref().unwrap_or("official"),
            request.download_collection
        ),
    );
    let mut video_info = match fetch_video_info_raw_async(request).await {
        Ok(info) => info,
        Err(err) if should_retry_youtube_without_cookies_after_error(request, &err) => {
            let cookieless_request = without_youtube_cookies(request);
            fetch_video_info_raw_async(&cookieless_request).await?
        }
        Err(err) => return Err(err),
    };
    debug_log_bilibili_bangumi(
        &request.url,
        "fetch_video_info_async.success",
        format!(
            "title={:?} formats={} subtitles={} auto_captions={} duration={:?} entries={} playlist_count={:?} n_entries={:?}",
            video_info.title,
            video_info.formats.as_ref().map(|items| items.len()).unwrap_or(0),
            video_info
                .subtitles
                .as_ref()
                .map(|items| items.len())
                .unwrap_or(0),
            video_info
                .automatic_captions
                .as_ref()
                .map(|items| items.len())
                .unwrap_or(0),
            video_info.duration,
            video_info.entries.as_ref().map(|items| items.len()).unwrap_or(0),
            video_info.playlist_count,
            video_info.n_entries
        ),
    );
    if should_trace_bilibili_bangumi_debug(&request.url)
        && should_fallback_bilibili_bangumi_entry(&video_info)
    {
        let entry_urls = video_info
            .entries
            .as_ref()
            .map(|entries| {
                entries
                    .iter()
                    .map(resolve_entry_url)
                    .filter(|url| !url.trim().is_empty() && url.trim() != request.url.trim())
                    .collect::<Vec<_>>()
            })
            .unwrap_or_default();
        debug_log_bilibili_bangumi(
            &request.url,
            "fetch_video_info_for_session.entry_fallback_candidates",
            format!("count={} first={:?}", entry_urls.len(), entry_urls.first()),
        );
        if let Some(entry_url) = entry_urls.first() {
            let entry_request = with_request_url(request, entry_url);
            let entry_video_info = fetch_video_info_raw_async(&entry_request).await?;
            debug_log_bilibili_bangumi(
                &request.url,
                "fetch_video_info_async.entry_fallback_selected",
                format!("selected_url={entry_url}"),
            );
            video_info = entry_video_info;
        }
    }

    if youtube_preview_format_score(&video_info) == 0 {
        for (retry_index, retry_request) in build_youtube_retry_requests(request).into_iter().enumerate() {
            if retry_index > 0 {
                tokio::time::sleep(std::time::Duration::from_millis(600)).await;
            }
            if let Ok(retry_video_info) = fetch_video_info_raw_async(&retry_request).await {
                let retry_score = youtube_preview_format_score(&retry_video_info);
                if retry_score > 0 {
                    video_info = retry_video_info;
                    break;
                }
            }
        }
    }
    Ok(video_info)
}

/// 在指定预览会话中获取视频信息并保留可取消能力。
pub(in crate::app) async fn fetch_video_info_for_session(
    app: &AppHandle,
    store: &DownloadStore,
    session_id: &str,
    request: &DownloadRequest,
) -> Result<VideoInfo, String> {
    debug_log_bilibili_bangumi(
        &request.url,
        "fetch_video_info_for_session.start",
        format!(
            "mode={} collection={}",
            request.bili_parse_mode.as_deref().unwrap_or("official"),
            request.download_collection
        ),
    );
    let mut video_info = match fetch_video_info_for_session_raw(app, store, session_id, request).await
    {
        Ok(info) => info,
        Err(err) if should_retry_youtube_without_cookies_after_error(request, &err) => {
            let cookieless_request = without_youtube_cookies(request);
            fetch_video_info_for_session_raw(app, store, session_id, &cookieless_request).await?
        }
        Err(err) => return Err(err),
    };
    debug_log_bilibili_bangumi(
        &request.url,
        "fetch_video_info_for_session.success",
        format!(
            "title={:?} formats={} subtitles={} auto_captions={} duration={:?} entries={} playlist_count={:?} n_entries={:?}",
            video_info.title,
            video_info.formats.as_ref().map(|items| items.len()).unwrap_or(0),
            video_info
                .subtitles
                .as_ref()
                .map(|items| items.len())
                .unwrap_or(0),
            video_info
                .automatic_captions
                .as_ref()
                .map(|items| items.len())
                .unwrap_or(0),
            video_info.duration,
            video_info.entries.as_ref().map(|items| items.len()).unwrap_or(0),
            video_info.playlist_count,
            video_info.n_entries
        ),
    );
    if should_trace_bilibili_bangumi_debug(&request.url)
        && should_fallback_bilibili_bangumi_entry(&video_info)
    {
        let entry_urls = video_info
            .entries
            .as_ref()
            .map(|entries| {
                entries
                    .iter()
                    .map(resolve_entry_url)
                    .filter(|url| !url.trim().is_empty() && url.trim() != request.url.trim())
                    .collect::<Vec<_>>()
            })
            .unwrap_or_default();
        debug_log_bilibili_bangumi(
            &request.url,
            "fetch_video_info_for_session.entry_fallback_candidates",
            format!("count={} first={:?}", entry_urls.len(), entry_urls.first()),
        );
        if let Some(entry_url) = entry_urls.first() {
            let entry_request = with_request_url(request, entry_url);
            let entry_video_info = fetch_video_info_raw_async(&entry_request).await?;
            debug_log_bilibili_bangumi(
                &request.url,
                "fetch_video_info_for_session.entry_fallback_selected",
                format!("selected_url={entry_url}"),
            );
            video_info = entry_video_info;
        }
    }

    if youtube_preview_format_score(&video_info) == 0 {
        for (retry_index, retry_request) in build_youtube_retry_requests(request).into_iter().enumerate() {
            if let Some(action) = take_control_action(store, session_id).await? {
                if action == "cancelled" {
                    return Err("\u{89e3}\u{6790}\u{5df2}\u{53d6}\u{6d88}".to_string());
                }
            }
            if retry_index > 0 {
                tokio::time::sleep(std::time::Duration::from_millis(600)).await;
                if let Some(action) = take_control_action(store, session_id).await? {
                    if action == "cancelled" {
                        return Err("\u{89e3}\u{6790}\u{5df2}\u{53d6}\u{6d88}".to_string());
                    }
                }
            }
            match fetch_video_info_for_session_raw(app, store, session_id, &retry_request).await {
                Ok(retry_video_info) => {
                    let retry_score = youtube_preview_format_score(&retry_video_info);
                    if retry_score > 0 {
                        video_info = retry_video_info;
                        break;
                    }
                }
                Err(err) if err == "\u{89e3}\u{6790}\u{5df2}\u{53d6}\u{6d88}" => {
                    return Err(err);
                }
                Err(_) => {}
            }
        }
    }
    Ok(video_info)
}

/// 优先走 B 站官方接口快速获取视频信息。
pub(super) async fn fetch_video_info_fast_async(
    request: &DownloadRequest,
) -> Result<Option<VideoInfo>, String> {
    if matches!(request.bili_parse_mode.as_deref(), Some("yt-dlp")) {
        return Ok(None);
    }

    if !is_bilibili_url(&request.url) {
        return Ok(None);
    }
    fetch_bilibili_video_info_official_async(request).await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn summarize_preview_yt_dlp_error_translates_windows_and_macos_cookie_errors() {
        assert!(
            summarize_preview_yt_dlp_error("ERROR: Failed to decrypt with DPAPI")
                .contains("Windows")
        );
        assert!(
            summarize_preview_yt_dlp_error("ERROR: Could not copy Chrome cookie database")
                .contains("完全关闭")
        );
        assert!(
            summarize_preview_yt_dlp_error("ERROR: could not find Chrome Safe Storage in keychain")
                .contains("钥匙串")
        );
        assert!(
            summarize_preview_yt_dlp_error(
                "PermissionError: [Errno 1] Operation not permitted: '.../Safari/Cookies.binarycookies'"
            )
            .contains("完全磁盘访问权限")
        );
        assert_eq!(
            summarize_preview_yt_dlp_error("ERROR: Video unavailable"),
            "ERROR: Video unavailable"
        );
    }

    #[test]
    fn should_retry_youtube_without_cookies_and_metadata_extra_args_strip_format() {
        let req = DownloadRequest {
            url: "https://www.youtube.com/watch?v=dQw4w9WgXcQ".to_string(),
            cookies_file: Some("/tmp/cookies.txt".to_string()),
            ..Default::default()
        };
        assert!(should_retry_youtube_without_cookies_after_error(
            &req,
            "Sign in to confirm you're not a bot"
        ));
        assert!(!should_retry_youtube_without_cookies_after_error(
            &req,
            "Join this channel to get access to members-only content"
        ));
        assert!(!should_retry_youtube_without_cookies_after_error(&req, "Private video"));
        assert!(!should_retry_youtube_without_cookies_after_error(
            &req,
            "Sign in to confirm your age"
        ));

        let mut cmd = std::process::Command::new("yt-dlp");
        append_metadata_extra_args(
            &mut cmd,
            "-f 137+140 --format=best --sleep-requests 1 --socket-timeout 10",
        );
        let args: Vec<String> = cmd
            .get_args()
            .map(|a| a.to_string_lossy().to_string())
            .collect();
        assert!(!args.contains(&"-f".to_string()));
        assert!(!args.contains(&"137+140".to_string()));
        assert!(!args.iter().any(|a| a.starts_with("--format=")));
        assert!(args.contains(&"--sleep-requests".to_string()));
    }

    #[tokio::test]
    async fn run_preview_command_with_timeout_async_aborts_when_already_cancelled() {
        let store = DownloadStore::default();
        store
            .proc_registry
            .control_actions
            .lock()
            .await
            .insert("sess-cancelled".to_string(), "cancelled".to_string());

        let cmd = std::process::Command::new("nonexistent-binary-should-never-spawn");
        let result = run_preview_command_with_timeout_async(
            &store,
            "sess-cancelled",
            cmd,
            "spawn failed",
            "wait failed",
            std::time::Duration::from_secs(5),
        )
        .await;
        assert_eq!(result.unwrap_err(), "解析已取消");
    }
}
