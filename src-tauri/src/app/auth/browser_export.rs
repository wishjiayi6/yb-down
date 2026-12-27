use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use reqwest::header::{HeaderMap, SET_COOKIE};
#[cfg(target_os = "windows")]
use rookie::common::enums::Cookie as RookieCookie;
use tokio::fs as tokio_fs;
use tokio::process::Command as TokioCommand;

use crate::app::models::{BiliAuthStatus, DownloadRequest};
use crate::app::runtime::{
    app_settings_file_path_sync, configure_background_command, normalize_proxy_mode,
    resolve_yt_dlp_command,
};
#[cfg(target_os = "windows")]
use crate::app::runtime::now_seconds;
use crate::app::{append_proxy_args, configure_yt_dlp_command, yb_root_dir};
use super::{
    build_proxy_only_download_request, build_youtube_cookie_header_from_file_async, BiliCookieInfo,
};

/// 把指定浏览器中的 B 站 Cookie 导出到目标文件。
pub(super) async fn export_browser_cookies(
    browser: &str,
    profile: Option<&str>,
    export_path: &Path,
) -> Result<(), String> {
    export_browser_cookies_for_url(browser, profile, export_path, "https://www.bilibili.com")
        .await
        .map(|_| ())
}

/// 把指定浏览器中的 YouTube Cookie 导出到目标文件。
pub(in crate::app) async fn export_youtube_browser_cookies(
    browser: &str,
    profile: Option<&str>,
    export_path: &Path,
) -> Result<BrowserCookieExportMethod, String> {
    export_browser_cookies_for_url(
        browser,
        profile,
        export_path,
        "https://www.youtube.com/watch?v=dQw4w9WgXcQ",
    )
    .await
}

/// 导出对应的数据或 Cookie 文件。
pub(in crate::app) async fn export_youtube_browser_cookies_with_logs(
    browser: &str,
    profile: Option<&str>,
    export_path: &Path,
) -> Result<Vec<String>, String> {
    let source = profile
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(|value| format!("{browser}:{value}"))
        .unwrap_or_else(|| browser.to_string());
    let method = export_youtube_browser_cookies(browser, profile, export_path).await?;
    let mut logs = Vec::new();

    match method {
        BrowserCookieExportMethod::YtDlp => {
            match build_youtube_cookie_header_from_file_async(export_path).await {
                Ok(_) => {
                    logs.push(format!("[Cookie导入] {source} 使用 yt-dlp 导入成功"));
                    Ok(logs)
                }
                Err(err) => {
                    logs.push(format!(
                        "[Cookie导入] {source} 使用 yt-dlp 导入成功，但未识别到有效登录 Cookie"
                    ));
                    if should_prefer_rookie_cookie_export(browser) {
                        logs.push(format!("[Cookie导入] {source} 已自动回退 rookie"));
                        try_export_browser_cookies_via_rookie(
                            browser,
                            export_path,
                            "https://www.youtube.com/watch?v=dQw4w9WgXcQ",
                        )
                        .await
                        .map_err(|rookie_err| {
                            format!("{err}；已尝试 rookie 回退但失败: {rookie_err}")
                        })?;
                        build_youtube_cookie_header_from_file_async(export_path)
                            .await
                            .map_err(|rookie_err| {
                                format!(
                                    "{err}；rookie 已导入但仍未识别到有效登录 Cookie: {rookie_err}"
                                )
                            })?;
                        logs.push(format!("[Cookie导入] {source} 使用 rookie 导入成功"));
                        Ok(logs)
                    } else {
                        Err(err)
                    }
                }
            }
        }
        BrowserCookieExportMethod::RookiePrimary => {
            build_youtube_cookie_header_from_file_async(export_path)
                .await
                .map_err(|err| {
                    format!(
                        "从 {source} 读取到了浏览器 Cookie，但未识别到有效的 YouTube 登录态: {err}"
                    )
                })?;
            logs.push(format!("[Cookie导入] {source} 已直接使用 rookie 导入成功"));
            Ok(logs)
        }
        BrowserCookieExportMethod::RookieFallback => {
            build_youtube_cookie_header_from_file_async(export_path)
                .await
                .map_err(|err| {
                    format!(
                        "yt-dlp 导出失败，已回退 rookie 读取 {source}，但仍未识别到有效的 YouTube 登录态: {err}"
                    )
                })?;
            logs.push(format!("[Cookie导入] {source} 使用 yt-dlp 导入失败"));
            logs.push(format!("[Cookie导入] {source} 已自动回退 rookie"));
            logs.push(format!("[Cookie导入] {source} 使用 rookie 导入成功"));
            Ok(logs)
        }
    }
}

