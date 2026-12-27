use crate::app::models::BiliAuthStatus;
use super::build_auth_status;

/// 根据 YouTube 在线响应内容构建最终登录状态对象。
pub(super) fn status_from_youtube_response(
    source: &str,
    username: Option<String>,
    avatar: Option<String>,
    has_weak_logged_out_markers: bool,
) -> BiliAuthStatus {
    if has_weak_logged_out_markers && username.is_none() && avatar.is_none() {
        return build_auth_status(
            false,
            source,
            None,
            None,
            None,
            Some("当前 YouTube Cookie 未确认登录，页面返回未登录状态".to_string()),
            None,
        );
    }

    let message = match (&username, &avatar) {
        (Some(name), Some(_)) => format!("已识别 YouTube 账号 {name}"),
        (Some(name), None) => format!("已识别 YouTube 账号 {name}"),
        (None, Some(_)) => "已识别 YouTube 账号头像".to_string(),
        (None, None) => "YouTube 登录状态已确认".to_string(),
    };

    let verification_level = if username.is_some() || avatar.is_some() {
        "account_identified"
    } else {
        "login_confirmed"
    };

    build_auth_status(
        true,
        source,
        username,
        avatar,
        None,
        Some(message),
        Some(verification_level),
    )
}

/// 在在线校验失败时，结合本地提示信息构建回退登录状态对象。
pub(super) fn status_from_youtube_fallback(
    source: &str,
    fallback_error: String,
    username: Option<String>,
    avatar: Option<String>,
) -> BiliAuthStatus {
    let is_network_error = is_youtube_network_error(&fallback_error);
    let fallback_message = if is_network_error {
        "当前网络环境无法直接访问 YouTube，已解析本地 Cookie；如需校验账号信息，请检查代理设置后重试".to_string()
    } else {
        format!("已解析本地 Cookie，但在线校验暂时不可用: {fallback_error}")
    };
    let message = match (username.as_deref(), avatar.as_deref()) {
        (Some(name), Some(_)) => {
            format!("已从登录窗口识别 YouTube 账号 {name}，当前网络环境无法在线校验")
        }
        (Some(name), None) => {
            format!("已从登录窗口识别 YouTube 账号 {name}，当前网络环境无法在线校验")
        }
        (None, Some(_)) => {
            "已从登录窗口识别 YouTube 账号头像，当前网络环境无法在线校验".to_string()
        }
        (None, None) => fallback_message,
    };
    let has_local_account_hint = username.is_some() || avatar.is_some();
    let verification_level = if has_local_account_hint {
        Some("account_identified")
    } else if is_network_error {
        Some("cookie_parsed")
    } else {
        None
    };

    build_auth_status(
        has_local_account_hint,
        source,
        if has_local_account_hint {
            username
        } else {
            None
        },
        avatar,
        None,
        Some(message),
        verification_level,
    )
}

/// 判断错误信息是否属于网络不可达或连接异常导致的 YouTube 请求失败。
fn is_youtube_network_error(error: &str) -> bool {
    let normalized = error.to_ascii_lowercase();
    normalized.contains("dns")
        || normalized.contains("timed out")
        || normalized.contains("timeout")
        || normalized.contains("error sending request")
        || normalized.contains("connection")
        || normalized.contains("tcp")
        || normalized.contains("tls")
        || normalized.contains("certificate")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn status_from_youtube_response_classifies_logged_out_confirmed_and_identified() {
        let logged_out = status_from_youtube_response("file", None, None, true);
        assert!(!logged_out.logged_in);

        let confirmed = status_from_youtube_response("webview", None, None, false);
        assert!(confirmed.logged_in);
        assert_eq!(confirmed.verification_level.as_deref(), Some("login_confirmed"));

        let identified = status_from_youtube_response(
            "webview",
            Some("DemoYT".to_string()),
            Some("https://yt.example/avatar.jpg".to_string()),
            false,
        );
        assert!(identified.logged_in);
        assert_eq!(identified.verification_level.as_deref(), Some("account_identified"));
        assert!(identified.message.unwrap_or_default().contains("DemoYT"));
    }

    #[test]
    fn status_from_youtube_fallback_handles_network_errors_and_local_hints() {
        let net_only = status_from_youtube_fallback("file", "connection timed out".to_string(), None, None);
        assert!(!net_only.logged_in);
        assert_eq!(net_only.verification_level.as_deref(), Some("cookie_parsed"));

        let with_hint = status_from_youtube_fallback(
            "webview",
            "dns error".to_string(),
            Some("CachedYT".to_string()),
            None,
        );
        assert!(with_hint.logged_in);
        assert_eq!(with_hint.verification_level.as_deref(), Some("account_identified"));
    }
}
