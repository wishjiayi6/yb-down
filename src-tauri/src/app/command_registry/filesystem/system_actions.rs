use std::path::{Path, PathBuf};
#[cfg(any(target_os = "windows", target_os = "macos"))]
use std::process::Stdio;
use std::time::Duration;

use reqwest::Url;
use serde::Serialize;
#[cfg(any(target_os = "windows", target_os = "macos"))]
use tokio::process::Command as TokioCommand;

use crate::app::models::DownloadTask;
use crate::app::toolchain_commands::build_async_command;
use crate::app::matches_task_output_file_name;
#[cfg(target_os = "macos")]
use super::process_stats::is_chrome_process_running_macos;
#[cfg(target_os = "windows")]
use super::{
    is_chrome_process_running_windows, summarize_windows_process_kill_output,
    summarize_windows_process_output,
};

/// 检查当前系统中是否仍有 Chrome 进程在运行。
#[tauri::command]
pub(in crate::app::command_registry) async fn is_chrome_process_running_command(
) -> Result<bool, String> {
    #[cfg(target_os = "windows")]
    {
        return is_chrome_process_running_windows().await;
    }

    #[cfg(target_os = "macos")]
    {
        return is_chrome_process_running_macos().await;
    }

    #[cfg(all(not(target_os = "windows"), not(target_os = "macos")))]
    {
        Ok(false)
    }
}

#[cfg(target_os = "windows")]
/// 轮询等待 Windows 上的 `chrome.exe` 进程完全退出，确认退出后再短暂缓冲以释放 SQLite 文件锁。
async fn wait_for_chrome_exit_windows(max_wait: Duration) -> bool {
    let deadline = std::time::Instant::now() + max_wait;
    loop {
        if !is_chrome_process_running_windows().await.unwrap_or(true) {
            tokio::time::sleep(Duration::from_millis(200)).await;
            return true;
        }
        if std::time::Instant::now() >= deadline {
            return false;
        }
        tokio::time::sleep(Duration::from_millis(200)).await;
    }
}

/// 关闭 Chrome 及其子进程：先尝试温和关闭让 Cookie 正常落盘，超时后再强制结束并确认进程完全退出。
#[tauri::command]
pub(in crate::app::command_registry) async fn force_close_chrome_processes_command(
) -> Result<(), String> {
    #[cfg(target_os = "windows")]
    {
        if !is_chrome_process_running_windows().await.unwrap_or(true) {
            return Ok(());
        }

        // 1. 先尝试温和关闭（不带 /F），让 Chrome 正常把内存中的最新 Cookie 与会话刷盘
        let _ = TokioCommand::from(build_async_command("taskkill"))
            .args(["/IM", "chrome.exe"])
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .output()
            .await;

        if wait_for_chrome_exit_windows(Duration::from_millis(2000)).await {
            return Ok(());
        }

        // 2. 若仍有残留后台进程，执行强制结束并轮询等待进程及 Cookie 文件锁彻底释放
        let output = TokioCommand::from(build_async_command("taskkill"))
            .args(["/IM", "chrome.exe", "/T", "/F"])
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .output()
            .await
            .map_err(|err| format!("关闭 Chrome 进程失败: {err}"))?;

        if output.status.success() {
            if wait_for_chrome_exit_windows(Duration::from_millis(3000)).await {
                return Ok(());
            }
            return Err("Chrome 进程未能及时退出，请手动关闭 Chrome 后重试".to_string());
        }

        let stdout = summarize_windows_process_kill_output(&output.stdout);
        let stderr = summarize_windows_process_kill_output(&output.stderr);
        let detail = if !stderr.is_empty() { stderr } else { stdout };
        let normalized = detail.to_ascii_lowercase();
        if normalized.contains("not found")
            || normalized.contains("no running instance")
            || detail.contains("没有运行的任务")
            || detail.contains("找不到进程")
        {
            let _ = wait_for_chrome_exit_windows(Duration::from_millis(500)).await;
            return Ok(());
        }

        if wait_for_chrome_exit_windows(Duration::from_millis(1500)).await {
            return Ok(());
        }

        return Err(if detail.is_empty() {
            "关闭 Chrome 进程失败".to_string()
        } else {
            format!("关闭 Chrome 进程失败: {detail}")
        });
    }

    #[cfg(target_os = "macos")]
    {
        if !is_chrome_process_running_macos().await.unwrap_or(false) {
            return Ok(());
        }
        let _ = TokioCommand::from(build_async_command("osascript"))
            .args(["-e", "tell application \"Google Chrome\" to quit"])
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .await;
        for _ in 0..15 {
            if !is_chrome_process_running_macos().await.unwrap_or(false) {
                return Ok(());
            }
            tokio::time::sleep(Duration::from_millis(200)).await;
        }
        if is_chrome_process_running_macos().await.unwrap_or(false) {
            let _ = TokioCommand::from(build_async_command("pkill"))
                .args(["-x", "Google Chrome"])
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .status()
                .await;
            for _ in 0..10 {
                if !is_chrome_process_running_macos().await.unwrap_or(false) {
                    break;
                }
                tokio::time::sleep(Duration::from_millis(200)).await;
            }
        }
        return Ok(());
    }

    #[cfg(all(not(target_os = "windows"), not(target_os = "macos")))]
    {
        Ok(())
    }
}

