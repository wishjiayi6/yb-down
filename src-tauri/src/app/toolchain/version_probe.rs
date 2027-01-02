use std::collections::HashMap;
use std::path::Path;
use std::process::Stdio;
use std::sync::{Mutex, OnceLock};
use std::time::Duration;

use tauri::AppHandle;
use tokio::process::Command as TokioCommand;

use crate::app::runtime::{
    resolve_deno_command, resolve_ffmpeg_command, resolve_yt_dlp_command_for_channel,
};
use crate::app::{load_tool_manifest_async, save_tool_manifest_async};
use super::{
    build_async_command, extract_ffmpeg_installed_version, fetch_github_release,
    normalize_tool_error_message, summarize_command_output, GithubRelease, ToolUpdateRequest,
    DENO_PLATFORM_ASSET_NAME, DENO_RELEASE_API, DENO_REPO,
};

const YT_DLP_VERSION_PROBE_TIMEOUT: Duration = Duration::from_secs(25);
const YT_DLP_VERSION_PROBE_MAX_ATTEMPTS: usize = 2;
const NATIVE_TOOL_VERSION_PROBE_TIMEOUT: Duration = Duration::from_secs(15);
const NATIVE_TOOL_VERSION_PROBE_MAX_ATTEMPTS: usize = 2;

static YT_DLP_VERSION_PROBE_MUTEX: OnceLock<tokio::sync::Mutex<()>> = OnceLock::new();
static TOOL_VERSION_CACHE: OnceLock<Mutex<HashMap<String, (String, String)>>> = OnceLock::new();

/// 计算可执行文件基于路径、大小和修改时间的指纹，用于缓存版本号并在文件替换后自动失效。
fn compute_binary_fingerprint(path: &Path) -> Option<String> {
    let metadata = std::fs::metadata(path).ok()?;
    let modified = metadata
        .modified()
        .ok()
        .and_then(|time| time.duration_since(std::time::UNIX_EPOCH).ok())
        .map(|duration| duration.as_nanos())
        .unwrap_or_default();
    Some(format!(
        "{}:{}:{}",
        path.to_string_lossy(),
        metadata.len(),
        modified
    ))
}

fn tool_version_cache_keys(cache_key: &str) -> (String, String) {
    (
        format!("tool-version-cache-fingerprint-{cache_key}"),
        format!("tool-version-cache-value-{cache_key}"),
    )
}

fn load_tool_version_from_memory_cache(cache_key: &str, fingerprint: &str) -> Option<String> {
    let cache = TOOL_VERSION_CACHE.get_or_init(|| Mutex::new(HashMap::new()));
    let guard = cache.lock().ok()?;
    guard
        .get(cache_key)
        .filter(|(cached_fp, version)| cached_fp == fingerprint && !version.trim().is_empty())
        .map(|(_, version)| version.clone())
}

fn store_tool_version_in_memory_cache(cache_key: &str, fingerprint: &str, version: &str) {
    let cache = TOOL_VERSION_CACHE.get_or_init(|| Mutex::new(HashMap::new()));
    if let Ok(mut guard) = cache.lock() {
        guard.insert(
            cache_key.to_string(),
            (fingerprint.to_string(), version.to_string()),
        );
    }
}

async fn load_tool_version_from_manifest_cache(
    cache_key: &str,
    fingerprint: &str,
) -> Option<String> {
    let (fp_key, val_key) = tool_version_cache_keys(cache_key);
    let manifest = load_tool_manifest_async().await;
    let cached_fp = manifest.get(&fp_key)?;
    if cached_fp != fingerprint {
        return None;
    }
    let version = manifest.get(&val_key)?.trim();
    if version.is_empty() {
        return None;
    }
    store_tool_version_in_memory_cache(cache_key, fingerprint, version);
    Some(version.to_string())
}

fn tool_manifest_write_lock() -> &'static tokio::sync::Mutex<()> {
    static MANIFEST_LOCK: std::sync::OnceLock<tokio::sync::Mutex<()>> = std::sync::OnceLock::new();
    MANIFEST_LOCK.get_or_init(|| tokio::sync::Mutex::new(()))
}

