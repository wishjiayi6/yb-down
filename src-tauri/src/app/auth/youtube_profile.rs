use std::path::Path;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use reqwest::header::{HeaderValue, ACCEPT, ACCEPT_LANGUAGE, COOKIE, LOCATION, REFERER};
use reqwest::Client;
use sha1::{Digest, Sha1};

use crate::app::models::{BiliAuthStatus, DownloadRequest};
use crate::app::runtime::configure_http_client_builder;
use super::{
    build_auth_status, build_youtube_cookie_header_from_file_async, extract_json_number_after,
    extract_json_object_after, extract_youtube_account_menu_api_url,
    load_youtube_webview_account_hint, normalize_youtube_avatar_url, status_from_youtube_fallback,
    status_from_youtube_response, youtube_body_has_weak_logged_out_markers,
    youtube_webview_cookie_file_path, YOUTUBE_AUTH_CHECK_URLS, YOUTUBE_USER_AGENT,
};

/// 使用指定的 YouTube Cookie 文件检测当前登录状态。
///
/// 该方法会用 Cookie 访问若干 YouTube 登录检测页面，根据返回 HTML、重定向行为
/// 以及页面中的账号信息推断是否已登录，并尽量提取用户名和头像。
pub(super) async fn fetch_youtube_auth_status_from_cookie_file(
    cookie_path: &Path,
    source: &str,
    proxy_request: Option<&DownloadRequest>,
) -> Result<BiliAuthStatus, String> {
    let cookie_header = match build_youtube_cookie_header_from_file_async(cookie_path).await {
        Ok(cookie_header) => cookie_header,
        Err(error) if is_youtube_cookie_missing_login_state_error(&error) => {
            return Ok(build_auth_status(
                false,
                "none",
                None,
                None,
                None,
                None,
                None,
            ));
        }
        Err(error) => return Err(error),
    };
    let builder = Client::builder()
        .user_agent(YOUTUBE_USER_AGENT)
        .timeout(Duration::from_secs(20))
        .redirect(reqwest::redirect::Policy::none());
    let builder = if let Some(request) = proxy_request {
        configure_http_client_builder(builder, request).await?
    } else {
        builder
    };
    let client = builder
        .build()
        .map_err(|err| format!("创建 YouTube 登录检测客户端失败: {err}"))?;
    let cookie_header = HeaderValue::from_str(&cookie_header)
        .map_err(|err| format!("构造 YouTube Cookie 请求头失败: {err}"))?;
    let mut last_request_error = None;
    let mut best_logged_in_status: Option<BiliAuthStatus> = None;

    for url in YOUTUBE_AUTH_CHECK_URLS {
        let response_result = client
            .get(*url)
            .header(COOKIE, cookie_header.clone())
            .header(
                ACCEPT,
                "text/html,application/xhtml+xml,application/xml;q=0.9,*/*;q=0.8",
            )
            .header(ACCEPT_LANGUAGE, "zh-CN,zh;q=0.9,en;q=0.8")
            .header(REFERER, "https://www.youtube.com/")
            .send()
            .await;

        let response = match response_result {
            Ok(response) => response,
            Err(err) => {
                last_request_error = Some(format!("{url}: {err}"));
                continue;
            }
        };

        if response.status().is_redirection() {
            let location = response
                .headers()
                .get(LOCATION)
                .and_then(|value| value.to_str().ok())
                .unwrap_or_default()
                .to_string();
            if location.contains("accounts.google.com")
                || location.contains("ServiceLogin")
                || location.contains("signin")
            {
                let message = if location.contains("CookieMismatch") {
                    "当前 YouTube Cookie 冲突或不一致，请重新导出并应用".to_string()
                } else {
                    "当前 YouTube Cookie 已失效，页面要求重新登录".to_string()
                };
                return Ok(build_auth_status(
                    false,
                    source,
                    None,
                    None,
                    None,
                    Some(message),
                    None,
                ));
            }
            continue;
        }

        let body = response
            .text()
            .await
            .map_err(|err| format!("读取 YouTube 登录检测响应失败: {err}"))?;
        let normalized_body = body.to_ascii_lowercase();
        let has_weak_logged_out_markers =
            youtube_body_has_weak_logged_out_markers(&normalized_body);
        let (mut username, mut avatar) = extract_youtube_profile_from_html(&body);
        if username.is_none() && !has_weak_logged_out_markers {
            if let Some((menu_username, menu_avatar)) =
                fetch_youtube_account_menu_profile(&client, &cookie_header, &body).await
            {
                if username.is_none() {
                    username = menu_username;
                }
                if menu_avatar.is_some() {
                    avatar = menu_avatar;
                }
            }
        }
        let status = status_from_youtube_response(
            source,
            username.clone(),
            avatar.clone(),
            has_weak_logged_out_markers,
        );
        if !status.logged_in || status.username.is_some() {
            return Ok(status);
        }
        let should_replace = best_logged_in_status
            .as_ref()
            .map(|current| current.avatar.is_none() && status.avatar.is_some())
            .unwrap_or(true);
        if should_replace {
            best_logged_in_status = Some(status);
        }
    }

    if let Some(status) = best_logged_in_status {
        return Ok(status);
    }

    let local_hint = if cookie_path == youtube_webview_cookie_file_path().as_path() {
        load_youtube_webview_account_hint().await
    } else {
        None
    };
    let fallback_error = last_request_error.unwrap_or_else(|| "未获得可用响应".to_string());
    let username = local_hint.as_ref().and_then(|hint| hint.username.clone());
    let avatar = local_hint.as_ref().and_then(|hint| hint.avatar.clone());

    let status = status_from_youtube_fallback(
        source,
        fallback_error.clone(),
        username.clone(),
        avatar.clone(),
    );
    Ok(status)
}

