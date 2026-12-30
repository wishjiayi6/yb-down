use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use serde::{Deserialize, Serialize};

use crate::app::deserialize_optional_u64;
use crate::app::models::{
    BiliAuthStatus, BiliBrowserAuthRequest, DownloadNamingTemplates, DownloadRequest,
    YoutubeCookieFileAuthRequest,
};
use crate::app::runtime::now_seconds;

#[path = "auth/bili_refresh.rs"]
mod bili_refresh;
#[path = "auth/cookie_sanitizer.rs"]
mod cookie_sanitizer;
#[path = "auth/youtube_status.rs"]
mod youtube_status;
#[path = "auth/bili_login.rs"]
mod bili_login;
#[path = "auth/youtube_webview.rs"]
mod youtube_webview;
#[path = "auth/youtube_profile.rs"]
mod youtube_profile;
#[path = "auth/browser_export.rs"]
mod browser_export;
pub(super) use bili_login::*;
pub(super) use youtube_webview::*;
use youtube_profile::*;
pub(super) use browser_export::*;
pub(super) use cookie_sanitizer::*;
use tokio::fs as tokio_fs;
use youtube_status::{status_from_youtube_fallback, status_from_youtube_response};

const BILI_PASSPORT_ORIGIN: &str = "https://passport.bilibili.com";
const BILI_API_ORIGIN: &str = "https://api.bilibili.com";
const BILI_USER_AGENT: &str = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/134.0.0.0 Safari/537.36";
const YOUTUBE_USER_AGENT: &str = BILI_USER_AGENT;
const YOUTUBE_AUTH_CHECK_URLS: &[&str] = &[
    "https://www.youtube.com/feed/history",
    "https://www.youtube.com/account",
    "https://www.youtube.com/",
];
const YOUTUBE_WEBVIEW_PRECHECK_TTL_SECONDS: u64 = 900;
static YOUTUBE_WEBVIEW_PRECHECK_VERIFIED_AT: AtomicU64 = AtomicU64::new(0);

/// 清除 YouTube WebView Cookie 预检缓存，确保下次请求或失败重试立即重新校验。
pub(super) fn invalidate_youtube_webview_precheck_cache() {
    YOUTUBE_WEBVIEW_PRECHECK_VERIFIED_AT.store(0, Ordering::Relaxed);
}

fn mark_youtube_webview_precheck_verified() {
    YOUTUBE_WEBVIEW_PRECHECK_VERIFIED_AT.store(now_seconds(), Ordering::Relaxed);
}

fn is_youtube_webview_precheck_fresh() -> bool {
    let verified_at = YOUTUBE_WEBVIEW_PRECHECK_VERIFIED_AT.load(Ordering::Relaxed);
    verified_at > 0 && now_seconds().saturating_sub(verified_at) < YOUTUBE_WEBVIEW_PRECHECK_TTL_SECONDS
}

/// Bilibili API response envelope.
#[derive(Debug, Deserialize)]
struct BiliApiResponse<T> {
    code: i64,
    message: String,
    data: Option<T>,
}

/// Bilibili QR login generation payload.
#[derive(Debug, Deserialize)]
struct BiliQrGenerateData {
    url: String,
    qrcode_key: String,
}

/// Bilibili QR login polling payload.
#[derive(Debug, Deserialize)]
#[allow(dead_code)]
struct BiliQrPollData {
    code: i64,
    message: String,
    url: Option<String>,
    refresh_token: Option<String>,
    #[serde(default, deserialize_with = "deserialize_optional_u64")]
    timestamp: Option<u64>,
}

/// Bilibili SMS login preparation payload.
#[derive(Debug, Deserialize)]
struct BiliSmsPrepareData {
    token: String,
    geetest: BiliGeetestData,
}

/// Bilibili Geetest parameters.
#[derive(Debug, Deserialize)]
struct BiliGeetestData {
    challenge: String,
    gt: String,
}

/// Bilibili SMS send response.
#[derive(Debug, Deserialize)]
struct BiliSmsSendData {
    captcha_key: String,
}

/// Bilibili SMS web login response.
#[derive(Debug, Deserialize)]
struct BiliSmsWebLoginData {
    url: Option<String>,
    cookie_info: Option<BiliCookieInfo>,
    refresh_token: Option<String>,
}

/// Bilibili cookie response container.
#[derive(Debug, Deserialize)]
struct BiliCookieInfo {
    #[serde(default)]
    cookies: Vec<BiliCookieItem>,
}

