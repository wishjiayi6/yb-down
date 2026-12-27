#[cfg(target_os = "windows")]
use std::path::Path;
use std::path::PathBuf;

#[cfg(target_os = "windows")]
use aes_gcm::{aead::Aead, KeyInit};
use reqwest::Url;
use tauri::webview::Cookie;
use tauri::{AppHandle, Manager};
use tokio::fs as tokio_fs;
#[cfg(target_os = "windows")]
use windows_sys::Win32::{
    Foundation::LocalFree,
    Security::Cryptography::{CryptUnprotectData, CRYPT_INTEGER_BLOB},
};

use crate::app::models::DownloadRequest;
use crate::app::runtime::now_seconds;
use crate::app::toolchain_commands::{
    try_capture_youtube_webview_account_hint_blocking, youtube_account_hint_score,
};
use crate::app::{app_state_dir, is_youtube_url};
use super::{
    build_proxy_only_download_request, build_youtube_cookie_header_from_file_async,
    ensure_app_state_dir, export_youtube_browser_cookies,
    fetch_youtube_auth_status_from_cookie_file, invalidate_youtube_webview_precheck_cache,
    is_supported_youtube_cookie_domain, is_youtube_webview_precheck_fresh,
    mark_youtube_webview_precheck_verified, normalize_cookie_domain_for_netscape,
    parse_browser_spec, sanitize_cookie_domain, sanitize_cookie_path, sanitize_cookie_token,
    sanitize_cookie_value, youtube_cookie_file_path, youtube_legacy_cookie_file_paths,
    youtube_webview_cookie_file_path, YoutubeAuthSourceState, YoutubeWebviewAccountHint,
};
#[cfg(target_os = "windows")]
use super::youtube_webview_data_dir;

/// 处理 `try_prepare_youtube_browser_cookie_file` 的相关逻辑。
pub(super) async fn try_prepare_youtube_browser_cookie_file(
    request: &mut DownloadRequest,
) -> Result<bool, String> {
    let Some(browser_spec) = request
        .cookies_from_browser
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
    else {
        return Ok(false);
    };

    let (browser, profile) = parse_browser_spec(browser_spec);
    if browser.is_empty() {
        return Ok(false);
    }

    let import_path = youtube_cookie_file_path();
    let _ = export_youtube_browser_cookies(browser, profile, &import_path).await?;
    request.cookies_file = Some(import_path.to_string_lossy().to_string());
    request.cookies_from_browser = None;
    Ok(true)
}

/// 处理 `try_attach_existing_youtube_cookie_file` 的相关逻辑。
pub(super) async fn try_attach_existing_youtube_cookie_file(request: &mut DownloadRequest) -> bool {
    if request
        .cookies_file
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .is_some()
    {
        return true;
    }

    if is_youtube_webview_auth_source().await {
        let webview_cookie_path = youtube_webview_cookie_file_path();
        if tokio_fs::try_exists(&webview_cookie_path).await.ok() == Some(true) {
            request.cookies_file = Some(webview_cookie_path.to_string_lossy().to_string());
            return true;
        }
    }

    let existing_cookie_path = youtube_cookie_file_path();
    if tokio_fs::try_exists(&existing_cookie_path).await.ok() == Some(true) {
        request.cookies_file = Some(existing_cookie_path.to_string_lossy().to_string());
        return true;
    }

    for legacy_path in youtube_legacy_cookie_file_paths().await {
        if legacy_path == existing_cookie_path {
            continue;
        }
        if tokio_fs::try_exists(&legacy_path).await.ok() != Some(true) {
            continue;
        }
        if tokio_fs::create_dir_all(app_state_dir()).await.is_err() {
            return false;
        }
        if tokio_fs::copy(&legacy_path, &existing_cookie_path)
            .await
            .is_ok()
        {
            request.cookies_file = Some(existing_cookie_path.to_string_lossy().to_string());
            return true;
        }
    }

    false
}

