use std::collections::HashMap;
use std::process::Stdio;
use std::time::Duration;

use reqwest::Url;
use serde::Deserialize;
use tauri::AppHandle;
use tokio::process::Command as TokioCommand;

use crate::app::models::GpuInfo;
use crate::app::parse_hardware_accels_output;
use crate::app::runtime::{
    detect_system_proxy_url, resolve_ffmpeg_command, resolve_persisted_proxy_url,
};
use super::{
    build_async_command, SystemProxyEndpoint, APP_R2_LATEST_JSON_URL, FFMPEG_R2_PLATFORM_KEY,
    GITHUB_API_USER_AGENT,
};

#[tauri::command]
/// 读取 ffmpeg 支持的硬件加速列表。
pub(in crate::app) async fn get_hardware_accels() -> Result<Vec<String>, String> {
    let mut command = build_async_command(resolve_ffmpeg_command());
    command
        .args(["-hide_banner", "-hwaccels"])
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let output = TokioCommand::from(command)
        .output()
        .await
        .map_err(|_| "无法启动 ffmpeg".to_string())?;

    let stdout = String::from_utf8_lossy(&output.stdout);
    let values = parse_hardware_accels_output(&stdout);
    Ok(if values.is_empty() {
        vec!["auto".to_string(), "disabled".to_string()]
    } else {
        values
    })
}

#[tauri::command]
/// 返回当前实现中的 GPU 信息列表占位结果。
pub(in crate::app) async fn get_gpu_infos() -> Result<Vec<GpuInfo>, String> {
    Ok(Vec::new())
}

#[tauri::command]
/// 读取系统剪贴板中的文本内容。
pub(in crate::app) async fn get_clipboard_text() -> Result<String, String> {
    tauri::async_runtime::spawn_blocking(|| {
        let mut clipboard =
            arboard::Clipboard::new().map_err(|err| format!("访问系统剪贴板失败: {err}"))?;
        clipboard
            .get_text()
            .map_err(|err| format!("读取剪贴板失败: {err}"))
    })
    .await
    .map_err(|err| format!("读取剪贴板任务失败: {err}"))?
}

#[derive(Debug, Deserialize)]
struct AppR2Manifest {
    version: String,
    #[serde(default)]
    notes: Option<String>,
    #[serde(default)]
    url: Option<String>,
    #[serde(default)]
    assets: HashMap<String, String>,
}

#[derive(Debug, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub(in crate::app) struct AppUpdateInfo {
    current_version: String,
    latest_version: String,
    update_available: bool,
    download_url: Option<String>,
    notes: Option<String>,
    platform: String,
    message: String,
}

/// 比较两个语义化版本号，仅当 `latest > current` 时返回 `true`。
pub(super) fn is_newer_semver(current: &str, latest: &str) -> bool {
    let parse_parts = |raw: &str| -> Vec<u64> {
        raw.trim()
            .trim_start_matches(['v', 'V'])
            .split(['-', '+'])
            .next()
            .unwrap_or_default()
            .split('.')
            .map(|part| part.trim().parse::<u64>().unwrap_or(0))
            .collect()
    };
    let cur = parse_parts(current);
    let lat = parse_parts(latest);
    let len = cur.len().max(lat.len());
    for idx in 0..len {
        let a = *cur.get(idx).unwrap_or(&0);
        let b = *lat.get(idx).unwrap_or(&0);
        if b != a {
            return b > a;
        }
    }
    false
}

#[tauri::command]
/// 从 Cloudflare R2 `releases/app/latest.json` 检查软件本体是否有新版本。
pub(in crate::app) async fn check_app_update(app: AppHandle) -> Result<AppUpdateInfo, String> {
    let current_version = app.package_info().version.to_string();
    let mut builder = reqwest::Client::builder()
        .connect_timeout(Duration::from_secs(10))
        .timeout(Duration::from_secs(20))
        .user_agent(GITHUB_API_USER_AGENT);
    if let Some(proxy_url) = resolve_persisted_proxy_url().await {
        if let Ok(proxy) = reqwest::Proxy::all(&proxy_url) {
            builder = builder.proxy(proxy);
        }
    }
    let client = builder
        .build()
        .map_err(|err| format!("创建更新检查客户端失败: {err}"))?;

    let manifest = client
        .get(APP_R2_LATEST_JSON_URL)
        .send()
        .await
        .map_err(|err| format!("连接更新服务器失败: {err}"))?
        .error_for_status()
        .map_err(|err| format!("获取更新信息失败: {err}"))?
        .json::<AppR2Manifest>()
        .await
        .map_err(|err| format!("解析更新信息失败: {err}"))?;

    let latest_version = manifest
        .version
        .trim()
        .trim_start_matches(['v', 'V'])
        .trim()
        .to_string();
    if latest_version.is_empty() {
        return Err("更新清单缺少有效的 version 字段".to_string());
    }

    let download_url = manifest
        .assets
        .get(FFMPEG_R2_PLATFORM_KEY)
        .map(|v| v.trim().to_string())
        .filter(|v| !v.is_empty())
        .or_else(|| {
            manifest
                .url
                .map(|v| v.trim().to_string())
                .filter(|v| !v.is_empty())
        });
    let notes = manifest
        .notes
        .map(|v| v.trim().to_string())
        .filter(|v| !v.is_empty());
    let update_available = is_newer_semver(&current_version, &latest_version);
    let message = if update_available {
        format!("发现新版本 v{latest_version}（当前 v{current_version}）")
    } else {
        format!("当前已是最新版本（v{current_version}）")
    };

    Ok(AppUpdateInfo {
        current_version,
        latest_version,
        update_available,
        download_url,
        notes,
        platform: FFMPEG_R2_PLATFORM_KEY.to_string(),
        message,
    })
}

