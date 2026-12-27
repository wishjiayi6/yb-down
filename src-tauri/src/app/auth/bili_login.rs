use std::path::Path;
use std::time::Duration;

use reqwest::header::{HeaderMap, HeaderValue, COOKIE};
use reqwest::{Client, Response};
use serde::Deserialize;
use tokio::fs as tokio_fs;

use crate::app::models::{
    BiliAuthStatus, BiliQrLoginPollResult, BiliQrLoginStart, BiliSmsLoginRequest, BiliSmsPrepare,
    BiliSmsSendRequest, BiliSmsSendResult,
};
use crate::app::runtime::now_seconds;
use super::{
    bili_auth_state_path, bili_cookie_path, bili_refresh, browser_cookie_export_path,
    build_auth_status, build_bili_cookie_header_from_file_async, ensure_app_state_dir,
    export_browser_cookies, extract_cookie_info_cookies, extract_login_url_cookies,
    extract_set_cookies, file_modified_unix_seconds, load_bili_auth_status, persist_bili_login,
    remove_bili_browser_cookie_exports, resolve_last_login_at, save_bili_auth_status,
    BiliApiResponse, BiliCookieInfo, BiliQrGenerateData, BiliQrPollData, BiliSmsPrepareData,
    BiliSmsSendData, BiliSmsWebLoginData, BILI_API_ORIGIN, BILI_PASSPORT_ORIGIN, BILI_USER_AGENT,
};

/// 在登录失效时尽量保留上一次识别到的账号信息，方便前端继续展示并允许用户手动退出。
pub(super) fn merge_bili_auth_identity(
    mut status: BiliAuthStatus,
    previous: Option<&BiliAuthStatus>,
) -> BiliAuthStatus {
    let Some(previous) = previous else {
        return status;
    };

    if status.username.is_none() {
        status.username = previous.username.clone();
    }
    if status.avatar.is_none() {
        status.avatar = previous.avatar.clone();
    }
    if status.mid.is_none() {
        status.mid = previous.mid;
    }
    if status.source == "none" && previous.source != "none" {
        status.source = previous.source.clone();
    }
    if status.last_login_at.is_none() {
        status.last_login_at = previous.last_login_at;
    }

    status.account_identified = Some(
        status.username.is_some() || status.avatar.is_some() || status.mid.is_some()
    );
    status
}

/// 读取应用内保存的 B 站登录状态；若本地 Cookie 不存在则返回未登录状态。
pub(in crate::app) async fn get_bili_auth_status() -> Result<BiliAuthStatus, String> {
    let cookie_path = bili_cookie_path();
    if !tokio_fs::try_exists(&cookie_path)
        .await
        .map_err(|err| format!("检查 B 站 Cookie 文件失败: {err}"))?
    {
        return Ok(build_auth_status(
            false,
            "none",
            None,
            None,
            None,
            Some("当前未登录 B 站账号".to_string()),
            None,
        ));
    }

    if let Ok(mut status) = load_bili_auth_status().await {
        status.last_login_at = resolve_last_login_at(status.last_login_at, &cookie_path);
        let needs_refresh = status.logged_in && !status.account_identified.unwrap_or(false);
        if !needs_refresh {
            return Ok(status);
        }

        let effective_source = if status.source.trim().is_empty() || status.source == "none" {
            "app"
        } else {
            status.source.as_str()
        };
        if let Ok(mut refreshed) =
            fetch_bili_nav_status_from_cookie_file(&cookie_path, effective_source).await
        {
            refreshed.last_login_at = resolve_last_login_at(status.last_login_at, &cookie_path);
            let _ = save_bili_auth_status(&refreshed).await;
            return Ok(refreshed);
        }

        return Ok(status);
    }

    if let Ok(mut refreshed) = fetch_bili_nav_status_from_cookie_file(&cookie_path, "app").await
    {
        refreshed.last_login_at = resolve_last_login_at(refreshed.last_login_at, &cookie_path);
        let _ = save_bili_auth_status(&refreshed).await;
        return Ok(refreshed);
    }

    let mut fallback = build_auth_status(
        false,
        "app",
        None,
        None,
        None,
        Some("已检测到本地 B 站 Cookie 文件，但当前登录已失效或 Cookie 已过期".to_string()),
        None,
    );
    fallback.last_login_at = resolve_last_login_at(None, &cookie_path);
    let _ = save_bili_auth_status(&fallback).await;
    Ok(fallback)
}