pub(super) fn is_youtube_cookie_missing_login_state_error(error: &str) -> bool {
    error.contains("当前 cookies.txt 中没有可用的 YouTube / Google Cookie")
        || error.contains("当前 cookies.txt 中没有检测到 YouTube / Google 登录 Cookie")
}

/// 从已登录的 YouTube 页面 HTML 中提取账号显示名和头像地址。
pub(super) fn extract_youtube_profile_from_html(body: &str) -> (Option<String>, Option<String>) {
    let username = [
        "\"accountName\":\"",
        "\"accountName\":{\"simpleText\":\"",
        "\"accountName\":{\"runs\":[{\"text\":\"",
        "\"ownerChannelName\":\"",
        "\"ownerChannelName\":{\"runs\":[{\"text\":\"",
        "\"channelName\":\"",
        "\"displayName\":\"",
    ]
    .into_iter()
    .find_map(|marker| extract_json_string_after(body, marker))
    .filter(|value| !value.trim().is_empty())
    .filter(|value| value.trim() != "YouTube");

    let avatar = [
        "\"accountPhoto\":{\"thumbnails\":[{\"url\":\"",
        "\"avatar\":{\"thumbnails\":[{\"url\":\"",
        "\"image\":{\"thumbnails\":[{\"url\":\"",
    ]
    .into_iter()
    .find_map(|marker| extract_json_string_after(body, marker))
    .and_then(|value| normalize_youtube_avatar_url(&value));

    (username, avatar)
}

/// 从 HTML 文本中截取某个标记后面的 JSON 字符串值，并完成反转义解析。
pub(super) fn extract_json_string_after(body: &str, marker: &str) -> Option<String> {
    let start = body.find(marker)? + marker.len();
    let remainder = body.get(start..)?;
    let mut escaped = false;
    let mut raw = String::new();

    for ch in remainder.chars() {
        if escaped {
            raw.push('\\');
            raw.push(ch);
            escaped = false;
            continue;
        }

        match ch {
            '\\' => escaped = true,
            '"' => break,
            _ => raw.push(ch),
        }
    }

    if raw.is_empty() {
        return None;
    }

    serde_json::from_str::<String>(&format!("\"{raw}\"")).ok()
}

/// 构建YouTubesapisidauthorization。
pub(super) fn build_youtube_sapisid_authorization(cookie_header: &str) -> Option<String> {
    let timestamp = SystemTime::now().duration_since(UNIX_EPOCH).ok()?.as_secs();
    let origin = "https://www.youtube.com";
    let make_hash = |scheme: &str, value: &str| {
        let input = format!("{timestamp} {value} {origin}");
        let digest = Sha1::digest(input.as_bytes());
        format!("{scheme} {timestamp}_{:x}", digest)
    };

    let sapisid = extract_cookie_value_from_header(cookie_header, "SAPISID");
    let sapisid_1p = extract_cookie_value_from_header(cookie_header, "__Secure-1PAPISID");
    let sapisid_3p = extract_cookie_value_from_header(cookie_header, "__Secure-3PAPISID");

    let mut tokens = Vec::new();
    if let Some(value) = sapisid
        .as_deref()
        .or(sapisid_3p.as_deref())
        .or(sapisid_1p.as_deref())
    {
        tokens.push(make_hash("SAPISIDHASH", value));
    }
    if let Some(value) = sapisid_1p.as_deref() {
        tokens.push(make_hash("SAPISID1PHASH", value));
    }
    if let Some(value) = sapisid_3p.as_deref() {
        tokens.push(make_hash("SAPISID3PHASH", value));
    }

    if tokens.is_empty() {
        None
    } else {
        Some(tokens.join(" "))
    }
}