/// 调用 `yt-dlp --cookies-from-browser`，为指定 URL 导出浏览器 Cookie。
///
/// 不同站点对 Cookie 的可见域不同，因此这里要求传入目标 URL，以便 `yt-dlp`
/// 导出与该站点最相关的 Cookie 集合。
pub(super) fn parse_persisted_proxy_request_from_settings_json(content: &str) -> DownloadRequest {
    let Ok(value) = serde_json::from_str::<serde_json::Value>(content) else {
        return build_proxy_only_download_request(None, None, None, None, None);
    };
    let get_str = |key: &str| {
        value
            .get(key)
            .and_then(serde_json::Value::as_str)
            .map(str::trim)
            .filter(|v| !v.is_empty())
            .map(str::to_string)
    };
    let mode = get_str("proxyMode");
    match normalize_proxy_mode(mode.as_deref()) {
        Some("http") | Some("https") => build_proxy_only_download_request(
            mode,
            get_str("httpsProxyAddress").or_else(|| get_str("proxyAddress")),
            get_str("httpsProxyPort").or_else(|| get_str("proxyPort")),
            get_str("httpsProxyUsername").or_else(|| get_str("proxyUsername")),
            get_str("httpsProxyPassword").or_else(|| get_str("proxyPassword")),
        ),
        Some("socket") => build_proxy_only_download_request(
            Some("socket".to_string()),
            get_str("socketProxyAddress").or_else(|| get_str("proxyAddress")),
            get_str("socketProxyPort").or_else(|| get_str("proxyPort")),
            get_str("socketProxyUsername").or_else(|| get_str("proxyUsername")),
            get_str("socketProxyPassword").or_else(|| get_str("proxyPassword")),
        ),
        Some("none") => build_proxy_only_download_request(
            Some("none".to_string()),
            None,
            None,
            None,
            None,
        ),
        _ => build_proxy_only_download_request(mode, None, None, None, None),
    }
}

/// 从已持久化的 settings.json 中读取代理设置，供浏览器 Cookie 导出时传给 yt-dlp。
pub(super) async fn load_persisted_proxy_request_for_cookie_export() -> DownloadRequest {
    if let Ok(settings_path) = app_settings_file_path_sync() {
        if let Ok(content) = tokio_fs::read_to_string(&settings_path).await {
            return parse_persisted_proxy_request_from_settings_json(&content);
        }
    }
    build_proxy_only_download_request(None, None, None, None, None)
}

pub(super) async fn export_browser_cookies_for_url(
    browser: &str,
    profile: Option<&str>,
    export_path: &Path,
    url: &str,
) -> Result<BrowserCookieExportMethod, String> {
    let mut errors = Vec::new();
    let mut rookie_attempted = false;
    for browser_spec in browser_cookie_export_specs(browser, profile) {
        match export_browser_cookies_once(
            browser,
            &browser_spec,
            export_path,
            url,
            &mut rookie_attempted,
        )
        .await
        {
            Ok(method) => return Ok(method),
            Err(err) => errors.push(err),
        }
    }
    let last_error = Some(select_browser_cookie_export_error(browser, errors));

    Err(last_error.unwrap_or_else(|| format!("导出 {browser} 浏览器 Cookie 失败")))
}

/// 生成浏览器 Cookie 导出时要依次尝试的浏览器规格列表。
///
/// 如果用户显式提供了 profile，则只尝试该 profile；否则对于 Chromium 系浏览器
/// 会自动扩展多个常见 profile 名称，提升导出成功率。
pub(super) fn browser_cookie_export_specs(browser: &str, profile: Option<&str>) -> Vec<String> {
    let browser = browser.trim();
    let profile = profile.map(str::trim).filter(|value| !value.is_empty());
    if let Some(profile) = profile {
        return vec![format!("{browser}:{profile}")];
    }

    let mut specs = vec![browser.to_string()];
    if matches!(
        browser.to_ascii_lowercase().as_str(),
        "chrome" | "chromium" | "edge" | "msedge"
    ) {
        for profile in existing_chromium_cookie_profiles(browser) {
            specs.push(format!("{browser}:{profile}"));
        }
    }
    specs
}

/// 判断 Chromium 系浏览器 profile 目录中是否存在 Cookie 数据库文件。
///
/// Windows 新版 Chromium 通常放在 `<profile>/Network/Cookies`，macOS/Linux 通常放在 `<profile>/Cookies`。
pub(super) fn chromium_profile_has_cookies_file(profile_dir: &Path) -> bool {
    profile_dir.join("Network").join("Cookies").is_file()
        || profile_dir.join("Cookies").is_file()
}

/// 在指定的 Chromium `User Data` 目录中枚举存在 Cookie 数据库的 profile 列表。
pub(super) fn existing_chromium_cookie_profiles_in_dir(user_data_dir: &Path) -> Vec<String> {
    let mut profiles = Vec::new();
    for profile in [
        "Default",
        "Profile 1",
        "Profile 2",
        "Profile 3",
        "Profile 4",
    ] {
        if chromium_profile_has_cookies_file(&user_data_dir.join(profile)) {
            profiles.push(profile.to_string());
        }
    }
    profiles
}

/// 枚举当前机器上 Chromium 系浏览器可能存在 Cookie 数据库的 profile 列表。
pub(super) fn existing_chromium_cookie_profiles(browser: &str) -> Vec<String> {
    let Some(user_data_dir) = chromium_user_data_dir(browser) else {
        return Vec::new();
    };
    existing_chromium_cookie_profiles_in_dir(&user_data_dir)
}

/// 返回 Windows 下 Chromium 系浏览器的用户数据目录。
#[cfg(target_os = "windows")]
/// 处理 `chromium_user_data_dir` 的相关逻辑。
pub(super) fn chromium_user_data_dir(browser: &str) -> Option<PathBuf> {
    let local_app_data = std::env::var_os("LOCALAPPDATA").map(PathBuf::from)?;
    match browser.to_ascii_lowercase().as_str() {
        "chrome" | "chromium" => Some(
            local_app_data
                .join("Google")
                .join("Chrome")
                .join("User Data"),
        ),
        "edge" | "msedge" => Some(
            local_app_data
                .join("Microsoft")
                .join("Edge")
                .join("User Data"),
        ),
        _ => None,
    }
}