pub(in crate::app) async fn refresh_bili_auth_status() -> Result<BiliAuthStatus, String> {
    let cookie_path = bili_cookie_path();
    let cached_status = load_bili_auth_status().await.ok();
    let cached_last_login = cached_status.as_ref().and_then(|item| item.last_login_at);

    if !tokio_fs::try_exists(&cookie_path)
        .await
        .map_err(|err| format!("检查 B 站 Cookie 文件失败: {err}"))?
    {
        let status = build_auth_status(
            false,
            "none",
            None,
            None,
            None,
            Some("当前未登录 B 站账号".to_string()),
            None,
        );
        let _ = save_bili_auth_status(&status).await;
        return Ok(status);
    }

    let effective_source = cached_status
        .as_ref()
        .map(|item| item.source.trim())
        .filter(|value| !value.is_empty() && *value != "none")
        .unwrap_or("app");

    let silently_refreshed = bili_refresh::maybe_refresh_bili_cookies_if_needed()
        .await
        .unwrap_or(false);

    match fetch_bili_nav_status_from_cookie_file(&cookie_path, effective_source).await {
        Ok(mut refreshed) => {
            refreshed.last_login_at = if silently_refreshed {
                cached_last_login.or_else(|| file_modified_unix_seconds(&cookie_path))
            } else {
                resolve_last_login_at(cached_last_login, &cookie_path)
            };
            let _ = save_bili_auth_status(&refreshed).await;
            Ok(refreshed)
        }
        Err(_) => {
            let mut fallback = merge_bili_auth_identity(build_auth_status(
                false,
                "app",
                None,
                None,
                None,
                Some("已检测到本地 B 站 Cookie 文件，但当前登录已失效或 Cookie 已过期".to_string()),
                None,
            ), cached_status.as_ref());
            fallback.last_login_at = resolve_last_login_at(fallback.last_login_at, &cookie_path);
            let _ = save_bili_auth_status(&fallback).await;
            Ok(fallback)
        }
    }
}
/// 向 B 站申请扫码登录二维码，返回二维码链接和后续轮询所需的 key。
pub(in crate::app) async fn start_bili_qr_login() -> Result<BiliQrLoginStart, String> {
    let client = bili_client()?;
    let response = client
        .get(format!(
            "{BILI_PASSPORT_ORIGIN}/x/passport-login/web/qrcode/generate"
        ))
        .send()
        .await
        .map_err(|err| format!("获取扫码登录二维码失败: {err}"))?;
    let payload =
        parse_bili_response::<BiliQrGenerateData>(response, "获取扫码登录二维码失败").await?;
    Ok(BiliQrLoginStart {
        qrcode_key: payload.qrcode_key,
        url: payload.url,
    })
}
/// 轮询扫码登录状态；在用户确认登录后提取并持久化 B 站 Cookie。
pub(in crate::app) async fn poll_bili_qr_login(qrcode_key: &str) -> Result<BiliQrLoginPollResult, String> {
    let client = bili_client()?;
    let response = client
        .get(format!(
            "{BILI_PASSPORT_ORIGIN}/x/passport-login/web/qrcode/poll"
        ))
        .query(&[("qrcode_key", qrcode_key)])
        .send()
        .await
        .map_err(|err| format!("轮询扫码登录状态失败: {err}"))?;

    let headers = response.headers().clone();
    let payload = response
        .json::<BiliApiResponse<BiliQrPollData>>()
        .await
        .map_err(|err| format!("轮询扫码登录状态失败: {err}"))?;

    if payload.code != 0 {
        return Err(format!(
            "轮询扫码登录状态失败: {} ({})",
            payload.message, payload.code
        ));
    }

    let Some(data) = payload.data else {
        return Err("轮询扫码登录状态失败: 缺少响应数据".to_string());
    };

    match data.code {
        0 => {
            let auth =
                persist_bili_login_from_sources(&headers, data.url.as_deref(), None, "qrcode")
                    .await?;
            bili_refresh::save_bili_refresh_token(data.refresh_token.as_deref()).await;
            Ok(BiliQrLoginPollResult {
                status: "confirmed".to_string(),
                message: "登录成功".to_string(),
                auth: Some(auth),
            })
        }
        86038 => Ok(BiliQrLoginPollResult {
            status: "expired".to_string(),
            message: "二维码已过期".to_string(),
            auth: None,
        }),
        86090 => Ok(BiliQrLoginPollResult {
            status: "scanned".to_string(),
            message: "已扫码，请在手机上确认".to_string(),
            auth: None,
        }),
        86101 => Ok(BiliQrLoginPollResult {
            status: "pending".to_string(),
            message: "等待扫码".to_string(),
            auth: None,
        }),
        _ => Ok(BiliQrLoginPollResult {
            status: "pending".to_string(),
            message: data.message,
            auth: None,
        }),
    }
}
/// 规范化 B 站短信接口的国家区号：去掉前导 `+`、`00` 与空白，缺失时默认 `"86"`。
pub(super) fn normalize_bili_sms_country_code(raw: &str) -> String {
    let digits = raw
        .trim()
        .trim_start_matches('+')
        .chars()
        .filter(|ch| ch.is_ascii_digit())
        .collect::<String>();
    let normalized = digits.strip_prefix("00").unwrap_or(&digits);
    if normalized.is_empty() {
        "86".to_string()
    } else {
        normalized.to_string()
    }
}