/// 在线程池中执行 Windows 平台的 YouTube WebView Cookie 导出逻辑。
///
/// 读取 Chromium WebView 的 SQLite 数据库和本地密钥需要阻塞式文件/系统调用，
/// 因此这里通过 `spawn_blocking` 避免阻塞异步运行时。
#[cfg(target_os = "windows")]
/// 导出对应的数据或 Cookie 文件。
pub(in crate::app) async fn export_youtube_webview_cookies_from_data_dir() -> Result<PathBuf, String> {
    let data_dir = youtube_webview_data_dir();
    tauri::async_runtime::spawn_blocking(move || {
        export_youtube_webview_cookies_from_data_dir_blocking(&data_dir)
    })
    .await
    .map_err(|err| format!("导出 YouTube WebView Cookie 失败: {err}"))?
}

/// 非 Windows 平台下的占位实现。
///
/// 当前仅实现了 Windows WebView Cookie 解密与导出流程，因此其他平台直接返回
/// 明确的不支持错误，交由上层决定是否回退到其他认证方式。
#[cfg(not(target_os = "windows"))]
/// 导出对应的数据或 Cookie 文件。
pub(in crate::app) async fn export_youtube_webview_cookies_from_data_dir() -> Result<PathBuf, String> {
    Err("当前平台暂不支持直接导出 YouTube WebView Cookie 数据库".to_string())
}

pub(in crate::app) async fn sync_youtube_webview_cookies_from_app(app: &AppHandle) -> Result<PathBuf, String> {
    eprintln!("[youtube-webview-cookie-refresh][backend-start]");
    let app_handle = app.clone();
    let window_cookie_result = tauri::async_runtime::spawn_blocking(move || {
        let windows = app_handle
            .webview_windows()
            .into_iter()
            .filter_map(|(label, window)| {
                let matches_label = label.starts_with("youtube-login-");
                let matches_url = window
                    .url()
                    .ok()
                    .map(|url| is_youtube_login_related_url(url.as_str()))
                    .unwrap_or(false);
                if matches_label || matches_url {
                    Some(window)
                } else {
                    None
                }
            })
            .collect::<Vec<_>>();
        if windows.is_empty() {
            return Err("请先打开 YouTube 登录窗口并完成登录".to_string());
        }

        let mut cookies = Vec::new();
        let mut best_account_hint = None;
        let mut push_cookies = |items: Vec<tauri::webview::Cookie<'static>>| {
            for cookie in items {
                let exists = cookies
                    .iter()
                    .any(|current: &tauri::webview::Cookie<'static>| {
                        current.domain() == cookie.domain()
                            && current.path() == cookie.path()
                            && current.name() == cookie.name()
                    });
                if !exists {
                    cookies.push(cookie);
                }
            }
        };

        for window in windows {
            if let Some(hint) = try_capture_youtube_webview_account_hint_blocking(&window) {
                let should_replace = best_account_hint
                    .as_ref()
                    .map(|current| {
                        youtube_account_hint_score(&hint) > youtube_account_hint_score(current)
                    })
                    .unwrap_or(true);
                if should_replace {
                    best_account_hint = Some(hint);
                }
            }

            push_cookies(
                window
                    .cookies()
                    .map_err(|err| format!("读取当前 YouTube 登录窗口 Cookie 失败: {err}"))?,
            );

            for url in [
                "https://www.youtube.com",
                "https://m.youtube.com",
                "https://studio.youtube.com",
                "https://accounts.google.com",
                "https://www.google.com",
            ] {
                let scoped_url =
                    Url::parse(url).map_err(|err| format!("解析 {url} 失败: {err}"))?;
                let scoped = window
                    .cookies_for_url(scoped_url)
                    .map_err(|err| format!("读取 {url} Cookie 失败: {err}"))?;
                push_cookies(scoped);
            }
        }

        Ok::<
            (
                Vec<tauri::webview::Cookie<'static>>,
                Option<(Option<String>, Option<String>, Option<String>)>,
            ),
            String,
        >((cookies, best_account_hint))
    })
    .await
    .map_err(|err| format!("同步 YouTube 登录窗口 Cookie 失败: {err}"))?;

    match window_cookie_result {
        Ok((cookies, account_hint)) => {
            let cookie_path = save_youtube_webview_cookies(&cookies).await?;
            if let Some((username, avatar, source_url)) = account_hint {
                let _ = save_youtube_webview_account_hint(username, avatar, source_url).await;
            }
            let _ = save_youtube_auth_source_state("webview").await;
            eprintln!(
                "[youtube-webview-cookie-refresh][backend-success] cookie_path={}",
                cookie_path.to_string_lossy()
            );
            let proxy_request = build_proxy_only_download_request(
                Some("system".to_string()),
                None,
                None,
                None,
                None,
            );
            match fetch_youtube_auth_status_from_cookie_file(&cookie_path, "file", Some(&proxy_request)).await {
                Ok(status) => {
                    eprintln!(
                        "[youtube-webview-cookie-refresh][backend-post-check] logged_in={} source={} message={}",
                        status.logged_in,
                        status.source,
                        status.message.as_deref().unwrap_or("-")
                    );
                }
                Err(error) => {
                    eprintln!(
                        "[youtube-webview-cookie-refresh][backend-post-check-failed] error={}",
                        error
                    );
                }
            }
            Ok(cookie_path)
        }
        Err(window_err) => {
            if let Ok(cookie_path) = export_youtube_webview_cookies_from_data_dir().await {
                let _ = save_youtube_auth_source_state("webview").await;
                eprintln!(
                    "[youtube-webview-cookie-refresh][backend-success] cookie_path={} source=data_dir",
                    cookie_path.to_string_lossy()
                );
                let proxy_request = build_proxy_only_download_request(
                    Some("system".to_string()),
                    None,
                    None,
                    None,
                    None,
                );
                match fetch_youtube_auth_status_from_cookie_file(&cookie_path, "file", Some(&proxy_request)).await {
                    Ok(status) => {
                        eprintln!(
                            "[youtube-webview-cookie-refresh][backend-post-check] logged_in={} source={} message={}",
                            status.logged_in,
                            status.source,
                            status.message.as_deref().unwrap_or("-")
                        );
                    }
                    Err(error) => {
                        eprintln!(
                            "[youtube-webview-cookie-refresh][backend-post-check-failed] error={}",
                            error
                        );
                    }
                }
                return Ok(cookie_path);
            }
            eprintln!(
                "[youtube-webview-cookie-refresh][backend-failed] error={}",
                window_err
            );
            Err(window_err)
        }
    }
}

