use std::collections::HashMap;
use std::time::Duration;

use reqwest::header::{HeaderMap, HeaderValue, ACCEPT, ACCEPT_ENCODING};
use reqwest::{Client, Url};
use serde::Deserialize;
use tauri::AppHandle;

use crate::app::models::ToolUpdateInfo;
use crate::app::runtime::{
    build_proxy_endpoint_from_parts, detect_system_proxy_url, normalize_proxy_mode,
};
use super::{
    emit_tool_update_progress, GithubRelease, GithubReleaseAsset, ToolUpdateRequest,
    DOWNLOAD_CHUNK_WAIT_TIMEOUT, FFMPEG_GITHUB_REPO, FFMPEG_R2_LATEST_JSON_URL,
    FFMPEG_R2_PLATFORM_KEY, FFMPEG_RELEASE_VERSION_URL,
    GITHUB_API_USER_AGENT, YT_DLP_NIGHTLY_RELEASE_API, YT_DLP_NIGHTLY_REPO,
    YT_DLP_PLATFORM_ASSET_NAME, YT_DLP_STABLE_RELEASE_API, YT_DLP_STABLE_REPO,
};
#[cfg(any(target_os = "windows", test))]
use super::FFMPEG_RELEASE_DOWNLOAD_URL_GYAN;

#[derive(Debug, Deserialize)]
struct FfmpegR2Manifest {
    version: String,
    #[serde(default)]
    url: Option<String>,
    #[serde(default)]
    assets: HashMap<String, String>,
}

/// 根据工具更新请求中的代理设置构建自定义代理端点。
pub(super) fn build_tool_update_proxy_endpoint(request: &ToolUpdateRequest) -> Option<String> {
    build_proxy_endpoint_from_parts(
        request.proxy_mode.as_deref(),
        request.proxy_address.as_deref(),
        request.proxy_port.as_deref(),
        request.proxy_username.as_deref(),
        request.proxy_password.as_deref(),
    )
}

/// 根据工具更新请求中的代理配置构建 HTTP 客户端。
pub(super) async fn configure_tool_update_client_builder(
    builder: reqwest::ClientBuilder,
    request: &ToolUpdateRequest,
) -> Result<reqwest::ClientBuilder, String> {
    match normalize_proxy_mode(request.proxy_mode.as_deref()) {
        Some("none") => Ok(builder.no_proxy()),
        Some("system") => {
            if let Some(proxy_url) = detect_system_proxy_url("https").await? {
                let proxy = reqwest::Proxy::all(&proxy_url)
                    .map_err(|err| format!("系统代理地址无效: {err}"))?;
                Ok(builder.proxy(proxy))
            } else {
                Ok(builder)
            }
        }
        Some("http") | Some("https") | Some("socket") => {
            let proxy_url = build_tool_update_proxy_endpoint(request)
                .ok_or_else(|| "代理配置不完整".to_string())?;
            let proxy =
                reqwest::Proxy::all(&proxy_url).map_err(|err| format!("代理地址无效: {err}"))?;
            Ok(builder.proxy(proxy))
        }
        _ => Ok(builder.no_proxy()),
    }
}

/// 创建用于检查更新的 HTTP 客户端。
pub(super) async fn github_api_client(request: &ToolUpdateRequest) -> Result<Client, String> {
    let mut default_headers = HeaderMap::new();
    default_headers.insert(ACCEPT_ENCODING, HeaderValue::from_static("identity"));
    default_headers.insert(ACCEPT, HeaderValue::from_static("*/*"));
    configure_tool_update_client_builder(
        Client::builder()
            .connect_timeout(Duration::from_secs(15))
            .timeout(Duration::from_secs(120))
            .default_headers(default_headers)
            .user_agent(GITHUB_API_USER_AGENT),
        request,
    )
    .await?
    .build()
    .map_err(|err| format!("创建更新检查客户端失败: {err}"))
}

