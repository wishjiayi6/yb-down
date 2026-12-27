#[cfg(target_os = "windows")]
use std::ffi::OsStr;
#[cfg(target_os = "windows")]
use std::os::windows::ffi::OsStrExt;
use std::process::Command;
#[cfg(target_os = "windows")]
use windows_sys::Win32::System::Registry::{
    RegCloseKey, RegOpenKeyExW, RegQueryValueExW, HKEY, HKEY_CURRENT_USER, KEY_QUERY_VALUE,
    REG_DWORD, REG_EXPAND_SZ, REG_SZ,
};

use crate::app::models::DownloadRequest;
use crate::app::preview::is_bilibili_url;

/// 规范化代理模式字符串，返回受支持的代理模式。
pub(in crate::app) fn normalize_proxy_mode(value: Option<&str>) -> Option<&'static str> {
    match value.map(str::trim).filter(|value| !value.is_empty()) {
        Some("none") => Some("none"),
        Some("system") => Some("system"),
        Some("http") => Some("http"),
        Some("https") => Some("https"),
        Some("socket") => Some("socket"),
        _ => None,
    }
}

/// 清洗代理主机地址：剥离误填的协议前缀与尾部斜杠，并为裸 IPv6 地址补齐方括号。
fn sanitize_proxy_host(raw: &str) -> Option<String> {
    let mut host = raw.trim();
    for prefix in ["http://", "https://", "socks5h://", "socks5://", "socks://"] {
        if host
            .get(..prefix.len())
            .is_some_and(|head| head.eq_ignore_ascii_case(prefix))
        {
            host = &host[prefix.len()..];
            break;
        }
    }
    let host = host.trim_end_matches('/').trim();
    if host.is_empty() {
        return None;
    }
    // 仅对包含 2 个及以上冒号的裸 IPv6 地址补方括号，避免把 127.0.0.1:7890 误包成 [127.0.0.1:7890]
    if host.matches(':').count() >= 2 && !(host.starts_with('[') && host.ends_with(']')) {
        Some(format!("[{host}]"))
    } else {
        Some(host.to_string())
    }
}

/// 根据代理各字段构建规范化代理端点 URL（`socket` 使用 `socks5h://` 避免本地 DNS 污染）。
pub(in crate::app) fn build_proxy_endpoint_from_parts(
    mode: Option<&str>,
    address: Option<&str>,
    port: Option<&str>,
    username: Option<&str>,
    password: Option<&str>,
) -> Option<String> {
    let mode = normalize_proxy_mode(mode)?;
    if mode == "none" || mode == "system" {
        return None;
    }

    let host = sanitize_proxy_host(address?)?;
    let port_num = port
        .map(str::trim)
        .filter(|value| !value.is_empty())?
        .parse::<u16>()
        .ok()
        .filter(|value| *value > 0)?;
    let scheme = if mode == "socket" { "socks5h" } else { "http" };
    let username = username.map(str::trim).unwrap_or_default();
    let password = password.unwrap_or_default();
    let auth = if username.is_empty() {
        String::new()
    } else {
        let encoded_username = urlencoding::encode(username);
        let encoded_password = urlencoding::encode(password);
        format!("{encoded_username}:{encoded_password}@")
    };

    Some(format!("{scheme}://{auth}{host}:{port_num}"))
}

/// 根据下载请求中的代理配置构建代理端点 URL 字符串。
pub(in crate::app) fn build_proxy_endpoint(request: &DownloadRequest) -> Option<String> {
    build_proxy_endpoint_from_parts(
        request.proxy_mode.as_deref(),
        request.proxy_address.as_deref(),
        request.proxy_port.as_deref(),
        request.proxy_username.as_deref(),
        request.proxy_password.as_deref(),
    )
}