async fn save_tool_version_to_cache(cache_key: &str, fingerprint: &str, version: &str) {
    let _guard = tool_manifest_write_lock().lock().await;
    store_tool_version_in_memory_cache(cache_key, fingerprint, version);
    let (fp_key, val_key) = tool_version_cache_keys(cache_key);
    let mut manifest = load_tool_manifest_async().await;
    manifest.insert(fp_key, fingerprint.to_string());
    manifest.insert(val_key, version.to_string());
    let _ = save_tool_manifest_async(&manifest).await;
}

/// 串行且带文件指纹缓存地探测指定通道 yt-dlp 的本地版本号，
/// 避免 Windows 上多个 PyInstaller 单文件进程并发解压触发杀软扫描导致误超时。
pub(super) async fn detect_yt_dlp_installed_version_for_channel(
    channel: &str,
) -> (Option<String>, Option<String>) {
    let command = resolve_yt_dlp_command_for_channel(channel);
    if !command.is_file() {
        return (None, None);
    }

    let cache_key = format!("yt-dlp-{channel}");
    let fingerprint = compute_binary_fingerprint(&command);
    if let Some(fp) = fingerprint.as_deref() {
        if let Some(version) = load_tool_version_from_memory_cache(&cache_key, fp) {
            return (Some(version), None);
        }
        if let Some(version) = load_tool_version_from_manifest_cache(&cache_key, fp).await {
            return (Some(version), None);
        }
    }

    let probe_mutex = YT_DLP_VERSION_PROBE_MUTEX.get_or_init(|| tokio::sync::Mutex::new(()));
    let _probe_guard = probe_mutex.lock().await;

    // 拿到锁后再查一次缓存，避免同通道并发调用重复启动 yt-dlp.exe。
    if let Some(fp) = fingerprint.as_deref() {
        if let Some(version) = load_tool_version_from_memory_cache(&cache_key, fp) {
            return (Some(version), None);
        }
    }

    for attempt in 0..YT_DLP_VERSION_PROBE_MAX_ATTEMPTS {
        let mut version_command = build_async_command(&command);
        version_command
            .args(["--ignore-config", "--version"])
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        let mut tokio_command = TokioCommand::from(version_command);
        tokio_command.kill_on_drop(true);

        match tokio::time::timeout(YT_DLP_VERSION_PROBE_TIMEOUT, tokio_command.output()).await {
            Ok(Ok(output)) if output.status.success() => {
                let version = String::from_utf8_lossy(&output.stdout).trim().to_string();
                if !version.is_empty() {
                    if let Some(fp) = fingerprint.as_deref() {
                        save_tool_version_to_cache(&cache_key, fp, &version).await;
                    }
                    return (Some(version), None);
                }
                return (
                    None,
                    Some(format!(
                        "检查 {} 通道的 yt-dlp 版本失败: 未返回版本号",
                        channel
                    )),
                );
            }
            Ok(Ok(output)) => {
                let stderr = String::from_utf8_lossy(&output.stderr).to_string();
                let stdout = String::from_utf8_lossy(&output.stdout).to_string();
                let detail = normalize_tool_error_message(&stderr)
                    .or_else(|| normalize_tool_error_message(&stdout))
                    .unwrap_or_else(|| "未知错误".to_string());
                return (
                    None,
                    Some(format!(
                        "检查 {} 通道的 yt-dlp 版本失败: {}",
                        channel, detail
                    )),
                );
            }
            Ok(Err(err)) => {
                return (
                    None,
                    Some(format!("检查 {} 通道的 yt-dlp 版本失败: {}", channel, err)),
                );
            }
            Err(_) if attempt + 1 < YT_DLP_VERSION_PROBE_MAX_ATTEMPTS => {
                tokio::time::sleep(Duration::from_millis(300)).await;
                continue;
            }
            Err(_) => {
                let yt_dlp_bin = crate::app::runtime::executable_name("yt-dlp");
                return (
                    None,
                    Some(format!(
                        "检查 {} 通道的 yt-dlp 版本超时，请确认 {} 未被拦截或损坏",
                        channel, yt_dlp_bin
                    )),
                );
            }
        }
    }

    (None, None)
}