/// 创建用于下载工具更新文件的 HTTP 客户端。
pub(super) async fn download_client(request: &ToolUpdateRequest) -> Result<Client, String> {
    let mut default_headers = HeaderMap::new();
    default_headers.insert(ACCEPT_ENCODING, HeaderValue::from_static("identity"));
    default_headers.insert(ACCEPT, HeaderValue::from_static("*/*"));
    configure_tool_update_client_builder(
        Client::builder()
            .connect_timeout(Duration::from_secs(15))
            .read_timeout(DOWNLOAD_CHUNK_WAIT_TIMEOUT)
            .default_headers(default_headers)
            .no_gzip()
            .no_brotli()
            .no_deflate()
            .no_zstd()
            .user_agent(GITHUB_API_USER_AGENT),
        request,
    )
    .await?
    .build()
    .map_err(|err| format!("创建下载客户端失败: {err}"))
}

/// 把字节数格式化为适合展示的下载大小文本。
pub(super) fn format_download_size(bytes: u64) -> String {
    const KB: f64 = 1024.0;
    const MB: f64 = KB * 1024.0;
    let bytes_f64 = bytes as f64;

    if bytes_f64 < MB {
        format!("{:.0} KB", bytes_f64 / KB)
    } else if bytes_f64 < 10.0 * MB {
        format!("{:.2} MB", bytes_f64 / MB)
    } else {
        format!("{:.1} MB", bytes_f64 / MB)
    }
}

/// 生成刚连接到下载源时的进度提示文本。
pub(super) fn format_download_connected_message(tool: &str, total_bytes: Option<u64>) -> String {
    let total_hint = total_bytes
        .filter(|value| *value > 0)
        .map(|value| format!(" ({})", format_download_size(value)))
        .unwrap_or_default();
    format!("已连接下载源，正在接收 {tool} 数据{total_hint}...")
}

/// 生成工具更新下载过程中的进度提示文本。
pub(super) fn format_download_progress_message(
    tool: &str,
    downloaded: u64,
    total_bytes: Option<u64>,
) -> String {
    let downloaded_text = format_download_size(downloaded);
    if let Some(total) = total_bytes.filter(|value| *value > 0) {
        format!(
            "正在下载 {tool}... {} / {}",
            downloaded_text,
            format_download_size(total)
        )
    } else {
        format!("正在下载 {tool}... 已下载 {downloaded_text}")
    }
}

/// 生成下载短暂卡住时的等待提示文本。
pub(super) fn format_download_waiting_message(tool: &str, total_bytes: Option<u64>) -> String {
    let total_hint = total_bytes
        .filter(|value| *value > 0)
        .map(|value| format!(" ({})", format_download_size(value)))
        .unwrap_or_default();
    format!("已连接下载源，等待 {tool} 下载数据{total_hint}...")
}

#[cfg(any(target_os = "windows", test))]
/// 根据版本号构建 ffmpeg GitHub 发布包下载地址。
pub(super) fn build_ffmpeg_release_download_url(version: &str) -> String {
    let normalized = version.trim().trim_start_matches('v');
    format!(
        "https://github.com/GyanD/codexffmpeg/releases/download/{normalized}/ffmpeg-{normalized}-essentials_build.zip"
    )
}

/// 从下载地址中提取更适合展示的来源名称。
pub(super) fn describe_download_source(url: &str) -> String {
    Url::parse(url)
        .ok()
        .and_then(|parsed| parsed.host_str().map(str::to_string))
        .filter(|host| !host.is_empty())
        .unwrap_or_else(|| url.to_string())
}

/// 根据镜像线路配置返回对应的 GitHub 代理前缀。
pub(super) fn tool_update_mirror_prefix(mirror: Option<&str>) -> Option<&'static str> {
    match mirror.map(str::trim) {
        Some("cloudflare") => Some("https://gh-proxy.org/"),
        Some("cloudflare_v4") => Some("https://v4.gh-proxy.org/"),
        Some("cloudflare_v6") => Some("https://v6.gh-proxy.org/"),
        _ => None,
    }
}

/// 按当前镜像配置为下载地址追加代理前缀。
pub(super) fn apply_tool_update_mirror(url: &str, mirror: Option<&str>) -> String {
    if let Some(prefix) = tool_update_mirror_prefix(mirror) {
        format!("{prefix}{url}")
    } else {
        url.to_string()
    }
}