/// Bilibili cookie item.
#[derive(Debug, Deserialize)]
struct BiliCookieItem {
    name: Option<String>,
    value: Option<String>,
    #[serde(default, deserialize_with = "deserialize_optional_u64")]
    expires: Option<u64>,
    #[serde(default, deserialize_with = "deserialize_optional_u64")]
    http_only: Option<u64>,
    #[serde(default, deserialize_with = "deserialize_optional_u64")]
    secure: Option<u64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct YoutubeWebviewAccountHint {
    username: Option<String>,
    avatar: Option<String>,
    source_url: Option<String>,
    captured_at: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct YoutubeAuthSourceState {
    source: String,
    updated_at: u64,
}

/// 构建统一的登录状态对象，并补充账号识别标记。
/// 读取文件最后修改时间（Unix 秒级时间戳），用于推断已有 Cookie 文件的上次登录/导入时间。
fn file_modified_unix_seconds(path: &Path) -> Option<u64> {
    std::fs::metadata(path)
        .ok()?
        .modified()
        .ok()?
        .duration_since(std::time::UNIX_EPOCH)
        .ok()
        .map(|duration| duration.as_secs())
}

/// 合并已缓存的上次登录时间与本地 Cookie 文件修改时间，取较新值。
fn resolve_last_login_at(cached: Option<u64>, cookie_path: &Path) -> Option<u64> {
    let file_mtime = file_modified_unix_seconds(cookie_path);
    match (cached, file_mtime) {
        (Some(a), Some(b)) => Some(a.max(b)),
        (a, b) => a.or(b),
    }
}

fn build_auth_status(
    logged_in: bool,
    source: impl Into<String>,
    username: Option<String>,
    avatar: Option<String>,
    mid: Option<u64>,
    message: Option<String>,
    verification_level: Option<&str>,
) -> BiliAuthStatus {
    let account_identified = username.is_some() || avatar.is_some() || mid.is_some();
    BiliAuthStatus {
        logged_in,
        source: source.into(),
        username,
        avatar,
        mid,
        message,
        verification_level: verification_level.map(ToString::to_string),
        account_identified: Some(account_identified),
        last_login_at: None,
    }
}

/// 从指定浏览器导出 YouTube Cookie，并据此检测当前是否处于已登录状态。
///
/// 该方法会先把浏览器中的 Cookie 导出到应用私有目录，再尝试构造可用于请求
/// YouTube 的 Cookie 请求头；如果 Cookie 结构可读，则继续访问 YouTube 页面
/// 判断登录态，并尽量提取用户名、头像等账号信息。
pub(super) async fn get_youtube_browser_auth_status(
    request: &BiliBrowserAuthRequest,
) -> Result<BiliAuthStatus, String> {
    let browser = request.browser.trim();
    let profile = request.profile.as_deref();
    if browser.is_empty() {
        return Err("浏览器名称不能为空".to_string());
    }

    let export_path = app_state_dir().join(browser_cookie_export_file_name(
        browser,
        profile,
        "youtube-status",
    ));
    let export_method = export_youtube_browser_cookies(browser, profile, &export_path).await?;
    let source = profile
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(|value| format!("browser:{browser}:{value}"))
        .unwrap_or_else(|| format!("browser:{browser}"));
    if let Err(err) = build_youtube_cookie_header_from_file_async(&export_path).await {
        return Ok(build_auth_status(
            false,
            source,
            None,
            None,
            None,
            Some(format!("浏览器 Cookie 读取成功，但 {err}")),
            None,
        ));
    }
    let proxy_request = build_proxy_only_download_request(
        request.proxy_mode.clone(),
        request.proxy_address.clone(),
        request.proxy_port.clone(),
        request.proxy_username.clone(),
        request.proxy_password.clone(),
    );
    let mut auth =
        fetch_youtube_auth_status_from_cookie_file(&export_path, "browser", Some(&proxy_request))
            .await?;
    auth.last_login_at = file_modified_unix_seconds(&export_path);
    let method_hint = export_method.youtube_status_hint();
    auth.message = Some(match auth.message.take() {
        Some(message) if !message.trim().is_empty() => format!("{message} · {method_hint}"),
        _ => method_hint.to_string(),
    });
    Ok(BiliAuthStatus { source, ..auth })
}

/// 使用外部提供的 `cookies.txt` 文件检查 YouTube 登录状态。
///
/// 该方法主要用于手动导入 Cookie 的场景：先校验文件路径是否存在，再把代理设置
/// 映射为统一的请求配置，最后复用 YouTube 登录态检测逻辑返回账号状态。
pub(super) async fn get_youtube_cookie_file_auth_status(
    request: &YoutubeCookieFileAuthRequest,
) -> Result<BiliAuthStatus, String> {
    let path = &request.path;
    let trimmed = path.trim();
    if trimmed.is_empty() {
        return Err("cookies.txt 路径不能为空".to_string());
    }

    let cookie_path = PathBuf::from(trimmed);
    let exists = tokio_fs::try_exists(&cookie_path)
        .await
        .map_err(|err| format!("检查 cookies.txt 文件失败: {err}"))?;
    if !exists {
        return Err("cookies.txt 文件不存在".to_string());
    }

    let proxy_request = build_proxy_only_download_request(
        request.proxy_mode.clone(),
        request.proxy_address.clone(),
        request.proxy_port.clone(),
        request.proxy_username.clone(),
        request.proxy_password.clone(),
    );
    let stored_source = load_youtube_auth_source_state().await;
    let effective_source = if stored_source == "none" {
        "file"
    } else {
        stored_source.as_str()
    };
    let cookie_mtime = file_modified_unix_seconds(&cookie_path);
    let mut auth = fetch_youtube_auth_status_from_cookie_file(
        &cookie_path,
        effective_source,
        Some(&proxy_request),
    )
    .await?;
    auth.last_login_at = cookie_mtime;
    Ok(auth)
}

/// 将外部选择的 B 站 Cookie 文件清洗后保存到应用数据目录。
pub(super) async fn import_bili_cookies_file_to_app_data(path: &str) -> Result<String, String> {
    let selected = path.trim();
    if selected.is_empty() {
        return Err("请先选择 B站 cookies.txt".to_string());
    }

    let source_path = PathBuf::from(selected);
    if !tokio::fs::try_exists(&source_path)
        .await
        .map_err(|err| format!("检查 B站 cookies.txt 失败: {err}"))?
    {
        return Err("选择的 B站 cookies.txt 不存在".to_string());
    }

    let content = tokio_fs::read_to_string(&source_path)
        .await
        .map_err(|err| format!("读取 B站 cookies.txt 失败: {err}"))?;
    let (sanitized, valid_count) = sanitize_bilibili_cookies_file_for_yt_dlp_with_count(&content);
    if valid_count == 0 {
        return Err("选择的 B站 cookies.txt 不是有效的 Netscape 格式，无法用于 yt-dlp".to_string());
    }

    ensure_app_state_dir().await?;
    let import_path = bili_cookie_path();
    tokio_fs::write(&import_path, sanitized)
        .await
        .map_err(|err| format!("保存 B站 cookies.txt 到数据目录失败: {err}"))?;
    let mut imported_status = build_auth_status(false, "file", None, None, None, None, None);
    imported_status.last_login_at = Some(now_seconds());
    let _ = save_bili_auth_status(&imported_status).await;
    bili_refresh::clear_bili_refresh_token().await;
    Ok(import_path.to_string_lossy().to_string())
}

/// 构造一个仅携带代理配置的下载请求对象。
///
/// 认证检测和 Cookie 校验流程会复用现有的 HTTP/下载代理配置逻辑，但这些流程本身
/// 并不关心下载参数，因此这里用最小字段集合拼出一个 `DownloadRequest` 供后续复用。
fn build_proxy_only_download_request(
    proxy_mode: Option<String>,
    proxy_address: Option<String>,
    proxy_port: Option<String>,
    proxy_username: Option<String>,
    proxy_password: Option<String>,
) -> DownloadRequest {
    DownloadRequest {
        url: String::new(),
        output_dir: None,
        extra_args: None,
        cookies_from_browser: None,
        cookies_file: None,
        youtube_cookie_mode: None,
        proxy_mode,
        proxy_address,
        proxy_port,
        proxy_username,
        proxy_password,
        bili_parse_mode: None,
        bili_cdn_host: None,
        bili_collection_parse_mode: None,
        hardware_accel: None,
        speed_limit: None,
        concurrent_fragments: None,
        max_concurrent_downloads: None,
        youtube_collection_request_pacing_mode: None,
        media_mode: "video".to_string(),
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
        youtube_channel_parse_scope: None,
        bilibili_space_parse_scope: None,
        bilibili_favorite_parse_scope: None,
        debug_request_id: None,
        debug_request_source: None,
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
    }
}
/// 判断应用私有目录中是否已经保存了 B 站 Cookie 文件。
/// 读取应用内保存的 B 站 Cookie 文件，并转换成 HTTP `Cookie` 请求头文本。
///
/// 如果文件不存在或解析失败，则返回 `None`，由上层决定是否继续尝试其他 Cookie 来源。
pub(super) async fn load_bili_cookie_header_async() -> Option<String> {
    let cookie_path = bili_cookie_path();
    if !tokio_fs::try_exists(&cookie_path).await.ok()? {
        return None;
    }

    build_bili_cookie_header_from_file_async(&cookie_path)
        .await
        .ok()
}

/// 解析可用于 B 站请求的 Cookie 请求头。
///
/// 解析顺序为：优先使用应用内已保存的 B 站 Cookie；如果本地没有可用 Cookie，且调用方
/// 指定了浏览器来源，则尝试临时导出该浏览器 Cookie，再从导出文件中构造请求头。
pub(super) async fn resolve_bili_cookie_header_async(_browser: Option<&str>) -> Option<String> {
    load_bili_cookie_header_async().await
}

/// 解析 `browser[:profile]` 形式的浏览器描述字符串。
///
/// 返回值的第一个元素是浏览器名称，第二个元素是可选的 profile 名称；如果没有提供
/// profile 或 profile 为空，则只返回浏览器名称。
fn parse_browser_spec(browser_spec: &str) -> (&str, Option<&str>) {
    let trimmed = browser_spec.trim();
    if let Some((browser, profile)) = trimmed.split_once(':') {
        let browser = browser.trim();
        let profile = profile.trim();
        if !browser.is_empty() {
            return (browser, (!profile.is_empty()).then_some(profile));
        }
    }

    (trimmed, None)
}

/// 清洗 Cookie 导出文件名中的单个组成部分，避免出现 Windows 非法路径字符。
fn sanitize_cookie_export_component(value: &str) -> String {
    value
        .chars()
        .map(|ch| {
            if ['<', '>', ':', '"', '/', '\\', '|', '?', '*'].contains(&ch) {
                '_'
            } else {
                ch
            }
        })
        .collect::<String>()
}

/// 生成应用私有目录中用于保存 B 站浏览器 Cookie 导出结果的文件路径。
fn browser_cookie_export_path(browser: &str, profile: Option<&str>) -> PathBuf {
    app_state_dir().join(browser_cookie_export_file_name(
        browser, profile, "bilibili",
    ))
}

/// 删除应用目录下缓存的 B 站浏览器 Cookie 导出文件。
async fn remove_bili_browser_cookie_exports() -> Result<(), String> {
    let state_dir = app_state_dir();
    if !tokio_fs::try_exists(&state_dir)
        .await
        .map_err(|err| format!("检查应用目录失败: {err}"))?
    {
        return Ok(());
    }

    let mut entries = tokio_fs::read_dir(&state_dir)
        .await
        .map_err(|err| format!("读取应用目录失败: {err}"))?;
    while let Some(entry) = entries
        .next_entry()
        .await
        .map_err(|err| format!("遍历应用目录失败: {err}"))?
    {
        let file_type = entry
            .file_type()
            .await
            .map_err(|err| format!("读取导出 Cookie 文件类型失败: {err}"))?;
        if !file_type.is_file() {
            continue;
        }

        let file_name = entry.file_name().to_string_lossy().to_string();
        if !file_name.starts_with("browser-") || !file_name.ends_with("-bilibili.cookies.txt") {
            continue;
        }

        tokio_fs::remove_file(entry.path())
            .await
            .map_err(|err| format!("删除浏览器导出的 B站 Cookie 缓存失败: {err}"))?;
    }

    Ok(())
}

/// 根据浏览器名、profile 和站点标识生成稳定的 Cookie 导出文件名。
///
/// 文件名会先进行路径安全清洗，确保相同输入总能落到同一文件名，便于缓存和复用。
fn browser_cookie_export_file_name(browser: &str, profile: Option<&str>, site: &str) -> String {
    let browser = sanitize_cookie_export_component(browser.trim());
    let profile = profile
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(sanitize_cookie_export_component);
    let site = sanitize_cookie_export_component(site.trim());
    profile
        .map(|profile| format!("browser-{browser}-{profile}-{site}.cookies.txt"))
        .unwrap_or_else(|| format!("browser-{browser}-{site}.cookies.txt"))
}

/// 生成建议用于 YouTube Cookie 导出的 `cookies.txt` 文件名。
#[allow(dead_code)]
pub(super) fn suggested_youtube_cookie_export_file_name(
    browser: &str,
    profile: Option<&str>,
) -> String {
    browser_cookie_export_file_name(browser, profile, "youtube")
}

/// 返回导入浏览器来源 YouTube `cookies.txt` 后，在应用内保存副本的目标路径。
#[allow(dead_code)]
/// 返回浏览器导入版 YouTube Cookie 文件在应用目录中的保存路径。
pub(super) fn imported_youtube_cookie_file_path(browser: &str, profile: Option<&str>) -> PathBuf {
    app_state_dir().join(browser_cookie_export_file_name(
        browser,
        profile,
        "youtube-imported",
    ))
}

/// 返回手动导入 YouTube `cookies.txt` 时在应用内使用的固定存储路径。
pub(super) fn manual_youtube_cookie_import_file_path() -> PathBuf {
    app_state_dir().join("manual-youtube-imported.cookies.txt")
}

/// 返回应用内统一保存的 YouTube `cookies.txt` 文件路径。
pub(super) fn youtube_cookie_file_path() -> PathBuf {
    app_state_dir().join("youtube.cookies.txt")
}

/// 返回应用内 YouTube 登录 WebView 的持久化数据目录。
pub(super) fn youtube_webview_data_dir() -> PathBuf {
    app_state_dir().join("youtube-webview")
}

/// 返回后台页面探测专用隐藏 WebView 的独立数据目录（与登录态隔离，避免触发 YouTube Cookie 轮换）。
#[cfg_attr(not(target_os = "windows"), allow(dead_code))]
pub(super) fn youtube_probe_webview_data_dir() -> PathBuf {
    app_state_dir().join("youtube-probe-webview")
}

/// 返回从 YouTube WebView 导出后保存的 `cookies.txt` 文件路径。
pub(super) fn youtube_webview_cookie_file_path() -> PathBuf {
    app_state_dir().join("youtube-webview.cookies.txt")
}

/// 处理 YouTube 相关逻辑。
async fn youtube_legacy_cookie_file_paths() -> Vec<PathBuf> {
    let mut paths = vec![
        youtube_webview_cookie_file_path(),
        manual_youtube_cookie_import_file_path(),
    ];

    if let Ok(mut entries) = tokio_fs::read_dir(app_state_dir()).await {
        while let Ok(Some(entry)) = entries.next_entry().await {
            let file_name = entry.file_name().to_string_lossy().to_string();
            if file_name.contains("-youtube-imported.cookies.txt") {
                paths.push(entry.path());
            }
        }
    }

    paths
}

/// 读取之前保存的 YouTube WebView 账号提示信息。
///
/// 如果提示文件不存在、不可读或 JSON 解析失败，则返回 `None`。
async fn load_youtube_webview_account_hint() -> Option<YoutubeWebviewAccountHint> {
    let hint_path = youtube_webview_account_hint_path();
    if !tokio_fs::try_exists(&hint_path).await.ok()? {
        return None;
    }
    let content = tokio_fs::read(&hint_path).await.ok()?;
    serde_json::from_slice::<YoutubeWebviewAccountHint>(&content).ok()
}

/// 持久化保存 B 站登录 Cookie，并立即刷新本地缓存的账号状态。
///
/// 该方法通常在扫码登录、短信登录等流程成功后调用，用于把服务端返回的 Cookie
/// 落盘并再次请求用户信息，确保本地缓存状态与服务端一致。
async fn persist_bili_login(cookies: Vec<String>, source: &str) -> Result<BiliAuthStatus, String> {
    save_bili_cookie_file(&cookies).await?;
    let mut auth = fetch_bili_nav_status_from_cookie_file(&bili_cookie_path(), source).await?;
    auth.last_login_at = Some(now_seconds());
    save_bili_auth_status(&auth).await?;
    Ok(auth)
}
/// 把 B 站接口返回的 `Set-Cookie` 响应头写成 Netscape `cookies.txt` 文件。
///
/// 这样生成的文件既可用于后续应用内登录态恢复，也能直接供 `yt-dlp` 等工具复用。
async fn save_bili_cookie_file(raw_set_cookie_headers: &[String]) -> Result<(), String> {
    ensure_app_state_dir().await?;
    let mut content = String::from("# Netscape HTTP Cookie File\n");
    let mut parsed_count = 0usize;

    for cookie in raw_set_cookie_headers
        .iter()
        .filter_map(|line| parse_set_cookie_line(line))
    {
        parsed_count += 1;
        let (domain, include_subdomains) = normalize_cookie_domain_for_netscape(&cookie.domain);
        let secure = if cookie.secure { "TRUE" } else { "FALSE" };
        content.push_str(&format!(
            "{}\t{}\t{}\t{}\t{}\t{}\t{}\n",
            domain,
            include_subdomains,
            cookie.path,
            secure,
            cookie.expires,
            cookie.name,
            cookie.value
        ));
    }

    if parsed_count == 0 {
        return Err("未能从 B 站响应头解析到有效 Cookie，已中止覆盖原 Cookie 文件".to_string());
    }

    let target_path = bili_cookie_path();
    let temp_path = target_path.with_extension(format!("txt.{}.tmp", uuid::Uuid::new_v4()));
    tokio_fs::write(&temp_path, content)
        .await
        .map_err(|err| format!("写入 B 站 Cookie 临时文件失败: {err}"))?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(&temp_path, std::fs::Permissions::from_mode(0o600));
    }
    tokio_fs::rename(&temp_path, &target_path).await.map_err(|err| {
        let _ = std::fs::remove_file(&temp_path);
        format!("替换 B 站 Cookie 文件失败: {err}")
    })
}
/// 将 Cookie 域名规范化为适合 Netscape `cookies.txt` 输出的格式。
fn normalize_cookie_domain_for_netscape(domain: &str) -> (String, &'static str) {
    let raw = domain.trim();
    let has_leading_dot = raw.starts_with('.');
    let stripped = raw.trim_start_matches('.').trim();
    if stripped.is_empty() {
        return (".bilibili.com".to_string(), "TRUE");
    }

    if has_leading_dot {
        (format!(".{stripped}"), "TRUE")
    } else {
        (stripped.to_string(), "FALSE")
    }
}

/// 读取 B 站 Cookie 文件，并构造 HTTP `Cookie` 请求头文本。
async fn build_bili_cookie_header_from_file_async(cookie_path: &Path) -> Result<String, String> {
    let content = tokio_fs::read_to_string(cookie_path)
        .await
        .map_err(|err| format!("读取 B 站 Cookie 文件失败: {err}"))?;
    build_bili_cookie_header(&content)
}

/// 从 Netscape `cookies.txt` 内容中过滤并拼接出 B 站 `Cookie` 请求头。
///
/// 只会保留 `bilibili.com` 域下的 Cookie，其他站点的条目会被忽略。
fn build_bili_cookie_header(content: &str) -> Result<String, String> {
    let pairs = content
        .lines()
        .filter_map(|raw_line| {
            let trimmed = raw_line.trim();
            if trimmed.is_empty() {
                return None;
            }
            // 保留浏览器导出的 #HttpOnly_ Cookie（如 SESSDATA），其余注释行跳过。
            let effective = if let Some(stripped) = trimmed.strip_prefix("#HttpOnly_") {
                stripped
            } else if trimmed.starts_with('#') {
                return None;
            } else {
                raw_line
            };
            let mut parts = effective.split('\t');
            let domain = parts.next()?.trim().trim_start_matches('.');
            let _include_subdomains = parts.next()?;
            let _path = parts.next()?;
            let _secure = parts.next()?;
            let _expires = parts.next()?;
            let name = parts.next()?.trim();
            let value = parts.next()?.trim();
            if name.is_empty()
                || (!domain.eq_ignore_ascii_case("bilibili.com")
                    && !domain.to_ascii_lowercase().ends_with(".bilibili.com"))
            {
                return None;
            }
            Some(format!("{name}={value}"))
        })
        .collect::<Vec<_>>();

    if pairs.is_empty() {
        return Err("当前没有可用的 B 站 Cookie".to_string());
    }

    Ok(pairs.join("; "))
}

/// 提取对应内容中的关键字段。
fn extract_youtube_account_menu_api_url(body: &str) -> Option<String> {
    let marker = "\"apiUrl\":\"";
    let mut search_start = 0usize;
    while let Some(relative_index) = body.get(search_start..)?.find(marker) {
        let start = search_start + relative_index + marker.len();
        let remainder = body.get(start..)?;
        let end = remainder.find('"')?;
        let candidate = remainder.get(..end)?;
        if candidate.contains("/youtubei/v1/account/") {
            return Some(candidate.to_string());
        }
        search_start = start + end + 1;
    }
    None
}

/// 提取对应内容中的关键字段。
fn extract_json_number_after(body: &str, marker: &str) -> Option<String> {
    let start = body.find(marker)? + marker.len();
    let remainder = body.get(start..)?;
    let digits = remainder
        .chars()
        .skip_while(|ch| ch.is_ascii_whitespace())
        .take_while(|ch| ch.is_ascii_digit())
        .collect::<String>();
    if digits.is_empty() {
        None
    } else {
        Some(digits)
    }
}

/// 提取对应内容中的关键字段。
fn extract_json_object_after(body: &str, marker: &str) -> Option<String> {
    let start = body.find(marker)? + marker.len();
    let remainder = body.get(start..)?;
    let mut chars = remainder.char_indices();
    let (first_index, first_char) = chars.find(|(_, ch)| !ch.is_ascii_whitespace())?;
    if first_char != '{' {
        return None;
    }

    let mut depth = 0usize;
    let mut in_string = false;
    let mut escaped = false;

    for (offset, ch) in remainder.get(first_index..)?.char_indices() {
        if in_string {
            if escaped {
                escaped = false;
                continue;
            }
            match ch {
                '\\' => escaped = true,
                '"' => in_string = false,
                _ => {}
            }
            continue;
        }

        match ch {
            '"' => in_string = true,
            '{' => depth += 1,
            '}' => {
                depth = depth.saturating_sub(1);
                if depth == 0 {
                    let end = first_index + offset + ch.len_utf8();
                    return remainder.get(first_index..end).map(ToString::to_string);
                }
            }
            _ => {}
        }
    }

    None
}

/// 规范化 YouTube 头像 URL，在缺少协议头时自动补上 `https:`。
fn normalize_youtube_avatar_url(value: &str) -> Option<String> {
    let trimmed = value.trim();
    if trimmed.is_empty() {
        return None;
    }

    let normalized = if trimmed.starts_with("//") {
        format!("https:{trimmed}")
    } else {
        trimmed.to_string()
    };

    Some(normalized)
}

/// 根据页面内容中的弱特征判断当前响应是否更像“未登录”页面。
///
/// 某些情况下页面不会显式跳转登录，但会在 HTML 中留下 `loggedIn=false` 等标记，
/// 可作为登录态判断的辅助信号。
fn youtube_body_has_weak_logged_out_markers(normalized_body: &str) -> bool {
    normalized_body.contains("\"logged_in\":false")
        || normalized_body.contains("\"loggedin\":false")
}

/// 读取 YouTube Cookie 文件，并构造 HTTP `Cookie` 请求头文本。
async fn build_youtube_cookie_header_from_file_async(cookie_path: &Path) -> Result<String, String> {
    let content = tokio_fs::read_to_string(cookie_path)
        .await
        .map_err(|err| format!("读取 YouTube Cookie 文件失败: {err}"))?;
    build_youtube_cookie_header(&content)
}

/// 判断指定 YouTube Cookie 文件中是否包含可用的登录认证 Cookie。
pub(super) async fn has_youtube_auth_cookies_in_file(cookie_path: &Path) -> bool {
    build_youtube_cookie_header_from_file_async(cookie_path)
        .await
        .is_ok()
}

/// 从 YouTube / Google `cookies.txt` 内容中构造 HTTP `Cookie` 请求头。
///
/// 该方法会过滤到与 YouTube 登录检测相关的域名和关键认证 Cookie，避免把无关
/// 条目也一并带入请求。
fn build_youtube_cookie_header(content: &str) -> Result<String, String> {
    let auth_cookie_names = [
        "sid",
        "hsid",
        "ssid",
        "apisid",
        "sapisid",
        "__secure-1psid",
        "__secure-3psid",
        "__secure-1papisid",
        "__secure-3papisid",
        "login_info",
    ];

    let mut other_domain_pairs = Vec::new();
    let mut youtube_domain_pairs = Vec::new();
    for line in content.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() || (trimmed.starts_with('#') && !trimmed.starts_with("#HttpOnly_")) {
            continue;
        }

        let mut parts = line.split('\t');
        let Some(raw_domain) = parts.next() else {
            continue;
        };
        let raw_domain = raw_domain
            .trim()
            .trim_start_matches("#HttpOnly_")
            .trim_start_matches('.');
        let Some(domain) = sanitize_cookie_domain(raw_domain).map(str::to_ascii_lowercase) else {
            continue;
        };
        let Some(_include_subdomains) = parts.next() else {
            continue;
        };
        let Some(_path) = parts.next().and_then(sanitize_cookie_path) else {
            continue;
        };
        let Some(_secure) = parts.next() else {
            continue;
        };
        let Some(_expires) = parts.next() else {
            continue;
        };
        let Some(name) = parts.next().and_then(sanitize_cookie_token) else {
            continue;
        };
        let Some(value) = parts.next().and_then(sanitize_cookie_value) else {
            continue;
        };

        let is_youtube_domain = domain == "youtube.com" || domain.ends_with(".youtube.com");
        let matches_domain = is_youtube_domain
            || domain == "google.com"
            || domain.ends_with(".google.com")
            || domain == "googleapis.com"
            || domain.ends_with(".googleapis.com")
            || domain == "accounts.google.com";
        if !matches_domain {
            continue;
        }

        if is_youtube_domain {
            youtube_domain_pairs.push((name.to_string(), value));
        } else {
            other_domain_pairs.push((name.to_string(), value));
        }
    }
    let mut pairs = other_domain_pairs;
    pairs.extend(youtube_domain_pairs);
    let pairs = dedupe_youtube_cookie_pairs(normalize_youtube_cookie_pairs(pairs));