/// 请求 B 站短信登录接口的前置验证码参数。
pub(in crate::app) async fn prepare_bili_sms_login() -> Result<BiliSmsPrepare, String> {
    let client = bili_client()?;
    let response = client
        .get(format!("{BILI_PASSPORT_ORIGIN}/x/passport-login/captcha"))
        .header("Origin", "https://www.bilibili.com")
        .header("Referer", "https://www.bilibili.com/")
        .query(&[("source", "main_web")])
        .send()
        .await
        .map_err(|err| format!("获取短信登录验证码参数失败: {err}"))?;
    let payload =
        parse_bili_response::<BiliSmsPrepareData>(response, "获取短信登录验证码参数失败").await?;
    Ok(BiliSmsPrepare {
        token: payload.token,
        challenge: payload.geetest.challenge,
        gt: payload.geetest.gt,
    })
}
/// 调用 B 站短信接口发送验证码，并返回后续登录所需的 captcha_key。
pub(in crate::app) async fn send_bili_sms_code(
    request: &BiliSmsSendRequest,
) -> Result<BiliSmsSendResult, String> {
    let phone = request.phone.trim();
    if phone.is_empty() {
        return Err("请输入手机号".to_string());
    }
    let cid = normalize_bili_sms_country_code(&request.country_code);
    let client = bili_client()?;
    let response = client
        .post(format!(
            "{BILI_PASSPORT_ORIGIN}/x/passport-login/web/sms/send"
        ))
        .header("Origin", "https://www.bilibili.com")
        .header("Referer", "https://www.bilibili.com/")
        .form(&[
            ("cid", cid.as_str()),
            ("tel", phone),
            ("source", "main_web"),
            ("token", request.token.trim()),
            ("challenge", request.challenge.trim()),
            ("validate", request.validate.trim()),
            ("seccode", request.seccode.trim()),
        ])
        .send()
        .await
        .map_err(|err| format!("发送短信验证码失败: {err}"))?;
    let payload = parse_bili_response::<BiliSmsSendData>(response, "发送短信验证码失败").await?;
    Ok(BiliSmsSendResult {
        captcha_key: payload.captcha_key,
        message: "验证码已发送，请查收手机短信".to_string(),
    })
}
/// 使用短信验证码完成 B 站登录，并把返回的登录状态保存到本地。
pub(in crate::app) async fn login_bili_with_sms(
    request: &BiliSmsLoginRequest,
) -> Result<BiliAuthStatus, String> {
    let phone = request.phone.trim();
    if phone.is_empty() {
        return Err("请输入手机号".to_string());
    }
    let code = request.code.trim();
    if code.is_empty() {
        return Err("请输入短信验证码".to_string());
    }
    let cid = normalize_bili_sms_country_code(&request.country_code);
    let client = bili_client()?;
    let response = client
        .post(format!(
            "{BILI_PASSPORT_ORIGIN}/x/passport-login/web/login/sms"
        ))
        .header("Origin", "https://www.bilibili.com")
        .header("Referer", "https://www.bilibili.com/")
        .form(&[
            ("cid", cid.as_str()),
            ("tel", phone),
            ("code", code),
            ("captcha_key", request.captcha_key.trim()),
            ("source", "main_web"),
            ("go_url", "https://www.bilibili.com"),
            ("keep", "true"),
        ])
        .send()
        .await
        .map_err(|err| format!("短信登录失败: {err}"))?;

    let headers = response.headers().clone();
    let payload = response
        .json::<BiliApiResponse<BiliSmsWebLoginData>>()
        .await
        .map_err(|err| format!("解析短信登录响应失败: {err}"))?;
    if payload.code != 0 {
        return Err(format!(
            "短信登录失败: {} ({})",
            payload.message, payload.code
        ));
    }

    let login_data = payload
        .data
        .ok_or_else(|| "短信登录失败: 缺少响应数据".to_string())?;
    let auth = persist_bili_login_from_sources(
        &headers,
        login_data.url.as_deref(),
        login_data.cookie_info.as_ref(),
        "sms",
    )
    .await?;
    bili_refresh::save_bili_refresh_token(login_data.refresh_token.as_deref()).await;
    Ok(auth)
}
/// 删除应用内保存的 B 站 Cookie 与登录状态文件。
pub(in crate::app) async fn logout_bili_auth() -> Result<(), String> {
    let cookie_path = bili_cookie_path();
    if tokio_fs::try_exists(&cookie_path)
        .await
        .map_err(|err| format!("检查 B 站 Cookie 文件失败: {err}"))?
    {
        tokio_fs::remove_file(&cookie_path)
            .await
            .map_err(|err| format!("删除登录 Cookie 失败: {err}"))?;
    }

    let state_path = bili_auth_state_path();
    if tokio_fs::try_exists(&state_path)
        .await
        .map_err(|err| format!("检查 B 站登录状态文件失败: {err}"))?
    {
        tokio_fs::remove_file(&state_path)
            .await
            .map_err(|err| format!("删除登录状态失败: {err}"))?;
    }

    remove_bili_browser_cookie_exports().await?;
    bili_refresh::clear_bili_refresh_token().await;

    Ok(())
}
/// 导出指定浏览器中的 B 站 Cookie，并据此检测当前浏览器登录状态。
pub(in crate::app) async fn get_bili_browser_auth_status(
    browser: &str,
    profile: Option<&str>,
) -> Result<BiliAuthStatus, String> {
    let browser = browser.trim();
    if browser.is_empty() {
        return Err("浏览器名称不能为空".to_string());
    }

    let export_path = browser_cookie_export_path(browser, profile);
    export_browser_cookies(browser, profile, &export_path).await?;
    let mut auth = fetch_bili_nav_status_from_cookie_file(&export_path, "browser").await?;
    if auth.logged_in {
        ensure_app_state_dir().await?;
        let target_path = bili_cookie_path();
        let temp_path = target_path.with_extension("txt.tmp");
        tokio_fs::copy(&export_path, &temp_path)
            .await
            .map_err(|err| format!("保存浏览器导出的 B站 Cookie 临时文件失败: {err}"))?;
        tokio_fs::rename(&temp_path, &target_path)
            .await
            .map_err(|err| format!("保存浏览器导出的 B站 Cookie 失败: {err}"))?;
        bili_refresh::clear_bili_refresh_token().await;
        auth.last_login_at = Some(now_seconds());
        save_bili_auth_status(&auth).await?;
    }
    Ok(BiliAuthStatus {
        source: profile
            .map(str::trim)
            .filter(|value| !value.is_empty())
            .map(|value| format!("browser:{browser}:{value}"))
            .unwrap_or_else(|| format!("browser:{browser}")),
        ..auth
    })
}