/// 重新启动 Chrome，并尝试恢复关闭前的窗口与标签页。
#[tauri::command]
pub(in crate::app::command_registry) async fn restart_chrome_with_restore_command(
) -> Result<(), String> {
    #[cfg(target_os = "windows")]
    {
        let script = concat!(
            "$candidates = @(); ",
            "$registryPaths = @(",
            "'HKCU:\\Software\\Microsoft\\Windows\\CurrentVersion\\App Paths\\chrome.exe', ",
            "'HKLM:\\Software\\Microsoft\\Windows\\CurrentVersion\\App Paths\\chrome.exe', ",
            "'HKLM:\\Software\\WOW6432Node\\Microsoft\\Windows\\CurrentVersion\\App Paths\\chrome.exe'",
            "); ",
            "foreach ($registryPath in $registryPaths) { ",
            "  $registryEntry = Get-ItemProperty -Path $registryPath -ErrorAction SilentlyContinue; ",
            "  if ($registryEntry -and $registryEntry.'(default)') { $candidates += $registryEntry.'(default)'; } ",
            "} ",
            "$command = Get-Command chrome.exe -ErrorAction SilentlyContinue; ",
            "if ($command) { $candidates += $command.Source; } ",
            "$candidates += @(",
            "$Env:ProgramFiles + '\\Google\\Chrome\\Application\\chrome.exe', ",
            "${Env:ProgramFiles(x86)} + '\\Google\\Chrome\\Application\\chrome.exe', ",
            "$Env:LocalAppData + '\\Google\\Chrome\\Application\\chrome.exe'",
            "); ",
            "$chrome = $candidates | Where-Object { $_ -and (Test-Path $_) } | Select-Object -First 1; ",
            "if (-not $chrome) { Write-Error 'Chrome executable not found'; exit 1; } ",
            "Start-Process -FilePath $chrome -ArgumentList '--restore-last-session','--hide-crash-restore-bubble'"
        );
        let output = TokioCommand::from(build_async_command("powershell"))
            .args(["-NoProfile", "-Command", script])
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .output()
            .await
            .map_err(|err| format!("重启 Chrome 失败: {err}"))?;

        if output.status.success() {
            return Ok(());
        }

        let stdout = summarize_windows_process_output(&output.stdout);
        let stderr = summarize_windows_process_output(&output.stderr);
        let detail = if !stderr.is_empty() { stderr } else { stdout };
        return Err(if detail.is_empty() {
            "重启 Chrome 失败".to_string()
        } else {
            format!("重启 Chrome 失败: {detail}")
        });
    }

    #[cfg(target_os = "macos")]
    {
        let output = TokioCommand::from(build_async_command("open"))
            .args(["-a", "Google Chrome", "--args", "--restore-last-session"])
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .output()
            .await
            .map_err(|err| format!("重启 Chrome 失败: {err}"))?;
        if !output.status.success() {
            let detail = String::from_utf8_lossy(&output.stderr).trim().to_string();
            return Err(if detail.is_empty() {
                "重启 Chrome 失败".to_string()
            } else {
                format!("重启 Chrome 失败: {detail}")
            });
        }
        return Ok(());
    }

    #[cfg(all(not(target_os = "windows"), not(target_os = "macos")))]
    {
        Ok(())
    }
}