/// 带文件指纹缓存与超时重试地探测原生工具（ffmpeg / Deno）的本地版本号。
pub(super) async fn detect_native_tool_installed_version<F>(
    cache_key: &str,
    command: &Path,
    args: &[&str],
    display_name: &str,
    exe_name: &str,
    extract_version: F,
) -> (Option<String>, Option<String>)
where
    F: Fn(&str) -> Option<String>,
{
    if !command.is_file() {
        return (None, None);
    }

    let fingerprint = compute_binary_fingerprint(command);
    if let Some(fp) = fingerprint.as_deref() {
        if let Some(version) = load_tool_version_from_memory_cache(cache_key, fp) {
            return (Some(version), None);
        }
        if let Some(version) = load_tool_version_from_manifest_cache(cache_key, fp).await {
            return (Some(version), None);
        }
    }

    for attempt in 0..NATIVE_TOOL_VERSION_PROBE_MAX_ATTEMPTS {
        let mut version_command = build_async_command(command);
        version_command
            .args(args)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        let mut tokio_command = TokioCommand::from(version_command);
        tokio_command.kill_on_drop(true);

        match tokio::time::timeout(NATIVE_TOOL_VERSION_PROBE_TIMEOUT, tokio_command.output()).await
        {
            Ok(Ok(output)) if output.status.success() => {
                let first_line = String::from_utf8_lossy(&output.stdout)
                    .lines()
                    .next()
                    .unwrap_or_default()
                    .trim()
                    .to_string();
                let version = extract_version(&first_line)
                    .or(Some(first_line))
                    .filter(|value| !value.is_empty());
                if let Some(ver) = version {
                    if let Some(fp) = fingerprint.as_deref() {
                        save_tool_version_to_cache(cache_key, fp, &ver).await;
                    }
                    return (Some(ver), None);
                }
                return (
                    None,
                    Some(format!("检查 {display_name} 版本失败: 未返回版本号")),
                );
            }
            Ok(Ok(output)) => {
                let detail = normalize_tool_error_message(&summarize_command_output(&output))
                    .unwrap_or_else(|| "未知错误".to_string());
                return (
                    None,
                    Some(format!("检查 {display_name} 版本失败: {detail}")),
                );
            }
            Ok(Err(err)) => {
                return (None, Some(format!("无法启动 {display_name}: {err}")));
            }
            Err(_) if attempt + 1 < NATIVE_TOOL_VERSION_PROBE_MAX_ATTEMPTS => {
                tokio::time::sleep(Duration::from_millis(300)).await;
                continue;
            }
            Err(_) => {
                return (
                    None,
                    Some(format!(
                        "检查 {display_name} 版本超时，请确认 {exe_name} 未被拦截或损坏"
                    )),
                );
            }
        }
    }

    (None, None)
}

/// 从工具清单中读取指定键的值，缺失时返回默认值。
pub(super) async fn load_manifest_value(key: &str, default: &str) -> String {
    load_tool_manifest_async()
        .await
        .get(key)
        .cloned()
        .unwrap_or_else(|| default.to_string())
}

/// 将指定键值写入工具清单并持久化保存。
pub(super) async fn save_manifest_value(key: &str, value: &str) -> Result<(), String> {
    let _guard = tool_manifest_write_lock().lock().await;
    let mut manifest = load_tool_manifest_async().await;
    manifest.insert(key.to_string(), value.to_string());
    save_tool_manifest_async(&manifest).await
}

/// 获取 Deno 的最新发布信息。
pub(super) async fn fetch_deno_release(
    request: &ToolUpdateRequest,
    progress_ctx: Option<(&AppHandle, &str, Option<&str>)>,
) -> Result<GithubRelease, String> {
    fetch_github_release(
        request,
        DENO_RELEASE_API,
        DENO_REPO,
        DENO_PLATFORM_ASSET_NAME,
        "检查 Deno 更新失败",
        progress_ctx,
    )
    .await
}

