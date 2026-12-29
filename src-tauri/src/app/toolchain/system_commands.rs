use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

use reqwest::Url;
use serde::Deserialize;
use sha2::{Digest, Sha256};
use tauri::{AppHandle, Emitter};
use tokio::io::AsyncWriteExt;
use tokio::process::Command as TokioCommand;
use tokio_util::sync::CancellationToken;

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
#[serde(untagged)]
enum ManifestNotes {
    Shared(String),
    ByPlatform(HashMap<String, String>),
}

impl ManifestNotes {
    fn resolve(&self, platform_key: &str, os_family: &str) -> Option<String> {
        let pick = |raw: &str| {
            let trimmed = raw.trim();
            if trimmed.is_empty() {
                None
            } else {
                Some(trimmed.to_string())
            }
        };
        match self {
            ManifestNotes::Shared(text) => pick(text),
            ManifestNotes::ByPlatform(map) => map
                .get(platform_key)
                .and_then(|v| pick(v))
                .or_else(|| map.get(os_family).and_then(|v| pick(v)))
                .or_else(|| map.get("default").and_then(|v| pick(v))),
        }
    }
}

#[cfg(target_os = "windows")]
const APP_UPDATE_OS_FAMILY: &str = "windows";
#[cfg(target_os = "macos")]
const APP_UPDATE_OS_FAMILY: &str = "macos";
#[cfg(all(unix, not(target_os = "macos")))]
const APP_UPDATE_OS_FAMILY: &str = "linux";

#[derive(Debug, Deserialize)]
struct AppR2Manifest {
    #[serde(default)]
    version: String,
    #[serde(default)]
    versions: HashMap<String, String>,
    #[serde(default)]
    notes: Option<ManifestNotes>,
    #[serde(default)]
    url: Option<String>,
    #[serde(default)]
    assets: HashMap<String, String>,
    #[serde(default)]
    sha256: HashMap<String, String>,
}

#[derive(Debug, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub(in crate::app) struct AppUpdateInfo {
    current_version: String,
    latest_version: String,
    update_available: bool,
    download_url: Option<String>,
    sha256: Option<String>,
    direct_installer: bool,
    notes: Option<String>,
    platform: String,
    message: String,
}

#[derive(Debug, Clone, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub(in crate::app) struct AppUpdateProgressEvent {
    stage: String,
    downloaded_bytes: u64,
    total_bytes: Option<u64>,
    percent: f64,
    speed_bytes_per_sec: f64,
    message: String,
}

#[derive(Debug, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub(in crate::app) struct AppUpdateDownloadResult {
    file_path: String,
    launched: bool,
    should_exit: bool,
    message: String,
}

static APP_UPDATE_CANCEL_SLOT: OnceLock<Mutex<Option<CancellationToken>>> = OnceLock::new();

fn app_update_cancel_slot() -> &'static Mutex<Option<CancellationToken>> {
    APP_UPDATE_CANCEL_SLOT.get_or_init(|| Mutex::new(None))
}

fn is_direct_installer_url(raw: &str) -> bool {
    let Ok(parsed) = Url::parse(raw.trim()) else {
        return false;
    };
    let path_lower = parsed.path().to_ascii_lowercase();
    [".exe", ".msi", ".dmg", ".pkg", ".appimage", ".deb", ".rpm", ".zip"]
        .iter()
        .any(|ext| path_lower.ends_with(ext))
}

fn resolve_installer_filename(url: &Url, version: &str) -> String {
    if let Some(segment) = url
        .path_segments()
        .and_then(|mut segments| segments.rfind(|s| !s.is_empty()))
    {
        let sanitized: String = segment
            .chars()
            .filter(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '.' | '-' | '_'))
            .collect();
        if !sanitized.is_empty() && sanitized != "." && sanitized != ".." {
            return sanitized;
        }
    }
    let clean_ver: String = version
        .trim()
        .trim_start_matches(['v', 'V'])
        .chars()
        .filter(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '.' | '-' | '_'))
        .collect();
    let ver_part = if clean_ver.is_empty() {
        "latest".to_string()
    } else {
        clean_ver
    };
    #[cfg(target_os = "windows")]
    {
        format!("yb-down_{ver_part}_setup.exe")
    }
    #[cfg(target_os = "macos")]
    {
        format!("yb-down_{ver_part}.dmg")
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        format!("yb-down_{ver_part}.bin")
    }
}

