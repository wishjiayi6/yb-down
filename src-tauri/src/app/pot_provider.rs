use std::collections::HashMap;
use std::env;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicU64, AtomicU8, Ordering};
use std::sync::Mutex;

use crate::app::models::DownloadRequest;
use crate::app::{app_state_dir, is_youtube_url, load_tool_manifest_async};
use super::{
    app_settings_file_path_sync, build_proxy_endpoint, build_proxy_endpoint_from_parts,
    configure_background_command, dedupe_paths, detect_system_proxy_url, kill_process_by_pid,
    normalize_proxy_mode, now_seconds, platform_tools_subpath, prepend_command_env_path,
    resolve_deno_command, tool_manifest_file_sync,
};

static BGUTIL_PROVIDER_PID_CACHE: std::sync::OnceLock<Mutex<Option<u32>>> =
    std::sync::OnceLock::new();
static BGUTIL_PROVIDER_PROXY_CACHE: std::sync::OnceLock<Mutex<Option<Option<String>>>> =
    std::sync::OnceLock::new();
static BGUTIL_PROVIDER_START_LOCK: std::sync::OnceLock<tokio::sync::Mutex<()>> =
    std::sync::OnceLock::new();
static BGUTIL_PING_CLIENT: std::sync::OnceLock<reqwest::Client> = std::sync::OnceLock::new();

/// 健康检查短缓存（30 秒内且代理未变更时免重复 `/ping`）。
const BGUTIL_HEALTH_CACHE_TTL_SECONDS: u64 = 30;
static BGUTIL_LAST_HEALTHY_AT: AtomicU64 = AtomicU64::new(0);

/// 缓存 PO Token provider 开关状态：0 = 未加载，1 = 关闭，2 = 开启。
static PO_TOKEN_ENABLED_CACHE: AtomicU8 = AtomicU8::new(0);

/// 返回缓存 bgutil provider 进程 ID 的全局互斥锁。
fn bgutil_provider_pid_cache() -> &'static Mutex<Option<u32>> {
    BGUTIL_PROVIDER_PID_CACHE.get_or_init(|| Mutex::new(None))
}

/// 返回缓存 bgutil provider 当前生效代理的全局互斥锁。
fn bgutil_provider_proxy_cache() -> &'static Mutex<Option<Option<String>>> {
    BGUTIL_PROVIDER_PROXY_CACHE.get_or_init(|| Mutex::new(None))
}

/// 读取当前缓存的 bgutil provider 代理配置，供工具更新重启服务时沿用。
pub(in crate::app) fn current_bgutil_provider_proxy() -> Option<Option<String>> {
    bgutil_provider_proxy_cache()
        .lock()
        .ok()
        .and_then(|guard| guard.clone())
}

/// 返回串行化启动/重启 bgutil provider 的异步互斥锁，避免并发重复拉起。
fn bgutil_provider_start_lock() -> &'static tokio::sync::Mutex<()> {
    BGUTIL_PROVIDER_START_LOCK.get_or_init(|| tokio::sync::Mutex::new(()))
}

/// 返回专用于本地 `/ping` 的 HTTP 客户端（强制禁用代理 + 2 秒超时）。
fn bgutil_ping_client() -> &'static reqwest::Client {
    BGUTIL_PING_CLIENT.get_or_init(|| {
        reqwest::Client::builder()
            .no_proxy()
            .connect_timeout(std::time::Duration::from_secs(2))
            .timeout(std::time::Duration::from_secs(2))
            .build()
            .unwrap_or_else(|_| reqwest::Client::new())
    })
}

/// 更新内存中的 PO Token provider 开关状态缓存。
pub(in crate::app) fn set_youtube_po_token_provider_enabled_cache(enabled: bool) {
    PO_TOKEN_ENABLED_CACHE.store(if enabled { 2 } else { 1 }, Ordering::Relaxed);
}