#[cfg(any(target_os = "windows", test))]
/// 按镜像优先级构建 ffmpeg 更新下载候选地址列表。
pub(super) fn build_ffmpeg_download_candidates(version: &str, mirror: Option<&str>) -> Vec<(String, String)> {
    let github_url = apply_tool_update_mirror(&build_ffmpeg_release_download_url(version), mirror);
    // gh-proxy.org 仅代理 GitHub 域名，gyan.dev 备用源保持直连。
    let gyan_url = FFMPEG_RELEASE_DOWNLOAD_URL_GYAN.to_string();
    let github_source = describe_download_source(&github_url);
    let gyan_source = describe_download_source(&gyan_url);

    vec![(github_source, github_url), (gyan_source, gyan_url)]
}
/// 规范化工具更新通道，得到实际使用的 stable 或 nightly。
pub(super) fn normalize_update_channel(tool: &str, channel: Option<&str>) -> String {
    if tool == "yt-dlp" && matches!(channel.map(str::trim), Some("nightly")) {
        "nightly".to_string()
    } else {
        "stable".to_string()
    }
}

/// 从 ffmpeg `-version` 首行中提取已安装版本号。
pub(super) fn extract_ffmpeg_installed_version(line: &str) -> Option<String> {
    let normalized = line.trim();
    let prefix = "ffmpeg version ";
    let remainder = normalized.strip_prefix(prefix)?;
    let version = remainder
        .split_whitespace()
        .next()
        .map(str::trim)
        .filter(|value| !value.is_empty())?;
    Some(version.to_string())
}

/// 按用户选择的镜像线路构造 GitHub 请求地址顺序（选择镜像时镜像优先，失败再回退直连）。
pub(super) fn build_github_request_urls(url: &str, mirror: Option<&str>) -> Vec<(bool, String)> {
    if tool_update_mirror_prefix(mirror).is_some() {
        vec![
            (true, apply_tool_update_mirror(url, mirror)),
            (false, url.to_string()),
        ]
    } else {
        vec![(false, url.to_string())]
    }
}

/// 从 GitHub `releases/latest` 的 `Location` 重定向头中提取最新 tag 名称。
pub(super) fn extract_release_tag_from_redirect_location(location: &str) -> Option<String> {
    let (_, after_tag) = location.split_once("/releases/tag/")?;
    let tag = after_tag
        .split(['?', '#'])
        .next()
        .map(str::trim)
        .filter(|value| !value.is_empty())?;
    Some(tag.to_string())
}

/// 通过 `github.com/<repo>/releases/latest` 的 302 重定向获取最新版本，绕开 GitHub API 60次/小时限流。
pub(super) async fn fetch_github_release_via_redirect(
    request: &ToolUpdateRequest,
    repo: &str,
    asset_name: &str,
    error_prefix: &str,
) -> Result<GithubRelease, String> {
    let mut default_headers = HeaderMap::new();
    default_headers.insert(ACCEPT_ENCODING, HeaderValue::from_static("identity"));
    default_headers.insert(ACCEPT, HeaderValue::from_static("*/*"));
    let client = configure_tool_update_client_builder(
        Client::builder()
            .connect_timeout(Duration::from_secs(15))
            .timeout(Duration::from_secs(30))
            .redirect(reqwest::redirect::Policy::none())
            .default_headers(default_headers)
            .user_agent(GITHUB_API_USER_AGENT),
        request,
    )
    .await?
    .build()
    .map_err(|err| format!("{error_prefix}: {err}"))?;

    let latest_page_url = format!("https://github.com/{repo}/releases/latest");
    let candidates = build_github_request_urls(&latest_page_url, request.mirror.as_deref());
    let mut last_error = String::new();

    for (_, candidate_url) in candidates {
        match client.head(&candidate_url).send().await {
            Ok(response) => {
                if let Some(location) = response
                    .headers()
                    .get(reqwest::header::LOCATION)
                    .and_then(|value| value.to_str().ok())
                {
                    if let Some(tag_name) = extract_release_tag_from_redirect_location(location) {
                        let download_url = format!(
                            "https://github.com/{repo}/releases/download/{tag_name}/{asset_name}"
                        );
                        return Ok(GithubRelease {
                            tag_name,
                            assets: vec![GithubReleaseAsset {
                                name: asset_name.to_string(),
                                browser_download_url: download_url,
                            }],
                        });
                    }
                }
                last_error = format!(
                    "{error_prefix}: 发布页未返回有效重定向 (status: {})",
                    response.status()
                );
            }
            Err(err) => {
                last_error = format!("{error_prefix}: {err}");
            }
        }
    }

    Err(last_error)
}