/// 获取对应的数据或状态。
pub(in crate::app) async fn get_bili_cookie_file_path() -> Result<String, String> {
    Ok(bili_cookie_path().to_string_lossy().to_string())
}

/// 从多个可能的来源中提取 B 站登录 Cookie，并完成持久化保存。
///
/// 提取优先级为：
/// 1. HTTP `Set-Cookie` 响应头
/// 2. 登录跳转 URL 中内嵌的 Cookie 参数
/// 3. 接口返回的结构化 Cookie 元数据
pub(super) async fn persist_bili_login_from_sources(
    headers: &HeaderMap,
    login_url: Option<&str>,
    cookie_info: Option<&BiliCookieInfo>,
    source: &str,
) -> Result<BiliAuthStatus, String> {
    let mut cookies = extract_set_cookies(headers);

    if cookies.is_empty() {
        cookies.extend(extract_login_url_cookies(login_url));
    }
    if cookies.is_empty() {
        cookies.extend(extract_cookie_info_cookies(cookie_info));
    }
    if cookies.is_empty() {
        return Err("未能从登录响应中提取有效 Cookie".to_string());
    }

    persist_bili_login(cookies, source).await
}
/// 使用指定的 B 站 Cookie 文件请求导航接口，判断登录状态并提取账号信息。
///
/// 该方法会构造 `Cookie` 请求头访问 `/x/web-interface/nav`，然后根据接口返回判断
/// 是否仍然有效，并在成功时提取昵称、头像、UID 等信息。
pub(super) async fn fetch_bili_nav_status_from_cookie_file(
    cookie_path: &Path,
    source: &str,
) -> Result<BiliAuthStatus, String> {
    let cookie_header = build_bili_cookie_header_from_file_async(cookie_path).await?;
    let client = bili_client()?;
    let mut headers = HeaderMap::new();
    headers.insert(
        COOKIE,
        HeaderValue::from_str(&cookie_header)
            .map_err(|err| format!("构造 B 站 Cookie 请求头失败: {err}"))?,
    );

    let response = client
        .get(format!("{BILI_API_ORIGIN}/x/web-interface/nav"))
        .headers(headers)
        .send()
        .await
        .map_err(|err| format!("获取 B 站登录状态失败: {err}"))?;

    let payload = response
        .json::<serde_json::Value>()
        .await
        .map_err(|err| format!("解析 B 站登录状态失败: {err}"))?;
    let code = payload
        .get("code")
        .and_then(serde_json::Value::as_i64)
        .unwrap_or_default();
    if code != 0 {
        let message = payload
            .get("message")
            .and_then(serde_json::Value::as_str)
            .unwrap_or("未知错误");
        return Err(format!("获取 B 站登录状态失败: {message} ({code})"));
    }

    let data = payload
        .get("data")
        .ok_or_else(|| "获取 B 站登录状态失败: 缺少响应数据".to_string())?;
    let is_login = data
        .get("isLogin")
        .or_else(|| data.get("is_login"))
        .and_then(serde_json::Value::as_bool)
        .unwrap_or(false);
    if !is_login {
        return Ok(build_auth_status(
            false,
            "none",
            None,
            None,
            None,
            Some("当前 Cookie 已失效，请重新登录".to_string()),
            None,
        ));
    }

    Ok(build_auth_status(
        true,
        source,
        data.get("uname")
            .and_then(serde_json::Value::as_str)
            .map(ToString::to_string),
        data.get("face")
            .and_then(serde_json::Value::as_str)
            .map(ToString::to_string),
        data.get("mid").and_then(|value| {
            value.as_u64().or_else(|| {
                value
                    .as_str()
                    .and_then(|text| text.trim().parse::<u64>().ok())
            })
        }),
        Some("已登录 B 站".to_string()),
        Some("account_identified"),
    ))
}
/// 创建或复用 B 站登录相关接口统一使用的 HTTP 客户端连接池。
pub(super) fn bili_client() -> Result<Client, String> {
    static SHARED_CLIENT: std::sync::OnceLock<Result<Client, String>> = std::sync::OnceLock::new();
    SHARED_CLIENT
        .get_or_init(|| {
            Client::builder()
                .user_agent(BILI_USER_AGENT)
                .timeout(Duration::from_secs(20))
                .build()
                .map_err(|err| format!("创建 B 站登录客户端失败: {err}"))
        })
        .clone()
}