/// 从环境变量中读取系统代理 URL（按模式优先级依次回退检查常见代理环境变量）。
fn system_proxy_from_env(mode: &str) -> Result<Option<String>, String> {
    let env_names: &[&str] = if mode == "socket" {
        &[
            "ALL_PROXY",
            "SOCKS5_PROXY",
            "SOCKS_PROXY",
            "HTTPS_PROXY",
            "HTTP_PROXY",
        ]
    } else {
        &["HTTPS_PROXY", "HTTP_PROXY", "ALL_PROXY"]
    };
    let mut raw_value = None;
    for env_name in env_names {
        if let Ok(value) =
            std::env::var(env_name).or_else(|_| std::env::var(env_name.to_ascii_lowercase()))
        {
            if !value.trim().is_empty() {
                raw_value = Some(value);
                break;
            }
        }
    }
    let Some(raw) = raw_value else {
        return Ok(None);
    };
    let trimmed = raw.trim();
    let normalized = if trimmed.contains("://") {
        trimmed.to_string()
    } else if mode == "socket" {
        format!("socks5h://{trimmed}")
    } else {
        format!("http://{trimmed}")
    };
    let _ = reqwest::Url::parse(&normalized).map_err(|err| format!("系统代理地址无效: {err}"))?;
    Ok(Some(normalized))
}

/// 从 Windows 系统注册表读取系统代理设置（仅 Windows 平台）。
#[cfg(target_os = "windows")]
async fn system_proxy_from_windows_settings(mode: &str) -> Result<Option<String>, String> {
    let key_path = OsStr::new("Software\\Microsoft\\Windows\\CurrentVersion\\Internet Settings")
        .encode_wide()
        .chain(std::iter::once(0))
        .collect::<Vec<u16>>();
    let mut key: HKEY = std::ptr::null_mut();
    let open_status = unsafe {
        RegOpenKeyExW(
            HKEY_CURRENT_USER,
            key_path.as_ptr(),
            0,
            KEY_QUERY_VALUE,
            &mut key,
        )
    };
    if open_status != 0 || key.is_null() {
        return Ok(None);
    }

    let enabled = read_registry_dword(key, "ProxyEnable");
    let raw_result = match enabled {
        Ok(Some(value)) if value != 0 => read_registry_string(key, "ProxyServer"),
        Ok(_) => {
            unsafe {
                RegCloseKey(key);
            }
            return Ok(None);
        }
        Err(err) => {
            unsafe {
                RegCloseKey(key);
            }
            return Err(err);
        }
    };
    unsafe {
        RegCloseKey(key);
    }
    let raw = raw_result?;

    let raw = raw
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty());
    let Some(raw) = raw else {
        return Ok(None);
    };

    parse_windows_proxy_server(raw, mode)
}

#[cfg(target_os = "windows")]
fn read_registry_dword(key: HKEY, value_name: &str) -> Result<Option<u32>, String> {
    let value_name = OsStr::new(value_name)
        .encode_wide()
        .chain(std::iter::once(0))
        .collect::<Vec<u16>>();
    let mut value_type = 0u32;
    let mut data = 0u32;
    let mut data_len = std::mem::size_of::<u32>() as u32;
    let status = unsafe {
        RegQueryValueExW(
            key,
            value_name.as_ptr(),
            std::ptr::null_mut(),
            &mut value_type,
            (&mut data as *mut u32).cast::<u8>(),
            &mut data_len,
        )
    };
    if status != 0 {
        return Ok(None);
    }
    if value_type != REG_DWORD {
        return Ok(None);
    }
    Ok(Some(data))
}

#[cfg(target_os = "windows")]
fn read_registry_string(key: HKEY, value_name: &str) -> Result<Option<String>, String> {
    let value_name = OsStr::new(value_name)
        .encode_wide()
        .chain(std::iter::once(0))
        .collect::<Vec<u16>>();
    let mut value_type = 0u32;
    let mut data_len = 0u32;
    let status = unsafe {
        RegQueryValueExW(
            key,
            value_name.as_ptr(),
            std::ptr::null_mut(),
            &mut value_type,
            std::ptr::null_mut(),
            &mut data_len,
        )
    };
    if status != 0 || data_len == 0 {
        return Ok(None);
    }
    if value_type != REG_SZ && value_type != REG_EXPAND_SZ {
        return Ok(None);
    }

    let mut buffer = vec![0u16; (data_len as usize + 1) / 2];
    let status = unsafe {
        RegQueryValueExW(
            key,
            value_name.as_ptr(),
            std::ptr::null_mut(),
            &mut value_type,
            buffer.as_mut_ptr().cast::<u8>(),
            &mut data_len,
        )
    };
    if status != 0 {
        return Ok(None);
    }

    let end = buffer
        .iter()
        .position(|&value| value == 0)
        .unwrap_or(buffer.len());
    let value = String::from_utf16_lossy(&buffer[..end]).trim().to_string();
    if value.is_empty() {
        return Ok(None);
    }
    Ok(Some(value))
}