/// 通过 GitHub API 获取发布信息；遵循用户所选线路优先顺序，失败时自动切换备用线路并通过发布页重定向绕开 API 限流。
pub(super) async fn fetch_github_release(
    request: &ToolUpdateRequest,
    api_url: &str,
    repo: &str,
    asset_name: &str,
    error_prefix: &str,
    progress_ctx: Option<(&AppHandle, &str, Option<&str>)>,
) -> Result<GithubRelease, String> {
    let client = github_api_client(request).await?;
    let urls = build_github_request_urls(api_url, request.mirror.as_deref());

    let mut last_error = String::new();
    for (index, (is_mirror, url)) in urls.iter().enumerate() {
        if index > 0 {
            if let Some((app, tool, channel)) = progress_ctx {
                let fallback_msg = if *is_mirror {
                    "直连失败，正在通过镜像源获取最新版本..."
                } else {
                    "镜像源获取失败，正在切换直连重试..."
                };
                emit_tool_update_progress(app, tool, channel, 65.0, fallback_msg).await;
            }
        }
        match client.get(url).send().await {
            Ok(response) => match response.error_for_status() {
                Ok(ok_response) => match ok_response.json::<GithubRelease>().await {
                    Ok(release) => return Ok(release),
                    Err(err) => last_error = format!("{error_prefix}: {err}"),
                },
                Err(err) => last_error = format!("{error_prefix}: {err}"),
            },
            Err(err) => last_error = format!("{error_prefix}: {err}"),
        }
    }

    if let Some((app, tool, channel)) = progress_ctx {
        emit_tool_update_progress(
            app,
            tool,
            channel,
            78.0,
            "API 请求受限，正在通过发布页重定向获取最新版本...",
        )
        .await;
    }

    match fetch_github_release_via_redirect(request, repo, asset_name, error_prefix).await {
        Ok(release) => Ok(release),
        Err(redirect_err) => Err(if last_error.is_empty() {
            redirect_err
        } else {
            last_error
        }),
    }
}

/// 获取指定通道的 yt-dlp 最新发布信息。
pub(super) async fn fetch_yt_dlp_release(
    request: &ToolUpdateRequest,
    channel: &str,
    progress_ctx: Option<(&AppHandle, &str, Option<&str>)>,
) -> Result<GithubRelease, String> {
    let (api_url, repo) = if channel == "nightly" {
        (YT_DLP_NIGHTLY_RELEASE_API, YT_DLP_NIGHTLY_REPO)
    } else {
        (YT_DLP_STABLE_RELEASE_API, YT_DLP_STABLE_REPO)
    };

    fetch_github_release(
        request,
        api_url,
        repo,
        YT_DLP_PLATFORM_ASSET_NAME,
        "检查 yt-dlp 更新失败",
        progress_ctx,
    )
    .await
}

/// 从自托管 Cloudflare R2 `latest.json` 读取当前平台的 FFmpeg 版本与下载地址（带自动重试）。
pub(super) async fn fetch_ffmpeg_r2_release(
    request: &ToolUpdateRequest,
) -> Result<(String, Option<String>), String> {
    let client = github_api_client(request).await?;
    let mut last_error = String::new();

    for attempt in 0..3 {
        if attempt > 0 {
            tokio::time::sleep(Duration::from_millis(800)).await;
        }
        match client.get(FFMPEG_R2_LATEST_JSON_URL).send().await {
            Ok(response) => match response.error_for_status() {
                Ok(ok_resp) => match ok_resp.json::<FfmpegR2Manifest>().await {
                    Ok(manifest) => {
                        let version = manifest
                            .version
                            .trim()
                            .trim_start_matches('v')
                            .trim()
                            .to_string();
                        if version.is_empty() {
                            return Err("FFmpeg 更新清单缺少 version 字段".to_string());
                        }
                        let asset_url = manifest
                            .assets
                            .get(FFMPEG_R2_PLATFORM_KEY)
                            .map(|value| value.trim().to_string())
                            .filter(|value| !value.is_empty())
                            .or_else(|| {
                                if cfg!(target_os = "windows") {
                                    manifest
                                        .url
                                        .map(|value| value.trim().to_string())
                                        .filter(|value| !value.is_empty())
                                } else {
                                    None
                                }
                            });
                        return Ok((version, asset_url));
                    }
                    Err(err) => last_error = format!("解析 FFmpeg 更新清单失败: {err}"),
                },
                Err(err) => last_error = format!("请求 FFmpeg 更新清单失败: {err}"),
            },
            Err(err) => last_error = format!("请求 FFmpeg 更新清单失败: {err}"),
        }
    }

    Err(last_error)
}