pub(super) fn parse_po_token_enabled_from_manifest(content: &str) -> bool {
    serde_json::from_str::<HashMap<String, String>>(content)
        .ok()
        .and_then(|manifest| manifest.get("youtube-po-token-provider-enabled").cloned())
        .map(|value| value == "true")
        .unwrap_or(false)
}

/// 同步读取 PO Token provider 是否启用（首次调用时从本地清单加载并缓存）。
pub(in crate::app) fn is_youtube_po_token_provider_enabled_cached() -> bool {
    match PO_TOKEN_ENABLED_CACHE.load(Ordering::Relaxed) {
        2 => true,
        1 => false,
        _ => {
            let enabled = tool_manifest_file_sync()
                .ok()
                .and_then(|path| std::fs::read_to_string(path).ok())
                .map(|content| parse_po_token_enabled_from_manifest(&content))
                .unwrap_or(false);
            set_youtube_po_token_provider_enabled_cache(enabled);
            enabled
        }
    }
}

/// 枚举 bgutil provider 工作目录的候选路径列表。
pub(in crate::app) fn bgutil_server_home_candidates() -> Vec<PathBuf> {
    let mut candidates = Vec::new();
    let platform_sub = platform_tools_subpath();
    let current_dir = std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."));
    let mut bases = Vec::new();
    if current_dir.file_name().and_then(|name| name.to_str()) == Some("src-tauri") {
        if let Some(parent) = current_dir.parent() {
            bases.push(parent.to_path_buf());
        }
    }
    bases.push(current_dir.clone());

    for base in bases {
        if !platform_sub.as_os_str().is_empty() {
            candidates.push(
                base.join("tools")
                    .join(&platform_sub)
                    .join("bgutil-ytdlp-pot-provider")
                    .join("server"),
            );
        }
        candidates.push(
            base.join("tools")
                .join("bgutil-ytdlp-pot-provider")
                .join("server"),
        );
        candidates.push(
            base.join("resources")
                .join("tools")
                .join("bgutil-ytdlp-pot-provider")
                .join("server"),
        );
        candidates.push(
            base.join("resources")
                .join("_up_")
                .join("tools")
                .join("bgutil-ytdlp-pot-provider")
                .join("server"),
        );
        candidates.push(base.join("bgutil-ytdlp-pot-provider").join("server"));
    }

    if let Ok(current_exe) = env::current_exe() {
        if let Some(exe_dir) = current_exe.parent() {
            candidates.push(
                exe_dir
                    .join("resources")
                    .join("tools")
                    .join("bgutil-ytdlp-pot-provider")
                    .join("server"),
            );
            candidates.push(
                exe_dir
                    .join("resources")
                    .join("_up_")
                    .join("tools")
                    .join("bgutil-ytdlp-pot-provider")
                    .join("server"),
            );
            candidates.push(
                exe_dir
                    .join("tools")
                    .join("bgutil-ytdlp-pot-provider")
                    .join("server"),
            );

            if let Some(parent) = exe_dir.parent() {
                candidates.push(
                    parent
                        .join("resources")
                        .join("tools")
                        .join("bgutil-ytdlp-pot-provider")
                        .join("server"),
                );
                candidates.push(
                    parent
                        .join("resources")
                        .join("_up_")
                        .join("tools")
                        .join("bgutil-ytdlp-pot-provider")
                        .join("server"),
                );
                #[cfg(target_os = "macos")]
                {
                    candidates.push(
                        parent
                            .join("Resources")
                            .join("tools")
                            .join("bgutil-ytdlp-pot-provider")
                            .join("server"),
                    );
                    candidates.push(
                        parent
                            .join("Resources")
                            .join("_up_")
                            .join("tools")
                            .join("bgutil-ytdlp-pot-provider")
                            .join("server"),
                    );
                }
            }
        }
    }

    if let Some(home_dir) = dirs::home_dir() {
        candidates.push(home_dir.join("bgutil-ytdlp-pot-provider").join("server"));
    }

    dedupe_paths(candidates)
}