#[cfg(any(target_os = "macos", test))]
/// 解析 macOS `scutil --proxy` 输出，提取与指定模式匹配的代理端点。
fn parse_scutil_proxy_output(output: &str, mode: &str) -> Result<Option<String>, String> {
    let mut values = std::collections::HashMap::<String, String>::new();
    for line in output.lines() {
        let trimmed = line.trim();
        let Some((key, raw_val)) = trimmed.split_once(':') else {
            continue;
        };
        let key = key.trim().to_string();
        let val = raw_val.trim().to_string();
        if !key.is_empty() && !val.is_empty() {
            values.insert(key, val);
        }
    }

    let enabled = |key: &str| values.get(key).map(|v| v == "1").unwrap_or(false);
    let endpoint_for = |enable_key: &str, host_key: &str, port_key: &str, scheme: &'static str| {
        if !enabled(enable_key) {
            return None;
        }
        let host = values.get(host_key)?.trim();
        let port = values.get(port_key)?.trim();
        if host.is_empty() || port.is_empty() || port == "0" {
            return None;
        }
        Some((format!("{host}:{port}"), scheme))
    };

    let candidates: Vec<Option<(String, &str)>> = if mode == "socket" {
        vec![
            endpoint_for("SOCKSEnable", "SOCKSProxy", "SOCKSPort", "socks5"),
            endpoint_for("HTTPSEnable", "HTTPSProxy", "HTTPSPort", "https"),
            endpoint_for("HTTPEnable", "HTTPProxy", "HTTPPort", "http"),
        ]
    } else {
        vec![
            endpoint_for("HTTPSEnable", "HTTPSProxy", "HTTPSPort", "https"),
            endpoint_for("HTTPEnable", "HTTPProxy", "HTTPPort", "http"),
            endpoint_for("SOCKSEnable", "SOCKSProxy", "SOCKSPort", "socks5"),
        ]
    };

    for candidate in candidates.into_iter().flatten() {
        let (endpoint, scheme) = candidate;
        if let Some(normalized) = normalize_system_proxy_endpoint(&endpoint, scheme)? {
            return Ok(Some(normalized));
        }
    }

    Ok(None)
}

/// macOS 下通过 `scutil --proxy` 读取系统代理配置。
#[cfg(target_os = "macos")]
async fn system_proxy_from_windows_settings(mode: &str) -> Result<Option<String>, String> {
    let mode = mode.to_string();
    tokio::task::spawn_blocking(move || {
        let output = Command::new("scutil")
            .arg("--proxy")
            .output()
            .map_err(|err| format!("读取 macOS 系统代理失败: {err}"))?;
        if !output.status.success() {
            return Ok(None);
        }
        let stdout = String::from_utf8_lossy(&output.stdout);
        parse_scutil_proxy_output(&stdout, &mode)
    })
    .await
    .map_err(|err| format!("读取 macOS 系统代理任务异常: {err}"))?
}

/// 其他非 Windows/macOS 平台下返回空的系统代理结果。
#[cfg(all(not(target_os = "windows"), not(target_os = "macos")))]
async fn system_proxy_from_windows_settings(_mode: &str) -> Result<Option<String>, String> {
    Ok(None)
}