pub(super) fn is_youtube_login_related_url(url: &str) -> bool {
    let normalized = url.trim().to_ascii_lowercase();
    normalized.starts_with("https://www.youtube.com/")
        || normalized == "https://www.youtube.com"
        || normalized.starts_with("https://m.youtube.com/")
        || normalized == "https://m.youtube.com"
        || normalized.starts_with("https://studio.youtube.com/")
        || normalized == "https://studio.youtube.com"
        || normalized.starts_with("https://accounts.google.com/")
        || normalized == "https://accounts.google.com"
        || normalized.starts_with("https://www.google.com/")
        || normalized == "https://www.google.com"
}

/// 在发起 YouTube 下载前，尝试把内置 WebView 中最新的 Cookie 同步到请求中。
///
/// 只有当目标是 YouTube，且用户没有显式指定浏览器 Cookie 来源时，才会尝试导出
/// WebView Cookie，并把生成的 `cookies.txt` 路径挂到请求对象上供后续复用。
pub(in crate::app) async fn refresh_youtube_webview_cookie_file_for_request(
    app: &AppHandle,
    request: &mut DownloadRequest,
) {
    if !is_youtube_url(&request.url) {
        return;
    }

    if request
        .cookies_from_browser
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .is_some()
        && try_prepare_youtube_browser_cookie_file(request)
            .await
            .is_ok()
    {
        return;
    }

    request.cookies_from_browser = None;
    let _ = try_attach_existing_youtube_cookie_file(request).await;

    let Some(cookie_path) = request
        .cookies_file
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(PathBuf::from)
    else {
        return;
    };

    if cookie_path != youtube_webview_cookie_file_path() {
        return;
    }

    if !is_youtube_webview_auth_source().await {
        eprintln!(
            "[youtube-webview-cookie-refresh][precheck-skip] url={} reason=auth_source_not_webview",
            request.url
        );
        return;
    }

    if is_youtube_webview_precheck_fresh() {
        return;
    }

    let auth_status =
        fetch_youtube_auth_status_from_cookie_file(&cookie_path, "file", Some(request)).await;
    if auth_status.as_ref().is_ok_and(|status| status.logged_in) {
        mark_youtube_webview_precheck_verified();
        return;
    }

    if let Ok(ref status) = auth_status {
        eprintln!(
            "[youtube-webview-cookie-refresh][precheck] url={} logged_in=false source={} message={}",
            request.url,
            status.source,
            status.message.as_deref().unwrap_or("-")
        );
    }

    if let Ok(refreshed_path) = sync_youtube_webview_cookies_from_app(app).await {
        request.cookies_file = Some(refreshed_path.to_string_lossy().to_string());
        mark_youtube_webview_precheck_verified();
        eprintln!(
            "[youtube-webview-cookie-refresh][precheck-sync-success] url={} cookie_path={}",
            request.url,
            refreshed_path.to_string_lossy()
        );
    } else {
        invalidate_youtube_webview_precheck_cache();
        eprintln!(
            "[youtube-webview-cookie-refresh][precheck-sync-failed] url={}",
            request.url
        );
    }
}

