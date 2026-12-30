use std::process::Stdio;
use std::time::Duration;

use serde::{Deserialize, Serialize};
use tokio::process::Command as TokioCommand;

use crate::app::models::{DownloadNamingTemplates, DownloadRequest};
use crate::app::runtime::{
    app_settings_file_path_sync, configure_http_client_builder,
    ensure_youtube_po_token_provider_for_request, resolve_yt_dlp_command,
};
use crate::app::{
    append_proxy_args, configure_yt_dlp_command,
    configure_yt_dlp_command_with_plugins, is_bilibili_url, is_youtube_url,
    prepare_bilibili_cookies_file_for_yt_dlp, prepare_youtube_cookies_file_for_yt_dlp,
    youtube_cookie_file_path,
};
use super::build_async_command;

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub(in crate::app) struct NetworkDiagnosticItem {
    pub(super) key: String,
    pub(super) label: String,
    pub(super) ok: bool,
    pub(super) message: String,
    pub(super) detail: Option<String>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub(in crate::app) struct NetworkDiagnosticResult {
    pub(super) items: Vec<NetworkDiagnosticItem>,
    pub(super) checked_at: String,
}

#[derive(Debug, Deserialize, Clone, Default)]
#[serde(rename_all = "camelCase")]
pub(in crate::app) struct NetworkDiagnosticRequest {
    pub(super) proxy_mode: Option<String>,
    pub(super) proxy_address: Option<String>,
    pub(super) proxy_port: Option<String>,
    pub(super) proxy_username: Option<String>,
    pub(super) proxy_password: Option<String>,
}

#[derive(Debug, Deserialize, Clone, Copy)]
#[serde(rename_all = "camelCase")]
pub(in crate::app) enum NetworkDiagnosticTarget {
    BilibiliAccess,
    BilibiliDownload,
    YoutubeAccess,
    YoutubeDownload,
    YoutubeBotCheck,
}

pub(super) fn build_network_diagnostic_item(
    key: &str,
    label: &str,
    ok: bool,
    message: impl Into<String>,
    detail: Option<String>,
) -> NetworkDiagnosticItem {
    NetworkDiagnosticItem {
        key: key.to_string(),
        label: label.to_string(),
        ok,
        message: message.into(),
        detail,
    }
}

pub(super) fn build_network_diagnostic_download_request(
    request: &NetworkDiagnosticRequest,
) -> DownloadRequest {
    DownloadRequest {
        url: String::new(),
        output_dir: None,
        extra_args: None,
        cookies_from_browser: None,
        cookies_file: None,
        youtube_cookie_mode: None,
        proxy_mode: request.proxy_mode.clone(),
        proxy_address: request.proxy_address.clone(),
        proxy_port: request.proxy_port.clone(),
        proxy_username: request.proxy_username.clone(),
        proxy_password: request.proxy_password.clone(),
        bili_parse_mode: None,
        bili_cdn_host: None,
        bili_collection_parse_mode: None,
        hardware_accel: None,
        speed_limit: None,
        concurrent_fragments: None,
        max_concurrent_downloads: None,
        youtube_collection_request_pacing_mode: None,
        media_mode: "av".to_string(),
        selected_resolution: None,
        selected_container: None,
        selected_thumbnail_format: None,
        selected_subtitles: None,
        subtitle_format: None,
        embed_subtitles_mode: None,
        audio_quality: None,
        codec: None,
        audio_codec: None,
        selected_audio_track: None,
        download_collection: false,
        selected_entries: None,
        preview: None,
        download_danmaku: false,
        download_thumbnail: false,
        download_subtitles: false,
        clip_enabled: false,
        clip_start: None,
        clip_end: None,
        clip_mode: None,
        clip_subtitle_danmaku_mode: None,
        naming_templates: DownloadNamingTemplates::default(),
        youtube_channel_parse_scope: None,
        bilibili_space_parse_scope: None,
        bilibili_favorite_parse_scope: None,
        debug_request_id: None,
        debug_request_source: None,
    }
}

pub(super) fn summarize_network_diagnostic_detail(value: &str) -> Option<String> {
    let text = value
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .collect::<Vec<_>>()
        .join(" ");
    if text.is_empty() {
        return None;
    }

    let mut summarized = text;
    if summarized.chars().count() > 220 {
        summarized = summarized.chars().take(220).collect::<String>();
        summarized.push_str("...");
    }
    Some(summarized)
}

pub(super) async fn probe_bilibili_download_api(
    bvid: &str,
    _request: &NetworkDiagnosticRequest,
) -> Result<String, String> {
    // B 站下载始终直连，诊断探针同样绕过代理避免误报。
    let client = reqwest::Client::builder()
        .no_proxy()
        .timeout(Duration::from_secs(15))
        .redirect(reqwest::redirect::Policy::limited(5))
        .user_agent(
            "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 Chrome/126 Safari/537.36",
        )
        .build()
        .map_err(|err| format!("创建网络检测客户端失败: {err}"))?;

    let response = client
        .get("https://api.bilibili.com/x/web-interface/view")
        .query(&[("bvid", bvid)])
        .send()
        .await
        .map_err(|err| format!("调用 B站 接口失败: {err}"))?;
    let status = response.status();
    if !status.is_success() {
        return Err(format!("B站 接口返回 HTTP {}", status.as_u16()));
    }

    let payload = response
        .json::<serde_json::Value>()
        .await
        .map_err(|err| format!("解析 B站 接口返回失败: {err}"))?;
    let code = payload
        .get("code")
        .and_then(|value| value.as_i64())
        .unwrap_or(-1);
    if code != 0 {
        let message = payload
            .get("message")
            .and_then(|value| value.as_str())
            .unwrap_or("未知错误");
        return Err(format!("B站 接口返回 code={code}: {message}"));
    }

    Ok("B站 接口调用成功".to_string())
}

pub(super) async fn probe_site_access_via_yt_dlp(
    key: &str,
    label: &str,
    url: &str,
    request: &NetworkDiagnosticRequest,
) -> NetworkDiagnosticItem {
    let mut probe_request = build_network_diagnostic_download_request(request);
    probe_request.url = url.to_string();
    let builder = reqwest::Client::builder()
        .timeout(Duration::from_secs(15))
        .redirect(reqwest::redirect::Policy::limited(5))
        .user_agent(
            "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 Chrome/126 Safari/537.36",
        );
    let configured_builder = if is_bilibili_url(url) {
        Ok(builder.no_proxy())
    } else {
        configure_http_client_builder(builder, &probe_request).await
    };
    let client = match configured_builder {
        Ok(builder) => match builder.build() {
            Ok(client) => client,
            Err(err) => {
                return build_network_diagnostic_item(
                    key,
                    label,
                    false,
                    format!("创建网络检测客户端失败: {err}"),
                    None,
                );
            }
        },
        Err(err) => {
            return build_network_diagnostic_item(
                key,
                label,
                false,
                format!("应用代理配置失败: {err}"),
                None,
            );
        }
    };

    match client.get(url).send().await {
        Ok(response) => {
            let status = response.status();
            if status.is_success() {
                build_network_diagnostic_item(
                    key,
                    label,
                    true,
                    format!("网站访问正常，HTTP {}", status.as_u16()),
                    None,
                )
            } else {
                build_network_diagnostic_item(
                    key,
                    label,
                    false,
                    format!("网站访问失败，HTTP {}", status.as_u16()),
                    None,
                )
            }
        }
        Err(err) => {
            build_network_diagnostic_item(key, label, false, format!("网站访问失败: {err}"), None)
        }
    }
}

pub(super) async fn resolve_bilibili_probe_cookie_path() -> Option<String> {
    let cookie_path = super::super::auth::get_bili_cookie_file_path().await.ok()?;
    if cookie_path.trim().is_empty() {
        return None;
    }
    if !tokio::fs::try_exists(cookie_path.trim()).await.ok()? {
        return None;
    }
    prepare_bilibili_cookies_file_for_yt_dlp(cookie_path.trim())
        .await
        .ok()
        .filter(|value| !value.trim().is_empty())
}

pub(super) async fn resolve_youtube_probe_cookie_path() -> Option<String> {
    if let Ok(settings_path) = app_settings_file_path_sync() {
        if let Ok(content) = tokio::fs::read_to_string(&settings_path).await {
            if let Ok(value) = serde_json::from_str::<serde_json::Value>(&content) {
                if let Some(configured_path) = value
                    .get("youtubeCookiesFile")
                    .and_then(serde_json::Value::as_str)
                    .map(str::trim)
                    .filter(|path| !path.is_empty())
                {
                    if tokio::fs::try_exists(configured_path).await.unwrap_or(false) {
                        if let Ok(prepared) =
                            prepare_youtube_cookies_file_for_yt_dlp(configured_path).await
                        {
                            if !prepared.trim().is_empty() {
                                return Some(prepared);
                            }
                        }
                    }
                }
            }
        }
    }

    let cookie_path = youtube_cookie_file_path();
    if !tokio::fs::try_exists(&cookie_path).await.ok()? {
        return None;
    }
    prepare_youtube_cookies_file_for_yt_dlp(cookie_path.to_string_lossy().as_ref())
        .await
        .ok()
        .filter(|value| !value.trim().is_empty())
}

pub(super) async fn probe_site_download(
    key: &str,
    label: &str,
    url: &str,
    cookie_path: Option<String>,
    request: &NetworkDiagnosticRequest,
) -> NetworkDiagnosticItem {
    let program = resolve_yt_dlp_command();
    let mut command = build_async_command(&program);
    let mut probe_request = build_network_diagnostic_download_request(request);
    probe_request.url = url.to_string();
    if is_youtube_url(url) {
        let _ = ensure_youtube_po_token_provider_for_request(&probe_request, url).await;
    }
    configure_yt_dlp_command(&mut command);
    command
        .args([
            "--simulate",
            "--skip-download",
            "--no-warnings",
            "--no-playlist",
            "--playlist-end",
            "1",
            "--socket-timeout",
            "15",
            url,
        ])
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    append_proxy_args(&mut command, &probe_request, "--proxy");

    if let Some(path) = cookie_path
        .as_deref()
        .filter(|value| !value.trim().is_empty())
    {
        command.args(["--cookies", path]);
    }

    let mut tokio_cmd = TokioCommand::from(command);
    tokio_cmd.kill_on_drop(true);
    let output = match tokio::time::timeout(Duration::from_secs(45), tokio_cmd.output()).await {
        Ok(Ok(output)) => output,
        Ok(Err(err)) => {
            return build_network_diagnostic_item(
                key,
                label,
                false,
                format!("启动 yt-dlp 失败: {err}"),
                None,
            );
        }
        Err(_) => {
            return build_network_diagnostic_item(key, label, false, "检测超时，请稍后重试", None);
        }
    };

    let stdout = String::from_utf8_lossy(&output.stdout).to_string();
    let stderr = String::from_utf8_lossy(&output.stderr).to_string();
    let detail = summarize_network_diagnostic_detail(&format!("{stdout}\n{stderr}"));

    let bilibili_api_result = if key == "bilibiliDownload" {
        Some(probe_bilibili_download_api("BV1xx411c7mD", request).await)
    } else {
        None
    };

    let detail = if let Some(api_result) = bilibili_api_result.as_ref() {
        let api_text = match api_result {
            Ok(message) => format!("接口探测：{message}"),
            Err(message) => format!("接口探测：{message}"),
        };
        summarize_network_diagnostic_detail(&format!("{api_text}\n{stdout}\n{stderr}"))
    } else {
        detail
    };

    if output.status.success() {
        let success_message = if let Some(Ok(api_message)) = bilibili_api_result.as_ref() {
            format!("yt-dlp 探测成功，{api_message}，可以尝试下载公开视频")
        } else {
            "yt-dlp 探测成功，可以尝试下载公开视频".to_string()
        };
        return build_network_diagnostic_item(key, label, true, success_message, detail);
    }

    let has_cookie = cookie_path
        .as_deref()
        .is_some_and(|value| !value.trim().is_empty());
    let combined_output = format!("{stdout}\n{stderr}");
    let failure_message = if key == "youtubeDownload" {
        classify_youtube_diagnostic_failure(&combined_output, has_cookie).unwrap_or_else(|| {
            format!(
                "yt-dlp 探测失败，退出码 {}",
                output.status.code().unwrap_or(-1)
            )
        })
    } else if let Some(Ok(api_message)) = bilibili_api_result.as_ref() {
        format!(
            "yt-dlp 探测失败，退出码 {}；{api_message}",
            output.status.code().unwrap_or(-1)
        )
    } else {
        format!(
            "yt-dlp 探测失败，退出码 {}",
            output.status.code().unwrap_or(-1)
        )
    };

    build_network_diagnostic_item(key, label, false, failure_message, detail)
}

/// 根据 yt-dlp 探测输出分类 YouTube 常见风控/登录失败原因，给出可操作提示。
pub(super) fn classify_youtube_diagnostic_failure(
    output_text: &str,
    has_cookie: bool,
) -> Option<String> {
    let lower = output_text.to_ascii_lowercase();
    let is_bot_check = lower.contains("sign in to confirm")
        || lower.contains("not a bot")
        || lower.contains("login_required")
        || lower.contains("use --cookies-from-browser or --cookies")
        || output_text.contains("确认你不是聊天机器人")
        || output_text.contains("确认您不是聊天机器人")
        || output_text.contains("请登录，以便我们确认");
    if is_bot_check {
        return Some(if has_cookie {
            "触发 YouTube 人机验证（要求登录确认不是机器人），当前 Cookie 可能已失效或代理 IP 风控较重，请刷新 Cookie 或切换代理节点".to_string()
        } else {
            "触发 YouTube 人机验证（要求登录确认不是机器人），请在设置中登录/导入 YouTube Cookie 或切换代理节点".to_string()
        });
    }
    if lower.contains("http error 429") || lower.contains("too many requests") {
        return Some("触发 YouTube 429 限流（请求过于频繁），请稍后重试或切换代理节点".to_string());
    }
    if lower.contains("http error 403") || lower.contains("403 forbidden") {
        return Some("YouTube 返回 403 访问受限，请检查代理节点或刷新 Cookie".to_string());
    }
    None
}

/// 统计 yt-dlp `--dump-single-json` 输出中真正可播放的视频/音频流数量（排除 `mhtml` 缩略图/故事板）。
pub(super) fn count_playable_media_formats_in_yt_dlp_json(payload: &serde_json::Value) -> usize {
    let Some(formats) = payload.get("formats").and_then(serde_json::Value::as_array) else {
        return 0;
    };
    formats
        .iter()
        .filter(|fmt| {
            let ext = fmt
                .get("ext")
                .and_then(serde_json::Value::as_str)
                .unwrap_or_default()
                .to_ascii_lowercase();
            let protocol = fmt
                .get("protocol")
                .and_then(serde_json::Value::as_str)
                .unwrap_or_default()
                .to_ascii_lowercase();
            if ext == "mhtml" || protocol == "mhtml" || protocol == "storyboard" {
                return false;
            }
            let has_video = fmt
                .get("vcodec")
                .and_then(serde_json::Value::as_str)
                .map(|v| !v.trim().is_empty() && !v.eq_ignore_ascii_case("none"))
                .unwrap_or(false);
            let has_audio = fmt
                .get("acodec")
                .and_then(serde_json::Value::as_str)
                .map(|v| !v.trim().is_empty() && !v.eq_ignore_ascii_case("none"))
                .unwrap_or(false);
            has_video || has_audio
        })
        .count()
}

/// 综合评估 `yt-dlp --dump-single-json --extractor-args youtube:player_client=web` 的探测结果，
/// 严格判断是否触发 YouTube 人机验证或缺失可播放视频/音频流。
pub(super) fn evaluate_youtube_bot_check_yt_dlp_output(
    success: bool,
    exit_code: Option<i32>,
    stdout: &str,
    stderr: &str,
    has_cookie: bool,
) -> (bool, String, Option<String>) {
    let combined = format!("{stdout}\n{stderr}");
    let detail = summarize_network_diagnostic_detail(if !stderr.trim().is_empty() {
        stderr
    } else {
        &combined
    });

    if !success {
        if let Some(classified) = classify_youtube_diagnostic_failure(&combined, has_cookie) {
            return (false, classified, detail);
        }
        let lower = combined.to_ascii_lowercase();
        if lower.contains("only images are available")
            || lower.contains("no video formats found")
            || lower.contains("requested format is not available")
            || lower.contains("the page needs to be reloaded")
        {
            let msg = if has_cookie {
                "YouTube 网页客户端未返回可播放流（Cookie 可能已失效或代理 IP 风控较重），请刷新 Cookie 或切换代理节点"
            } else {
                "YouTube 网页客户端未返回可播放流（当前代理 IP 可能已触发风控/人机验证），请在设置中登录 YouTube / 导入 Cookie 或切换代理节点"
            };
            return (false, msg.to_string(), detail);
        }
        return (
            false,
            format!(
                "YouTube 网页客户端探测失败（退出码 {}），请检查代理节点或登录状态",
                exit_code.unwrap_or(-1)
            ),
            detail,
        );
    }

    let parsed = serde_json::from_str::<serde_json::Value>(stdout.trim()).ok();
    let playable_count = parsed
        .as_ref()
        .map(count_playable_media_formats_in_yt_dlp_json)
        .unwrap_or(0);

    if playable_count == 0 {
        let msg = if has_cookie {
            "YouTube 网页客户端未返回任何可播放视频/音频流（仅返回基础信息或缩略图），Cookie 可能已失效或代理 IP 风控较重，请刷新 Cookie 或切换代理节点"
        } else {
            "YouTube 网页客户端未返回任何可播放视频/音频流（仅返回基础信息或缩略图），当前代理 IP 可能已触发人机验证，请登录/导入 Cookie 或切换代理节点"
        };
        return (false, msg.to_string(), detail);
    }

    let ok_msg = if has_cookie {
        format!(
            "未触发人机验证（已登录状态），网页客户端可正常获取可播放流（{playable_count} 条）"
        )
    } else {
        format!(
            "未触发人机验证（未登录状态），当前代理 IP 干净，网页客户端可正常获取可播放流（{playable_count} 条）"
        )
    };
    (true, ok_msg, None)
}

/// 通过禁用 PO Token 插件并强制使用 `youtube:player_client=web` 调用 `yt-dlp --dump-single-json`，
/// 真实检验当前代理 IP / Cookie 是否触发 YouTube 人机验证或缺失可播放视频/音频流；
/// 仅当本地已登录或导入 YouTube Cookie 时携带 `--cookies`，否则以未登录状态检测。
pub(super) async fn probe_youtube_bot_check(
    request: &NetworkDiagnosticRequest,
) -> NetworkDiagnosticItem {
    const YOUTUBE_BOT_PROBE_URL: &str = "https://www.youtube.com/watch?v=dQw4w9WgXcQ";

    let key = "youtubeBotCheck";
    let label = "YouTube 人机验证检测";
    let program = resolve_yt_dlp_command();
    let mut command = build_async_command(&program);
    let mut probe_request = build_network_diagnostic_download_request(request);
    probe_request.url = YOUTUBE_BOT_PROBE_URL.to_string();

    // 显式关闭 PO Token 插件，并锁定 web 客户端，避免 android_vr/tv/PO Token 掩盖代理 IP 的人机风控
    configure_yt_dlp_command_with_plugins(&mut command, false);
    command
        .args([
            "--dump-single-json",
            "--skip-download",
            "--no-warnings",
            "--no-playlist",
            "--socket-timeout",
            "15",
            "--extractor-args",
            "youtube:player_client=web",
            YOUTUBE_BOT_PROBE_URL,
        ])
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    append_proxy_args(&mut command, &probe_request, "--proxy");

    // 携不携带 Cookie 完全取决于本地是否已登录或导入了有效 YouTube Cookie
    let cookie_path = resolve_youtube_probe_cookie_path().await;
    let has_cookie = cookie_path
        .as_deref()
        .is_some_and(|value| !value.trim().is_empty());
    if let Some(path) = cookie_path
        .as_deref()
        .filter(|value| !value.trim().is_empty())
    {
        command.args(["--cookies", path]);
    }

    let mut tokio_cmd = TokioCommand::from(command);
    tokio_cmd.kill_on_drop(true);
    let output = match tokio::time::timeout(Duration::from_secs(30), tokio_cmd.output()).await {
        Ok(Ok(output)) => output,
        Ok(Err(err)) => {
            return build_network_diagnostic_item(
                key,
                label,
                false,
                format!("启动 yt-dlp 进行人机检测失败: {err}"),
                None,
            );
        }
        Err(_) => {
            return build_network_diagnostic_item(
                key,
                label,
                false,
                "YouTube 人机验证检测超时，请检查代理节点后重试",
                None,
            );
        }
    };

    let stdout = String::from_utf8_lossy(&output.stdout);
    let stderr = String::from_utf8_lossy(&output.stderr);
    let (ok, message, detail) = evaluate_youtube_bot_check_yt_dlp_output(
        output.status.success(),
        output.status.code(),
        &stdout,
        &stderr,
        has_cookie,
    );
    build_network_diagnostic_item(key, label, ok, message, detail)
}

pub(super) async fn run_network_diagnostic_item_inner(
    request: &NetworkDiagnosticRequest,
    target: NetworkDiagnosticTarget,
) -> NetworkDiagnosticItem {
    const BILIBILI_HOME_URL: &str = "https://www.bilibili.com";
    const YOUTUBE_HOME_URL: &str = "https://www.youtube.com";
    const BILIBILI_PROBE_URL: &str = "https://www.bilibili.com/video/BV1xx411c7mD";
    const YOUTUBE_PROBE_URL: &str = "https://www.youtube.com/watch?v=dQw4w9WgXcQ";

    match target {
        NetworkDiagnosticTarget::BilibiliAccess => {
            probe_site_access_via_yt_dlp(
                "bilibiliAccess",
                "能否访问 B站",
                BILIBILI_HOME_URL,
                request,
            )
            .await
        }
        NetworkDiagnosticTarget::BilibiliDownload => {
            let bilibili_cookie_path = resolve_bilibili_probe_cookie_path().await;
            probe_site_download(
                "bilibiliDownload",
                "能否下载 B站视频",
                BILIBILI_PROBE_URL,
                bilibili_cookie_path,
                request,
            )
            .await
        }
        NetworkDiagnosticTarget::YoutubeAccess => {
            probe_site_access_via_yt_dlp(
                "youtubeAccess",
                "能否访问 YouTube",
                YOUTUBE_HOME_URL,
                request,
            )
            .await
        }
        NetworkDiagnosticTarget::YoutubeDownload => {
            let youtube_cookie_path = resolve_youtube_probe_cookie_path().await;
            probe_site_download(
                "youtubeDownload",
                "能否下载 YouTube 视频",
                YOUTUBE_PROBE_URL,
                youtube_cookie_path,
                request,
            )
            .await
        }
        NetworkDiagnosticTarget::YoutubeBotCheck => probe_youtube_bot_check(request).await,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn evaluate_youtube_bot_check_yt_dlp_output_distinguishes_playable_storyboard_and_bot() {
        let playable_json = serde_json::json!({
            "formats": [
                { "format_id": "sb0", "ext": "mhtml", "protocol": "mhtml", "vcodec": "none", "acodec": "none" },
                { "format_id": "18", "ext": "mp4", "protocol": "https", "vcodec": "avc1", "acodec": "mp4a" }
            ]
        })
        .to_string();
        let (ok, msg, detail) =
            evaluate_youtube_bot_check_yt_dlp_output(true, Some(0), &playable_json, "", false);
        assert!(ok);
        assert!(msg.contains("未触发人机验证"));
        assert!(msg.contains("1 条"));
        assert!(detail.is_none());

        // Only storyboard mhtml formats must FAIL (not silently pass!)
        let storyboard_only_json = serde_json::json!({
            "formats": [
                { "format_id": "sb0", "ext": "mhtml", "protocol": "mhtml", "vcodec": "none", "acodec": "none" }
            ]
        })
        .to_string();
        let (ok_sb, msg_sb, _) = evaluate_youtube_bot_check_yt_dlp_output(
            true,
            Some(0),
            &storyboard_only_json,
            "",
            false,
        );
        assert!(!ok_sb);
        assert!(msg_sb.contains("未返回任何可播放视频/音频流"));

        // Bot error in stderr must FAIL with bot message
        let bot_stderr = "ERROR: [youtube] dQw4w9WgXcQ: Sign in to confirm you're not a bot. Use --cookies-from-browser or --cookies";
        let (ok_bot, msg_bot, detail_bot) =
            evaluate_youtube_bot_check_yt_dlp_output(false, Some(1), "", bot_stderr, false);
        assert!(!ok_bot);
        assert!(msg_bot.contains("人机验证"));
        assert!(detail_bot.is_some());

        // Only images available error must FAIL
        let (ok_img, msg_img, _) = evaluate_youtube_bot_check_yt_dlp_output(
            false,
            Some(1),
            "",
            "ERROR: Only images are available for download",
            true,
        );
        assert!(!ok_img);
        assert!(msg_img.contains("未返回可播放流"));
    }

    #[test]
    fn classify_youtube_diagnostic_failure_distinguishes_bot_429_and_403() {
        let bot_err = "ERROR: [youtube] dQw4w9WgXcQ: Sign in to confirm you're not a bot. Use --cookies-from-browser or --cookies";
        let no_cookie_msg = classify_youtube_diagnostic_failure(bot_err, false).unwrap();
        assert!(no_cookie_msg.contains("人机验证"));
        assert!(no_cookie_msg.contains("登录/导入"));

        let with_cookie_msg = classify_youtube_diagnostic_failure(bot_err, true).unwrap();
        assert!(with_cookie_msg.contains("人机验证"));
        assert!(with_cookie_msg.contains("刷新 Cookie"));

        let err_429 = classify_youtube_diagnostic_failure("HTTP Error 429: Too Many Requests", false).unwrap();
        assert!(err_429.contains("429"));

        let err_403 = classify_youtube_diagnostic_failure("HTTP Error 403: Forbidden", false).unwrap();
        assert!(err_403.contains("403"));

        assert!(classify_youtube_diagnostic_failure("some other error", false).is_none());
    }

    #[test]
    fn summarize_detail_and_count_playable_formats() {
        let long_utf8 = "中".repeat(300);
        let summary = summarize_network_diagnostic_detail(&format!("line1\n  line2\n{long_utf8}"))
            .expect("summary");
        assert!(summary.chars().count() <= 225);
        assert!(!summary.contains('\n'));
        assert_eq!(summarize_network_diagnostic_detail("   \n  "), None);

        let json: serde_json::Value = serde_json::json!({
            "formats": [
                {"format_id": "sb0", "ext": "mhtml", "vcodec": "none", "acodec": "none"},
                {"format_id": "137", "ext": "mp4", "vcodec": "avc1", "acodec": "none"},
                {"format_id": "140", "ext": "m4a", "vcodec": "none", "acodec": "mp4a"}
            ]
        });
        let count = count_playable_media_formats_in_yt_dlp_json(&json);
        assert_eq!(count, 2);
    }
}