#[cfg(target_os = "windows")]
/// 解析 Windows 代理服务器字符串，提取与指定模式匹配的代理端点。
fn parse_windows_proxy_server(raw: &str, mode: &str) -> Result<Option<String>, String> {
    let normalized_mode = if mode == "socket" { "socket" } else { "https" };
    let mut candidates = Vec::<(&str, &str)>::new();

    if raw.contains('=') {
        for segment in raw
            .split(';')
            .map(str::trim)
            .filter(|value| !value.is_empty())
        {
            let Some((scheme, endpoint)) = segment.split_once('=') else {
                continue;
            };
            candidates.push((scheme.trim(), endpoint.trim()));
        }
    } else {
        candidates.push(("http", raw.trim()));
    }

    let preferred = if normalized_mode == "socket" {
        ["socks", "socks5", "https", "http"]
    } else {
        ["https", "http", "socks", "socks5"]
    };

    for key in preferred {
        if let Some((_, endpoint)) = candidates
            .iter()
            .copied()
            .find(|(scheme, _)| scheme.eq_ignore_ascii_case(key))
        {
            return normalize_system_proxy_endpoint(endpoint, key);
        }
    }

    if let Some((scheme, endpoint)) = candidates.first().copied() {
        return normalize_system_proxy_endpoint(endpoint, scheme);
    }

    Ok(None)
}

#[cfg(any(target_os = "windows", target_os = "macos", test))]
/// 规范化系统代理端点字符串，添加协议前缀并验证 URL 合法性。
fn normalize_system_proxy_endpoint(
    endpoint: &str,
    scheme_hint: &str,
) -> Result<Option<String>, String> {
    let trimmed = endpoint.trim();
    if trimmed.is_empty() {
        return Ok(None);
    }
    let normalized = if trimmed.contains("://") {
        trimmed.to_string()
    } else {
        let scheme = if scheme_hint.eq_ignore_ascii_case("socks")
            || scheme_hint.eq_ignore_ascii_case("socks5")
            || scheme_hint.eq_ignore_ascii_case("socks5h")
        {
            "socks5h"
        } else {
            "http"
        };
        format!("{scheme}://{trimmed}")
    };
    let _ = reqwest::Url::parse(&normalized).map_err(|err| format!("系统代理地址无效: {err}"))?;
    Ok(Some(normalized))
}

/// 自动检测系统代理 URL，优先从 Windows 系统设置读取，回退到环境变量。
pub(in crate::app) async fn detect_system_proxy_url(mode: &str) -> Result<Option<String>, String> {
    if let Some(proxy) = system_proxy_from_windows_settings(mode).await? {
        return Ok(Some(proxy));
    }
    system_proxy_from_env(mode)
}

/// 根据代理配置向命令追加代理相关参数（B 站链接始终直连，不走代理）。
pub(in crate::app) fn append_proxy_args(
    command: &mut Command,
    request: &DownloadRequest,
    flag: &str,
) {
    if is_bilibili_url(&request.url) {
        command.arg(flag).arg("");
        return;
    }
    match normalize_proxy_mode(request.proxy_mode.as_deref()) {
        Some("none") => {
            command.arg(flag).arg("");
        }
        Some("http") | Some("https") | Some("socket") => {
            if let Some(proxy) = build_proxy_endpoint(request) {
                command.arg(flag).arg(proxy);
            }
        }
        _ => {}
    }
}