/// 从 Windows 下的 YouTube WebView 数据目录中导出 Cookie，并写成 Netscape 格式文件。
///
/// 该方法会复制 WebView 的 SQLite Cookie 数据库，读取 `Local State` 中保存的主密钥，
/// 再逐条解密属于 YouTube / Google 域的 Cookie，最终写入应用私有目录下的
/// `youtube-webview.cookies.txt` 文件。
#[cfg(target_os = "windows")]
/// 导出对应的数据或 Cookie 文件。
pub(super) fn export_youtube_webview_cookies_from_data_dir_blocking(
    data_dir: &Path,
) -> Result<PathBuf, String> {
    use rusqlite::Connection;

    std::fs::create_dir_all(app_state_dir()).map_err(|err| format!("创建应用目录失败: {err}"))?;

    let profile_root = data_dir.join("EBWebView");
    let local_state_path = profile_root.join("Local State");
    let cookies_db_path = profile_root.join("Default").join("Network").join("Cookies");
    if !local_state_path.exists() || !cookies_db_path.exists() {
        return Err("当前 YouTube 登录窗口数据目录中未找到 Cookie 数据库".to_string());
    }

    let master_key = load_windows_chromium_master_key(&local_state_path)?;
    let db_copy_path = app_state_dir().join("youtube-webview-cookies.sqlite");
    let wal_copy_path = app_state_dir().join("youtube-webview-cookies.sqlite-wal");
    let shm_copy_path = app_state_dir().join("youtube-webview-cookies.sqlite-shm");
    let _ = std::fs::remove_file(&wal_copy_path);
    let _ = std::fs::remove_file(&shm_copy_path);
    std::fs::copy(&cookies_db_path, &db_copy_path)
        .map_err(|err| format!("复制 WebView Cookie 数据库失败: {err}"))?;
    let cookies_wal_path = cookies_db_path.with_file_name("Cookies-wal");
    if cookies_wal_path.exists() {
        let _ = std::fs::copy(&cookies_wal_path, &wal_copy_path);
    }
    let cookies_shm_path = cookies_db_path.with_file_name("Cookies-shm");
    if cookies_shm_path.exists() {
        let _ = std::fs::copy(&cookies_shm_path, &shm_copy_path);
    }

    let connection = Connection::open(&db_copy_path)
        .map_err(|err| format!("打开 WebView Cookie 数据库失败: {err}"))?;
    let mut statement = connection
        .prepare(
            "SELECT host_key, path, is_secure, expires_utc, name, value, encrypted_value \
             FROM cookies ORDER BY host_key, name",
        )
        .map_err(|err| format!("读取 WebView Cookie 数据库失败: {err}"))?;

    let mut content = String::from("# Netscape HTTP Cookie File\n");
    let mut written = 0usize;
    let rows = statement
        .query_map([], |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, bool>(2)?,
                row.get::<_, i64>(3)?,
                row.get::<_, String>(4)?,
                row.get::<_, String>(5)?,
                row.get::<_, Vec<u8>>(6)?,
            ))
        })
        .map_err(|err| format!("遍历 WebView Cookie 数据库失败: {err}"))?;

    for row in rows {
        let (domain, path, secure, expires_utc, name, value, encrypted_value) =
            row.map_err(|err| format!("解析 WebView Cookie 行失败: {err}"))?;
        if !is_supported_youtube_cookie_domain(&domain) {
            continue;
        }

        let Some(domain) = sanitize_cookie_domain(&domain) else {
            continue;
        };
        let Some(path) = sanitize_cookie_path(&path) else {
            continue;
        };
        let Some(name) = sanitize_cookie_token(&name) else {
            continue;
        };

        let value = if !value.trim().is_empty() {
            value.into_bytes()
        } else {
            let Ok(decrypted) = decrypt_windows_chromium_cookie_value(&master_key, &encrypted_value)
            else {
                continue;
            };
            decrypted
        };
        let value = normalize_windows_webview_cookie_value(&value);
        let value = String::from_utf8_lossy(value).to_string();
        let Some(value) = sanitize_cookie_value(&value) else {
            continue;
        };

        let (domain, include_subdomains) = normalize_cookie_domain_for_netscape(domain);
        let secure = if secure { "TRUE" } else { "FALSE" };
        let expires = chromium_cookie_expires_to_unix(expires_utc);
        content.push_str(&format!(
            "{}\t{}\t{}\t{}\t{}\t{}\t{}\n",
            domain, include_subdomains, path, secure, expires, name, value
        ));
        written += 1;
    }

    if written == 0 {
        return Err("当前 WebView 数据目录中未解析到可用的 YouTube / Google Cookie".to_string());
    }

    let cookie_path = youtube_webview_cookie_file_path();
    std::fs::write(&cookie_path, content)
        .map_err(|err| format!("写入 YouTube WebView Cookie 文件失败: {err}"))?;
    Ok(cookie_path)
}

