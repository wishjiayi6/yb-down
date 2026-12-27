use std::{path::Path, time::Duration};

use crate::app::{
    is_youtube_url, state::DownloadStore, take_control_action, youtube_webview_cookie_file_path,
    DownloadRequest,
};

/// 计算失败重试退避秒数：YouTube 429/403 退避更保守，B 站适度退避。
pub(super) fn failed_retry_backoff_seconds(is_youtube: bool, attempt: u32) -> u64 {
    if is_youtube {
        match attempt {
            1 => 3,
            2 => 6,
            3 => 10,
            4 => 15,
            _ => 20,
        }
    } else {
        match attempt {
            1 => 2,
            2 => 4,
            3 => 6,
            4 => 8,
            _ => 10,
        }
    }
}

/// 在失败重试退避期间分片休眠，实时响应用户的暂停/取消指令。
pub(super) async fn wait_failed_retry_backoff_or_control(
    store: &DownloadStore,
    task_id: &str,
    seconds: u64,
) -> Result<(), String> {
    let ticks = seconds.saturating_mul(5);
    for _ in 0..ticks {
        if let Some(action) = take_control_action(store, task_id).await? {
            if action == "paused" {
                return Err("任务已暂停".to_string());
            }
            if action == "cancelled" {
                return Err("任务已取消".to_string());
            }
        }
        tokio::time::sleep(Duration::from_millis(200)).await;
    }
    if let Some(action) = take_control_action(store, task_id).await? {
        if action == "paused" {
            return Err("任务已暂停".to_string());
        }
        if action == "cancelled" {
            return Err("任务已取消".to_string());
        }
    }
    Ok(())
}

/// 将 B 站（含 yt-dlp 及直连计划获取阶段）错误归类为失败重试配置项。
pub(super) fn classify_bili_failed_retry_error_for_yt_dlp(
    failure_message: &str,
    stderr_text: &str,
) -> Option<&'static str> {
    let combined = format!("{failure_message}\n{stderr_text}").to_ascii_lowercase();

    if combined.contains("b 站直连资源响应异常") {
        return Some("direct-response-status");
    }
    if combined.contains("error decoding response body")
        || combined.contains("connection reset")
        || combined.contains("incomplete read")
        || combined.contains("unexpected eof")
        || combined.contains("remote end closed connection")
        || combined.contains("eof occurred in violation of protocol")
    {
        return Some("chunk-read-failed");
    }
    if combined.contains("error sending request for url")
        || combined.contains("timed out")
        || combined.contains("connection refused")
        || combined.contains("connect error")
        || combined.contains("failed to resolve")
        || combined.contains("temporary failure in name resolution")
    {
        return Some("chunk-request-failed");
    }
    if combined.contains("403 forbidden")
        || combined.contains("http error 403")
        || combined.contains("http error 404")
        || combined.contains("404 not found")
        || combined.contains("http error 500")
        || combined.contains("http error 502")
        || combined.contains("http error 503")
        || combined.contains("http error 504")
        || combined.contains("http error 520")
        || combined.contains("http error 522")
        || combined.contains("http error 524")
    {
        return Some("chunk-response-status");
    }
    if combined.contains("invalid data found when processing input")
        || combined.contains("moov atom not found")
        || combined.contains("error reading header")
    {
        return Some("merge-invalid-input");
    }
    if combined.contains("database is locked") || combined.contains("sqlite_busy") {
        return Some("task-db-locked");
    }
    None
}

pub(super) fn bili_failed_retry_type_label(error_type: &str) -> &'static str {
    match error_type {
        "chunk-read-failed" => "分片读取失败",
        "chunk-request-failed" => "分片请求失败",
        "chunk-response-status" => "分片响应异常",
        "direct-response-status" => "直连资源响应异常",
        "merge-invalid-input" => "音视频合并输入无效",
        "task-db-locked" => "任务数据库被锁定",
        _ => "未知错误",
    }
}

/// 将 YouTube 下载错误归类为失败重试配置项，并排除明确的不可恢复错误。
pub(super) fn classify_youtube_failed_retry_error(
    failure_message: &str,
    stderr_text: &str,
) -> Option<&'static str> {
    let combined = format!("{failure_message}\n{stderr_text}").to_ascii_lowercase();

    if combined.contains("members-only")
        || combined.contains("join this channel")
        || combined.contains("private video")
        || combined.contains("video unavailable")
        || combined.contains("not available in your country")
        || combined.contains("age-restricted")
        || combined.contains("sign in to confirm your age")
    {
        return None;
    }

    if combined.contains("http error 429")
        || combined.contains("429 too many requests")
        || combined.contains("too many requests")
        || combined.contains("status code 429")
        || combined.contains("http status 429")
    {
        return Some("http-429");
    }
    if combined.contains("403 forbidden")
        || combined.contains("http error 403")
        || combined.contains("status code 403")
        || combined.contains("http status 403")
    {
        return Some("http-403");
    }
    None
}

pub(super) fn should_refresh_youtube_webview_cookies_after_failure(
    request: &DownloadRequest,
    failure_message: &str,
    stderr_text: &str,
) -> bool {
    if !is_youtube_url(&request.url) {
        return false;
    }

    let Some(cookies_file) = request.cookies_file.as_deref().map(str::trim) else {
        return false;
    };
    if cookies_file.is_empty() {
        return false;
    }

    if Path::new(cookies_file) != youtube_webview_cookie_file_path().as_path() {
        return false;
    }

    let combined = format!("{failure_message}\n{stderr_text}").to_ascii_lowercase();
    combined.contains("the provided youtube account cookies are no longer valid")
        || combined.contains("rotated in the browser as a security measure")
        || combined.contains("the page needs to be reloaded")
        || combined.contains("sign in to confirm you're not a bot")
        || combined.contains("sign in to confirm you’re not a bot")
}