/// 从 YouTube 文本 JSON 节点中提取显示字符串（兼容 `simpleText`、`runs` 与纯字符串）。
pub(super) fn extract_youtube_json_text(value: &serde_json::Value) -> Option<String> {
    if let Some(text) = value.as_str() {
        let trimmed = text.trim();
        if !trimmed.is_empty() && trimmed != "YouTube" {
            return Some(trimmed.to_string());
        }
    }
    if let Some(text) = value.get("simpleText").and_then(serde_json::Value::as_str) {
        let trimmed = text.trim();
        if !trimmed.is_empty() && trimmed != "YouTube" {
            return Some(trimmed.to_string());
        }
    }
    if let Some(runs) = value.get("runs").and_then(serde_json::Value::as_array) {
        let joined = runs
            .iter()
            .filter_map(|item| item.get("text").and_then(serde_json::Value::as_str))
            .collect::<String>();
        let trimmed = joined.trim();
        if !trimmed.is_empty() && trimmed != "YouTube" {
            return Some(trimmed.to_string());
        }
    }
    None
}

/// 从 YouTube 缩略图 JSON 节点中提取头像 URL。
pub(super) fn extract_youtube_json_thumbnail_url(value: &serde_json::Value) -> Option<String> {
    value
        .get("thumbnails")
        .and_then(serde_json::Value::as_array)
        .and_then(|thumbnails| {
            thumbnails
                .iter()
                .rev()
                .find_map(|item| item.get("url").and_then(serde_json::Value::as_str))
        })
        .and_then(normalize_youtube_avatar_url)
}

/// 递归遍历 YouTube `account_menu` 接口 JSON，提取当前激活账号的用户名和头像。
pub(super) fn extract_youtube_profile_from_account_menu_json(
    value: &serde_json::Value,
) -> (Option<String>, Option<String>) {
    fn visit(
        node: &serde_json::Value,
        primary_name: &mut Option<String>,
        fallback_handle: &mut Option<String>,
        fallback_email: &mut Option<String>,
        avatar: &mut Option<String>,
    ) {
        match node {
            serde_json::Value::Object(map) => {
                if let Some(header) = map.get("activeAccountHeaderRenderer") {
                    if primary_name.is_none() {
                        *primary_name = header
                            .get("accountName")
                            .and_then(extract_youtube_json_text);
                    }
                    if fallback_handle.is_none() {
                        *fallback_handle = header
                            .get("channelHandle")
                            .and_then(extract_youtube_json_text);
                    }
                    if fallback_email.is_none() {
                        *fallback_email =
                            header.get("email").and_then(extract_youtube_json_text);
                    }
                    if avatar.is_none() {
                        *avatar = header
                            .get("accountPhoto")
                            .and_then(extract_youtube_json_thumbnail_url);
                    }
                }
                if let Some(account_item) = map.get("accountItemRenderer") {
                    let is_selected = account_item
                        .get("isSelected")
                        .and_then(serde_json::Value::as_bool)
                        .unwrap_or(false);
                    if is_selected {
                        if primary_name.is_none() {
                            *primary_name = account_item
                                .get("accountName")
                                .and_then(extract_youtube_json_text);
                        }
                        if fallback_handle.is_none() {
                            *fallback_handle = account_item
                                .get("channelHandle")
                                .and_then(extract_youtube_json_text);
                        }
                        if avatar.is_none() {
                            *avatar = account_item
                                .get("accountPhoto")
                                .and_then(extract_youtube_json_thumbnail_url);
                        }
                    }
                }
                for child in map.values() {
                    visit(child, primary_name, fallback_handle, fallback_email, avatar);
                }
            }
            serde_json::Value::Array(items) => {
                for item in items {
                    visit(item, primary_name, fallback_handle, fallback_email, avatar);
                }
            }
            _ => {}
        }
    }

    let mut primary_name = None;
    let mut fallback_handle = None;
    let mut fallback_email = None;
    let mut avatar = None;
    visit(
        value,
        &mut primary_name,
        &mut fallback_handle,
        &mut fallback_email,
        &mut avatar,
    );
    (
        primary_name.or(fallback_handle).or(fallback_email),
        avatar,
    )
}

/// 提取对应内容中的关键字段。
pub(super) fn extract_cookie_value_from_header(cookie_header: &str, name: &str) -> Option<String> {
    cookie_header
        .split(';')
        .map(str::trim)
        .filter(|pair| !pair.is_empty())
        .filter_map(|pair| pair.split_once('='))
        .find_map(|(cookie_name, value)| {
            (cookie_name.trim() == name).then(|| value.trim().to_string())
        })
}