/// 读取并解密 Windows Chromium/WebView 使用的主密钥。
///
/// Chromium 会把 AES 密钥保存在 `Local State` 的 `os_crypt.encrypted_key` 字段中，
/// 该字段还需要经过 base64 解码和 DPAPI 解密，才能用于后续 Cookie 内容解密。
#[cfg(target_os = "windows")]
/// 加载对应的数据或状态。
pub(super) fn load_windows_chromium_master_key(local_state_path: &Path) -> Result<Vec<u8>, String> {
    let content = std::fs::read_to_string(local_state_path)
        .map_err(|err| format!("读取 WebView Local State 失败: {err}"))?;
    let payload: serde_json::Value = serde_json::from_str(&content)
        .map_err(|err| format!("解析 WebView Local State 失败: {err}"))?;
    let encrypted_key = payload
        .get("os_crypt")
        .and_then(|value| value.get("encrypted_key"))
        .and_then(|value| value.as_str())
        .ok_or_else(|| "WebView Local State 缺少 encrypted_key".to_string())?;
    let encrypted_key =
        base64::Engine::decode(&base64::engine::general_purpose::STANDARD, encrypted_key)
            .map_err(|err| format!("解码 WebView encrypted_key 失败: {err}"))?;
    let encrypted_key = encrypted_key
        .strip_prefix(b"DPAPI")
        .ok_or_else(|| "WebView encrypted_key 缺少 DPAPI 前缀".to_string())?;
    decrypt_windows_dpapi(encrypted_key)
}

/// 解密 Windows Chromium/WebView 存储的单条 Cookie 值。
///
/// 新版 Chromium Cookie 通常采用 `v10` / `v11` 前缀的 AES-GCM 格式；较旧或特殊情况
/// 则可能直接使用 DPAPI 加密，这里会按数据前缀自动选择对应解密方式。
#[cfg(target_os = "windows")]
/// 处理 `decrypt_windows_chromium_cookie_value` 的相关逻辑。
pub(super) fn decrypt_windows_chromium_cookie_value(
    master_key: &[u8],
    encrypted_value: &[u8],
) -> Result<Vec<u8>, String> {
    if encrypted_value.is_empty() {
        return Err("Cookie 加密值为空".to_string());
    }

    if encrypted_value.starts_with(b"v10") || encrypted_value.starts_with(b"v11") {
        if encrypted_value.len() <= 15 {
            return Err("Cookie AES-GCM 数据长度不足".to_string());
        }
        let cipher = aes_gcm::Aes256Gcm::new_from_slice(master_key)
            .map_err(|err| format!("初始化 Cookie AES-GCM 失败: {err}"))?;
        let nonce = aes_gcm::Nonce::from_slice(&encrypted_value[3..15]);
        return cipher
            .decrypt(nonce, &encrypted_value[15..])
            .map_err(|err| format!("解密 Cookie AES-GCM 数据失败: {err}"));
    }

    decrypt_windows_dpapi(encrypted_value)
}