/// 使用系统文件管理器打开指定的输出目录。
#[tauri::command]
pub(in crate::app::command_registry) async fn open_output_dir(path: String) -> Result<(), String> {
    let output_dir = validate_output_dir_path(&path)?;

    #[cfg(target_os = "windows")]
    {
        build_async_command("explorer")
            .arg(output_dir)
            .spawn()
            .map_err(|err| format!("打开输出目录失败: {err}"))?;
    }

    #[cfg(target_os = "macos")]
    {
        build_async_command("open")
            .arg(output_dir)
            .spawn()
            .map_err(|err| format!("打开输出目录失败: {err}"))?;
    }

    #[cfg(all(unix, not(target_os = "macos")))]
    {
        build_async_command("xdg-open")
            .arg(output_dir)
            .spawn()
            .map_err(|err| format!("打开输出目录失败: {err}"))?;
    }

    Ok(())
}

/// 校验目标路径存在且确实为目录，避免通过 OS 打开器误执行文件。
pub(super) fn validate_output_dir_path(path: &str) -> Result<PathBuf, String> {
    let output_dir = PathBuf::from(path.trim());
    if !output_dir.exists() {
        return Err("目录不存在".to_string());
    }
    if !output_dir.is_dir() {
        return Err("目标路径不是目录".to_string());
    }
    Ok(output_dir)
}

/// 校验目标日志文件位于应用日志目录内且后缀为 `.log`，防止通过 OS 打开器执行任意文件。
pub(super) fn validate_log_file_path_within(path: &str, logs_dir: &Path) -> Result<PathBuf, String> {
    let file_path = PathBuf::from(path.trim());
    if !file_path.exists() {
        return Err("日志文件不存在".to_string());
    }
    if !file_path.is_file() {
        return Err("目标不是日志文件".to_string());
    }
    let is_log_ext = file_path
        .extension()
        .and_then(|ext| ext.to_str())
        .is_some_and(|ext| ext.eq_ignore_ascii_case("log"));
    if !is_log_ext {
        return Err("仅允许打开 .log 日志文件".to_string());
    }
    let canonical_logs_dir = logs_dir
        .canonicalize()
        .map_err(|err| format!("解析日志目录失败: {err}"))?;
    let canonical_target = file_path
        .canonicalize()
        .map_err(|err| format!("解析日志文件路径失败: {err}"))?;
    if !canonical_target.starts_with(&canonical_logs_dir) {
        return Err("仅允许打开应用日志目录内的日志文件".to_string());
    }
    Ok(canonical_target)
}