    if pairs.is_empty() {
        return Err("当前 cookies.txt 中没有可用的 YouTube / Google Cookie".to_string());
    }

    let has_auth_cookie = pairs.iter().any(|(name, _)| {
        let lower_name = name.to_ascii_lowercase();
        auth_cookie_names.contains(&lower_name.as_str())
    });
    if !has_auth_cookie {
        return Err("当前 cookies.txt 中没有检测到 YouTube / Google 登录 Cookie".to_string());
    }

    Ok(pairs
        .into_iter()
        .map(|(name, value)| format!("{name}={value}"))
        .collect::<Vec<_>>()
        .join("; "))
}

/// 处理 `dedupe_youtube_cookie_pairs` 的相关逻辑。
fn dedupe_youtube_cookie_pairs(pairs: Vec<(String, String)>) -> Vec<(String, String)> {
    use std::collections::HashSet;

    let mut seen = HashSet::new();
    let mut deduped = Vec::with_capacity(pairs.len());

    for (name, value) in pairs.into_iter().rev() {
        let lower_name = name.to_ascii_lowercase();
        if seen.insert(lower_name) {
            deduped.push((name, value));
        }
    }

    deduped.reverse();
    deduped
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    /// 验证构建 YouTube Cookie 头时会忽略 Cookie 值中的控制字符。
    fn youtube_cookie_header_ignores_control_chars_in_cookie_values() {
        let content = concat!(
            "# Netscape HTTP Cookie File\n",
            ".youtube.com\tTRUE\t/\tTRUE\t1810955482\tSAPISID\tabc\u{001e}def\n",
            ".youtube.com\tTRUE\t/\tFALSE\t1810955482\tSID\txyz\u{0007}123\n",
        );

        let header = build_youtube_cookie_header(content).expect("header should parse");

        assert!(header.contains("SAPISID=abcdef"));
        assert!(header.contains("SID=xyz123"));
    }

    #[test]
    /// 验证共享 WebView 前缀会在 YouTube Cookie 值中被规范化移除。
    fn youtube_cookie_header_normalizes_shared_webview_prefixes() {
        let content = concat!(
            "# Netscape HTTP Cookie File\n",
            ".google.com\tTRUE\t/\tTRUE\t1810955482\t__Secure-3PAPISID\t]Yq\u{001e}\"7s~M87nx0a9x_oI89NxbVONw/A_gnue2cmol9gMPWj\n",
            ".youtube.com\tTRUE\t/\tTRUE\t1810955482\t__Secure-3PAPISID\t<a^(e\u{8982}!+z\x1B*\u{0006}\u{000E}c(OjI0a9x_oI89NxbVONw/A_gnue2cmol9gMPWj\n",
            ".google.com\tTRUE\t/\tTRUE\t1810955482\t__Secure-3PSID\t]Yq\u{001e}\"7s~M87nxg.a0009AiCQWDNlb6GlufBSPBYDQhmKu5cA5Srqa1WNVqyTVFPwSRytHDDThcE-9bvrpiO7Iy3-QACgYKAZUSARASFQHGX2MiUoTIv6z1Gl8kGX7qMTpoWhoVAUF8yKp5hxuB-prKWo52aPWKWvpp0076\n",
            ".youtube.com\tTRUE\t/\tTRUE\t1810955482\t__Secure-3PSID\t<a^(e\u{8982}!+z\x1B*\u{0006}\u{000E}c(OjIg.a0009AiCQWDNlb6GlufBSPBYDQhmKu5cA5Srqa1WNVqyTVFPwSRytHDDThcE-9bvrpiO7Iy3-QACgYKAZUSARASFQHGX2MiUoTIv6z1Gl8kGX7qMTpoWhoVAUF8yKp5hxuB-prKWo52aPWKWvpp0076\n",
        );

        let header = build_youtube_cookie_header(content).expect("header should parse");

        assert!(header.contains("__Secure-3PAPISID=0a9x_oI89NxbVONw/A_gnue2cmol9gMPWj"));
        assert!(header.contains("__Secure-3PSID=g.a0009AiCQWDNlb6GlufBSPBYDQhmKu5cA5Srqa1WNVqyTVFPwSRytHDDThcE-9bvrpiO7Iy3-QACgYKAZUSARASFQHGX2MiUoTIv6z1Gl8kGX7qMTpoWhoVAUF8yKp5hxuB-prKWo52aPWKWvpp0076"));
        assert!(!header.contains("<a^(e"));
        assert!(!header.contains("]Yq"));
    }

    #[test]
    /// 验证同名 YouTube / Google Cookie 在请求头中只保留一份，并优先采用后出现的值。
    fn youtube_cookie_header_dedupes_duplicate_auth_cookie_names() {
        let content = concat!(
            "# Netscape HTTP Cookie File\n",
            ".google.com\tTRUE\t/\tTRUE\t1810955482\t__Secure-3PSID\tgoogle-value\n",
            ".youtube.com\tTRUE\t/\tTRUE\t1810955482\t__Secure-3PSID\tyoutube-value\n",
            ".google.com\tTRUE\t/\tFALSE\t1810955482\tSID\tgoogle-sid\n",
            ".youtube.com\tTRUE\t/\tTRUE\t1810955482\tLOGIN_INFO\tlogin-value\n",
        );

        let header = build_youtube_cookie_header(content).expect("header should parse");

        assert!(header.contains("__Secure-3PSID=youtube-value"));
        assert!(!header.contains("__Secure-3PSID=google-value"));
        assert_eq!(header.matches("__Secure-3PSID=").count(), 1);
        assert!(header.contains("SID=google-sid"));
        assert!(header.contains("LOGIN_INFO=login-value"));
    }

    #[test]
    /// 验证构建 YouTube Cookie 头时支持 `#HttpOnly_` 行，且 `.youtube.com` 优先于 `.google.com`。
    fn youtube_cookie_header_supports_httponly_and_prefers_youtube_domain() {
        let content = concat!(
            "# Netscape HTTP Cookie File\n",
            "#HttpOnly_.youtube.com\tTRUE\t/\tTRUE\t1810955482\t__Secure-3PSID\tyoutube-psid\n",
            ".youtube.com\tTRUE\t/\tTRUE\t1810955482\tSAPISID\tyoutube-sapisid\n",
            ".google.com\tTRUE\t/\tTRUE\t1810955482\tSAPISID\tgoogle-sapisid\n",
            "#HttpOnly_.google.com\tTRUE\t/\tTRUE\t1810955482\tHSID\tgoogle-hsid\n",
        );

        let header = build_youtube_cookie_header(content).expect("header should parse");

        assert!(header.contains("__Secure-3PSID=youtube-psid"));
        assert!(header.contains("SAPISID=youtube-sapisid"));
        assert!(!header.contains("SAPISID=google-sapisid"));
        assert!(header.contains("HSID=google-hsid"));
    }

    #[test]
    /// 验证构造 YouTube InnerTube Authorization 头时会包含 SAPISIDHASH / 1PHASH / 3PHASH。
    fn youtube_sapisid_authorization_includes_1p_and_3p_hashes() {
        let header = "SAPISID=abc; __Secure-1PAPISID=def; __Secure-3PAPISID=ghi";
        let auth = build_youtube_sapisid_authorization(header).expect("auth should build");

        assert!(auth.contains("SAPISIDHASH "));
        assert!(auth.contains("SAPISID1PHASH "));
        assert!(auth.contains("SAPISID3PHASH "));
    }

    #[test]
    /// 验证能从 account_menu JSON 中结构化提取用户名、句柄兜底与头像。
    fn extract_youtube_profile_from_account_menu_json_handles_simple_text_and_handle_fallback() {
        let payload = serde_json::json!({
            "actions": [{
                "openPopupAction": {
                    "popup": {
                        "multiPageMenuRenderer": {
                            "header": {
                                "activeAccountHeaderRenderer": {
                                    "accountName": { "simpleText": "TestUser" },
                                    "channelHandle": { "simpleText": "@testuser" },
                                    "accountPhoto": {
                                        "thumbnails": [
                                            { "url": "//yt3.ggpht.com/a=s48" },
                                            { "url": "https://yt3.ggpht.com/a=s88" }
                                        ]
                                    }
                                }
                            }
                        }
                    }
                }
            }]
        });

        let (username, avatar) = extract_youtube_profile_from_account_menu_json(&payload);
        assert_eq!(username.as_deref(), Some("TestUser"));
        assert_eq!(avatar.as_deref(), Some("https://yt3.ggpht.com/a=s88"));

        let handle_only = serde_json::json!({
            "header": {
                "activeAccountHeaderRenderer": {
                    "channelHandle": { "runs": [{ "text": "@handle_only" }] }
                }
            }
        });
        let (fallback_name, _) = extract_youtube_profile_from_account_menu_json(&handle_only);
        assert_eq!(fallback_name.as_deref(), Some("@handle_only"));
    }

    #[test]
    /// 验证能够从账号相关的 runs.text 结构中提取用户名。
    fn extract_youtube_profile_reads_username_from_runs_text() {
        let body = concat!(
            r#"{"topbar":{"desktopTopbarRenderer":{"avatar":{"thumbnails":[{"url":"#,
            r#""https://yt3.ggpht.com/example=s88-c-k-c0x00ffffff-no-rj""#,
            r#"}]}},"menu":{"multiPageMenuRenderer":{"header":{"activeAccountHeaderRenderer":{"accountName":{"runs":[{"text":"#,
            r#""拳桦林""#,
            r#"}]}}}}}}"#
        );

        let (username, avatar) = extract_youtube_profile_from_html(body);

        assert_eq!(username.as_deref(), Some("拳桦林"));
        assert_eq!(
            avatar.as_deref(),
            Some("https://yt3.ggpht.com/example=s88-c-k-c0x00ffffff-no-rj")
        );
    }

    #[test]
    /// 验证不会误把普通页面文本当成 YouTube 用户名。
    fn extract_youtube_profile_ignores_unrelated_runs_text() {
        let body = concat!(
            r#"{"contents":{"twoColumnBrowseResultsRenderer":{"tabs":[{"tabRenderer":{"title":{"simpleText":"#,
            r#""May 9""#,
            r#"},"content":{"sectionListRenderer":{"contents":[{"itemSectionRenderer":{"contents":[{"channelAboutFullMetadataRenderer":{"name":"#,
            r#""YouTube""#,
            r#""}}]}}]}}}}]}},"accountPhoto":{"thumbnails":[{"url":"#,
            r#""https://yt3.ggpht.com/example=s88-c-k-c0x00ffffff-no-rj""#,
            r#"}]}}"#
        );

        let (username, avatar) = extract_youtube_profile_from_html(body);

        assert_eq!(username, None);
        assert_eq!(
            avatar.as_deref(),
            Some("https://yt3.ggpht.com/example=s88-c-k-c0x00ffffff-no-rj")
        );
    }

    #[test]
    /// 验证不会把图标枚举名误识别为 YouTube 用户名。
    fn extract_youtube_profile_ignores_icon_name_tokens() {
        let body = concat!(
            r#"{"contents":{"icon":{"iconType":"CHECK_CIRCLE_FILLED"},"displayName":"#,
            r#""MrBeast""#,
            r#"","accountPhoto":{"thumbnails":[{"url":"#,
            r#""https://yt3.ggpht.com/example=s88-c-k-c0x00ffffff-no-rj""#,
            r#"}]}}"#
        );

        let (username, avatar) = extract_youtube_profile_from_html(body);

        assert_eq!(username.as_deref(), Some("MrBeast"));
        assert_eq!(
            avatar.as_deref(),
            Some("https://yt3.ggpht.com/example=s88-c-k-c0x00ffffff-no-rj")
        );
    }

    #[test]
    /// 验证能够识别 YouTube 页面中的弱未登录标记。
    fn youtube_weak_logged_out_marker_is_detected() {
        let body = r#"{"loggedIn":false}"#;
        let normalized = body.to_ascii_lowercase();

        assert!(youtube_body_has_weak_logged_out_markers(&normalized));
    }

    #[test]
    /// 验证清洗 cookies.txt 时会移除值中的非 Latin-1 字符和控制字符。
    fn sanitize_youtube_cookies_file_for_yt_dlp_removes_non_latin1_chars_from_values() {
        let content = concat!(
            "# Netscape HTTP Cookie File\n",
            ".youtube.com\tTRUE\t/\tTRUE\t1810955482\tSAPISID\tabc\u{0483}def\n",
            ".youtube.com\tTRUE\t/\tTRUE\t1810955482\tLOGIN_INFO\tgood\x1Fvalue\n",
        );

        let sanitized = sanitize_youtube_cookies_file_for_yt_dlp(content);

        assert!(sanitized.contains(".youtube.com\tTRUE\t/\tTRUE\t1810955482\tSAPISID\tabcdef"));
        assert!(
            sanitized.contains(".youtube.com\tTRUE\t/\tTRUE\t1810955482\tLOGIN_INFO\tgoodvalue")
        );
    }

    #[test]
    /// 验证清洗 cookies.txt 时会去掉重复 YouTube Cookie 行中的共享前缀噪声。
    fn sanitize_youtube_cookies_file_for_yt_dlp_strips_shared_webview_prefix_from_duplicate_youtube_rows(
    ) {
        let content = concat!(
            "# Netscape HTTP Cookie File\n",
            ".google.com\tTRUE\t/\tTRUE\t1810955482\t__Secure-3PAPISID\t]Yq\u{001e}\"7s~M87nx0a9x_oI89NxbVONw/A_gnue2cmol9gMPWj\n",
            ".youtube.com\tTRUE\t/\tTRUE\t1810955482\t__Secure-3PAPISID\t<a^(e\u{8982}!+z\x1B*\u{0006}\u{000E}c(OjI0a9x_oI89NxbVONw/A_gnue2cmol9gMPWj\n",
            ".google.com\tTRUE\t/\tTRUE\t1810955482\t__Secure-3PSID\t]Yq\u{001e}\"7s~M87nxg.a0009AiCQWDNlb6GlufBSPBYDQhmKu5cA5Srqa1WNVqyTVFPwSRytHDDThcE-9bvrpiO7Iy3-QACgYKAZUSARASFQHGX2MiUoTIv6z1Gl8kGX7qMTpoWhoVAUF8yKp5hxuB-prKWo52aPWKWvpp0076\n",
            ".youtube.com\tTRUE\t/\tTRUE\t1810955482\t__Secure-3PSID\t<a^(e\u{8982}!+z\x1B*\u{0006}\u{000E}c(OjIg.a0009AiCQWDNlb6GlufBSPBYDQhmKu5cA5Srqa1WNVqyTVFPwSRytHDDThcE-9bvrpiO7Iy3-QACgYKAZUSARASFQHGX2MiUoTIv6z1Gl8kGX7qMTpoWhoVAUF8yKp5hxuB-prKWo52aPWKWvpp0076\n",
        );

        let sanitized = sanitize_youtube_cookies_file_for_yt_dlp(content);

        assert!(sanitized.contains("\t__Secure-3PAPISID\t0a9x_oI89NxbVONw/A_gnue2cmol9gMPWj"));
        assert!(sanitized.contains(
            "\t__Secure-3PSID\tg.a0009AiCQWDNlb6GlufBSPBYDQhmKu5cA5Srqa1WNVqyTVFPwSRytHDDThcE-9bvrpiO7Iy3-QACgYKAZUSARASFQHGX2MiUoTIv6z1Gl8kGX7qMTpoWhoVAUF8yKp5hxuB-prKWo52aPWKWvpp0076"
        ));
        assert!(!sanitized.contains("\t__Secure-3PAPISID\t<a^(e!+z*c(OjI"));
        assert!(!sanitized.contains("\t__Secure-3PSID\t]Yq\"7s~M87nx"));
    }

    #[test]
    /// 验证 `sanitize_bilibili_cookies_file_for_yt_dlp_accepts_whitespace_separated_http_only_rows` 的行为是否符合预期。
    fn sanitize_bilibili_cookies_file_for_yt_dlp_accepts_whitespace_separated_http_only_rows() {
        let content = concat!(
            "# Netscape HTTP Cookie File\n",
            "#HttpOnly_.bilibili.com TRUE / FALSE 1893456000 SESSDATA abc123\n",
        );

        let (sanitized, valid_count) =
            sanitize_bilibili_cookies_file_for_yt_dlp_with_count(content);

        assert_eq!(valid_count, 1);
        assert!(sanitized
            .contains("#HttpOnly_.bilibili.com\tTRUE\t/\tFALSE\t1893456000\tSESSDATA\tabc123"));
    }

    #[test]
    /// 验证 `sanitize_bilibili_cookies_file_for_yt_dlp_rejects_files_without_valid_cookie_rows` 的行为是否符合预期。
    fn sanitize_bilibili_cookies_file_for_yt_dlp_rejects_files_without_valid_cookie_rows() {
        let content = "<html><body>not cookies</body></html>\n";

        let (sanitized, valid_count) =
            sanitize_bilibili_cookies_file_for_yt_dlp_with_count(content);

        assert_eq!(valid_count, 0);
        assert_eq!(sanitized, "# Netscape HTTP Cookie File\n");
    }

    #[test]
    /// 验证 `sanitize_bilibili_cookies_file_for_yt_dlp_keeps_distinct_duplicate_values` 的行为是否符合预期。
    fn sanitize_bilibili_cookies_file_for_yt_dlp_keeps_distinct_duplicate_values() {
        let content = concat!(
            "# Netscape HTTP Cookie File\n",
            ".bilibili.com\tTRUE\t/\tFALSE\t1893456000\tSESSDATA\tprefix-one-value\n",
            ".bilibili.com\tTRUE\t/\tFALSE\t1893456000\tSESSDATA\tprefix-two-value\n",
        );

        let sanitized = sanitize_bilibili_cookies_file_for_yt_dlp(content);

        assert!(sanitized.contains("\tSESSDATA\tprefix-one-value"));
        assert!(sanitized.contains("\tSESSDATA\tprefix-two-value"));
    }

    #[test]
    /// 验证 Netscape 域名规范化会保留 Host-Only Cookie 作用域，不强行改写成子域通配。
    fn normalize_cookie_domain_preserves_host_only_vs_wildcard() {
        assert_eq!(
            normalize_cookie_domain_for_netscape("accounts.google.com"),
            ("accounts.google.com".to_string(), "FALSE")
        );
        assert_eq!(
            normalize_cookie_domain_for_netscape(".youtube.com"),
            (".youtube.com".to_string(), "TRUE")
        );
    }

    #[test]
    /// 验证清洗 YouTube cookies.txt 时不会误截断合法前缀的同名 Cookie。
    fn sanitize_youtube_cookies_keeps_clean_duplicate_values_with_shared_suffix() {
        let content = concat!(
            "# Netscape HTTP Cookie File\n",
            ".google.com\tTRUE\t/\tTRUE\t1810955482\tSID\tvalidPrefixA_1234567890abcdef\n",
            ".youtube.com\tTRUE\t/\tTRUE\t1810955482\tSID\tvalidPrefixB_1234567890abcdef\n",
        );

        let sanitized = sanitize_youtube_cookies_file_for_yt_dlp(content);

        assert!(sanitized.contains("\tSID\tvalidPrefixA_1234567890abcdef"));
        assert!(sanitized.contains("\tSID\tvalidPrefixB_1234567890abcdef"));
    }

    #[test]
    /// 验证 YouTube WebView 预检 TTL 缓存的标记与失效行为。
    fn youtube_webview_precheck_cache_mark_and_invalidate() {
        invalidate_youtube_webview_precheck_cache();
        assert!(!is_youtube_webview_precheck_fresh());

        mark_youtube_webview_precheck_verified();
        assert!(is_youtube_webview_precheck_fresh());

        invalidate_youtube_webview_precheck_cache();
        assert!(!is_youtube_webview_precheck_fresh());
    }

    #[cfg(target_os = "windows")]
    #[tokio::test]
    #[ignore]
    /// 处理 `rookie_edge_poc_exports_and_validates_youtube_auth` 的相关逻辑。
    async fn rookie_edge_poc_exports_and_validates_youtube_auth() {
        let export_path = app_state_dir().join("rookie-edge-poc-youtube.cookies.txt");
        let _ = tokio_fs::remove_file(&export_path).await;

        try_export_browser_cookies_via_rookie(
            "edge",
            &export_path,
            "https://www.youtube.com/watch?v=dQw4w9WgXcQ",
        )
        .await
        .expect("direct rookie export should succeed");

        let proxy_request = build_proxy_only_download_request(
            Some("http".to_string()),
            Some("127.0.0.1".to_string()),
            Some("7897".to_string()),
            None,
            None,
        );
        let helper_status =
            fetch_youtube_auth_status_from_cookie_file(&export_path, "poc", Some(&proxy_request))
                .await
                .expect("direct rookie auth status should parse");
        assert!(
            helper_status.logged_in,
            "expected helper-exported cookie to be logged in: {helper_status:?}"
        );

        let _ = tokio_fs::remove_file(&export_path).await;

        let _ = export_youtube_browser_cookies("edge", None, &export_path)
            .await
            .expect("edge export should succeed");

        let status =
            fetch_youtube_auth_status_from_cookie_file(&export_path, "poc", Some(&proxy_request))
                .await
                .expect("youtube auth status should parse");

        assert!(
            status.logged_in,
            "expected logged-in youtube status: {status:?}"
        );
        assert!(
            status.avatar.is_some() || status.username.is_some(),
            "expected account hint from youtube status: {status:?}"
        );
    }

    #[test]
    fn bili_cookie_header_preserves_httponly_sessdata_line() {
        let content = concat!(
            "# Netscape HTTP Cookie File\n",
            "#HttpOnly_.bilibili.com\tTRUE\t/\tTRUE\t1893456000\tSESSDATA\tsecret_sessdata\n",
            ".bilibili.com\tTRUE\t/\tFALSE\t1893456000\tbili_jct\tcsrf_token\n",
        );
        let header = build_bili_cookie_header(content).expect("should parse #HttpOnly_ SESSDATA");
        assert!(header.contains("SESSDATA=secret_sessdata"));
        assert!(header.contains("bili_jct=csrf_token"));
    }
}