/// 清理 Windows WebView Cookie 解密结果中的异常二进制前缀。
///
/// 某些环境下解密后的值前面会夹带固定长度的非文本头部，而真正的 Cookie 文本位于后段；
/// 这里用启发式规则把这类前缀剥离掉，尽量恢复可用的纯文本 Cookie 值。
#[cfg(target_os = "windows")]
/// 规范化对应输入、路径或结果。
pub(super) fn normalize_windows_webview_cookie_value(value: &[u8]) -> &[u8] {
    if value.len() > 32 {
        let prefix = &value[..32];
        let suffix = &value[32..];
        let prefix_has_binary = prefix.iter().any(|byte| !byte.is_ascii_graphic());
        let suffix_is_text = suffix.iter().all(|byte| !byte.is_ascii_control());
        if prefix_has_binary && suffix_is_text {
            return suffix;
        }
    }
    value
}

/// 把 Chromium 的 `expires_utc` 时间戳转换为 Unix 秒级时间戳。
///
/// Chromium 使用自定义纪元（1601-01-01）并以微秒计数，这里会统一折算到 Unix 时间，
/// 便于写入 Netscape `cookies.txt`。
#[cfg(target_os = "windows")]
/// 处理 `chromium_cookie_expires_to_unix` 的相关逻辑。
pub(super) fn chromium_cookie_expires_to_unix(expires_utc: i64) -> i64 {
    const CHROMIUM_EPOCH_OFFSET_SECONDS: i64 = 11_644_473_600;
    if expires_utc <= 0 {
        0
    } else {
        ((expires_utc / 1_000_000) - CHROMIUM_EPOCH_OFFSET_SECONDS).max(0)
    }
}

/// 调用 Windows DPAPI 解密一段字节数据。
///
/// 这是 Chromium 本地密钥和部分旧版 Cookie 加密值的基础解密步骤。
#[cfg(target_os = "windows")]
/// 处理 `decrypt_windows_dpapi` 的相关逻辑。
pub(super) fn decrypt_windows_dpapi(input: &[u8]) -> Result<Vec<u8>, String> {
    let mut input_copy = input.to_vec();
    let mut input_blob = CRYPT_INTEGER_BLOB {
        cbData: input_copy.len() as u32,
        pbData: input_copy.as_mut_ptr(),
    };
    let mut output_blob = CRYPT_INTEGER_BLOB {
        cbData: 0,
        pbData: std::ptr::null_mut(),
    };
    let ok = unsafe {
        CryptUnprotectData(
            &mut input_blob,
            std::ptr::null_mut(),
            std::ptr::null(),
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            0,
            &mut output_blob,
        )
    };
    if ok == 0 {
        return Err("调用 Windows DPAPI 解密失败".to_string());
    }
    let output =
        unsafe { std::slice::from_raw_parts(output_blob.pbData, output_blob.cbData as usize) }
            .to_vec();
    unsafe {
        LocalFree(output_blob.pbData as _);
    }
    Ok(output)
}

/// 返回保存 YouTube WebView 账号提示信息的 JSON 文件路径。
pub(in crate::app) fn youtube_webview_account_hint_path() -> PathBuf {
    app_state_dir().join("youtube-webview-account.json")
}

pub(in crate::app) fn youtube_auth_source_state_path() -> PathBuf {
    app_state_dir().join("youtube-auth-source.json")
}

pub(in crate::app) async fn load_youtube_auth_source_state() -> String {
    let path = youtube_auth_source_state_path();
    let content = match tokio_fs::read_to_string(path).await {
        Ok(content) => content,
        Err(_) => return "none".to_string(),
    };

    serde_json::from_str::<YoutubeAuthSourceState>(&content)
        .ok()
        .map(|state| state.source.trim().to_ascii_lowercase())
        .filter(|value| matches!(value.as_str(), "none" | "file" | "browser" | "webview"))
        .unwrap_or_else(|| "none".to_string())
}

pub(in crate::app) async fn is_youtube_webview_auth_source() -> bool {
    load_youtube_auth_source_state().await == "webview"
}

