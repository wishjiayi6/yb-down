use chrono::Local;
use serde_json::{Map as JsonMap, Value as JsonValue};
use std::path::PathBuf;
#[cfg(any(target_os = "windows", target_os = "macos"))]
use std::process::Stdio;

#[path = "filesystem/network_diag.rs"]
mod network_diag;
#[path = "filesystem/process_stats.rs"]
mod process_stats;
#[path = "filesystem/daily_logs.rs"]
mod daily_logs;
#[path = "filesystem/diagnostics.rs"]
mod diagnostics;
#[path = "filesystem/youtube_cookies.rs"]
mod youtube_cookies;
#[path = "filesystem/system_actions.rs"]
mod system_actions;
pub(super) use network_diag::*;
pub(super) use process_stats::*;
pub(super) use daily_logs::*;
pub(super) use diagnostics::*;
pub(super) use youtube_cookies::*;
pub(super) use system_actions::*;
pub(in crate::app) use diagnostics::install_panic_hook;
#[cfg(target_os = "windows")]
use encoding_rs::GBK;
use dirs::download_dir;
#[cfg(any(target_os = "windows", target_os = "macos"))]
use tokio::process::Command as TokioCommand;

use crate::app::runtime::{app_settings_file_path_sync, log_data_dir_async, now_string};
#[cfg(any(target_os = "windows", target_os = "macos"))]
use crate::app::toolchain_commands::build_async_command;
#[cfg(all(not(target_os = "windows"), not(target_os = "macos")))]
pub(super) use crate::app::toolchain_commands::build_async_command;
use crate::app::{app_settings_write_lock, yb_root_dir};

fn app_settings_file_path() -> Result<PathBuf, String> {
    app_settings_file_path_sync()
}

#[cfg(any(target_os = "macos", test))]
pub(super) fn normalize_macos_selected_dir(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    if trimmed == "/" {
        return Some("/".to_string());
    }
    let stripped = trimmed.trim_end_matches('/');
    if stripped.is_empty() {
        Some("/".to_string())
    } else {
        Some(stripped.to_string())
    }
}

#[tauri::command]
/// 读取应用设置 JSON 文件；文件不存在时返回空对象。
pub(super) async fn get_app_settings() -> Result<JsonValue, String> {
    let path = app_settings_file_path()?;
    let content = match tokio::fs::read_to_string(&path).await {
        Ok(content) => content,
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => {
            return Ok(JsonValue::Object(JsonMap::new()))
        }
        Err(err) => {
            return Err(format!(
                "读取设置文件失败 [{}]: {err}",
                path.to_string_lossy()
            ))
        }
    };

    serde_json::from_str::<JsonValue>(&content)
        .map_err(|err| format!("解析设置文件失败 [{}]: {err}", path.to_string_lossy()))
}

#[tauri::command]
/// 保存应用设置到 JSON 文件。
pub(super) async fn set_app_settings(settings: JsonValue) -> Result<(), String> {
    let JsonValue::Object(incoming_settings) = settings else {
        return Err("设置内容必须为 JSON 对象".to_string());
    };
    let _write_guard = app_settings_write_lock().lock().await;

    let root_dir = yb_root_dir()?;
    tokio::fs::create_dir_all(&root_dir)
        .await
        .map_err(|err| format!("创建设置目录失败 [{}]: {err}", root_dir.to_string_lossy()))?;

    let path = root_dir.join("settings.json");
    let existing = match tokio::fs::read_to_string(&path).await {
        Ok(content) => serde_json::from_str::<JsonValue>(&content)
            .unwrap_or_else(|_| JsonValue::Object(JsonMap::new())),
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => JsonValue::Object(JsonMap::new()),
        Err(err) => {
            return Err(format!(
                "读取设置文件失败 [{}]: {err}",
                path.to_string_lossy()
            ))
        }
    };

    let mut merged_settings = match existing {
        JsonValue::Object(map) => map,
        _ => JsonMap::new(),
    };
    for (key, value) in incoming_settings {
        merged_settings.insert(key, value);
    }

    let merged_value = JsonValue::Object(merged_settings);
    let serialized = serde_json::to_string_pretty(&merged_value)
        .map_err(|err| format!("序列化设置失败: {err}"))?;
    let temp_path = path.with_extension(format!("json.{}.tmp", uuid::Uuid::new_v4()));
    tokio::fs::write(&temp_path, serialized)
        .await
        .map_err(|err| format!("写入临时设置文件失败: {err}"))?;
    tokio::fs::rename(&temp_path, &path).await.map_err(|err| {
        let _ = std::fs::remove_file(&temp_path);
        format!("替换设置文件失败: {err}")
    })
        .map_err(|err| format!("写入设置文件失败 [{}]: {err}", path.to_string_lossy()))?;
    crate::app::update_clipboard_monitoring_enabled_from_settings(&merged_value);
    Ok(())
}