/// 解析当前环境中可用的 bgutil provider 工作目录（优先选择同时包含 `node_modules` 的完整目录）。
pub(in crate::app) fn resolve_bgutil_server_home() -> Option<PathBuf> {
    let candidates = bgutil_server_home_candidates();
    if let Some(ready) = candidates.iter().find(|candidate| {
        candidate.join("src").join("main.ts").is_file() && candidate.join("node_modules").is_dir()
    }) {
        return Some(ready.clone());
    }
    candidates
        .into_iter()
        .find(|candidate| candidate.join("src").join("main.ts").is_file())
}

/// 返回 bgutil provider 启动错误日志文件路径。
fn bgutil_provider_stderr_log_path() -> PathBuf {
    app_state_dir().join("bgutil-provider.log")
}

/// 读取 bgutil provider 启动日志末尾摘要，便于定位启动失败原因。
fn read_bgutil_stderr_tail() -> Option<String> {
    let content = std::fs::read_to_string(bgutil_provider_stderr_log_path()).ok()?;
    let lines = content
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .collect::<Vec<_>>();
    if lines.is_empty() {
        return None;
    }
    let start = lines.len().saturating_sub(4);
    Some(lines[start..].join(" | "))
}

/// 探测对应服务或进程是否可用（强制直连本地回环地址，不经过系统代理）。
async fn ping_bgutil_provider(url: &str) -> bool {
    let response = match bgutil_ping_client().get(url).send().await {
        Ok(response) => response,
        Err(_) => return false,
    };

    if !response.status().is_success() {
        return false;
    }

    let payload = match response.json::<serde_json::Value>().await {
        Ok(payload) => payload,
        Err(_) => return false,
    };

    payload
        .get("version")
        .and_then(serde_json::Value::as_str)
        .map(|value| !value.trim().is_empty())
        .or_else(|| {
            payload
                .get("server_uptime")
                .and_then(serde_json::Value::as_f64)
                .map(|value| value >= 0.0)
        })
        .unwrap_or(false)
}

/// 检查本地 bgutil provider 服务当前是否处于运行状态。
pub(in crate::app) async fn is_bgutil_provider_running() -> bool {
    for url in [
        "http://127.0.0.1:4416/ping",
        "http://localhost:4416/ping",
        "http://[::1]:4416/ping",
    ] {
        if ping_bgutil_provider(url).await {
            BGUTIL_LAST_HEALTHY_AT.store(now_seconds(), Ordering::Relaxed);
            return true;
        }
    }

    BGUTIL_LAST_HEALTHY_AT.store(0, Ordering::Relaxed);
    false
}

/// 从下载请求中解析应透传给 bgutil provider 的代理地址，确保签发 PO Token 与 yt-dlp 使用同一出口 IP。
pub(in crate::app) async fn resolve_bgutil_proxy_url_from_request(
    request: &DownloadRequest,
) -> Option<String> {
    match normalize_proxy_mode(request.proxy_mode.as_deref()) {
        Some("none") => None,
        Some("http") | Some("https") | Some("socket") => build_proxy_endpoint(request),
        Some("system") | None => detect_system_proxy_url("https").await.ok().flatten(),
        _ => None,
    }
}