/// 返回 macOS 下 Chromium 系浏览器的用户数据目录。
#[cfg(target_os = "macos")]
pub(super) fn chromium_user_data_dir(browser: &str) -> Option<PathBuf> {
    let app_support = dirs::data_dir()?;
    match browser.to_ascii_lowercase().as_str() {
        "chrome" | "chromium" => Some(app_support.join("Google").join("Chrome")),
        "edge" | "msedge" => Some(app_support.join("Microsoft Edge")),
        "brave" => Some(app_support.join("BraveSoftware").join("Brave-Browser")),
        "vivaldi" => Some(app_support.join("Vivaldi")),
        _ => None,
    }
}

/// 其他平台下返回空值，占位表示不支持自动探测 Chromium 用户目录。
#[cfg(all(not(target_os = "windows"), not(target_os = "macos")))]
/// 处理 `chromium_user_data_dir` 的相关逻辑。
pub(super) fn chromium_user_data_dir(_browser: &str) -> Option<PathBuf> {
    None
}

/// 对单个浏览器规格执行一次 Cookie 导出尝试。
///
/// 该方法真正负责启动 `yt-dlp` 导出 Cookie，并在完成后校验导出文件是否存在且非空。
pub(super) async fn export_browser_cookies_once(
    browser: &str,
    browser_spec: &str,
    export_path: &Path,
    url: &str,
    rookie_attempted: &mut bool,
) -> Result<BrowserCookieExportMethod, String> {
    ensure_app_state_dir().await?;
    if let Some(parent) = export_path.parent() {
        tokio_fs::create_dir_all(parent)
            .await
            .map_err(|err| format!("创建 Cookie 导出目录失败: {err}"))?;
    }
    let _ = tokio_fs::remove_file(export_path).await;

    let mut rookie_error = None;
    let has_explicit_profile = browser_spec.contains(':');
    if !*rookie_attempted && !has_explicit_profile && should_prefer_rookie_cookie_export(browser) {
        *rookie_attempted = true;
        match try_export_browser_cookies_via_rookie(browser, export_path, url).await {
            Ok(()) => return Ok(BrowserCookieExportMethod::RookiePrimary),
            Err(err) => rookie_error = Some(err),
        }
    }
    let mut proxy_request = load_persisted_proxy_request_for_cookie_export().await;
    proxy_request.url = url.to_string();
    let mut command = Command::new(resolve_yt_dlp_command());
    configure_background_command(&mut command);
    configure_yt_dlp_command(&mut command);
    append_proxy_args(&mut command, &proxy_request, "--proxy");
    command
        .args([
            "--ignore-config",
            "--skip-download",
            "--no-playlist",
            "--no-warnings",
            "--ignore-no-formats-error",
            "--cookies-from-browser",
            &browser_spec,
        ])
        .args(["--cookies", &export_path.to_string_lossy()])
        .arg(url);

    let mut tokio_cmd = TokioCommand::from(command);
    tokio_cmd.kill_on_drop(true);
    let output = tokio::time::timeout(Duration::from_secs(45), tokio_cmd.output())
        .await
        .map_err(|_| {
            format!(
                "导出 {browser} 浏览器 Cookie 超时（45 秒），请检查网络连接/代理设置或先关闭浏览器后重试"
            )
        })?
        .map_err(|err| format!("导出 {browser} 浏览器 Cookie 失败: {err}"))?;

    let exported_file_exists = tokio_fs::try_exists(export_path)
        .await
        .map_err(|err| format!("检查导出的浏览器 Cookie 文件失败: {err}"))?;
    let exported_file_len = if exported_file_exists {
        tokio_fs::metadata(export_path)
            .await
            .map_err(|err| format!("检查导出的浏览器 Cookie 文件失败: {err}"))?
            .len()
    } else {
        0
    };

    if !output.status.success() && exported_file_len == 0 {
        let raw_stderr = String::from_utf8_lossy(&output.stderr);
        let raw_stdout = String::from_utf8_lossy(&output.stdout);
        if !*rookie_attempted
            && should_try_rookie_after_yt_dlp_failure(browser, &raw_stderr, &raw_stdout)
        {
            *rookie_attempted = true;
            match try_export_browser_cookies_via_rookie(browser, export_path, url).await {
                Ok(()) => return Ok(BrowserCookieExportMethod::RookieFallback),
                Err(err) => rookie_error = Some(err),
            }
        }
        let stderr =
            summarize_cookie_export_command_output(&String::from_utf8_lossy(&output.stderr));
        let stdout =
            summarize_cookie_export_command_output(&String::from_utf8_lossy(&output.stdout));
        let detail = if !stderr.is_empty() { stderr } else { stdout };
        let detail = match (detail.is_empty(), rookie_error) {
            (true, Some(rookie_err)) => {
                format!("yt-dlp 导出失败；rookie 回退也失败: {rookie_err}")
            }
            (false, Some(rookie_err)) => {
                format!("{detail}；已尝试 rookie 回退但失败: {rookie_err}")
            }
            _ => detail,
        };
        return Err(if detail.is_empty() {
            format!("导出 {browser} 浏览器 Cookie 失败")
        } else {
            format!("导出 {browser} 浏览器 Cookie 失败: {detail}")
        });
    }

    if !exported_file_exists {
        return Err(match rookie_error {
            Some(err) => format!(
                "导出 {browser} 浏览器 Cookie 失败: rookie 预取失败，yt-dlp 也未生成 cookies.txt 文件: {err}"
            ),
            None => format!("导出 {browser} 浏览器 Cookie 失败: 未生成 cookies.txt 文件"),
        });
    }

    if exported_file_len == 0 {
        return Err(match rookie_error {
            Some(err) => format!(
                "导出 {browser} 浏览器 Cookie 失败: rookie 预取失败，yt-dlp 生成的 cookies.txt 为空: {err}"
            ),
            None => format!("导出 {browser} 浏览器 Cookie 失败: 生成的 cookies.txt 为空"),
        });
    }

    Ok(BrowserCookieExportMethod::YtDlp)
}