pub(super) fn should_retry_youtube_without_cookies_after_failure(
    request: &DownloadRequest,
    failure_message: &str,
    stderr_text: &str,
) -> bool {
    if !is_youtube_url(&request.url) {
        return false;
    }

    let has_cookies = request
        .cookies_file
        .as_deref()
        .map(str::trim)
        .is_some_and(|value| !value.is_empty())
        || request
            .cookies_from_browser
            .as_deref()
            .map(str::trim)
            .is_some_and(|value| !value.is_empty());
    if !has_cookies {
        return false;
    }

    let combined = format!("{failure_message}\n{stderr_text}").to_ascii_lowercase();
    if combined.contains("members-only")
        || combined.contains("join this channel")
        || combined.contains("private video")
        || combined.contains("sign in to confirm your age")
        || combined.contains("age-restricted")
    {
        return false;
    }

    combined.contains("the provided youtube account cookies are no longer valid")
        || combined.contains("rotated in the browser as a security measure")
        || combined.contains("the page needs to be reloaded")
        || combined.contains("sign in to confirm you're not a bot")
        || combined.contains("sign in to confirm you’re not a bot")
        || combined.contains("requested format is not available")
        || combined.contains("no video formats found")
        || combined.contains("only images are available for download")
}

pub(super) fn youtube_failed_retry_type_label(error_type: &str) -> &'static str {
    match error_type {
        "http-429" => "429 限流",
        "http-403" => "403 访问拒绝",
        _ => "未知错误",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn backoff_seconds_follow_platform_curves() {
        assert_eq!(failed_retry_backoff_seconds(false, 1), 2);
        assert_eq!(failed_retry_backoff_seconds(false, 3), 6);
        assert_eq!(failed_retry_backoff_seconds(false, 5), 10);
        assert_eq!(failed_retry_backoff_seconds(true, 1), 3);
        assert_eq!(failed_retry_backoff_seconds(true, 3), 10);
        assert_eq!(failed_retry_backoff_seconds(true, 5), 20);
    }

    #[test]
    fn classify_bili_retry_errors_covers_direct_status_and_english_ffmpeg_merge() {
        assert_eq!(
            classify_bili_failed_retry_error_for_yt_dlp("B 站直连资源响应异常: 403 Forbidden", ""),
            Some("direct-response-status")
        );
        assert_eq!(
            classify_bili_failed_retry_error_for_yt_dlp("", "ERROR: HTTP Error 404: Not Found"),
            Some("chunk-response-status")
        );
        assert_eq!(
            classify_bili_failed_retry_error_for_yt_dlp("", "HTTP Error 522: Origin Connection Time-out"),
            Some("chunk-response-status")
        );
        assert_eq!(
            classify_bili_failed_retry_error_for_yt_dlp(
                "",
                "ERROR: Postprocessing: Invalid data found when processing input"
            ),
            Some("merge-invalid-input")
        );
        assert_eq!(
            classify_bili_failed_retry_error_for_yt_dlp("", "Remote end closed connection without response"),
            Some("chunk-read-failed")
        );
        assert_eq!(
            classify_bili_failed_retry_error_for_yt_dlp("sqlite error: database is locked", ""),
            Some("task-db-locked")
        );
    }

    #[test]
    fn classify_youtube_retry_errors_excludes_non_retryable_restrictions() {
        assert_eq!(
            classify_youtube_failed_retry_error("", "ERROR: HTTP Error 429: Too Many Requests"),
            Some("http-429")
        );
        assert_eq!(
            classify_youtube_failed_retry_error("", "ERROR: unable to download video data: HTTP Error 403: Forbidden"),
            Some("http-403")
        );
        assert_eq!(
            classify_youtube_failed_retry_error(
                "",
                "ERROR: Join this channel to get access to members-only content (HTTP Error 403)"
            ),
            None
        );
        assert_eq!(
            classify_youtube_failed_retry_error("", "ERROR: Private video (403 Forbidden)"),
            None
        );
        assert_eq!(
            classify_youtube_failed_retry_error("", "ERROR: Sign in to confirm your age (403)"),
            None
        );
    }

    #[test]
    fn retry_without_cookies_and_backoff_control_interruption() {
        let yt_req = DownloadRequest {
            url: "https://www.youtube.com/watch?v=dQw4w9WgXcQ".to_string(),
            cookies_file: Some("/tmp/cookies.txt".to_string()),
            ..Default::default()
        };
        assert!(should_retry_youtube_without_cookies_after_failure(
            &yt_req,
            "Requested format is not available",
            ""
        ));
        assert!(should_retry_youtube_without_cookies_after_failure(
            &yt_req,
            "The provided YouTube account cookies are no longer valid",
            ""
        ));
        assert!(!should_retry_youtube_without_cookies_after_failure(
            &yt_req,
            "This video is members-only",
            ""
        ));
        assert!(!should_retry_youtube_without_cookies_after_failure(
            &DownloadRequest {
                url: yt_req.url.clone(),
                ..Default::default()
            },
            "Sign in to confirm you're not a bot",
            ""
        ));

        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .expect("rt");
        rt.block_on(async {
            let store = DownloadStore::default();
            store
                .proc_registry
                .control_actions
                .lock()
                .await
                .insert("retry-1".to_string(), "paused".to_string());
            let err = wait_failed_retry_backoff_or_control(&store, "retry-1", 60)
                .await
                .expect_err("must abort immediately on paused");
            assert_eq!(err, "任务已暂停");
        });
    }
}
