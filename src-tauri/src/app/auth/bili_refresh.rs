//! B站 Web 端 Cookie 自动检查与静默续期模块。
//!
//! 遵循 B站官方 Web 续期协议：
//! 1. `GET /x/passport-login/web/cookie/info` 检查是否需要续期；
//! 2. 使用固定 RSA 公钥 (RSA-OAEP SHA-256) 生成 `CorrespondPath`；
//! 3. `GET https://www.bilibili.com/correspond/1/{correspond_path}` 提取 `refresh_csrf`；
//! 4. `POST /x/passport-login/web/cookie/refresh` 换取新 Cookie 与新 `refresh_token`；
//! 5. `POST /x/passport-login/web/confirm/refresh` 确认刷新使旧 `refresh_token` 失效。

use std::path::PathBuf;
use std::sync::OnceLock;

use reqwest::header::{HeaderMap, HeaderValue, COOKIE};
use rsa::pkcs8::DecodePublicKey;
use serde::{Deserialize, Serialize};
use tokio::fs as tokio_fs;
use tokio::sync::Mutex as AsyncMutex;

use crate::app::runtime::now_seconds;
use crate::app::{app_state_dir, deserialize_optional_u64};
use super::{
    bili_client, bili_cookie_path, build_bili_cookie_header_from_file_async, ensure_app_state_dir,
    extract_set_cookies, parse_bili_response, save_bili_cookie_file, BILI_PASSPORT_ORIGIN,
};
use rsa::{Oaep, RsaPublicKey};
use sha2::Sha256;
use std::sync::atomic::{AtomicU64, Ordering};

/// B站官方 Web Cookie 续期固定 RSA 公钥（1024-bit）。
const BILI_CORRESPOND_RSA_PUBLIC_KEY_PEM: &str = "\
-----BEGIN PUBLIC KEY-----
MIGfMA0GCSqGSIb3DQEBAQUAA4GNADCBiQKBgQDLgd2OAkcGVtoE3ThUREbio0Eg
Uc/prcajMKXvkCKFCWhJYJcLkcM2DKKcSeFpD/j6Boy538YXnR6VhcuUJOhH2x71
nzPjfdTcqMz7djHum0qPZA0AyCBDABUqCrfNgCiJ00Ra7GmRj+YCK1NJEuewlb40
JNrRuoEUXpabUzGB8QIDAQAB
-----END PUBLIC KEY-----";

/// 自动检查是否需要续期的冷却间隔（12 小时）。
const BILI_COOKIE_REFRESH_CHECK_COOLDOWN_SECONDS: u64 = 12 * 60 * 60;

static LAST_BILI_REFRESH_CHECK_AT: AtomicU64 = AtomicU64::new(0);

#[derive(Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct BiliRefreshTokenState {
    refresh_token: String,
    updated_at: u64,
}

#[derive(Debug, Deserialize)]
struct BiliCookieInfoResponseData {
    #[serde(default)]
    refresh: bool,
    #[serde(default, deserialize_with = "deserialize_optional_u64")]
    timestamp: Option<u64>,
}

#[derive(Debug, Deserialize)]
struct BiliCookieRefreshResponseData {
    #[serde(default)]
    status: i64,
    #[serde(default)]
    message: String,
    refresh_token: Option<String>,
}

/// 返回本地保存 B 站 `refresh_token` 的文件路径。
fn bili_refresh_token_path() -> PathBuf {
    app_state_dir().join("bili-refresh-token.json")
}

static BILI_REFRESH_MUTEX: OnceLock<AsyncMutex<()>> = OnceLock::new();