/// 获取 ffmpeg 最新正式版本号：优先查询自托管更新源（最多重试 3 次），全部失败后再回退到 gyan.dev / GitHub。
pub(super) async fn fetch_ffmpeg_latest_version(request: &ToolUpdateRequest) -> Result<String, String> {
    if let Ok((version, _)) = fetch_ffmpeg_r2_release(request).await {
        return Ok(version);
    }

    let gyan_result: Result<String, String> = async {
        let version = github_api_client(request)
            .await?
            .get(FFMPEG_RELEASE_VERSION_URL)
            .send()
            .await
            .map_err(|err| format!("检查 ffmpeg 更新失败: {err}"))?
            .error_for_status()
            .map_err(|err| format!("检查 ffmpeg 更新失败: {err}"))?
            .text()
            .await
            .map_err(|err| format!("读取 ffmpeg 最新版本失败: {err}"))?;
        let normalized = version.trim().trim_start_matches('v').trim();
        if normalized.is_empty() {
            Err("未获取到 ffmpeg 最新版本".to_string())
        } else {
            Ok(normalized.to_string())
        }
    }
    .await;

    match gyan_result {
        Ok(version) => Ok(version),
        Err(gyan_err) => {
            if let Ok(release) = fetch_github_release_via_redirect(
                request,
                FFMPEG_GITHUB_REPO,
                "ffmpeg-release-essentials.zip",
                "检查 ffmpeg 更新失败",
            )
            .await
            {
                let normalized = release.tag_name.trim().trim_start_matches('v').trim();
                if !normalized.is_empty() {
                    return Ok(normalized.to_string());
                }
            }
            Err(gyan_err)
        }
    }
}

/// 根据已安装版本和最新版本组装工具更新状态信息。
pub(super) fn build_tool_update_info(
    tool: String,
    display_name: String,
    installed_version: Option<String>,
    latest_version: Option<String>,
    message_override: Option<String>,
) -> ToolUpdateInfo {
    let installed_normalized =
        normalize_tool_version_for_compare(&tool, installed_version.as_deref());
    let latest_normalized = normalize_tool_version_for_compare(&tool, latest_version.as_deref());
    let local_probe_failed = installed_normalized.is_empty() && message_override.is_some();
    let update_available = !latest_normalized.is_empty()
        && !local_probe_failed
        && (installed_normalized.is_empty() || installed_normalized != latest_normalized);

    let message = message_override.unwrap_or_else(|| {
        if latest_normalized.is_empty() {
            "未获取到最新版本".to_string()
        } else if installed_normalized.is_empty() {
            "检测到可下载版本".to_string()
        } else if update_available {
            "检测到新版本".to_string()
        } else {
            "当前已是最新版本".to_string()
        }
    });

    ToolUpdateInfo {
        tool,
        display_name,
        installed_version,
        latest_version,
        update_available,
        message,
    }
}

/// 规范化工具版本字符串，便于做更新比较。
pub(super) fn normalize_tool_version_for_compare(tool: &str, version: Option<&str>) -> String {
    let raw = version.map(str::trim).unwrap_or_default();
    if raw.is_empty() {
        return String::new();
    }

    if tool == "ffmpeg" || tool == "deno" {
        return raw
            .trim_start_matches(['v', 'V', 'n', 'N'])
            .split(|ch: char| !(ch.is_ascii_alphanumeric() || ch == '.' || ch == '_'))
            .next()
            .unwrap_or_default()
            .trim_matches('.')
            .to_ascii_lowercase();
    }

    if tool == "yt-dlp" {
        return raw
            .trim_start_matches(['v', 'V'])
            .split('.')
            .map(|part| {
                let lowered = part.trim().to_ascii_lowercase();
                if !lowered.is_empty() && lowered.chars().all(|ch| ch.is_ascii_digit()) {
                    let stripped = lowered.trim_start_matches('0');
                    if stripped.is_empty() {
                        "0".to_string()
                    } else {
                        stripped.to_string()
                    }
                } else {
                    lowered
                }
            })
            .collect::<Vec<_>>()
            .join(".");
    }

    raw.to_ascii_lowercase()
}