#[tauri::command]
/// 使用系统默认浏览器打开指定的外部 HTTP/HTTPS 链接（如软件更新包下载地址）。
pub(in crate::app) async fn open_external_url(url: String) -> Result<(), String> {
    let parsed = validate_external_http_url(&url)?;
    let safe_url = parsed.as_str();

    #[cfg(target_os = "windows")]
    {
        // 使用 rundll32 url.dll,FileProtocolHandler 替代 cmd /C start，彻底避免命令注入并保留 & / % 查询参数。
        build_async_command("rundll32.exe")
            .args(["url.dll,FileProtocolHandler", safe_url])
            .spawn()
            .map_err(|err| format!("打开链接失败: {err}"))?;
    }

    #[cfg(target_os = "macos")]
    {
        build_async_command("open")
            .arg(safe_url)
            .spawn()
            .map_err(|err| format!("打开链接失败: {err}"))?;
    }

    #[cfg(all(unix, not(target_os = "macos")))]
    {
        build_async_command("xdg-open")
            .arg(safe_url)
            .spawn()
            .map_err(|err| format!("打开链接失败: {err}"))?;
    }

    Ok(())
}

/// 校验外部链接必须是合法的 http/https URL，且不含控制字符。
pub(super) fn validate_external_http_url(raw: &str) -> Result<reqwest::Url, String> {
    let trimmed = raw.trim();
    if trimmed.is_empty()
        || trimmed
            .chars()
            .any(|ch| ch == '\r' || ch == '\n' || ch == '\0')
    {
        return Err("仅支持打开合法的 http/https 链接".to_string());
    }
    let parsed =
        reqwest::Url::parse(trimmed).map_err(|_| "仅支持打开合法的 http/https 链接".to_string())?;
    if !matches!(parsed.scheme(), "http" | "https") || parsed.host_str().is_none() {
        return Err("仅支持打开 http/https 链接".to_string());
    }
    Ok(parsed)
}

#[tauri::command]
/// 获取系统代理地址并拆分为主机和端口返回。
pub(in crate::app) async fn get_system_proxy_endpoint(
    proxy_mode: String,
) -> Result<SystemProxyEndpoint, String> {
    let mode = if proxy_mode.trim() == "socket" {
        "socket"
    } else {
        "http"
    };
    let mode_owned = mode.to_string();
    let normalized = detect_system_proxy_url(&mode_owned)
        .await?
        .ok_or_else(|| "当前未检测到系统代理".to_string())?;
    let url = Url::parse(&normalized).map_err(|err| format!("解析系统代理失败: {err}"))?;
    let host = url
        .host_str()
        .ok_or_else(|| "系统代理缺少主机地址".to_string())?;
    let port = url
        .port_or_known_default()
        .ok_or_else(|| "系统代理缺少端口".to_string())?;
    Ok(SystemProxyEndpoint {
        address: host.to_string(),
        port: port.to_string(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn validate_external_http_url_accepts_http_https_and_rejects_unsafe_inputs() {
        assert!(validate_external_http_url("https://www.bilibili.com/video/BV1xx411c7mD").is_ok());
        assert!(validate_external_http_url("http://127.0.0.1:8080/health").is_ok());
        assert!(validate_external_http_url("file:///etc/passwd").is_err());
        assert!(validate_external_http_url("javascript:alert(1)").is_err());
        assert!(validate_external_http_url("https://example.com/\r\nInjected").is_err());
        assert!(validate_external_http_url("https://").is_err());
        assert!(validate_external_http_url("").is_err());
    }
}