/// 持久化保存 B 站 `refresh_token`（原子写入，返回写入结果）。
async fn save_bili_refresh_token_checked(
    refresh_token: &str,
    reset_cooldown: bool,
) -> Result<(), String> {
    let token = refresh_token.trim();
    if token.is_empty() {
        return Err("B 站 refresh_token 为空".to_string());
    }
    ensure_app_state_dir().await?;
    let state = BiliRefreshTokenState {
        refresh_token: token.to_string(),
        updated_at: now_seconds(),
    };
    let content = serde_json::to_string_pretty(&state)
        .map_err(|err| format!("序列化 B 站 refresh_token 失败: {err}"))?;
    let target_path = bili_refresh_token_path();
    let temp_path = target_path.with_extension(format!("json.{}.tmp", uuid::Uuid::new_v4()));
    tokio_fs::write(&temp_path, content)
        .await
        .map_err(|err| format!("写入 B 站 refresh_token 临时文件失败: {err}"))?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(&temp_path, std::fs::Permissions::from_mode(0o600));
    }
    tokio_fs::rename(&temp_path, &target_path)
        .await
        .map_err(|err| {
            let _ = std::fs::remove_file(&temp_path);
            format!("替换 B 站 refresh_token 文件失败: {err}")
        })?;
    if reset_cooldown {
        LAST_BILI_REFRESH_CHECK_AT.store(0, Ordering::Relaxed);
    }
    Ok(())
}

/// 持久化保存 B 站 `refresh_token`。
pub(super) async fn save_bili_refresh_token(refresh_token: Option<&str>) {
    let Some(token) = refresh_token.map(str::trim).filter(|value| !value.is_empty()) else {
        return;
    };
    let _ = save_bili_refresh_token_checked(token, true).await;
}

/// 读取本地保存的 B 站 `refresh_token`。
async fn load_bili_refresh_token() -> Option<String> {
    let content = tokio_fs::read_to_string(bili_refresh_token_path())
        .await
        .ok()?;
    serde_json::from_str::<BiliRefreshTokenState>(&content)
        .ok()
        .map(|state| state.refresh_token.trim().to_string())
        .filter(|value| !value.is_empty())
}

/// 清除本地保存的 B 站 `refresh_token` 并重置检查冷却。
pub(super) async fn clear_bili_refresh_token() {
    let _ = tokio_fs::remove_file(bili_refresh_token_path()).await;
    LAST_BILI_REFRESH_CHECK_AT.store(0, Ordering::Relaxed);
}

/// 从 `Cookie` 请求头字符串中提取 `bili_jct`（即 CSRF token）。
pub(super) fn extract_bili_csrf_from_cookie_header(cookie_header: &str) -> Option<String> {
    for part in cookie_header.split(';') {
        let Some((name, value)) = part.trim().split_once('=') else {
            continue;
        };
        if name.trim() == "bili_jct" {
            let trimmed = value.trim();
            if !trimmed.is_empty() {
                return Some(trimmed.to_string());
            }
        }
    }
    None
}

/// 使用 B站官方固定 RSA 公钥对 `refresh_{timestamp_ms}` 做 RSA-OAEP(SHA-256) 加密并转为小写十六进制。
pub(super) fn compute_bili_correspond_path(timestamp_ms: u64) -> Result<String, String> {
    static CACHED_KEY: std::sync::OnceLock<Result<RsaPublicKey, String>> =
        std::sync::OnceLock::new();
    let public_key = CACHED_KEY
        .get_or_init(|| {
            RsaPublicKey::from_public_key_pem(BILI_CORRESPOND_RSA_PUBLIC_KEY_PEM)
                .map_err(|err| format!("解析 B 站续期 RSA 公钥失败: {err}"))
        })
        .as_ref()
        .map_err(Clone::clone)?;
    let mut rng = rand::thread_rng();
    let padding = Oaep::new::<Sha256>();
    let plaintext = format!("refresh_{timestamp_ms}");
    let encrypted = public_key
        .encrypt(&mut rng, padding, plaintext.as_bytes())
        .map_err(|err| format!("计算 B 站 CorrespondPath 失败: {err}"))?;

    let mut hex = String::with_capacity(encrypted.len() * 2);
    for byte in encrypted {
        use std::fmt::Write;
        let _ = write!(&mut hex, "{byte:02x}");
    }
    Ok(hex)
}