/// 整理命令输出中的错误文本，生成单行可展示消息。
pub(super) fn normalize_tool_error_message(message: &str) -> Option<String> {
    let normalized = message
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .collect::<Vec<_>>()
        .join(" | ");
    (!normalized.is_empty()).then_some(normalized)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn format_download_sizes_and_messages_render_expected_units() {
        assert_eq!(format_download_size(512 * 1024), "512 KB");
        assert_eq!(format_download_size(2 * 1024 * 1024), "2.00 MB");
        assert_eq!(format_download_size(25 * 1024 * 1024), "25.0 MB");

        assert!(format_download_connected_message("yt-dlp", Some(10 * 1024 * 1024)).contains("10.0 MB"));
        assert!(!format_download_connected_message("yt-dlp", None).contains("("));

        assert!(format_download_progress_message("ffmpeg", 5 * 1024 * 1024, Some(20 * 1024 * 1024)).contains("5.00 MB / 20.0 MB"));
        assert!(format_download_progress_message("ffmpeg", 5 * 1024 * 1024, None).contains("已下载 5.00 MB"));

        assert!(format_download_waiting_message("yt-dlp", Some(1024 * 1024)).contains("1.00 MB"));
    }

    #[test]
    fn release_url_mirror_channel_and_ffmpeg_version_helpers() {
        assert_eq!(
            build_ffmpeg_release_download_url("v7.1.1"),
            "https://github.com/GyanD/codexffmpeg/releases/download/7.1.1/ffmpeg-7.1.1-essentials_build.zip"
        );
        assert_eq!(
            describe_download_source("https://gh-proxy.org/https://github.com/a/b"),
            "gh-proxy.org"
        );
        assert_eq!(tool_update_mirror_prefix(Some("cloudflare")), Some("https://gh-proxy.org/"));
        assert_eq!(tool_update_mirror_prefix(Some("cloudflare_v4")), Some("https://v4.gh-proxy.org/"));
        assert_eq!(tool_update_mirror_prefix(Some("cloudflare_v6")), Some("https://v6.gh-proxy.org/"));
        assert_eq!(tool_update_mirror_prefix(Some("direct")), None);

        assert_eq!(normalize_update_channel("yt-dlp", Some("nightly")), "nightly");
        assert_eq!(normalize_update_channel("yt-dlp", Some("stable")), "stable");
        assert_eq!(normalize_update_channel("ffmpeg", Some("nightly")), "stable");

        assert_eq!(
            extract_ffmpeg_installed_version("ffmpeg version 7.1-essentials_build-www.gyan.dev Copyright (c) 2000-2024"),
            Some("7.1-essentials_build-www.gyan.dev".to_string())
        );
        assert_eq!(extract_ffmpeg_installed_version("invalid output"), None);

        assert_eq!(
            normalize_tool_error_message("  line 1 \n\n  line 2  "),
            Some("line 1 | line 2".to_string())
        );
        assert_eq!(normalize_tool_error_message("   \n  "), None);
    }

    #[test]
    fn build_tool_update_proxy_endpoint_respects_mode_and_credentials() {
        let req = ToolUpdateRequest {
            tool: "yt-dlp".to_string(),
            channel: None,
            mirror: None,
            proxy_mode: Some("http".to_string()),
            proxy_address: Some("127.0.0.1".to_string()),
            proxy_port: Some("7890".to_string()),
            proxy_username: Some("user".to_string()),
            proxy_password: Some("pass".to_string()),
        };
        assert_eq!(
            build_tool_update_proxy_endpoint(&req).as_deref(),
            Some("http://user:pass@127.0.0.1:7890")
        );

        let no_proxy_req = ToolUpdateRequest {
            proxy_mode: Some("none".to_string()),
            ..req
        };
        assert_eq!(build_tool_update_proxy_endpoint(&no_proxy_req), None);
    }
}