/// 对 `yt-dlp` 浏览器 Cookie 导出输出做去重和摘要化处理。
///
/// 主要用于把冗长、重复的 stderr/stdout 压缩成更适合直接展示给用户的错误提示。
#[cfg(target_os = "windows")]
/// 判断是否应执行tryrookiepyCookieexport。
pub(super) fn should_try_rookiepy_cookie_export(browser: &str, stderr: &str, stdout: &str) -> bool {
    let browser = browser.trim().to_ascii_lowercase();
    if matches!(browser.as_str(), "firefox" | "librewolf") {
        return true;
    }
    if matches!(
        browser.as_str(),
        "chrome" | "chromium" | "edge" | "msedge" | "brave" | "vivaldi"
    ) {
        let combined = format!("{stderr}\n{stdout}").to_ascii_lowercase();
        return combined.contains("could not copy chrome cookie database")
            || combined.contains("failed to decrypt with dpapi")
            || combined.contains("decrypt_encrypted_value failed")
            || combined.contains("app-bound")
            || combined.contains("failed to decrypt");
    }
    false
}

#[cfg(not(target_os = "windows"))]
#[allow(dead_code)]
/// 判断是否应执行tryrookiepyCookieexport。
pub(super) fn should_try_rookiepy_cookie_export(_browser: &str, _stderr: &str, _stdout: &str) -> bool {
    false
}

#[cfg(target_os = "windows")]
/// 判断是否应执行forcerookieCookieexport。
pub(super) fn should_force_rookie_cookie_export(browser: &str) -> bool {
    matches!(
        browser.trim().to_ascii_lowercase().as_str(),
        "chrome" | "chromium" | "edge" | "msedge" | "firefox" | "librewolf" | "brave" | "vivaldi"
    )
}

#[cfg(not(target_os = "windows"))]
#[allow(dead_code)]
/// 判断是否应执行forcerookieCookieexport。
pub(super) fn should_force_rookie_cookie_export(_browser: &str) -> bool {
    false
}

#[cfg(target_os = "windows")]
/// 判断是否应执行preferrookieCookieexport。
pub(super) fn should_prefer_rookie_cookie_export(browser: &str) -> bool {
    matches!(
        browser.trim().to_ascii_lowercase().as_str(),
        "chrome" | "chromium" | "edge" | "msedge" | "brave" | "vivaldi"
    )
}

#[cfg(not(target_os = "windows"))]
/// 判断是否应执行preferrookieCookieexport。
pub(super) fn should_prefer_rookie_cookie_export(_browser: &str) -> bool {
    false
}

#[cfg(target_os = "windows")]
/// 判断是否应执行tryrookieafteryt-dlpfailure。
pub(super) fn should_try_rookie_after_yt_dlp_failure(browser: &str, stderr: &str, stdout: &str) -> bool {
    should_force_rookie_cookie_export(browser)
        || should_try_rookiepy_cookie_export(browser, stderr, stdout)
}

#[cfg(not(target_os = "windows"))]
/// 判断是否应执行tryrookieafteryt-dlpfailure。
pub(super) fn should_try_rookie_after_yt_dlp_failure(_browser: &str, _stderr: &str, _stdout: &str) -> bool {
    false
}

#[cfg(target_os = "windows")]
/// 处理 `try_export_browser_cookies_via_rookie` 的相关逻辑。
pub(super) async fn try_export_browser_cookies_via_rookie(
    browser: &str,
    export_path: &Path,
    url: &str,
) -> Result<(), String> {
    let domains =
        rookie_domains_for_url(url).ok_or_else(|| format!("rookie 暂不支持该站点导出: {url}"))?;
    let browser_name = match browser.trim().to_ascii_lowercase().as_str() {
        "msedge" => "edge".to_string(),
        _ => browser.trim().to_string(),
    };
    let export_path = export_path.to_path_buf();
    let domains = domains.into_iter().map(str::to_string).collect::<Vec<_>>();
    tauri::async_runtime::spawn_blocking(move || {
        export_browser_cookies_via_rookie_blocking(&browser_name, &domains, &export_path)
    })
    .await
    .map_err(|err| format!("等待 rookie Cookie 导出任务失败: {err}"))?
}