fn emit_app_update_progress(app: &AppHandle, event: AppUpdateProgressEvent) {
    let _ = app.emit("app-update-progress", event);
}

fn launch_downloaded_installer(file_path: &Path) -> Result<bool, String> {
    #[cfg(target_os = "windows")]
    {
        let is_msi = file_path
            .extension()
            .and_then(|ext| ext.to_str())
            .map(|ext| ext.eq_ignore_ascii_case("msi"))
            .unwrap_or(false);
        if is_msi {
            std::process::Command::new("msiexec.exe")
                .arg("/i")
                .arg(file_path)
                .spawn()
                .map_err(|err| format!("启动安装程序失败: {err}"))?;
        } else {
            std::process::Command::new(file_path)
                .spawn()
                .map_err(|err| format!("启动安装程序失败: {err}"))?;
        }
        Ok(true)
    }

    #[cfg(target_os = "macos")]
    {
        std::process::Command::new("open")
            .arg(file_path)
            .spawn()
            .map_err(|err| format!("打开更新包失败: {err}"))?;
        Ok(false)
    }

    #[cfg(all(unix, not(target_os = "macos")))]
    {
        let target = file_path.parent().unwrap_or(file_path);
        std::process::Command::new("xdg-open")
            .arg(target)
            .spawn()
            .map_err(|err| format!("打开更新包目录失败: {err}"))?;
        Ok(false)
    }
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

    let raw_version = manifest
        .versions
        .get(FFMPEG_R2_PLATFORM_KEY)
        .or_else(|| manifest.versions.get(APP_UPDATE_OS_FAMILY))
        .map(String::as_str)
        .unwrap_or(manifest.version.as_str());
    let latest_version = raw_version
        .trim()
        .trim_start_matches(['v', 'V'])
        .trim()
        .to_string();
    if latest_version.is_empty() {
        return Err("更新清单缺少有效的 version 字段".to_string());
    }

    let platform_asset_url = manifest
        .assets
        .get(FFMPEG_R2_PLATFORM_KEY)
        .map(|v| v.trim().to_string())
        .filter(|v| !v.is_empty());
    let download_url = platform_asset_url.clone().or_else(|| {
        manifest
            .url
            .map(|v| v.trim().to_string())
            .filter(|v| !v.is_empty())
    });
    let sha256 = manifest
        .sha256
        .get(FFMPEG_R2_PLATFORM_KEY)
        .map(|v| v.trim().to_ascii_lowercase())
        .filter(|v| !v.is_empty());
    let direct_installer = download_url
        .as_deref()
        .map(is_direct_installer_url)
        .unwrap_or(false);
    let notes = manifest
        .notes
        .as_ref()
        .and_then(|n| n.resolve(FFMPEG_R2_PLATFORM_KEY, APP_UPDATE_OS_FAMILY));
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
        sha256,
        direct_installer,
        notes,
        platform: FFMPEG_R2_PLATFORM_KEY.to_string(),
        message,
    })
}

#[tauri::command]
/// 取消正在进行的软件本体更新下载。
pub(in crate::app) async fn cancel_app_update_download() -> Result<(), String> {
    if let Ok(guard) = app_update_cancel_slot().lock() {
        if let Some(token) = guard.as_ref() {
            token.cancel();
        }
    }
    Ok(())
}