/// 使用系统默认程序打开指定日志文件。
#[tauri::command]
pub(in crate::app::command_registry) async fn open_log_file(path: String) -> Result<(), String> {
    let logs_dir = crate::app::runtime::log_data_dir_async().await?;
    let file_path = validate_log_file_path_within(&path, &logs_dir)?;

    #[cfg(target_os = "windows")]
    {
        // Windows 下 canonicalize() 会返回 `\\?\C:\...` 扩展前缀，explorer.exe 不接受该前缀，需剥离后再打开。
        let open_arg = file_path.to_string_lossy();
        let open_arg = open_arg.strip_prefix(r"\\?\").unwrap_or(&open_arg);
        build_async_command("explorer")
            .arg(open_arg)
            .spawn()
            .map_err(|err| format!("打开日志文件失败: {err}"))?;
    }

    #[cfg(target_os = "macos")]
    {
        build_async_command("open")
            .arg(file_path)
            .spawn()
            .map_err(|err| format!("打开日志文件失败: {err}"))?;
    }

    #[cfg(all(unix, not(target_os = "macos")))]
    {
        build_async_command("xdg-open")
            .arg(file_path)
            .spawn()
            .map_err(|err| format!("打开日志文件失败: {err}"))?;
    }

    Ok(())
}

/// 打开系统通知设置界面。
#[tauri::command]
pub(in crate::app::command_registry) async fn open_notification_settings() -> Result<(), String> {
    #[cfg(target_os = "windows")]
    {
        build_async_command("cmd")
            .args(["/C", "start", "", "ms-settings:notifications"])
            .spawn()
            .map_err(|err| format!("打开通知设置失败: {err}"))?;
        Ok(())
    }

    #[cfg(target_os = "macos")]
    {
        build_async_command("open")
            .arg("x-apple.systempreferences:com.apple.preference.notifications")
            .spawn()
            .map_err(|err| format!("打开通知设置失败: {err}"))?;
        Ok(())
    }

    #[cfg(all(unix, not(target_os = "macos")))]
    {
        Err("当前系统暂不支持直接打开通知设置".to_string())
    }
}

/// 播放系统通知提示音。
#[tauri::command]
pub(in crate::app::command_registry) async fn play_system_notification_sound() -> Result<(), String>
{
    #[cfg(target_os = "windows")]
    {
        #[link(name = "user32")]
        unsafe extern "system" {
            fn MessageBeep(u_type: u32) -> i32;
        }
        const MB_ICONASTERISK: u32 = 0x0000_0040;
        let ok = unsafe { MessageBeep(MB_ICONASTERISK) };
        if ok == 0 {
            return Err("调用 Windows 系统提示音接口失败".to_string());
        }
    }

    #[cfg(target_os = "macos")]
    {
        build_async_command("afplay")
            .arg("/System/Library/Sounds/Glass.aiff")
            .spawn()
            .map_err(|err| format!("播放系统提示音失败: {err}"))?;
    }

    #[cfg(all(unix, not(target_os = "macos")))]
    {
        build_async_command("sh")
            .args(["-c", "printf '\\a'"])
            .spawn()
            .map_err(|err| format!("播放系统提示音失败: {err}"))?;
    }

    Ok(())
}

/// 执行系统关闭操作。
#[tauri::command]
pub(in crate::app::command_registry) async fn shutdown_system() -> Result<(), String> {
    #[cfg(target_os = "windows")]
    {
        let output = tokio::task::spawn_blocking(|| {
            build_async_command("shutdown")
                .args(["/s", "/t", "0"])
                .output()
        })
        .await
        .map_err(|err| format!("执行关机任务异常: {err}"))?
        .map_err(|err| format!("执行关机失败: {err}"))?;
        if !output.status.success() {
            let stderr = String::from_utf8_lossy(&output.stderr).trim().to_string();
            let stdout = String::from_utf8_lossy(&output.stdout).trim().to_string();
            let detail = if !stderr.is_empty() { stderr } else { stdout };
            return Err(if detail.is_empty() {
                format!("执行关机命令失败（退出码 {:?}）", output.status.code())
            } else {
                format!("执行关机命令失败: {detail}")
            });
        }
    }

    #[cfg(target_os = "macos")]
    {
        let output = TokioCommand::from(build_async_command("osascript"))
            .args(["-e", "tell app \"System Events\" to shut down"])
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .output()
            .await
            .map_err(|err| format!("执行关机失败: {err}"))?;
        if !output.status.success() {
            let stderr = String::from_utf8_lossy(&output.stderr).trim().to_string();
            let lower = stderr.to_ascii_lowercase();
            if lower.contains("-1743") || lower.contains("not authorized") {
                return Err(
                    "macOS 未授权控制“系统事件”执行关机。请前往“系统设置 -> 隐私与安全性 -> 自动化”允许本应用控制 System Events 后重试。"
                        .to_string(),
                );
            }
            return Err(if stderr.is_empty() {
                format!("执行关机命令失败（退出码 {:?}）", output.status.code())
            } else {
                format!("执行关机命令失败: {stderr}")
            });
        }
    }

    #[cfg(all(unix, not(target_os = "macos")))]
    {
        build_async_command("systemctl")
            .arg("poweroff")
            .spawn()
            .map_err(|err| format!("执行关机失败: {err}"))?;
    }

    Ok(())
}

/// 返回已完成的视频/音频文件的扩展名列表。
fn completed_video_extensions() -> &'static [&'static str] {
    &[
        "mp4", "mkv", "webm", "mov", "m4v", "avi", "flv", "ts", "mpg", "mpeg", "m2ts", "wmv",
        "mp3", "m4a", "aac", "opus", "flac", "wav", "ogg",
    ]
}