/// 为 bgutil provider 子进程配置代理环境变量（同时强制本地回环地址不走代理）。
fn apply_bgutil_proxy_env(command: &mut Command, proxy_url: Option<&str>) {
    command.env("NO_PROXY", "127.0.0.1,localhost,::1");
    command.env("no_proxy", "127.0.0.1,localhost,::1");

    const PROXY_KEYS: [&str; 6] = [
        "HTTP_PROXY",
        "HTTPS_PROXY",
        "ALL_PROXY",
        "http_proxy",
        "https_proxy",
        "all_proxy",
    ];
    if let Some(url) = proxy_url.map(str::trim).filter(|value| !value.is_empty()) {
        for key in PROXY_KEYS {
            command.env(key, url);
        }
    } else {
        for key in PROXY_KEYS {
            command.env_remove(key);
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum PersistedProxyResolution {
    Disabled,
    Manual(Option<String>),
    System,
}

pub(super) fn resolve_proxy_from_settings_json(content: &str) -> PersistedProxyResolution {
    let Ok(value) = serde_json::from_str::<serde_json::Value>(content) else {
        return PersistedProxyResolution::System;
    };
    let get_str = |key: &str| {
        value
            .get(key)
            .and_then(serde_json::Value::as_str)
            .map(str::trim)
            .filter(|v| !v.is_empty())
            .map(str::to_string)
    };
    let mode = get_str("proxyMode");
    match normalize_proxy_mode(mode.as_deref()) {
        Some("none") => PersistedProxyResolution::Disabled,
        Some("http") | Some("https") => {
            let address = get_str("httpsProxyAddress").or_else(|| get_str("proxyAddress"));
            let port = get_str("httpsProxyPort").or_else(|| get_str("proxyPort"));
            let username = get_str("httpsProxyUsername").or_else(|| get_str("proxyUsername"));
            let password = get_str("httpsProxyPassword").or_else(|| get_str("proxyPassword"));
            PersistedProxyResolution::Manual(build_proxy_endpoint_from_parts(
                mode.as_deref(),
                address.as_deref(),
                port.as_deref(),
                username.as_deref(),
                password.as_deref(),
            ))
        }
        Some("socket") => {
            let address = get_str("socketProxyAddress").or_else(|| get_str("proxyAddress"));
            let port = get_str("socketProxyPort").or_else(|| get_str("proxyPort"));
            let username = get_str("socketProxyUsername").or_else(|| get_str("proxyUsername"));
            let password = get_str("socketProxyPassword").or_else(|| get_str("proxyPassword"));
            PersistedProxyResolution::Manual(build_proxy_endpoint_from_parts(
                Some("socket"),
                address.as_deref(),
                port.as_deref(),
                username.as_deref(),
                password.as_deref(),
            ))
        }
        Some("system") | None => PersistedProxyResolution::System,
        _ => PersistedProxyResolution::Disabled,
    }
}

/// 从已持久化的 settings.json 中解析当前生效的代理地址（供 bgutil 启动与 PO Token 诊断复用）。
pub(in crate::app) async fn resolve_persisted_proxy_url() -> Option<String> {
    if let Ok(settings_path) = app_settings_file_path_sync() {
        if let Ok(content) = tokio::fs::read_to_string(&settings_path).await {
            return match resolve_proxy_from_settings_json(&content) {
                PersistedProxyResolution::Disabled => None,
                PersistedProxyResolution::Manual(url) => url,
                PersistedProxyResolution::System => {
                    detect_system_proxy_url("https").await.ok().flatten()
                }
            };
        }
    }
    detect_system_proxy_url("https").await.ok().flatten()
}

/// 确保 bgutil provider 已启动并监听本地服务端口（按已持久化代理设置启动）。
pub(in crate::app) async fn ensure_bgutil_provider_started() -> Result<(), String> {
    let persisted_proxy = resolve_persisted_proxy_url().await;
    ensure_bgutil_provider_started_with_proxy(persisted_proxy.as_deref()).await
}

/// 确保 bgutil provider 已按指定代理配置启动；若受管进程代理已变更则自动重启以保持出口 IP 一致。
pub(in crate::app) async fn ensure_bgutil_provider_started_with_proxy(
    proxy_url: Option<&str>,
) -> Result<(), String> {
    let normalized_proxy = proxy_url
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(ToString::to_string);

    // 快速路径：30 秒内健康且代理未变更时直接放行，避免列表解析高频 ping。
    let last_healthy = BGUTIL_LAST_HEALTHY_AT.load(Ordering::Relaxed);
    if last_healthy > 0
        && now_seconds().saturating_sub(last_healthy) < BGUTIL_HEALTH_CACHE_TTL_SECONDS
    {
        let cached_proxy = bgutil_provider_proxy_cache()
            .lock()
            .ok()
            .and_then(|guard| guard.clone());
        if cached_proxy.as_ref() == Some(&normalized_proxy) {
            return Ok(());
        }
    }

    let _guard = bgutil_provider_start_lock().lock().await;

    let running = is_bgutil_provider_running().await;
    if running {
        let managed_proxy = bgutil_provider_proxy_cache()
            .lock()
            .ok()
            .and_then(|guard| guard.clone());
        let has_managed_pid = bgutil_provider_pid_cache()
            .lock()
            .ok()
            .and_then(|guard| *guard)
            .is_some();

        // 若是本应用拉起的进程且代理配置发生了变化，则重启以同步出口 IP。
        if has_managed_pid && managed_proxy.as_ref() != Some(&normalized_proxy) {
            let _ = stop_bgutil_provider_locked().await;
            tokio::time::sleep(std::time::Duration::from_millis(250)).await;
        } else {
            if let Ok(mut cache) = bgutil_provider_proxy_cache().lock() {
                if cache.is_none() {
                    *cache = Some(normalized_proxy);
                }
            }
            return Ok(());
        }
    }

    let deno_path = resolve_deno_command().ok_or_else(|| {
        let deno_bin = crate::app::runtime::executable_name("deno");
        format!("未找到 Deno，请先在设置中下载 Deno，或将其放到 tools/deno/{deno_bin}")
    })?;
    let server_home = resolve_bgutil_server_home().ok_or_else(|| {
        "未找到 bgutil-ytdlp-pot-provider/server，请将 provider 源码放到 resources/tools/bgutil-ytdlp-pot-provider/server、tools/bgutil-ytdlp-pot-provider/server 或用户目录下".to_string()
    })?;
    let node_modules_dir = server_home.join("node_modules");
    let entry = server_home.join("src").join("main.ts");

    if !node_modules_dir.is_dir() {
        return Err(
            "bgutil provider 缺少 node_modules 目录，请先在 server 目录完成 Deno 依赖安装"
                .to_string(),
        );
    }
    if !entry.is_file() {
        return Err("未找到 bgutil provider 的 src/main.ts 启动文件".to_string());
    }

    let cache_dir = bgutil_provider_cache_dir();
    let deno_cache_dir = app_state_dir().join("deno-cache");
    let _ = std::fs::create_dir_all(app_state_dir());
    let _ = std::fs::create_dir_all(&deno_cache_dir);
    let stderr_stdio = std::fs::File::create(bgutil_provider_stderr_log_path())
        .map(std::process::Stdio::from)
        .unwrap_or_else(|_| std::process::Stdio::null());

    let mut command = Command::new(&deno_path);
    configure_background_command(&mut command);
    prepend_command_env_path(
        &mut command,
        deno_path.parent().unwrap_or_else(|| Path::new("")),
    );
    apply_bgutil_proxy_env(&mut command, normalized_proxy.as_deref());
    command
        .current_dir(&server_home)
        .env("DENO_DIR", &deno_cache_dir)
        .arg("run")
        .arg("--allow-env")
        .arg("--allow-net")
        .arg(format!(
            "--allow-ffi={}",
            node_modules_dir.to_string_lossy()
        ))
        .arg(format!("--allow-read=.,{}", cache_dir.to_string_lossy()))
        .arg(format!("--allow-write={}", cache_dir.to_string_lossy()))
        .arg("src/main.ts")
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(stderr_stdio);

    let mut child = tokio::process::Command::from(command)
        .spawn()
        .map_err(|err| format!("启动 bgutil provider 失败: {err}"))?;

    let spawned_pid = child.id();
    if let Some(pid) = spawned_pid {
        if let Ok(mut cached) = bgutil_provider_pid_cache().lock() {
            *cached = Some(pid);
        }
    }
    if let Ok(mut cached_proxy) = bgutil_provider_proxy_cache().lock() {
        *cached_proxy = Some(normalized_proxy);
    }

    for _ in 0..40 {
        if is_bgutil_provider_running().await {
            // 后台回收子进程退出状态，避免 Unix 下成为僵尸进程，并在退出后清理 PID 缓存防止 PID 复用误杀。
            tauri::async_runtime::spawn(async move {
                let _ = child.wait().await;
                BGUTIL_LAST_HEALTHY_AT.store(0, Ordering::Relaxed);
                if let Some(pid) = spawned_pid {
                    if let Ok(mut cached) = bgutil_provider_pid_cache().lock() {
                        if *cached == Some(pid) {
                            *cached = None;
                        }
                    }
                }
            });
            return Ok(());
        }
        if let Ok(Some(status)) = child.try_wait() {
            clear_managed_bgutil_state();
            if let Some(detail) = read_bgutil_stderr_tail() {
                return Err(format!(
                    "bgutil provider 启动后异常退出 ({status}): {detail}"
                ));
            }
            return Err(format!("bgutil provider 启动后异常退出 ({status})"));
        }
        tokio::time::sleep(std::time::Duration::from_millis(250)).await;
    }

    let _ = child.kill().await;
    let _ = child.wait().await;
    clear_managed_bgutil_state();

    if let Some(detail) = read_bgutil_stderr_tail() {
        Err(format!(
            "bgutil provider 启动后仍未监听 127.0.0.1:4416: {detail}"
        ))
    } else {
        Err("bgutil provider 启动后仍未监听 127.0.0.1:4416".to_string())
    }
}

/// 清理受管 bgutil provider 的运行态缓存。
fn clear_managed_bgutil_state() {
    BGUTIL_LAST_HEALTHY_AT.store(0, Ordering::Relaxed);
    if let Ok(mut cached) = bgutil_provider_pid_cache().lock() {
        *cached = None;
    }
    if let Ok(mut cached_proxy) = bgutil_provider_proxy_cache().lock() {
        *cached_proxy = None;
    }
}

/// 在已持有 `BGUTIL_PROVIDER_START_LOCK` 的前提下停止当前应用拉起的 bgutil provider 进程。
async fn stop_bgutil_provider_locked() -> Result<(), String> {
    BGUTIL_LAST_HEALTHY_AT.store(0, Ordering::Relaxed);
    if let Ok(mut cached_proxy) = bgutil_provider_proxy_cache().lock() {
        *cached_proxy = None;
    }

    let pid = bgutil_provider_pid_cache()
        .lock()
        .map(|mut cached| cached.take())
        .unwrap_or(None);

    if let Some(pid) = pid {
        kill_process_by_pid(pid).await?;
    }

    Ok(())
}

/// 返回 bgutil provider 使用的缓存目录路径。
fn bgutil_provider_cache_dir() -> PathBuf {
    if let Ok(cache_home) = std::env::var("XDG_CACHE_HOME") {
        return PathBuf::from(cache_home).join("bgutil-ytdlp-pot-provider");
    }
    if let Some(home_dir) = dirs::home_dir() {
        return home_dir.join(".cache").join("bgutil-ytdlp-pot-provider");
    }
    PathBuf::from("bgutil-ytdlp-pot-provider-cache")
}

/// 停止当前应用管理的 bgutil provider 进程（与启动流程互斥，避免误杀外部实例）。
pub(in crate::app) async fn stop_bgutil_provider_if_managed() -> Result<(), String> {
    let _guard = bgutil_provider_start_lock().lock().await;
    stop_bgutil_provider_locked().await
}

/// 判断 YouTube PO Token provider 是否在配置中启用。
pub(in crate::app) async fn is_youtube_po_token_provider_enabled_async() -> bool {
    let enabled = load_tool_manifest_async()
        .await
        .get("youtube-po-token-provider-enabled")
        .map(|value| value == "true")
        .unwrap_or(false);
    set_youtube_po_token_provider_enabled_cache(enabled);
    enabled
}

/// 在访问 YouTube 链接前按需确保 PO Token provider 已按当前请求代理启动。
pub(in crate::app) async fn ensure_youtube_po_token_provider_for_request(
    request: &DownloadRequest,
    url: &str,
) -> Result<(), String> {
    if !is_youtube_url(url) {
        return Ok(());
    }

    if !is_youtube_po_token_provider_enabled_async().await {
        return Ok(());
    }

    let proxy_url = resolve_bgutil_proxy_url_from_request(request).await;
    ensure_bgutil_provider_started_with_proxy(proxy_url.as_deref()).await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn po_token_enabled_cache_tracks_toggle_state() {
        set_youtube_po_token_provider_enabled_cache(true);
        assert!(is_youtube_po_token_provider_enabled_cached());
        set_youtube_po_token_provider_enabled_cache(false);
        assert!(!is_youtube_po_token_provider_enabled_cached());
    }

    #[test]
    fn apply_bgutil_proxy_env_sets_and_clears_proxy_vars() {
        let mut with_proxy = Command::new("deno");
        apply_bgutil_proxy_env(&mut with_proxy, Some("http://127.0.0.1:7890"));
        let envs: std::collections::HashMap<_, _> = with_proxy.get_envs().collect();
        assert_eq!(
            envs.get(std::ffi::OsStr::new("HTTPS_PROXY")).and_then(|v| *v),
            Some(std::ffi::OsStr::new("http://127.0.0.1:7890"))
        );
        assert_eq!(
            envs.get(std::ffi::OsStr::new("NO_PROXY")).and_then(|v| *v),
            Some(std::ffi::OsStr::new("127.0.0.1,localhost,::1"))
        );

        let mut without_proxy = Command::new("deno");
        apply_bgutil_proxy_env(&mut without_proxy, None);
        let cleared: std::collections::HashMap<_, _> = without_proxy.get_envs().collect();
        assert_eq!(cleared.get(std::ffi::OsStr::new("HTTPS_PROXY")), Some(&None));
    }

    #[test]
    fn parse_po_token_enabled_from_manifest_handles_valid_and_invalid_json() {
        assert!(parse_po_token_enabled_from_manifest(
            r#"{"youtube-po-token-provider-enabled":"true"}"#
        ));
        assert!(!parse_po_token_enabled_from_manifest(
            r#"{"youtube-po-token-provider-enabled":"false"}"#
        ));
        assert!(!parse_po_token_enabled_from_manifest(r#"{}"#));
        assert!(!parse_po_token_enabled_from_manifest("not-json"));
    }

    #[test]
    fn resolve_proxy_from_settings_json_supports_all_modes() {
        assert_eq!(
            resolve_proxy_from_settings_json(r#"{"proxyMode":"none"}"#),
            PersistedProxyResolution::Disabled
        );
        assert_eq!(
            resolve_proxy_from_settings_json(
                r#"{"proxyMode":"https","httpsProxyAddress":"127.0.0.1","httpsProxyPort":"7890"}"#
            ),
            PersistedProxyResolution::Manual(Some("http://127.0.0.1:7890".to_string()))
        );
        assert_eq!(
            resolve_proxy_from_settings_json(
                r#"{"proxyMode":"http","proxyAddress":"127.0.0.1","proxyPort":"8080"}"#
            ),
            PersistedProxyResolution::Manual(Some("http://127.0.0.1:8080".to_string()))
        );
        assert_eq!(
            resolve_proxy_from_settings_json(
                r#"{"proxyMode":"socket","socketProxyAddress":"127.0.0.1","socketProxyPort":"1080"}"#
            ),
            PersistedProxyResolution::Manual(Some("socks5h://127.0.0.1:1080".to_string()))
        );
        assert_eq!(
            resolve_proxy_from_settings_json(r#"{"proxyMode":"system"}"#),
            PersistedProxyResolution::System
        );
        assert_eq!(
            resolve_proxy_from_settings_json(r#"{}"#),
            PersistedProxyResolution::System
        );
        assert_eq!(
            resolve_proxy_from_settings_json("invalid"),
            PersistedProxyResolution::System
        );
    }

    #[test]
    fn bgutil_server_home_candidates_are_non_empty_and_deduplicated() {
        let candidates = bgutil_server_home_candidates();
        assert!(!candidates.is_empty());
        let unique: std::collections::HashSet<_> = candidates.iter().collect();
        assert_eq!(unique.len(), candidates.len());
    }
}