#[tauri::command]
/// 在软件内流式下载新版本安装包、推送实时进度，并在下载完成后自动启动安装程序。
pub(in crate::app) async fn download_and_install_app_update(
    app: AppHandle,
    url: String,
    version: String,
    expected_sha256: Option<String>,
) -> Result<AppUpdateDownloadResult, String> {
    let parsed_url = validate_external_http_url(&url)?;
    let cancel_token = CancellationToken::new();
    {
        let mut guard = app_update_cancel_slot()
            .lock()
            .map_err(|_| "更新任务状态锁异常".to_string())?;
        if guard.is_some() {
            return Err("已有软件更新正在下载中".to_string());
        }
        *guard = Some(cancel_token.clone());
    }

    struct CancelSlotGuard;
    impl Drop for CancelSlotGuard {
        fn drop(&mut self) {
            if let Ok(mut guard) = app_update_cancel_slot().lock() {
                *guard = None;
            }
        }
    }
    let _slot_guard = CancelSlotGuard;

    emit_app_update_progress(
        &app,
        AppUpdateProgressEvent {
            stage: "connecting".to_string(),
            downloaded_bytes: 0,
            total_bytes: None,
            percent: 0.0,
            speed_bytes_per_sec: 0.0,
            message: "正在连接更新服务器...".to_string(),
        },
    );

    let mut builder = reqwest::Client::builder()
        .connect_timeout(Duration::from_secs(15))
        .user_agent(GITHUB_API_USER_AGENT);
    if let Some(proxy_url) = resolve_persisted_proxy_url().await {
        if let Ok(proxy) = reqwest::Proxy::all(&proxy_url) {
            builder = builder.proxy(proxy);
        }
    }
    let client = builder
        .build()
        .map_err(|err| format!("创建下载客户端失败: {err}"))?;

    let mut response = tokio::select! {
        _ = cancel_token.cancelled() => {
            emit_app_update_progress(
                &app,
                AppUpdateProgressEvent {
                    stage: "cancelled".to_string(),
                    downloaded_bytes: 0,
                    total_bytes: None,
                    percent: 0.0,
                    speed_bytes_per_sec: 0.0,
                    message: "已取消更新下载".to_string(),
                },
            );
            return Err("已取消更新下载".to_string());
        }
        res = client.get(parsed_url.clone()).send() => {
            res.map_err(|err| format!("连接更新服务器失败: {err}"))?
                .error_for_status()
                .map_err(|err| format!("下载更新包失败: {err}"))?
        }
    };

    let total_bytes = response.content_length();
    let updates_dir = std::env::temp_dir().join("yb-down-updates");
    tokio::fs::create_dir_all(&updates_dir)
        .await
        .map_err(|err| format!("创建临时更新目录失败: {err}"))?;

    let filename = resolve_installer_filename(&parsed_url, &version);
    let final_path: PathBuf = updates_dir.join(&filename);
    let part_path: PathBuf = updates_dir.join(format!("{filename}.part"));

    let mut file = tokio::fs::File::create(&part_path)
        .await
        .map_err(|err| format!("创建更新临时文件失败: {err}"))?;

    let mut hasher = Sha256::new();
    let mut downloaded_bytes: u64 = 0;
    let started_at = Instant::now();
    let mut last_emit = Instant::now() - Duration::from_secs(1);

    loop {
        let next_chunk = tokio::select! {
            _ = cancel_token.cancelled() => {
                drop(file);
                let _ = tokio::fs::remove_file(&part_path).await;
                emit_app_update_progress(
                    &app,
                    AppUpdateProgressEvent {
                        stage: "cancelled".to_string(),
                        downloaded_bytes,
                        total_bytes,
                        percent: total_bytes
                            .filter(|t| *t > 0)
                            .map(|t| ((downloaded_bytes as f64 / t as f64) * 100.0).min(100.0))
                            .unwrap_or(0.0),
                        speed_bytes_per_sec: 0.0,
                        message: "已取消更新下载".to_string(),
                    },
                );
                return Err("已取消更新下载".to_string());
            }
            chunk = response.chunk() => chunk,
        };

        match next_chunk {
            Ok(Some(bytes)) => {
                if let Err(err) = file.write_all(&bytes).await {
                    drop(file);
                    let _ = tokio::fs::remove_file(&part_path).await;
                    return Err(format!("写入更新文件失败: {err}"));
                }
                hasher.update(&bytes);
                downloaded_bytes += bytes.len() as u64;

                if last_emit.elapsed() >= Duration::from_millis(120) {
                    let elapsed = started_at.elapsed().as_secs_f64().max(0.001);
                    let speed = downloaded_bytes as f64 / elapsed;
                    let percent = total_bytes
                        .filter(|t| *t > 0)
                        .map(|t| ((downloaded_bytes as f64 / t as f64) * 100.0).min(99.5))
                        .unwrap_or(0.0);
                    emit_app_update_progress(
                        &app,
                        AppUpdateProgressEvent {
                            stage: "downloading".to_string(),
                            downloaded_bytes,
                            total_bytes,
                            percent,
                            speed_bytes_per_sec: speed,
                            message: "正在下载新版本安装包...".to_string(),
                        },
                    );
                    last_emit = Instant::now();
                }
            }
            Ok(None) => break,
            Err(err) => {
                drop(file);
                let _ = tokio::fs::remove_file(&part_path).await;
                return Err(format!("下载更新包中断: {err}"));
            }
        }
    }

    if let Err(err) = file.flush().await {
        drop(file);
        let _ = tokio::fs::remove_file(&part_path).await;
        return Err(format!("保存更新文件失败: {err}"));
    }
    drop(file);

    if let Some(expected) = expected_sha256
        .as_deref()
        .map(str::trim)
        .filter(|v| !v.is_empty())
    {
        emit_app_update_progress(
            &app,
            AppUpdateProgressEvent {
                stage: "verifying".to_string(),
                downloaded_bytes,
                total_bytes: total_bytes.or(Some(downloaded_bytes)),
                percent: 99.5,
                speed_bytes_per_sec: 0.0,
                message: "正在校验安装包完整性...".to_string(),
            },
        );
        let actual_hex: String = hasher
            .finalize()
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect();
        if !actual_hex.eq_ignore_ascii_case(expected) {
            let _ = tokio::fs::remove_file(&part_path).await;
            return Err("安装包 SHA-256 校验失败，请重试".to_string());
        }
    }

    if final_path.exists() {
        let _ = tokio::fs::remove_file(&final_path).await;
    }
    tokio::fs::rename(&part_path, &final_path)
        .await
        .map_err(|err| format!("准备安装包失败: {err}"))?;

    emit_app_update_progress(
        &app,
        AppUpdateProgressEvent {
            stage: "launching".to_string(),
            downloaded_bytes,
            total_bytes: total_bytes.or(Some(downloaded_bytes)),
            percent: 100.0,
            speed_bytes_per_sec: 0.0,
            message: "下载完成，正在启动安装程序...".to_string(),
        },
    );

    let should_exit = launch_downloaded_installer(&final_path)?;

    emit_app_update_progress(
        &app,
        AppUpdateProgressEvent {
            stage: "completed".to_string(),
            downloaded_bytes,
            total_bytes: total_bytes.or(Some(downloaded_bytes)),
            percent: 100.0,
            speed_bytes_per_sec: 0.0,
            message: if should_exit {
                "安装程序已启动，即将退出当前软件完成更新...".to_string()
            } else {
                "更新包已下载并打开，请按提示完成安装".to_string()
            },
        },
    );

    if should_exit {
        let app_for_exit = app.clone();
        tauri::async_runtime::spawn(async move {
            tokio::time::sleep(Duration::from_millis(600)).await;
            app_for_exit.exit(0);
        });
    }

    Ok(AppUpdateDownloadResult {
        file_path: final_path.to_string_lossy().to_string(),
        launched: true,
        should_exit,
        message: if should_exit {
            "安装程序已启动，即将退出当前软件完成更新...".to_string()
        } else {
            "更新包已下载并打开，请按提示完成安装".to_string()
        },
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
    fn manifest_notes_supports_shared_string_and_per_platform_map() {
        let shared: AppR2Manifest = serde_json::from_str(
            r#"{ "version": "0.2.0", "notes": "通用更新说明" }"#,
        )
        .unwrap();
        assert_eq!(
            shared
                .notes
                .as_ref()
                .and_then(|n| n.resolve("windows-x64", "windows"))
                .as_deref(),
            Some("通用更新说明")
        );

        let split: AppR2Manifest = serde_json::from_str(
            r#"{
                "version": "0.2.0",
                "notes": {
                    "windows-x64": "Windows 专属更新",
                    "macos-arm64": "macOS Apple Silicon 专属更新",
                    "macos": "macOS 通用更新",
                    "default": "默认更新"
                }
            }"#,
        )
        .unwrap();
        assert_eq!(
            split
                .notes
                .as_ref()
                .and_then(|n| n.resolve("windows-x64", "windows"))
                .as_deref(),
            Some("Windows 专属更新")
        );
        assert_eq!(
            split
                .notes
                .as_ref()
                .and_then(|n| n.resolve("macos-arm64", "macos"))
                .as_deref(),
            Some("macOS Apple Silicon 专属更新")
        );
        assert_eq!(
            split
                .notes
                .as_ref()
                .and_then(|n| n.resolve("macos-x64", "macos"))
                .as_deref(),
            Some("macOS 通用更新")
        );
        assert_eq!(
            split
                .notes
                .as_ref()
                .and_then(|n| n.resolve("linux-x64", "linux"))
                .as_deref(),
            Some("默认更新")
        );
    }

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