/// 解析 B 站接口统一响应包，并在出错时附带调用上下文信息。
///
/// B 站很多接口都返回 `{ code, message, data }` 结构；该方法负责统一校验 `code`
/// 是否为成功值，并把 `data` 提取为目标类型。
pub(super) async fn parse_bili_response<T: for<'de> Deserialize<'de>>(
    response: Response,
    context: &str,
) -> Result<T, String> {
    let payload = response
        .json::<BiliApiResponse<T>>()
        .await
        .map_err(|err| format!("{context}: {err}"))?;

    if payload.code != 0 {
        return Err(format!("{context}: {} ({})", payload.message, payload.code));
    }

    payload
        .data
        .ok_or_else(|| format!("{context}: 缺少响应数据"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalize_bili_sms_country_code_handles_prefixes_and_defaults() {
        assert_eq!(normalize_bili_sms_country_code("+86"), "86");
        assert_eq!(normalize_bili_sms_country_code(" 001 "), "1");
        assert_eq!(normalize_bili_sms_country_code(""), "86");
        assert_eq!(normalize_bili_sms_country_code("   "), "86");
    }

    #[test]
    fn merge_bili_auth_identity_fills_missing_fields_without_overwriting() {
        let target = BiliAuthStatus {
            logged_in: true,
            source: "qr".to_string(),
            username: Some("PrimaryName".to_string()),
            avatar: None,
            mid: None,
            message: None,
            account_identified: None,
            verification_level: None,
            last_login_at: None,
        };
        let fallback = BiliAuthStatus {
            logged_in: true,
            source: "cache".to_string(),
            username: Some("FallbackName".to_string()),
            avatar: Some("https://i0.hdslb.com/avatar.jpg".to_string()),
            mid: Some(42),
            message: None,
            account_identified: None,
            verification_level: None,
            last_login_at: None,
        };
        let merged = merge_bili_auth_identity(target, Some(&fallback));
        assert_eq!(merged.username.as_deref(), Some("PrimaryName"));
        assert_eq!(merged.avatar.as_deref(), Some("https://i0.hdslb.com/avatar.jpg"));
        assert_eq!(merged.mid, Some(42));
        assert_eq!(merged.account_identified, Some(true));
    }
}