#[cfg(target_os = "windows")]
/// 将 Windows 进程命令输出字节整理为可读文本。
fn summarize_windows_process_output_bytes(output: &[u8]) -> String {
    let (decoded, _, _) = GBK.decode(output);
    decoded
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .collect::<Vec<_>>()
        .join(" ")
}

#[cfg(target_os = "windows")]
/// 将 Windows 结束进程命令输出整理为可读文本。
fn summarize_windows_process_kill_output(output: &[u8]) -> String {
    summarize_windows_process_output_bytes(output)
}

#[cfg(target_os = "windows")]
/// 将 Windows 进程命令输出整理为单行文本。
fn summarize_windows_process_output(output: &[u8]) -> String {
    summarize_windows_process_output_bytes(output)
}

/// 获取默认的视频下载输出目录路径。
#[tauri::command]
/// 返回系统默认的视频下载输出目录。
pub(super) async fn get_default_output_dir() -> Result<String, String> {
    Ok(download_dir()
        .unwrap_or_else(std::env::temp_dir)
        .to_string_lossy()
        .to_string())
}

/// 获取当前应用进程占用内存，以及系统总内存、可用内存。
#[tauri::command]
/// 返回当前应用的内存与 CPU 占用信息。
pub(super) async fn get_memory_stats_command() -> Result<MemoryStats, String> {
    #[cfg(target_os = "windows")]
    {
        return tokio::task::spawn_blocking(collect_windows_memory_and_cpu_stats)
            .await
            .map_err(|err| format!("采集系统资源状态失败: {err}"))?;
    }

    #[cfg(target_os = "macos")]
    {
        return tokio::task::spawn_blocking(process_stats::collect_macos_memory_and_cpu_stats)
            .await
            .map_err(|err| format!("采集系统资源状态失败: {err}"))?;
    }

    #[cfg(all(not(target_os = "windows"), not(target_os = "macos")))]
    {
        Ok(MemoryStats {
            process_memory_bytes: 0,
            total_system_memory_bytes: 0,
            available_system_memory_bytes: 0,
            app_cpu_percent: None,
        })
    }
}

const DAILY_LOG_RETENTION_DAYS: i64 = 30;
static DAILY_LOG_WRITE_LOCK: std::sync::OnceLock<tokio::sync::Mutex<()>> =
    std::sync::OnceLock::new();
static LAST_DAILY_LOG_PRUNE_DATE: std::sync::OnceLock<std::sync::Mutex<String>> =
    std::sync::OnceLock::new();

fn daily_log_write_lock() -> &'static tokio::sync::Mutex<()> {
    DAILY_LOG_WRITE_LOCK.get_or_init(|| tokio::sync::Mutex::new(()))
}

async fn current_daily_log_file_path_async() -> Result<PathBuf, String> {
    let logs_dir = log_data_dir_async().await?;
    let now = Local::now();
    Ok(logs_dir.join(format!("{}.log", now.format("%Y-%m-%d"))))
}

async fn ensure_current_daily_log_file_async() -> Result<PathBuf, String> {
    let file_path = current_daily_log_file_path_async().await?;
    tokio::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(&file_path)
        .await
        .map_err(|err| format!("创建当天日志文件失败: {err}"))?;
    Ok(file_path)
}

#[tauri::command]
pub(super) async fn get_current_daily_log_path() -> Result<String, String> {
    Ok(current_daily_log_file_path_async()
        .await?
        .to_string_lossy()
        .to_string())
}

#[tauri::command]
pub(super) async fn ensure_current_daily_log_path() -> Result<String, String> {
    Ok(ensure_current_daily_log_file_async()
        .await?
        .to_string_lossy()
        .to_string())
}

#[tauri::command]
pub(super) async fn run_network_diagnostic(
    request: Option<NetworkDiagnosticRequest>,
) -> Result<NetworkDiagnosticResult, String> {
    let request = request.unwrap_or_default();
    let (bili_access, bili_download, yt_access, yt_download, yt_bot) = tokio::join!(
        run_network_diagnostic_item_inner(&request, NetworkDiagnosticTarget::BilibiliAccess),
        run_network_diagnostic_item_inner(&request, NetworkDiagnosticTarget::BilibiliDownload),
        run_network_diagnostic_item_inner(&request, NetworkDiagnosticTarget::YoutubeAccess),
        run_network_diagnostic_item_inner(&request, NetworkDiagnosticTarget::YoutubeDownload),
        run_network_diagnostic_item_inner(&request, NetworkDiagnosticTarget::YoutubeBotCheck),
    );
    let items = vec![bili_access, bili_download, yt_access, yt_download, yt_bot];

    Ok(NetworkDiagnosticResult {
        items,
        checked_at: now_string(),
    })
}