/// 根据代理设置配置 reqwest HTTP 客户端构建器。
pub(in crate::app) async fn configure_http_client_builder(
    builder: reqwest::ClientBuilder,
    request: &DownloadRequest,
) -> Result<reqwest::ClientBuilder, String> {
    match normalize_proxy_mode(request.proxy_mode.as_deref()) {
        Some("none") => Ok(builder.no_proxy()),
        Some("system") => {
            if let Some(proxy_url) = detect_system_proxy_url("http").await? {
                let proxy = reqwest::Proxy::all(&proxy_url)
                    .map_err(|err| format!("系统代理地址无效: {err}"))?;
                Ok(builder.proxy(proxy))
            } else {
                Ok(builder)
            }
        }
        Some("http") | Some("https") | Some("socket") => {
            let proxy_url = build_proxy_endpoint(request)
                .ok_or_else(|| "代理配置不完整，请填写代理地址和端口".to_string())?;
            let proxy =
                reqwest::Proxy::all(&proxy_url).map_err(|err| format!("代理地址无效: {err}"))?;
            Ok(builder.proxy(proxy))
        }
        _ => Ok(builder),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn build_proxy_endpoint_from_parts_normalizes_scheme_ipv6_and_port() {
        assert_eq!(
            build_proxy_endpoint_from_parts(
                Some("socket"),
                Some("socks5://127.0.0.1/"),
                Some("7890"),
                None,
                None,
            )
            .as_deref(),
            Some("socks5h://127.0.0.1:7890")
        );
        assert_eq!(
            build_proxy_endpoint_from_parts(
                Some("https"),
                Some("http://::1"),
                Some("7890"),
                Some("user"),
                Some("p@ss"),
            )
            .as_deref(),
            Some("http://user:p%40ss@[::1]:7890")
        );
        assert_eq!(
            build_proxy_endpoint_from_parts(Some("https"), Some("127.0.0.1"), Some("0"), None, None),
            None
        );
        assert_eq!(
            build_proxy_endpoint_from_parts(
                Some("https"),
                Some("127.0.0.1"),
                Some("70000"),
                None,
                None,
            ),
            None
        );
    }

    #[test]
    fn parse_scutil_proxy_output_extracts_http_https_and_socks_proxies() {
        let sample = "\
<dictionary> {
  HTTPEnable : 1
  HTTPPort : 7890
  HTTPProxy : 127.0.0.1
  HTTPSEnable : 1
  HTTPSPort : 7890
  HTTPSProxy : 127.0.0.1
  SOCKSEnable : 1
  SOCKSPort : 7891
  SOCKSProxy : 127.0.0.1
}
";
        assert_eq!(
            parse_scutil_proxy_output(sample, "https").expect("https proxy").as_deref(),
            Some("http://127.0.0.1:7890")
        );
        assert_eq!(
            parse_scutil_proxy_output(sample, "socket").expect("socks proxy").as_deref(),
            Some("socks5h://127.0.0.1:7891")
        );

        let disabled = "\
<dictionary> {
  HTTPEnable : 0
  HTTPPort : 7890
  HTTPProxy : 127.0.0.1
}
";
        assert_eq!(
            parse_scutil_proxy_output(disabled, "https").expect("disabled"),
            None
        );
    }

    #[test]
    fn normalize_proxy_mode_and_append_proxy_args_bypass_bilibili() {
        assert_eq!(normalize_proxy_mode(Some("  http ")), Some("http"));
        assert_eq!(normalize_proxy_mode(Some("socket")), Some("socket"));
        assert_eq!(normalize_proxy_mode(Some("invalid")), None);
        assert_eq!(normalize_proxy_mode(None), None);

        let bili_req = DownloadRequest {
            url: "https://www.bilibili.com/video/BV1xx411c7mD".to_string(),
            proxy_mode: Some("https".to_string()),
            proxy_address: Some("127.0.0.1".to_string()),
            proxy_port: Some("7890".to_string()),
            ..Default::default()
        };
        let mut bili_cmd = Command::new("yt-dlp");
        append_proxy_args(&mut bili_cmd, &bili_req, "--proxy");
        assert!(!bili_cmd
            .get_args()
            .any(|a| a.to_string_lossy() == "http://127.0.0.1:7890"));

        let yt_req = DownloadRequest {
            url: "https://www.youtube.com/watch?v=dQw4w9WgXcQ".to_string(),
            ..bili_req
        };
        let mut yt_cmd = Command::new("yt-dlp");
        append_proxy_args(&mut yt_cmd, &yt_req, "--proxy");
        assert!(yt_cmd
            .get_args()
            .any(|a| a.to_string_lossy() == "http://127.0.0.1:7890"));
    }

    #[test]
    fn sanitize_proxy_host_handles_utf8_and_ipv4_port_vs_ipv6() {
        assert_eq!(
            sanitize_proxy_host("代理服务器"),
            Some("代理服务器".to_string())
        );
        assert_eq!(
            sanitize_proxy_host("127.0.0.1:7890"),
            Some("127.0.0.1:7890".to_string())
        );
        assert_eq!(sanitize_proxy_host("::1"), Some("[::1]".to_string()));
        assert_eq!(
            sanitize_proxy_host("http://127.0.0.1:7890/"),
            Some("127.0.0.1:7890".to_string())
        );
    }
}