/// 为下载任务输出目录中的文件计算匹配分数，用于判断哪个文件是最佳的视频文件。
fn score_completed_video_file(task: &DownloadTask, file_name: &str) -> u8 {
    if let Some(container) = task
        .container
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(|value| value.to_ascii_lowercase())
    {
        if file_name
            .to_ascii_lowercase()
            .ends_with(&format!(".{container}"))
        {
            return 200;
        }
    }

    let lower = file_name.to_ascii_lowercase();
    for (index, ext) in completed_video_extensions().iter().enumerate() {
        if lower.ends_with(&format!(".{ext}")) {
            return 180u8.saturating_sub(index as u8);
        }
    }

    if lower.ends_with(".part")
        || lower.ends_with(".ytdl")
        || lower.ends_with(".temp")
        || lower.ends_with(".xml")
        || lower.ends_with(".srt")
        || lower.ends_with(".ass")
        || lower.ends_with(".ssa")
        || lower.ends_with(".vtt")
        || lower.ends_with(".lrc")
        || lower.ends_with(".json")
        || lower.ends_with(".json3")
        || lower.ends_with(".bcc")
        || lower.ends_with(".srv1")
        || lower.ends_with(".srv2")
        || lower.ends_with(".srv3")
        || lower.ends_with(".ttml")
        || lower.ends_with(".jpg")
        || lower.ends_with(".jpeg")
        || lower.ends_with(".png")
        || lower.ends_with(".webp")
        || lower.ends_with(".bmp")
        || lower.ends_with(".avif")
    {
        0
    } else {
        1
    }
}

/// 异步解析下载任务对应的最佳视频文件路径。
async fn resolve_completed_video_file_path_async(task: &DownloadTask) -> Result<PathBuf, String> {
    let mut entries = tokio::fs::read_dir(&task.output_dir)
        .await
        .map_err(|err| format!("读取输出目录失败: {err}"))?;

    let mut best: Option<(u8, std::time::SystemTime, PathBuf)> = None;
    while let Some(entry) = entries
        .next_entry()
        .await
        .map_err(|err| format!("读取输出目录失败: {err}"))?
    {
        let file_type = entry
            .file_type()
            .await
            .map_err(|err| format!("读取输出目录失败: {err}"))?;
        if !file_type.is_file() {
            continue;
        }

        let path = entry.path();
        let file_name = match path.file_name() {
            Some(name) => name.to_string_lossy().to_string(),
            None => continue,
        };

        if !matches_task_output_file_name(task, &file_name) {
            continue;
        }

        let score = score_completed_video_file(task, &file_name);
        if score == 0 {
            continue;
        }

        let modified = entry
            .metadata()
            .await
            .ok()
            .and_then(|metadata| metadata.modified().ok())
            .unwrap_or(std::time::SystemTime::UNIX_EPOCH);

        let should_replace = match best.as_ref() {
            None => true,
            Some((best_score, best_modified, _)) => {
                score > *best_score || (score == *best_score && modified > *best_modified)
            }
        };
        if should_replace {
            best = Some((score, modified, path));
        }
    }

    best.map(|(_, _, path)| path)
        .ok_or_else(|| "未找到可播放的视频文件".to_string())
}

/// 使用系统默认程序打开下载任务对应的视频文件。
#[tauri::command]
pub(in crate::app::command_registry) async fn open_completed_video_file(
    task: DownloadTask,
) -> Result<(), String> {
    let file_path = resolve_completed_video_file_path_async(&task).await?;

    #[cfg(target_os = "windows")]
    {
        build_async_command("explorer")
            .arg(file_path)
            .spawn()
            .map_err(|err| format!("打开视频失败: {err}"))?;
    }

    #[cfg(target_os = "macos")]
    {
        build_async_command("open")
            .arg(file_path)
            .spawn()
            .map_err(|err| format!("打开视频失败: {err}"))?;
    }

    #[cfg(all(unix, not(target_os = "macos")))]
    {
        build_async_command("xdg-open")
            .arg(file_path)
            .spawn()
            .map_err(|err| format!("打开视频失败: {err}"))?;
    }

    Ok(())
}