#[cfg(not(target_os = "windows"))]
/// 处理 `try_export_browser_cookies_via_rookie` 的相关逻辑。
pub(super) async fn try_export_browser_cookies_via_rookie(
    _browser: &str,
    _export_path: &Path,
    _url: &str,
) -> Result<(), String> {
    Err("rookie only supported on Windows in this path".to_string())
}

#[cfg(target_os = "windows")]
/// 处理 `rookie_domains_for_url` 的相关逻辑。
pub(super) fn rookie_domains_for_url(url: &str) -> Option<Vec<&'static str>> {
    let lower = url.to_ascii_lowercase();
    if lower.contains("youtube.com") || lower.contains("google.com") {
        return Some(vec![".youtube.com", ".google.com"]);
    }
    if lower.contains("bilibili.com") {
        return Some(vec![".bilibili.com"]);
    }
    None
}

#[cfg(target_os = "windows")]
/// 导出对应的数据或 Cookie 文件。
pub(super) fn export_browser_cookies_via_rookie_blocking(
    browser: &str,
    domains: &[String],
    export_path: &Path,
) -> Result<(), String> {
    let cookies = load_browser_cookies_via_rookie(browser, domains)?;
    if cookies.is_empty() {
        return Err("rookie 未返回任何 Cookie".to_string());
    }

    let content = build_netscape_cookie_file_from_rookie(&cookies)?;
    if let Some(parent) = export_path.parent() {
        std::fs::create_dir_all(parent)
            .map_err(|err| format!("创建 Cookie 导出目录失败: {err}"))?;
    }
    let temp_path = export_path.with_extension(format!("txt.{}.tmp", uuid::Uuid::new_v4()));
    std::fs::write(&temp_path, content)
        .map_err(|err| format!("写入 cookies.txt 临时文件失败: {err}"))?;
    if let Err(err) = std::fs::rename(&temp_path, export_path) {
        let _ = std::fs::remove_file(&temp_path);
        return Err(format!("替换 cookies.txt 文件失败: {err}"));
    }

    let file_len = std::fs::metadata(export_path)
        .map_err(|err| format!("检查 rookie 导出文件失败: {err}"))?
        .len();
    if file_len == 0 {
        return Err("rookie 生成的 cookies.txt 为空".to_string());
    }

    Ok(())
}

#[cfg(target_os = "windows")]
/// 加载对应的数据或状态。
pub(super) fn load_browser_cookies_via_rookie(
    browser: &str,
    domains: &[String],
) -> Result<Vec<RookieCookie>, String> {
    let domain_filter = Some(domains.to_vec());
    let result = match browser {
        "edge" => rookie::edge(domain_filter),
        "chrome" => rookie::chrome(domain_filter),
        "brave" => rookie::brave(domain_filter),
        "vivaldi" => rookie::vivaldi(domain_filter),
        "firefox" => rookie::firefox(domain_filter),
        "librewolf" => rookie::librewolf(domain_filter),
        other => return Err(format!("rookie 暂不支持浏览器 {other}")),
    };
    result.map_err(|err| format!("rookie 导出失败: {err}"))
}

#[cfg(target_os = "windows")]
/// 构建netscapeCookie文件fromrookie。
pub(super) fn build_netscape_cookie_file_from_rookie(cookies: &[RookieCookie]) -> Result<String, String> {
    let mut lines = Vec::with_capacity(cookies.len() + 3);
    lines.push("# Netscape HTTP Cookie File".to_string());
    lines.push("# Generated by rookie".to_string());
    lines.push(String::new());

    let now = now_seconds();
    let sanitize_field = |raw: &str| {
        raw.chars()
            .filter(|ch| !matches!(ch, '\r' | '\n' | '\t'))
            .collect::<String>()
    };

    let mut count = 0usize;
    for cookie in cookies {
        let domain = sanitize_field(cookie.domain.trim());
        let name = sanitize_field(cookie.name.trim());
        if domain.is_empty() || name.is_empty() {
            continue;
        }

        let expires = cookie.expires.unwrap_or(0);
        if expires > 0 && expires < now {
            continue;
        }

        let include_subdomains = if domain.starts_with('.') {
            "TRUE"
        } else {
            "FALSE"
        };
        let path = sanitize_field(if cookie.path.is_empty() {
            "/"
        } else {
            cookie.path.as_str()
        });
        let value = sanitize_field(&cookie.value);
        let secure = if cookie.secure { "TRUE" } else { "FALSE" };
        lines.push(format!(
            "{domain}\t{include_subdomains}\t{path}\t{secure}\t{expires}\t{name}\t{value}"
        ));
        count += 1;
    }

    if count == 0 {
        return Err("rookie 返回的 Cookie 集合为空".to_string());
    }

    Ok(format!("{}\n", lines.join("\n")))
}

