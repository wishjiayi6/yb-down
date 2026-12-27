use std::time::Duration;

use serde::{Deserialize, Serialize};

use super::{YOUTUBE_WINDOW_HINT_PREFIX, YOUTUBE_WINDOW_ICON_SIZE};

/// 生成用于 YouTube 登录窗口的应用图标。
#[cfg_attr(not(target_os = "windows"), allow(dead_code))]
pub(in crate::app) fn youtube_window_icon() -> tauri::image::Image<'static> {
    let size = YOUTUBE_WINDOW_ICON_SIZE;
    let mut rgba = vec![0_u8; (size * size * 4) as usize];
    let radius = 14_i32;
    let red = [255_u8, 0, 51, 255];
    let white = [255_u8, 255, 255, 255];

    for y in 0..size {
        for x in 0..size {
            let xi = x as i32;
            let yi = y as i32;
            let edge_x = xi.min(size as i32 - 1 - xi);
            let edge_y = yi.min(size as i32 - 1 - yi);
            let rounded_corner = edge_x < radius
                && edge_y < radius
                && (edge_x - radius).pow(2) + (edge_y - radius).pow(2) > radius.pow(2);
            if !rounded_corner {
                let index = ((y * size + x) * 4) as usize;
                rgba[index..index + 4].copy_from_slice(&red);
            }
        }
    }

    for y in 21..44 {
        for x in 26..46 {
            let left = x as i32 - 26;
            let distance_from_center = (y as i32 - 32).abs();
            if left * 11 >= distance_from_center * 19 {
                let index = ((y * size + x) * 4) as usize;
                rgba[index..index + 4].copy_from_slice(&white);
            }
        }
    }

    tauri::image::Image::new_owned(rgba, size, size)
}

#[derive(Debug, Serialize, Deserialize, Clone)]
#[serde(rename_all = "camelCase")]
pub(in crate::app) struct ToolUpdateRequest {
    pub(super) tool: String,
    pub(super) channel: Option<String>,
    pub(super) mirror: Option<String>,
    #[serde(default)]
    pub(super) proxy_mode: Option<String>,
    #[serde(default)]
    pub(super) proxy_address: Option<String>,
    #[serde(default)]
    pub(super) proxy_port: Option<String>,
    #[serde(default)]
    pub(super) proxy_username: Option<String>,
    #[serde(default)]
    pub(super) proxy_password: Option<String>,
}

#[derive(Debug, Serialize, Deserialize, Clone)]
#[serde(rename_all = "camelCase")]
pub(in crate::app) struct RuntimeDownloadPreferencesRequest {
    pub(in crate::app) speed_limit: String,
    pub(in crate::app) max_concurrent_downloads: u32,
    #[serde(default = "default_true")]
    pub(in crate::app) write_history_enabled: bool,
}

#[derive(Debug, Serialize, Deserialize, Clone)]
#[serde(rename_all = "camelCase")]
pub(in crate::app) struct BiliFailedRetryConfigRequest {
    #[serde(default)]
    pub(in crate::app) enabled: bool,
    #[serde(default)]
    pub(in crate::app) error_types: Vec<String>,
    #[serde(default = "default_bili_failed_retry_count")]
    pub(in crate::app) retry_count: u32,
}

#[derive(Debug, Serialize, Deserialize, Clone)]
#[serde(rename_all = "camelCase")]
pub(in crate::app) struct YoutubeFailedRetryConfigRequest {
    #[serde(default)]
    pub(in crate::app) enabled: bool,
    #[serde(default)]
    pub(in crate::app) error_types: Vec<String>,
    #[serde(default = "default_youtube_failed_retry_count")]
    pub(in crate::app) retry_count: u32,
}

pub(super) fn default_true() -> bool {
    true
}

pub(super) fn default_bili_failed_retry_count() -> u32 {
    3
}

pub(super) fn default_youtube_failed_retry_count() -> u32 {
    3
}