#[tauri::command]
pub(super) async fn run_network_diagnostic_item(
    request: Option<NetworkDiagnosticRequest>,
    target: NetworkDiagnosticTarget,
) -> Result<NetworkDiagnosticItem, String> {
    let request = request.unwrap_or_default();
    Ok(run_network_diagnostic_item_inner(&request, target).await)
}

/// 打开系统文件夹选择对话框，让用户选择视频下载的输出目录。
#[tauri::command]
/// 选择输出目录。
pub(super) async fn choose_output_dir() -> Result<Option<String>, String> {
    #[cfg(target_os = "windows")]
    {
        let script = concat!(
            "Add-Type -AssemblyName System.Windows.Forms; ",
            "$dialog = New-Object System.Windows.Forms.FolderBrowserDialog; ",
            "if ($dialog.ShowDialog() -eq [System.Windows.Forms.DialogResult]::OK) { ",
            "  [Console]::OutputEncoding = [System.Text.Encoding]::UTF8; ",
            "  Write-Output $dialog.SelectedPath; ",
            "}"
        );
        let output = TokioCommand::from(build_async_command("powershell"))
            .args(["-NoProfile", "-STA", "-Command", script])
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .output()
            .await
            .map_err(|err| format!("打开目录选择器失败: {err}"))?;
        let selected = String::from_utf8_lossy(&output.stdout).trim().to_string();
        return Ok((!selected.is_empty()).then_some(selected));
    }

    #[cfg(target_os = "macos")]
    {
        let output = TokioCommand::from(build_async_command("osascript"))
            .args([
                "-e",
                "activate",
                "-e",
                "POSIX path of (choose folder with prompt \"选择视频下载目录\")",
            ])
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .output()
            .await
            .map_err(|err| format!("打开目录选择器失败: {err}"))?;
        if !output.status.success() {
            return Ok(None);
        }
        return Ok(normalize_macos_selected_dir(&String::from_utf8_lossy(
            &output.stdout,
        )));
    }

    #[cfg(all(not(target_os = "windows"), not(target_os = "macos")))]
    {
        Ok(None)
    }
}

/// 打开系统文件选择对话框，让用户选择主题背景图片。
#[tauri::command]
/// 选择主题背景图片。
pub(super) async fn choose_theme_background_image() -> Result<Option<String>, String> {
    #[cfg(target_os = "windows")]
    {
        let script = concat!(
            "$OutputEncoding = [Console]::OutputEncoding = [System.Text.Encoding]::UTF8; ",
            "Add-Type -AssemblyName System.Windows.Forms; ",
            "$owner = New-Object System.Windows.Forms.Form; ",
            "$owner.TopMost = $true; ",
            "$dialog = New-Object System.Windows.Forms.OpenFileDialog; ",
            "$dialog.Filter = '图片文件|*.jpg;*.jpeg;*.png;*.webp;*.bmp;*.gif'; ",
            "$dialog.Multiselect = $false; ",
            "try { ",
            "  if ($dialog.ShowDialog($owner) -eq [System.Windows.Forms.DialogResult]::OK) { ",
            "    Write-Output $dialog.FileName; ",
            "  } ",
            "} finally { ",
            "  $owner.Dispose(); ",
            "}"
        );
        let output = TokioCommand::from(build_async_command("powershell"))
            .args(["-NoProfile", "-STA", "-Command", script])
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .output()
            .await
            .map_err(|err| format!("打开图片选择器失败: {err}"))?;
        if !output.status.success() {
            let stderr = String::from_utf8_lossy(&output.stderr).trim().to_string();
            return Err(if stderr.is_empty() {
                "打开图片选择器失败".to_string()
            } else {
                format!("打开图片选择器失败: {stderr}")
            });
        }
        let selected = String::from_utf8_lossy(&output.stdout).trim().to_string();
        return Ok((!selected.is_empty()).then_some(selected));
    }

    #[cfg(target_os = "macos")]
    {
        let output = TokioCommand::from(build_async_command("osascript"))
            .args([
                "-e",
                "POSIX path of (choose file of type {\"public.image\"} with prompt \"选择主题背景图片\")",
            ])
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .output()
            .await
            .map_err(|err| format!("打开图片选择器失败: {err}"))?;
        if !output.status.success() {
            return Ok(None);
        }
        let selected = String::from_utf8_lossy(&output.stdout).trim().to_string();
        return Ok((!selected.is_empty()).then_some(selected));
    }

    #[cfg(all(not(target_os = "windows"), not(target_os = "macos")))]
    {
        Ok(None)
    }
}