/// 处理 `summarize_cookie_export_command_output` 的相关逻辑。
pub(super) fn summarize_cookie_export_command_output(output: &str) -> String {
    let mut unique_lines = Vec::<String>::new();
    for line in output
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
    {
        if !unique_lines.iter().any(|existing| existing == line) {
            unique_lines.push(line.to_string());
        }
    }

    let summary = unique_lines.join(" ");
    if summary.is_empty() {
        return summary;
    }

    let lower = summary.to_ascii_lowercase();
    if lower.contains("could not copy chrome cookie database") {
        return "yt-dlp 无法复制 Chrome/Edge 的 Cookie 数据库。请先完全关闭 Chrome/Edge 及其后台进程后重试；如果仍失败，请改用 Firefox、应用内 YouTube 登录窗口同步 Cookie，或手动导入 cookies.txt。".to_string();
    }
    if lower.contains("failed to decrypt with dpapi") {
        return "yt-dlp 无法解密当前 Windows 环境下的 Chrome/Edge Cookie，通常是浏览器已使用 v20 / App-Bound Encryption。若 Chrome 仍可导出，通常说明 Chrome 还是旧版 v10 Cookie。请改用 Firefox、应用内 YouTube 登录窗口同步 Cookie，或手动导入 cookies.txt。".to_string();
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

    summary
}

/// 选中选择浏览器Cookieexporterror。
pub(super) fn select_browser_cookie_export_error(browser: &str, errors: Vec<String>) -> String {
    if errors.is_empty() {
        return format!("导出 {browser} 浏览器 Cookie 失败");
    }

    for error in &errors {
        let normalized = error.to_ascii_lowercase();
        if normalized.contains("could not copy chrome cookie database")
            || normalized.contains("无法复制 chrome/edge 的 cookie 数据库")
        {
            return error.clone();
        }
    }

    for error in &errors {
        let normalized = error.to_ascii_lowercase();
        if normalized.contains("failed to decrypt with dpapi")
            || normalized.contains("无法解密当前 windows 环境下的 chrome/edge cookie")
            || normalized.contains("无法读取 macos 钥匙串中的浏览器 cookie 密钥")
            || normalized.contains("macos 阻止了读取 safari cookie")
            || normalized.contains("keychain")
            || normalized.contains("safe storage")
        {
            return error.clone();
        }
    }

    errors
        .last()
        .cloned()
        .unwrap_or_else(|| format!("导出 {browser} 浏览器 Cookie 失败"))
}

/// 从响应头中提取原始的 `Set-Cookie` 字符串列表。
pub(super) fn extract_set_cookies(headers: &HeaderMap) -> Vec<String> {
    headers
        .get_all(SET_COOKIE)
        .iter()
        .filter_map(|value| value.to_str().ok().map(ToString::to_string))
        .collect()
}

/// 从 B 站登录跳转 URL 的查询参数中提取 Cookie。
///
/// 某些登录流程不会通过标准 `Set-Cookie` 下发，而是把关键 Cookie 放进跳转地址里；
/// 这里负责把这些参数重组为标准 Cookie 行。
pub(super) fn extract_login_url_cookies(login_url: Option<&str>) -> Vec<String> {
    let Some(login_url) = login_url.map(str::trim).filter(|value| !value.is_empty()) else {
        return Vec::new();
    };

    let url = match reqwest::Url::parse(login_url) {
        Ok(url) => url,
        Err(_) => return Vec::new(),
    };
    let mut expires = default_cookie_expiry();
    let mut parsed_pairs = Vec::new();
    for (key, value) in url.query_pairs() {
        let name = key.trim();
        let cookie_value = value.trim();
        if name.eq_ignore_ascii_case("Expires") {
            if let Ok(parsed) = cookie_value.parse::<u64>() {
                expires = parsed;
            }
            continue;
        }
        if !matches!(
            name,
            "DedeUserID" | "DedeUserID__ckMd5" | "SESSDATA" | "bili_jct" | "sid"
        ) || cookie_value.is_empty()
        {
            continue;
        }
        parsed_pairs.push((name.to_string(), cookie_value.to_string()));
    }

    let mut cookies = Vec::with_capacity(parsed_pairs.len());
    for (name, cookie_value) in parsed_pairs {
        let mut line =
            format!("{name}={cookie_value}; Domain=.bilibili.com; Path=/; Expires={expires}");
        if name == "SESSDATA" {
            line.push_str("; HttpOnly; Secure");
        }
        cookies.push(line);
    }

    cookies
}

/// 从接口返回的结构化 Cookie 元数据中提取 B 站 Cookie。
pub(super) fn extract_cookie_info_cookies(cookie_info: Option<&BiliCookieInfo>) -> Vec<String> {
    let Some(cookie_info) = cookie_info else {
        return Vec::new();
    };

    cookie_info
        .cookies
        .iter()
        .filter_map(|cookie| {
            let name = cookie.name.as_deref()?.trim();
            let value = cookie.value.as_deref()?.trim();
            if name.is_empty() || value.is_empty() {
                return None;
            }

            let expires = cookie.expires.unwrap_or_else(default_cookie_expiry);
            let mut line =
                format!("{name}={value}; Domain=.bilibili.com; Path=/; Expires={expires}");
            if cookie.http_only.unwrap_or(0) > 0 {
                line.push_str("; HttpOnly");
            }
            if cookie.secure.unwrap_or(0) > 0 {
                line.push_str("; Secure");
            }
            Some(line)
        })
        .collect()
}

/// 表示一条持久化 Cookie 的结构化数据。
pub(super) struct StoredCookie {
    pub(super) domain: String,
    pub(super) path: String,
    pub(super) secure: bool,
    pub(super) expires: u64,
    pub(super) name: String,
    pub(super) value: String,
}

/// 把一行 `Set-Cookie` 文本解析为内部使用的结构化 Cookie。
pub(super) fn parse_set_cookie_line(line: &str) -> Option<StoredCookie> {
    let cleaned = line.replace(['\r', '\n', '\t'], "");
    let mut parts = cleaned.split(';');
    let first = parts.next()?.trim();
    let (name, value) = first.split_once('=')?;
    let name = name.trim();
    if name.is_empty() {
        return None;
    }
    let mut domain = String::from(".bilibili.com");
    let mut path = "/".to_string();
    let mut secure = false;
    let mut expires = default_cookie_expiry();

    for part in parts {
        let trimmed = part.trim();
        let lower = trimmed.to_ascii_lowercase();
        if lower.starts_with("domain=") {
            if let Some((_, found_domain)) = trimmed.split_once('=') {
                let d = found_domain.trim();
                if !d.is_empty() {
                    domain = d.to_string();
                }
            }
        } else if lower.starts_with("path=") {
            if let Some((_, found_path)) = trimmed.split_once('=') {
                let p = found_path.trim();
                if !p.is_empty() {
                    path = p.to_string();
                }
            }
        } else if lower.starts_with("max-age=") {
            if let Some((_, raw_age)) = trimmed.split_once('=') {
                if let Ok(age) = raw_age.trim().parse::<i64>() {
                    if age <= 0 {
                        expires = 0;
                    } else {
                        expires = crate::app::runtime::now_seconds().saturating_add(age as u64);
                    }
                }
            }
        } else if lower.starts_with("expires=") {
            if let Some((_, raw_exp)) = trimmed.split_once('=') {
                if let Ok(dt) = chrono::DateTime::parse_from_rfc2822(raw_exp.trim()) {
                    expires = dt.timestamp().max(0) as u64;
                }
            }
        } else if lower == "secure" {
            secure = true;
        }
    }

    Some(StoredCookie {
        domain,
        path,
        secure,
        expires,
        name: name.to_string(),
        value: value.trim().to_string(),
    })
}

/// 生成默认的 Cookie 过期时间。
///
/// 当接口没有提供明确过期时间时，统一回退到“当前时间 + 180 天”。
pub(super) fn default_cookie_expiry() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_else(|_| Duration::from_secs(0))
        .as_secs()
        + 60 * 60 * 24 * 180
}