/// 获取对应远端接口的响应数据。
pub(super) async fn fetch_youtube_account_menu_profile(
    client: &Client,
    cookie_header: &HeaderValue,
    body: &str,
) -> Option<(Option<String>, Option<String>)> {
    let api_key = extract_json_string_after(body, "\"INNERTUBE_API_KEY\":\"")?;
    let client_version = extract_json_string_after(body, "\"INNERTUBE_CLIENT_VERSION\":\"")
        .unwrap_or_else(|| "2.20250509.01.00".to_string());
    let client_name = extract_json_number_after(body, "\"INNERTUBE_CLIENT_NAME\":")
        .unwrap_or_else(|| "1".to_string());
    let endpoint = extract_youtube_account_menu_api_url(body)
        .unwrap_or_else(|| "/youtubei/v1/account/account_menu".to_string());
    let context = extract_json_object_after(body, "\"INNERTUBE_CONTEXT\":")
        .and_then(|raw| serde_json::from_str::<serde_json::Value>(&raw).ok())
        .unwrap_or_else(|| {
            serde_json::json!({
                "client": {
                    "clientName": "WEB",
                    "clientVersion": client_version,
                    "hl": "en",
                }
            })
        });
    let api_url = if endpoint.starts_with("http://") || endpoint.starts_with("https://") {
        if endpoint.contains("?") {
            format!("{endpoint}&prettyPrint=false&key={api_key}")
        } else {
            format!("{endpoint}?prettyPrint=false&key={api_key}")
        }
    } else {
        format!("https://www.youtube.com{endpoint}?prettyPrint=false&key={api_key}")
    };
    let payload = serde_json::json!({ "context": context });
    let authorization = build_youtube_sapisid_authorization(cookie_header.to_str().ok()?);
    let session_index = extract_json_string_after(body, "\"SESSION_INDEX\":\"")
        .or_else(|| extract_json_number_after(body, "\"SESSION_INDEX\":"))
        .unwrap_or_else(|| "0".to_string());
    let visitor_data = extract_json_string_after(body, "\"VISITOR_DATA\":\"");

    let mut request = client
        .post(api_url.as_str())
        .header(COOKIE, cookie_header.clone())
        .header(ACCEPT, "application/json, text/plain, */*")
        .header(ACCEPT_LANGUAGE, "zh-CN,zh;q=0.9,en;q=0.8")
        .header(REFERER, "https://www.youtube.com/")
        .header("Origin", "https://www.youtube.com")
        .header("X-Origin", "https://www.youtube.com")
        .header("X-Goog-AuthUser", session_index.as_str())
        .header("X-Youtube-Client-Name", client_name.as_str())
        .header("X-Youtube-Client-Version", client_version.as_str())
        .json(&payload);
    if let Some(visitor) = visitor_data.as_deref() {
        request = request.header("X-Goog-Visitor-Id", visitor);
    }
    if let Some(auth_value) = authorization.as_deref() {
        request = request.header("Authorization", auth_value);
    }

    let response = match request.send().await {
        Ok(response) => response,
        Err(_) => {
            return None;
        }
    };

    let menu_text = match response.text().await {
        Ok(text) => text,
        Err(_) => {
            return None;
        }
    };
    let (mut username, mut avatar) = serde_json::from_str::<serde_json::Value>(&menu_text)
        .ok()
        .map(|json| extract_youtube_profile_from_account_menu_json(&json))
        .unwrap_or((None, None));
    if username.is_none() || avatar.is_none() {
        let (fallback_username, fallback_avatar) = extract_youtube_profile_from_html(&menu_text);
        if username.is_none() {
            username = fallback_username;
        }
        if avatar.is_none() {
            avatar = fallback_avatar;
        }
    }
    if username.is_none() && avatar.is_none() {
        None
    } else {
        Some((username, avatar))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extract_cookie_value_from_header_supports_compact_and_spaced_semicolons() {
        assert_eq!(
            extract_cookie_value_from_header("SAPISID=abc123; SID=xyz", "SID").as_deref(),
            Some("xyz")
        );
        assert_eq!(
            extract_cookie_value_from_header("SAPISID=abc123;SID=xyz;__Secure-3PAPISID=tok", "SID")
                .as_deref(),
            Some("xyz")
        );
        assert_eq!(
            extract_cookie_value_from_header("  foo = bar ;  baz=qux ", "foo").as_deref(),
            Some("bar")
        );
        assert_eq!(
            extract_cookie_value_from_header("SAPISID=abc", "MISSING"),
            None
        );
    }
}