#[derive(Debug, Serialize, Clone)]
#[serde(rename_all = "camelCase")]
pub(in crate::app::command_registry) struct BiliCdnProbeResult {
    pub(super) host: String,
    pub(super) reachable: bool,
    pub(super) latency_ms: Option<u64>,
    pub(super) error: Option<String>,
}

/// 并发探测一组 B 站 CDN 节点的连通性与响应延迟（毫秒）。
#[tauri::command]
pub(in crate::app::command_registry) async fn probe_bili_cdn_hosts(
    hosts: Vec<String>,
) -> Result<Vec<BiliCdnProbeResult>, String> {
    let client = reqwest::Client::builder()
        .connect_timeout(Duration::from_secs(3))
        .timeout(Duration::from_secs(4))
        .no_proxy()
        .build()
        .map_err(|err| format!("创建 CDN 探测客户端失败: {err}"))?;

    let mut join_set = tokio::task::JoinSet::new();
    for (index, raw_host) in hosts.into_iter().enumerate() {
        let client = client.clone();
        join_set.spawn(async move {
            let trimmed = raw_host.trim().to_string();
            let normalized = if trimmed.contains("://") {
                trimmed.clone()
            } else {
                format!("https://{trimmed}")
            };
            let parsed = match Url::parse(&normalized) {
                Ok(url) if url.host_str().is_some_and(|h| !h.trim().is_empty()) => url,
                _ => {
                    return (
                        index,
                        BiliCdnProbeResult {
                            host: trimmed,
                            reachable: false,
                            latency_ms: None,
                            error: Some("域名格式无效".to_string()),
                        },
                    );
                }
            };
            let probe_url = match parsed.port() {
                Some(port) => format!(
                    "https://{}:{}/",
                    parsed.host_str().unwrap_or_default(),
                    port
                ),
                None => format!("https://{}/", parsed.host_str().unwrap_or_default()),
            };
            let probe_once = || async {
                let started_at = std::time::Instant::now();
                // 使用 Range: bytes=0-0 的 GET 替代 HEAD，避免部分边缘节点（如 mirrorcosov）拒收 HEAD 导致误判。
                match client
                    .get(&probe_url)
                    .header("Referer", "https://www.bilibili.com/")
                    .header(reqwest::header::RANGE, "bytes=0-0")
                    .send()
                    .await
                {
                    Ok(resp) => {
                        let status = resp.status();
                        let elapsed_ms = started_at.elapsed().as_millis().max(1) as u64;
                        if resp.content_length().is_some_and(|len| len <= 65_536) {
                            let _ = resp.bytes().await;
                        }
                        if status.is_server_error() {
                            Err(format!("节点异常 ({})", status.as_u16()))
                        } else {
                            Ok(elapsed_ms)
                        }
                    }
                    Err(err) => {
                        let message = if err.is_timeout() {
                            "连接超时".to_string()
                        } else if err.is_connect() {
                            "无法连接".to_string()
                        } else {
                            "探测失败".to_string()
                        };
                        Err(message)
                    }
                }
            };

            // 先发 1 次预热请求（消除 DNS 冷启动干扰）；若直接失败/超时则立刻返回，不拖慢整体测速。
            let warmup_ms = match probe_once().await {
                Ok(ms) => ms,
                Err(error) => {
                    return (
                        index,
                        BiliCdnProbeResult {
                            host: trimmed,
                            reachable: false,
                            latency_ms: None,
                            error: Some(error),
                        },
                    );
                }
            };

            // 预热成功后正式采样 2 次，取最小值平滑偶发网络抖动。
            let mut samples = Vec::with_capacity(2);
            for _ in 0..2 {
                if let Ok(ms) = probe_once().await {
                    samples.push(ms);
                }
            }
            let latency_ms = samples.into_iter().min().unwrap_or(warmup_ms);

            (
                index,
                BiliCdnProbeResult {
                    host: trimmed,
                    reachable: true,
                    latency_ms: Some(latency_ms),
                    error: None,
                },
            )
        });
    }

    let mut indexed_results = Vec::new();
    while let Some(joined) = join_set.join_next().await {
        if let Ok(item) = joined {
            indexed_results.push(item);
        }
    }
    indexed_results.sort_by_key(|(index, _)| *index);
    Ok(indexed_results.into_iter().map(|(_, item)| item).collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn score_completed_video_file_prefers_matching_container_and_excludes_sidecars() {
        let task = DownloadTask {
            id: "v1".to_string(),
            container: Some("mp4".to_string()),
            ..Default::default()
        };
        assert_eq!(score_completed_video_file(&task, "video.mp4"), 200);
        assert!(score_completed_video_file(&task, "video.mkv") > 100);
        assert_eq!(score_completed_video_file(&task, "video.srt"), 0);
        assert_eq!(score_completed_video_file(&task, "video.jpg"), 0);
        assert_eq!(score_completed_video_file(&task, "video.part"), 0);
        assert_eq!(score_completed_video_file(&task, "video.unknown"), 1);
    }

    #[test]
    fn resolve_completed_video_file_path_picks_matching_video_and_ignores_sidecars() {
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .expect("rt");
        rt.block_on(async {
            let dir = std::env::temp_dir().join(format!(
                "yb_sys_actions_test_{}_{}",
                std::process::id(),
                std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .unwrap()
                    .as_nanos()
            ));
            let _ = tokio::fs::create_dir_all(&dir).await;
            let mp4 = dir.join("DemoVideo.mp4");
            let srt = dir.join("DemoVideo.srt");
            let jpg = dir.join("DemoVideo.jpg");
            tokio::fs::write(&mp4, b"video").await.unwrap();
            tokio::fs::write(&srt, b"sub").await.unwrap();
            tokio::fs::write(&jpg, b"cover").await.unwrap();

            let task = DownloadTask {
                id: "vid-1".to_string(),
                title: Some("DemoVideo".to_string()),
                file_name: Some("DemoVideo".to_string()),
                output_dir: dir.to_string_lossy().to_string(),
                container: Some("mp4".to_string()),
                status: "finished".to_string(),
                ..Default::default()
            };
            let resolved = resolve_completed_video_file_path_async(&task)
                .await
                .expect("should resolve mp4");
            assert_eq!(resolved, mp4);

            let _ = tokio::fs::remove_dir_all(&dir).await;
        });
    }

    #[test]
    fn score_and_path_validators_handle_uppercase_container_and_boundary_checks() {
        let dir = std::env::temp_dir().join(format!(
            "yb_sys_actions_validate_test_{}",
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let logs_dir = dir.join("logs");
        std::fs::create_dir_all(&logs_dir).unwrap();
        let file_path = dir.join("demo.mp4");
        let log_path = logs_dir.join("app.log");
        let txt_in_logs = logs_dir.join("notes.txt");
        let outside_log = dir.join("outside.log");
        std::fs::write(&file_path, b"video").unwrap();
        std::fs::write(&log_path, b"ok").unwrap();
        std::fs::write(&txt_in_logs, b"no").unwrap();
        std::fs::write(&outside_log, b"no").unwrap();

        let task = DownloadTask {
            id: "vid-upper".to_string(),
            title: Some("demo".to_string()),
            file_name: Some("demo".to_string()),
            container: Some("MP4".to_string()),
            ..Default::default()
        };
        assert!(score_completed_video_file(&task, "demo.mp4") > score_completed_video_file(&task, "demo.mkv"));

        assert!(validate_output_dir_path(&dir.to_string_lossy()).is_ok());
        assert!(validate_output_dir_path(&file_path.to_string_lossy()).is_err());

        assert!(validate_log_file_path_within(&log_path.to_string_lossy(), &logs_dir).is_ok());
        assert!(validate_log_file_path_within(&txt_in_logs.to_string_lossy(), &logs_dir).is_err());
        assert!(validate_log_file_path_within(&outside_log.to_string_lossy(), &logs_dir).is_err());

        let _ = std::fs::remove_dir_all(&dir);
    }
}