pub(in crate::app) async fn save_youtube_auth_source_state(source: &str) -> Result<(), String> {
    let normalized = source.trim().to_ascii_lowercase();
    if !matches!(normalized.as_str(), "none" | "file" | "browser" | "webview") {
        return Err("不支持的 YouTube 认证来源".to_string());
    }

    ensure_app_state_dir().await?;
    let payload = serde_json::to_vec(&YoutubeAuthSourceState {
        source: normalized,
        updated_at: now_seconds(),
    })
    .map_err(|err| format!("序列化 YouTube 认证来源状态失败: {err}"))?;
    tokio_fs::write(youtube_auth_source_state_path(), payload)
        .await
        .map_err(|err| format!("写入 YouTube 认证来源状态失败: {err}"))
}

/// 将从 YouTube WebView 捕获到的 Cookie 集合保存为 Netscape 格式的 `cookies.txt`。
///
/// 该方法会过滤出与 YouTube / Google 登录相关的 Cookie，逐项做域名、路径、名称和值
/// 的安全清洗，然后落盘为 `yt-dlp` 可直接使用的 Cookie 文件。
pub(in crate::app) async fn save_youtube_webview_cookies(
    cookies: &[Cookie<'static>],
) -> Result<PathBuf, String> {
    ensure_app_state_dir().await?;
    let cookie_path = youtube_webview_cookie_file_path();
    let mut content = String::from("# Netscape HTTP Cookie File\n");
    let mut written = 0usize;

    for cookie in cookies.iter().filter(|cookie| {
        cookie
            .domain()
            .map(is_supported_youtube_cookie_domain)
            .unwrap_or(false)
    }) {
        let domain = cookie.domain().unwrap_or("youtube.com");
        let Some(domain) = sanitize_cookie_domain(domain) else {
            continue;
        };
        let (domain, include_subdomains) = normalize_cookie_domain_for_netscape(domain);
        let Some(path_value) = sanitize_cookie_path(cookie.path().unwrap_or("/")) else {
            continue;
        };
        let Some(name) = sanitize_cookie_token(cookie.name()) else {
            continue;
        };
        let Some(value) = sanitize_cookie_value(cookie.value()) else {
            continue;
        };
        let secure = if cookie.secure().unwrap_or(false) {
            "TRUE"
        } else {
            "FALSE"
        };
        let expires = cookie
            .expires_datetime()
            .map(|value| value.unix_timestamp().max(0))
            .or_else(|| {
                cookie
                    .max_age()
                    .map(|value| now_seconds().saturating_add(value.whole_seconds().max(0) as u64) as i64)
            })
            .unwrap_or(0);

        content.push_str(&format!(
            "{}\t{}\t{}\t{}\t{}\t{}\t{}\n",
            domain, include_subdomains, path_value, secure, expires, name, value
        ));
        written += 1;
    }

    if written == 0 {
        return Err(
            "当前 WebView 会话中没有可用的 YouTube / Google Cookie，请先完成登录".to_string(),
        );
    }

    tokio_fs::write(&cookie_path, content)
        .await
        .map_err(|err| format!("写入 YouTube WebView Cookie 文件失败: {err}"))?;
    build_youtube_cookie_header_from_file_async(&cookie_path).await?;
    Ok(cookie_path)
}

/// 保存从 YouTube WebView 推断出的账号提示信息。
///
/// 这些信息主要用于在网络校验失败或 Cookie 状态模糊时，向前端补充最近一次已识别到的
/// 用户名、头像和来源页面，改善登录态展示。
pub(in crate::app) async fn save_youtube_webview_account_hint(
    username: Option<String>,
    avatar: Option<String>,
    source_url: Option<String>,
) -> Result<(), String> {
    ensure_app_state_dir().await?;
    let hint = YoutubeWebviewAccountHint {
        username: username
            .map(|value| value.trim().to_string())
            .filter(|value| !value.is_empty()),
        avatar: avatar
            .map(|value| value.trim().to_string())
            .filter(|value| !value.is_empty()),
        source_url: source_url
            .map(|value| value.trim().to_string())
            .filter(|value| !value.is_empty()),
        captured_at: now_seconds(),
    };
    let payload = serde_json::to_vec(&hint)
        .map_err(|err| format!("序列化 YouTube 登录窗口账号信息失败: {err}"))?;
    tokio_fs::write(youtube_webview_account_hint_path(), payload)
        .await
        .map_err(|err| format!("保存 YouTube 登录窗口账号信息失败: {err}"))?;
    Ok(())
}