/// 从本地状态文件中读取缓存的 B 站登录状态。
pub(super) async fn load_bili_auth_status() -> Result<BiliAuthStatus, String> {
    let content = tokio_fs::read_to_string(bili_auth_state_path())
        .await
        .map_err(|err| format!("读取 B 站登录状态失败: {err}"))?;
    serde_json::from_str::<BiliAuthStatus>(&content)
        .map_err(|err| format!("解析 B 站登录状态失败: {err}"))
}
/// 将 B 站登录状态缓存为本地 JSON 文件。
pub(super) async fn save_bili_auth_status(status: &BiliAuthStatus) -> Result<(), String> {
    ensure_app_state_dir().await?;
    let content = serde_json::to_string_pretty(status)
        .map_err(|err| format!("序列化 B 站登录状态失败: {err}"))?;
    tokio_fs::write(bili_auth_state_path(), content)
        .await
        .map_err(|err| format!("保存 B 站登录状态失败: {err}"))
}
/// 返回应用托管的 B 站 Cookie 文件路径。
pub(in crate::app) fn bili_cookie_path() -> PathBuf {
    app_state_dir().join(String::from("bilibili.cookies.txt"))
}

/// 返回应用托管的 B 站登录状态文件路径。
pub(super) fn bili_auth_state_path() -> PathBuf {
    app_state_dir().join(String::from("bilibili-auth.json"))
}