#[derive(Debug, Serialize, Deserialize, Clone)]
#[serde(rename_all = "camelCase")]
pub(in crate::app) struct ExportYoutubeCookiesRequest {
    pub(in crate::app) browser: String,
    pub(in crate::app) profile: Option<String>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub(in crate::app) struct SystemProxyEndpoint {
    pub(super) address: String,
    pub(super) port: String,
}

/// 为抓取到的 YouTube 账号提示信息计算完整度分数。
pub(in crate::app) fn youtube_account_hint_score(
    hint: &(Option<String>, Option<String>, Option<String>),
) -> usize {
    let mut score = 0usize;
    if hint
        .0
        .as_ref()
        .is_some_and(|value| !value.trim().is_empty())
    {
        score += 2;
    }
    if hint
        .1
        .as_ref()
        .is_some_and(|value| !value.trim().is_empty())
    {
        score += 1;
    }
    if hint
        .2
        .as_ref()
        .is_some_and(|value| !value.trim().is_empty())
    {
        score += 1;
    }
    score
}

/// 验证 `parse_youtube_webview_account_hint_from_window` 的行为是否符合预期。
pub(super) fn parse_youtube_webview_account_hint_from_window<R: tauri::Runtime>(
    window: &tauri::WebviewWindow<R>,
) -> Option<(Option<String>, Option<String>, Option<String>)> {
    let current_url = window.url().ok()?.to_string();
    let payload = current_url
        .split('#')
        .nth(1)?
        .strip_prefix(YOUTUBE_WINDOW_HINT_PREFIX)?;
    let decoded = urlencoding::decode(payload).ok()?;
    let value: serde_json::Value = serde_json::from_str(decoded.as_ref()).ok()?;
    let title_fallback = value
        .get("title")
        .and_then(serde_json::Value::as_str)
        .map(str::trim)
        .filter(|value| {
            !value.is_empty()
                && !value.eq_ignore_ascii_case("youtube")
                && !value.eq_ignore_ascii_case("google account")
                && !value.eq_ignore_ascii_case("google 帐号")
                && !value.eq_ignore_ascii_case("google 账号")
                && !value.to_ascii_lowercase().contains("sign in")
                && !value.to_ascii_lowercase().contains("登录")
        })
        .map(ToString::to_string)
        .or_else(|| {
            window
                .title()
                .ok()
                .map(|value| value.trim().to_string())
                .filter(|value| {
                    !value.is_empty()
                        && !value.eq_ignore_ascii_case("YouTube 登录")
                        && !value.eq_ignore_ascii_case("Google 登录")
                        && !value.eq_ignore_ascii_case("YouTube Studio")
                })
        });
    let username = value
        .get("username")
        .and_then(serde_json::Value::as_str)
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(ToString::to_string);
    let avatar = value
        .get("avatar")
        .and_then(serde_json::Value::as_str)
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(ToString::to_string);
    let source_url = value
        .get("url")
        .and_then(serde_json::Value::as_str)
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(ToString::to_string)
        .or_else(|| Some(current_url));
    let username = username.or(title_fallback);
    if username.is_none() && avatar.is_none() && source_url.is_none() {
        None
    } else {
        Some((username, avatar, source_url))
    }
}

/// 尝试从 YouTube 登录 WebView 中提取账号名称、头像和来源地址提示。
#[allow(dead_code)]
/// 尝试从 YouTube 登录 WebView 中异步提取账号提示信息。
pub(in crate::app) async fn try_capture_youtube_webview_account_hint<R: tauri::Runtime>(
    window: &tauri::WebviewWindow<R>,
) -> Option<(Option<String>, Option<String>, Option<String>)> {
    let script = format!(
        r##"
(() => {{
  try {{
    const normalizeName = (value) => {{
      if (typeof value !== "string") return "";
      const trimmed = value.trim();
      if (!trimmed || trimmed === "YouTube") return "";
      if (/^(Google|YouTube)( Account| 帐号| 账号)?$/i.test(trimmed)) return "";
      return trimmed;
    }};
    const pick = (...values) => values.map(normalizeName).find(Boolean) || "";
    const parseGoogleLabel = (value) => {{
      if (typeof value !== "string") return "";
      const trimmed = value.trim();
      if (!trimmed) return "";
      return trimmed
        .replace(/^Google Account[:：]?\s*/i, "")
        .replace(/^Google 帐号[:：]?\s*/i, "")
        .replace(/^Google 账号[:：]?\s*/i, "")
        .trim();
    }};
    const queryText = (selector) => document.querySelector(selector)?.textContent?.trim() || "";
    const queryAttr = (selector, attr) => document.querySelector(selector)?.getAttribute(attr) || "";
    const queryAllAttr = (selector, attr) => Array.from(document.querySelectorAll(selector)).map((node) => node.getAttribute(attr) || "");
    const queryAllText = (selector) => Array.from(document.querySelectorAll(selector)).map((node) => node.textContent?.trim() || "");
    const emailCandidate = pick(
      queryAttr("[data-email]", "data-email"),
      queryText("[data-email]"),
      queryText("a[href^='mailto:']"),
      ...queryAllText("[data-email], [email], [data-profile-email]")
    );
    const username = pick(
      window.ytcfg?.data_?.LOGGED_IN_USER_DISPLAY_NAME,
      typeof window.ytcfg?.get === "function" ? window.ytcfg.get("LOGGED_IN_USER_DISPLAY_NAME") : "",
      queryAttr("button#avatar-btn img", "alt"),
      queryAttr("img#img", "alt"),
      queryAttr("img[alt][src*='googleusercontent']", "alt"),
      queryText("yt-formatted-string#account-name"),
      queryText("yt-formatted-string#channel-handle"),
      queryText("#avatar-btn + *"),
      queryText("[aria-label*='Account']"),
      queryText("[aria-label*='账号']"),
      parseGoogleLabel(queryAttr("[aria-label*='Google Account']", "aria-label")),
      parseGoogleLabel(queryAttr("[aria-label*='Google 账号']", "aria-label")),
      parseGoogleLabel(queryAttr("[aria-label*='Google 帐号']", "aria-label")),
      queryAttr("meta[itemprop='name']", "content"),
      queryAttr("meta[property='og:title']", "content"),
      queryAttr("meta[name='title']", "content"),
      ...queryAllText("[data-profile-name], [data-name], [data-gb-name], [data-account-name]"),
      emailCandidate
    );
    const avatar = pick(
      queryAttr("button#avatar-btn img", "src"),
      queryAttr("img#img", "src"),
      queryAttr("img[alt*='Account']", "src"),
      queryAttr("img[alt*='账号']", "src"),
      queryAttr("img[alt*='Google']", "src"),
      queryAttr("img[src*='googleusercontent']", "src"),
      queryAttr("img[src*='yt3.ggpht.com']", "src"),
      ...queryAllAttr("img[src*='googleusercontent'], img[src*='yt3.ggpht.com']", "src")
    );
    const payload = encodeURIComponent(JSON.stringify({{
      username: username || null,
      avatar: avatar || null,
      url: location.href || null,
      title: document.title || null
    }}));
    history.replaceState(null, "", location.pathname + location.search + "#__YOUTUBE_ACCOUNT_HINT__" + payload);
  }} catch (_) {{}}
}})();
"##
    );
    let _ = window.eval(script);
    tokio::time::sleep(Duration::from_millis(250)).await;
    parse_youtube_webview_account_hint_from_window(window)
}

/// 以阻塞方式从 YouTube 登录 WebView 中提取账号提示信息。
pub(in crate::app) fn try_capture_youtube_webview_account_hint_blocking<R: tauri::Runtime>(
    window: &tauri::WebviewWindow<R>,
) -> Option<(Option<String>, Option<String>, Option<String>)> {
    let script = format!(
        r##"
(() => {{
  try {{
    const normalizeName = (value) => {{
      if (typeof value !== "string") return "";
      const trimmed = value.trim();
      if (!trimmed || trimmed === "YouTube") return "";
      if (/^(Google|YouTube)( Account| 帐号| 账号)?$/i.test(trimmed)) return "";
      return trimmed;
    }};
    const pick = (...values) => values.map(normalizeName).find(Boolean) || "";
    const parseGoogleLabel = (value) => {{
      if (typeof value !== "string") return "";
      const trimmed = value.trim();
      if (!trimmed) return "";
      return trimmed
        .replace(/^Google Account[:：]?\s*/i, "")
        .replace(/^Google 帐号[:：]?\s*/i, "")
        .replace(/^Google 账号[:：]?\s*/i, "")
        .trim();
    }};
    const queryText = (selector) => document.querySelector(selector)?.textContent?.trim() || "";
    const queryAttr = (selector, attr) => document.querySelector(selector)?.getAttribute(attr) || "";
    const queryAllAttr = (selector, attr) => Array.from(document.querySelectorAll(selector)).map((node) => node.getAttribute(attr) || "");
    const queryAllText = (selector) => Array.from(document.querySelectorAll(selector)).map((node) => node.textContent?.trim() || "");
    const emailCandidate = pick(
      queryAttr("[data-email]", "data-email"),
      queryText("[data-email]"),
      queryText("a[href^='mailto:']"),
      ...queryAllText("[data-email], [email], [data-profile-email]")
    );
    const username = pick(
      window.ytcfg?.data_?.LOGGED_IN_USER_DISPLAY_NAME,
      typeof window.ytcfg?.get === "function" ? window.ytcfg.get("LOGGED_IN_USER_DISPLAY_NAME") : "",
      queryAttr("button#avatar-btn img", "alt"),
      queryAttr("img#img", "alt"),
      queryAttr("img[alt][src*='googleusercontent']", "alt"),
      queryText("yt-formatted-string#account-name"),
      queryText("yt-formatted-string#channel-handle"),
      queryText("#avatar-btn + *"),
      queryText("[aria-label*='Account']"),
      queryText("[aria-label*='账号']"),
      parseGoogleLabel(queryAttr("[aria-label*='Google Account']", "aria-label")),
      parseGoogleLabel(queryAttr("[aria-label*='Google 账号']", "aria-label")),
      parseGoogleLabel(queryAttr("[aria-label*='Google 帐号']", "aria-label")),
      queryAttr("meta[itemprop='name']", "content"),
      queryAttr("meta[property='og:title']", "content"),
      queryAttr("meta[name='title']", "content"),
      ...queryAllText("[data-profile-name], [data-name], [data-gb-name], [data-account-name]"),
      emailCandidate
    );
    const avatar = pick(
      queryAttr("button#avatar-btn img", "src"),
      queryAttr("img#img", "src"),
      queryAttr("img[alt*='Account']", "src"),
      queryAttr("img[alt*='账号']", "src"),
      queryAttr("img[alt*='Google']", "src"),
      queryAttr("img[src*='googleusercontent']", "src"),
      queryAttr("img[src*='yt3.ggpht.com']", "src"),
      ...queryAllAttr("img[src*='googleusercontent'], img[src*='yt3.ggpht.com']", "src")
    );
    const payload = encodeURIComponent(JSON.stringify({{
      username: username || null,
      avatar: avatar || null,
      url: location.href || null,
      title: document.title || null
    }}));
    history.replaceState(null, "", location.pathname + location.search + "#__YOUTUBE_ACCOUNT_HINT__" + payload);
  }} catch (_) {{}}
}})();
"##
    );
    let _ = window.eval(script);
    std::thread::sleep(Duration::from_millis(250));
    parse_youtube_webview_account_hint_from_window(window)
}
pub(super) const DOWNLOAD_MAX_STALL_COUNT: u32 = 3;