/// 从 `/correspond/1/{correspond_path}` 页面 HTML 中提取 `<div id="1-name">...</div>` 内的 `refresh_csrf`。
pub(super) fn extract_refresh_csrf_from_html(html: &str) -> Option<String> {
    let marker = "id=\"1-name\"";
    let start = html.find(marker)?;
    let after_marker = &html[start + marker.len()..];
    let open_end = after_marker.find('>')?;
    let content_start = &after_marker[open_end + 1..];
    let close_start = content_start.find("</div>")?;
    let csrf = content_start[..close_start].trim();
    if csrf.is_empty() {
        None
    } else {
        Some(csrf.to_string())
    }
}

/// 检查 B 站 Cookie 是否需要续期；若需要且本地存在 `refresh_token`，则静默完成续期并更新本地 Cookie。
///
/// 返回 `Ok(true)` 表示已完成一次 Cookie 续期，`Ok(false)` 表示无需续期或跳过。
pub(super) async fn maybe_refresh_bili_cookies_if_needed() -> Result<bool, String> {
    let _refresh_guard = BILI_REFRESH_MUTEX
        .get_or_init(|| AsyncMutex::new(()))
        .lock()
        .await;

    let Some(old_refresh_token) = load_bili_refresh_token().await else {
        return Ok(false);
    };

    let now = now_seconds();
    let last_check = LAST_BILI_REFRESH_CHECK_AT.load(Ordering::Relaxed);
    if last_check > 0 && now.saturating_sub(last_check) < BILI_COOKIE_REFRESH_CHECK_COOLDOWN_SECONDS {
        return Ok(false);
    }

    let cookie_path = bili_cookie_path();
    let cookie_header = build_bili_cookie_header_from_file_async(&cookie_path).await?;
    let Some(csrf) = extract_bili_csrf_from_cookie_header(&cookie_header) else {
        return Ok(false);
    };

    let client = bili_client()?;
    let mut auth_headers = HeaderMap::new();
    auth_headers.insert(
        COOKIE,
        HeaderValue::from_str(&cookie_header)
            .map_err(|err| format!("构造 B 站续期 Cookie 请求头失败: {err}"))?,
    );

    // 1. 检查是否需要刷新
    let info_resp = client
        .get(format!(
            "{BILI_PASSPORT_ORIGIN}/x/passport-login/web/cookie/info"
        ))
        .headers(auth_headers.clone())
        .query(&[("csrf", csrf.as_str())])
        .send()
        .await
        .map_err(|err| format!("检查 B 站 Cookie 续期状态失败: {err}"))?;
    let info_data =
        parse_bili_response::<BiliCookieInfoResponseData>(info_resp, "检查 B 站 Cookie 续期状态失败")
            .await?;

    if !info_data.refresh {
        LAST_BILI_REFRESH_CHECK_AT.store(now_seconds(), Ordering::Relaxed);
        return Ok(false);
    }

    let timestamp_ms = info_data.timestamp.unwrap_or_else(|| now.saturating_mul(1000));
    // 2. 生成 CorrespondPath 并获取 refresh_csrf
    let correspond_path = compute_bili_correspond_path(timestamp_ms)?;
    let correspond_html = client
        .get(format!("https://www.bilibili.com/correspond/1/{correspond_path}"))
        .headers(auth_headers.clone())
        .send()
        .await
        .map_err(|err| format!("获取 B 站 refresh_csrf 页面失败: {err}"))?
        .error_for_status()
        .map_err(|err| format!("获取 B 站 refresh_csrf 页面失败: {err}"))?
        .text()
        .await
        .map_err(|err| format!("读取 B 站 refresh_csrf 页面失败: {err}"))?;
    let refresh_csrf = extract_refresh_csrf_from_html(&correspond_html)
        .ok_or_else(|| "未能从 B 站续期页面提取 refresh_csrf".to_string())?;

    // 3. 调用 cookie/refresh 换取新 Cookie 与新 refresh_token
    let refresh_resp = client
        .post(format!(
            "{BILI_PASSPORT_ORIGIN}/x/passport-login/web/cookie/refresh"
        ))
        .headers(auth_headers)
        .form(&[
            ("csrf", csrf.as_str()),
            ("refresh_csrf", refresh_csrf.as_str()),
            ("source", "main_web"),
            ("refresh_token", old_refresh_token.as_str()),
        ])
        .send()
        .await
        .map_err(|err| format!("刷新 B 站 Cookie 失败: {err}"))?;

    let new_set_cookies = extract_set_cookies(refresh_resp.headers());
    let refresh_data =
        parse_bili_response::<BiliCookieRefreshResponseData>(refresh_resp, "刷新 B 站 Cookie 失败")
            .await?;
    if refresh_data.status != 0 {
        return Err(format!(
            "刷新 B 站 Cookie 失败: {} ({})",
            refresh_data.message, refresh_data.status
        ));
    }
    if new_set_cookies.is_empty() {
        return Err("刷新 B 站 Cookie 失败: 响应未返回新 Cookie".to_string());
    }
    let Some(new_refresh_token) = refresh_data
        .refresh_token
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
    else {
        return Err("刷新 B 站 Cookie 失败: 响应缺少新 refresh_token".to_string());
    };

    // 4. 保存新 Cookie 与新 refresh_token（若写入新 token 失败则中止确认刷新，避免旧 token 失效）
    save_bili_cookie_file(&new_set_cookies).await?;
    save_bili_refresh_token_checked(new_refresh_token, false).await?;

    // 5. 用新 Cookie 中的 bili_jct + 旧 refresh_token 确认刷新（失败不回滚，新 Cookie 已生效）
    if let Ok(new_cookie_header) = build_bili_cookie_header_from_file_async(&cookie_path).await {
        if let Some(new_csrf) = extract_bili_csrf_from_cookie_header(&new_cookie_header) {
            if let Ok(header_val) = HeaderValue::from_str(&new_cookie_header) {
                let mut confirm_headers = HeaderMap::new();
                confirm_headers.insert(COOKIE, header_val);
                let _ = client
                    .post(format!(
                        "{BILI_PASSPORT_ORIGIN}/x/passport-login/web/confirm/refresh"
                    ))
                    .headers(confirm_headers)
                    .form(&[
                        ("csrf", new_csrf.as_str()),
                        ("refresh_token", old_refresh_token.as_str()),
                    ])
                    .send()
                    .await;
            }
        }
    }

    LAST_BILI_REFRESH_CHECK_AT.store(now_seconds(), Ordering::Relaxed);
    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn compute_bili_correspond_path_produces_256_lowercase_hex_chars() {
        let path = compute_bili_correspond_path(1_700_000_000_000).expect("rsa encrypt ok");
        assert_eq!(path.len(), 256);
        assert!(path.chars().all(|ch| matches!(ch, '0'..='9' | 'a'..='f')));
    }

    #[test]
    fn extract_refresh_csrf_from_html_reads_target_div() {
        let html = r#"<html><body><div id="1-name">abc123def456</div></body></html>"#;
        assert_eq!(
            extract_refresh_csrf_from_html(html),
            Some("abc123def456".to_string())
        );
        assert_eq!(extract_refresh_csrf_from_html("<html></html>"), None);
    }

    #[test]
    fn extract_bili_csrf_from_cookie_header_finds_bili_jct() {
        let header = "SESSDATA=xyz; bili_jct=csrf_token_123; DedeUserID=42";
        assert_eq!(
            extract_bili_csrf_from_cookie_header(header),
            Some("csrf_token_123".to_string())
        );
        assert_eq!(extract_bili_csrf_from_cookie_header("SESSDATA=xyz"), None);
    }
}