/// 从 `deno --version` 首行中提取已安装版本号。
pub(super) fn extract_deno_installed_version(line: &str) -> Option<String> {
    let normalized = line.trim();
    let prefix = "deno ";
    let remainder = normalized.strip_prefix(prefix)?;
    let version = remainder
        .split_whitespace()
        .next()
        .map(str::trim)
        .filter(|value| !value.is_empty())?;
    Some(version.to_string())
}

/// 检测本地已安装的工具版本号，缺失时返回 `(None, None)`，执行失败时返回错误提示而不中断版本查询。
pub(super) async fn detect_installed_tool_version(
    tool: &str,
    channel: &str,
) -> Result<(Option<String>, Option<String>), String> {
    let mut message_override = None;
    let installed_version = match tool {
        "yt-dlp" => {
            let (version, err_msg) = detect_yt_dlp_installed_version_for_channel(channel).await;
            message_override = err_msg;
            version
        }
        "ffmpeg" => {
            let command = resolve_ffmpeg_command();
            let ffmpeg_bin = crate::app::runtime::executable_name("ffmpeg");
            let (version, err_msg) = detect_native_tool_installed_version(
                "ffmpeg",
                &command,
                &["-version"],
                "ffmpeg",
                &ffmpeg_bin,
                extract_ffmpeg_installed_version,
            )
            .await;
            message_override = err_msg;
            version
        }
        "deno" => {
            if let Some(command) = resolve_deno_command() {
                let deno_bin = crate::app::runtime::executable_name("deno");
                let (version, err_msg) = detect_native_tool_installed_version(
                    "deno",
                    &command,
                    &["--version"],
                    "Deno",
                    &deno_bin,
                    extract_deno_installed_version,
                )
                .await;
                message_override = err_msg;
                version
            } else {
                None
            }
        }
        _ => return Err("不支持的工具类型".to_string()),
    };

    Ok((installed_version, message_override))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extract_deno_installed_version_parses_standard_and_rejects_invalid_lines() {
        assert_eq!(
            extract_deno_installed_version("deno 2.1.4 (stable, release, x86_64-unknown-linux-gnu)"),
            Some("2.1.4".to_string())
        );
        assert_eq!(
            extract_deno_installed_version("  deno 1.46.3  "),
            Some("1.46.3".to_string())
        );
        assert_eq!(extract_deno_installed_version("v8 12.9.202"), None);
        assert_eq!(extract_deno_installed_version("deno   "), None);
    }

    #[test]
    fn binary_fingerprint_and_memory_version_cache_invalidate_on_change() {
        let missing = std::env::temp_dir().join(format!(
            "yb_down_missing_bin_{}",
            uuid::Uuid::new_v4()
        ));
        assert!(compute_binary_fingerprint(&missing).is_none());

        let tmp = std::env::temp_dir().join(format!(
            "yb_down_probe_bin_{}",
            uuid::Uuid::new_v4()
        ));
        std::fs::write(&tmp, b"v1").expect("write v1");
        let fp1 = compute_binary_fingerprint(&tmp).expect("fp1");
        assert!(fp1.contains(":2:"));

        let cache_key = format!("test-tool-{}", uuid::Uuid::new_v4());
        let (fp_key, val_key) = tool_version_cache_keys(&cache_key);
        assert!(fp_key.ends_with(&cache_key));
        assert!(val_key.ends_with(&cache_key));

        store_tool_version_in_memory_cache(&cache_key, &fp1, "2026.01.01");
        assert_eq!(
            load_tool_version_from_memory_cache(&cache_key, &fp1).as_deref(),
            Some("2026.01.01")
        );
        assert_eq!(
            load_tool_version_from_memory_cache(&cache_key, "stale-fp"),
            None
        );

        std::fs::write(&tmp, b"v2-longer").expect("write v2");
        let fp2 = compute_binary_fingerprint(&tmp).expect("fp2");
        assert_ne!(fp1, fp2);
        assert_eq!(load_tool_version_from_memory_cache(&cache_key, &fp2), None);

        store_tool_version_in_memory_cache(&cache_key, &fp2, "   ");
        assert_eq!(load_tool_version_from_memory_cache(&cache_key, &fp2), None);

        let _ = std::fs::remove_file(&tmp);
    }
}