/// 确保应用用于保存认证状态的私有目录已经存在。
pub(super) async fn ensure_app_state_dir() -> Result<(), String> {
    tokio_fs::create_dir_all(app_state_dir())
        .await
        .map_err(|err| format!("创建应用状态目录失败: {err}"))
}
/// 返回应用保存认证状态文件的私有目录路径。
///
/// 固定使用 `%LOCALAPPDATA%\\yb-down\\cookies`。
pub(in crate::app) fn app_state_dir() -> PathBuf {
    yb_root_dir()
        .unwrap_or_else(|_| PathBuf::from(".").join("yb-down"))
        .join("cookies")
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(in crate::app) enum BrowserCookieExportMethod {
    YtDlp,
    RookiePrimary,
    RookieFallback,
}

impl BrowserCookieExportMethod {
    /// 处理 YouTube 相关逻辑。
    pub(super) fn youtube_status_hint(self) -> &'static str {
        match self {
            Self::YtDlp => "已通过 yt-dlp 获取浏览器 Cookie",
            Self::RookiePrimary => "已通过 rookie 获取浏览器 Cookie",
            Self::RookieFallback => "yt-dlp 获取失败，已通过 rookie 获取浏览器 Cookie",
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn make_temp_dir(prefix: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "{prefix}-{}-{}",
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map(|d| d.as_nanos())
                .unwrap_or(0)
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("create temp dir");
        dir
    }

    #[test]
    fn chromium_profile_discovery_supports_windows_and_macos_layouts() {
        let root = make_temp_dir("yb-down-cookie-profiles");
        let default_win = root.join("Default").join("Network");
        std::fs::create_dir_all(&default_win).unwrap();
        std::fs::write(default_win.join("Cookies"), b"sqlite").unwrap();

        let profile1_mac = root.join("Profile 1");
        std::fs::create_dir_all(&profile1_mac).unwrap();
        std::fs::write(profile1_mac.join("Cookies"), b"sqlite").unwrap();

        let profile2_empty = root.join("Profile 2");
        std::fs::create_dir_all(&profile2_empty).unwrap();

        assert!(chromium_profile_has_cookies_file(&root.join("Default")));
        assert!(chromium_profile_has_cookies_file(&root.join("Profile 1")));
        assert!(!chromium_profile_has_cookies_file(&root.join("Profile 2")));
        assert_eq!(
            existing_chromium_cookie_profiles_in_dir(&root),
            vec!["Default".to_string(), "Profile 1".to_string()]
        );

        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn browser_cookie_export_specs_respects_explicit_profile_and_browser_type() {
        assert_eq!(
            browser_cookie_export_specs("chrome", Some("Profile 1")),
            vec!["chrome:Profile 1".to_string()]
        );
        assert_eq!(
            browser_cookie_export_specs("firefox", None),
            vec!["firefox".to_string()]
        );
    }

    #[test]
    fn parse_persisted_proxy_request_from_settings_json_reads_https_socket_and_legacy_keys() {
        let https_req = parse_persisted_proxy_request_from_settings_json(
            r#"{"proxyMode":"https","httpsProxyAddress":"127.0.0.1","httpsProxyPort":"7890","httpsProxyUsername":"u","httpsProxyPassword":"p"}"#,
        );
        assert_eq!(https_req.proxy_mode.as_deref(), Some("https"));
        assert_eq!(https_req.proxy_address.as_deref(), Some("127.0.0.1"));
        assert_eq!(https_req.proxy_port.as_deref(), Some("7890"));
        assert_eq!(https_req.proxy_username.as_deref(), Some("u"));
        assert_eq!(https_req.proxy_password.as_deref(), Some("p"));

        let socket_req = parse_persisted_proxy_request_from_settings_json(
            r#"{"proxyMode":"socket","socketProxyAddress":"127.0.0.1","socketProxyPort":"1080"}"#,
        );
        assert_eq!(socket_req.proxy_mode.as_deref(), Some("socket"));
        assert_eq!(socket_req.proxy_address.as_deref(), Some("127.0.0.1"));
        assert_eq!(socket_req.proxy_port.as_deref(), Some("1080"));

        let none_req = parse_persisted_proxy_request_from_settings_json(
            r#"{"proxyMode":"none","httpsProxyAddress":"127.0.0.1","httpsProxyPort":"7890"}"#,
        );
        assert_eq!(none_req.proxy_mode.as_deref(), Some("none"));
        assert_eq!(none_req.proxy_address, None);

        let legacy_req = parse_persisted_proxy_request_from_settings_json(
            r#"{"proxyMode":"http","proxyAddress":"10.0.0.2","proxyPort":"8080"}"#,
        );
        assert_eq!(legacy_req.proxy_mode.as_deref(), Some("http"));
        assert_eq!(legacy_req.proxy_address.as_deref(), Some("10.0.0.2"));
        assert_eq!(legacy_req.proxy_port.as_deref(), Some("8080"));
    }

    #[test]
    fn summarize_and_select_cookie_export_error_handle_windows_and_macos() {
        let db_lock = summarize_cookie_export_command_output(
            "ERROR: Could not copy Chrome cookie database",
        );
        assert!(db_lock.contains("完全关闭"));

        let dpapi = summarize_cookie_export_command_output(
            "ERROR: Failed to decrypt with DPAPI",
        );
        assert!(dpapi.contains("Windows"));

        let keychain = summarize_cookie_export_command_output(
            "ERROR: could not find Chrome Safe Storage in keychain",
        );
        assert!(keychain.contains("钥匙串"));

        let safari = summarize_cookie_export_command_output(
            "PermissionError: [Errno 1] Operation not permitted: '/Users/a/Library/Cookies/Safari/Cookies.binarycookies'",
        );
        assert!(safari.contains("完全磁盘访问权限"));

        let chosen_lock = select_browser_cookie_export_error(
            "chrome",
            vec![db_lock.clone(), "generic trailing failure".to_string()],
        );
        assert_eq!(chosen_lock, db_lock);

        let chosen_keychain = select_browser_cookie_export_error(
            "chrome",
            vec![keychain.clone(), "generic trailing failure".to_string()],
        );
        assert_eq!(chosen_keychain, keychain);
    }

    #[test]
    fn extract_login_url_cookies_parses_bili_fields_and_expiry() {
        let cookies = extract_login_url_cookies(Some(
            "https://passport.biligame.com/x/passport-login/web/crossDomain?Expires=1800000000&SESSDATA=abc&bili_jct=xyz&DedeUserID=12345",
        ));
        assert!(cookies.iter().any(|line| line.starts_with("SESSDATA=abc;") && line.contains("HttpOnly; Secure")));
        assert!(cookies.iter().any(|line| line.starts_with("bili_jct=xyz;")));
        assert!(cookies.iter().any(|line| line.starts_with("DedeUserID=12345;")));
        assert!(cookies.iter().all(|line| line.contains("Expires=1800000000")));
    }
}