/// 打开系统文件选择对话框，让用户选择自定义下载完成提示音文件（.mp3 / .wav / .ogg / .m4a）。
#[tauri::command]
pub(super) async fn choose_sound_file() -> Result<Option<String>, String> {
    #[cfg(target_os = "windows")]
    {
        let script = concat!(
            "$OutputEncoding = [Console]::OutputEncoding = [System.Text.Encoding]::UTF8; ",
            "Add-Type -AssemblyName System.Windows.Forms; ",
            "$owner = New-Object System.Windows.Forms.Form; ",
            "$owner.TopMost = $true; ",
            "$dialog = New-Object System.Windows.Forms.OpenFileDialog; ",
            "$dialog.Filter = '音频文件|*.mp3;*.wav;*.ogg;*.m4a;*.aac;*.flac'; ",
            "$dialog.Multiselect = $false; ",
            "try { ",
            "  if ($dialog.ShowDialog($owner) -eq [System.Windows.Forms.DialogResult]::OK) { ",
            "    Write-Output $dialog.FileName; ",
            "  } ",
            "} finally { ",
            "  $owner.Dispose(); ",
            "}"
        );
        let output = TokioCommand::from(build_async_command("powershell"))
            .args(["-NoProfile", "-STA", "-Command", script])
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .output()
            .await
            .map_err(|err| format!("打开音频选择器失败: {err}"))?;
        if !output.status.success() {
            let stderr = String::from_utf8_lossy(&output.stderr).trim().to_string();
            return Err(if stderr.is_empty() {
                "打开音频选择器失败".to_string()
            } else {
                format!("打开音频选择器失败: {stderr}")
            });
        }
        let selected = String::from_utf8_lossy(&output.stdout).trim().to_string();
        return Ok((!selected.is_empty()).then_some(selected));
    }

    #[cfg(target_os = "macos")]
    {
        let output = TokioCommand::from(build_async_command("osascript"))
            .args([
                "-e",
                "POSIX path of (choose file of type {\"public.audio\"} with prompt \"选择下载完成提示音\")",
            ])
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .output()
            .await
            .map_err(|err| format!("打开音频选择器失败: {err}"))?;
        if !output.status.success() {
            return Ok(None);
        }
        let selected = String::from_utf8_lossy(&output.stdout).trim().to_string();
        return Ok((!selected.is_empty()).then_some(selected));
    }

    #[cfg(all(not(target_os = "windows"), not(target_os = "macos")))]
    {
        Ok(None)
    }
}

/// 读取用户选择的本地音频文件并编码为 Data URL，供前端稳定播放（不受 assetProtocol 目录范围限制）。
#[tauri::command]
pub(super) async fn read_audio_file_data_url(path: String) -> Result<String, String> {
    use base64::{engine::general_purpose::STANDARD, Engine as _};

    let trimmed = path.trim();
    if trimmed.is_empty() {
        return Err("音频文件路径不能为空".to_string());
    }
    let file_path = PathBuf::from(trimmed);
    let ext = file_path
        .extension()
        .and_then(|s| s.to_str())
        .map(|s| s.to_ascii_lowercase())
        .unwrap_or_default();

    let mime = match ext.as_str() {
        "mp3" => "audio/mpeg",
        "wav" => "audio/wav",
        "ogg" => "audio/ogg",
        "m4a" | "aac" => "audio/mp4",
        "flac" => "audio/flac",
        _ => return Err("仅支持 .mp3 / .wav / .ogg / .m4a / .aac / .flac 音频文件".to_string()),
    };

    let metadata = tokio::fs::metadata(&file_path)
        .await
        .map_err(|err| format!("读取音频文件失败: {err}"))?;
    const MAX_AUDIO_BYTES: u64 = 10 * 1024 * 1024;
    if metadata.len() > MAX_AUDIO_BYTES {
        return Err("自定义提示音文件不能超过 10MB".to_string());
    }

    let bytes = tokio::fs::read(&file_path)
        .await
        .map_err(|err| format!("读取音频文件失败: {err}"))?;
    let encoded = STANDARD.encode(bytes);
    Ok(format!("data:{mime};base64,{encoded}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalize_macos_selected_dir_trims_trailing_slashes_except_root() {
        assert_eq!(
            normalize_macos_selected_dir("/Users/demo/Downloads/\n"),
            Some("/Users/demo/Downloads".to_string())
        );
        assert_eq!(
            normalize_macos_selected_dir("/Users/demo/Downloads///"),
            Some("/Users/demo/Downloads".to_string())
        );
        assert_eq!(normalize_macos_selected_dir("/\n"), Some("/".to_string()));
        assert_eq!(normalize_macos_selected_dir("   \n"), None);
    }
}
