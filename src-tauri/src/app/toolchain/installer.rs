use std::env;
#[cfg(any(unix, test))]
use std::ffi::OsStr;
#[cfg(any(unix, test))]
use std::path::Path;
use std::path::PathBuf;
use std::process::Output;
use std::time::Duration;

use reqwest::header::{ACCEPT, ACCEPT_ENCODING};
use tauri::{AppHandle, Emitter};
use tokio::io::AsyncWriteExt;
use tokio::process::Command as TokioCommand;

use super::{
    build_async_command, download_client, format_download_connected_message,
    format_download_progress_message, format_download_waiting_message, ToolUpdateRequest,
    DOWNLOAD_CHUNK_WAIT_TIMEOUT, DOWNLOAD_MAX_STALL_COUNT,
};

#[cfg(target_os = "windows")]
/// 生成强制使用 UTF-8 编码执行的 PowerShell 脚本文本。
pub(super) fn build_powershell_utf8_script(body: &str) -> String {
    format!(
        "$OutputEncoding = [Console]::OutputEncoding = New-Object System.Text.UTF8Encoding($false); \
         [Console]::InputEncoding = New-Object System.Text.UTF8Encoding($false); \
         {body}"
    )
}

/// 汇总命令的标准输出和错误输出，生成可展示的错误文本。
pub(super) fn summarize_command_output(output: &Output) -> String {
    let stdout = String::from_utf8_lossy(&output.stdout).trim().to_string();
    let stderr = String::from_utf8_lossy(&output.stderr).trim().to_string();
    [stderr, stdout]
        .into_iter()
        .filter(|value| !value.is_empty())
        .collect::<Vec<_>>()
        .join("\n")
}

#[cfg(target_os = "windows")]
/// 对嵌入 PowerShell 单引号字符串字面量的路径进行转义（`'` -> `''`）。
pub(super) fn escape_powershell_single_quoted(value: &str) -> String {
    value.replace('\'', "''")
}

#[cfg(target_os = "windows")]
/// 在 Windows 上安全解压并原子替换 Deno 可执行文件（带失败回滚与临时目录清理）。
pub(super) async fn install_deno_windows_safe(zip_path: &PathBuf) -> Result<(), String> {
    let target_deno = deno_target_path()?;
    let temp_root = env::temp_dir().join("yb-down-tool-update");
    tokio::fs::create_dir_all(&temp_root)
        .await
        .map_err(|err| format!("创建临时更新目录失败: {err}"))?;
    let extract_dir = temp_root.join("deno-extract-safe");
    let extract_escaped = escape_powershell_single_quoted(&extract_dir.to_string_lossy());
    let zip_escaped = escape_powershell_single_quoted(&zip_path.to_string_lossy());
    let target_escaped = escape_powershell_single_quoted(&target_deno.to_string_lossy());
    let extract_script = build_powershell_utf8_script(&format!(
        "$ErrorActionPreference='Stop'; \
         if (Test-Path -LiteralPath '{extract}') {{ Remove-Item -LiteralPath '{extract}' -Recurse -Force -ErrorAction SilentlyContinue }}; \
         Expand-Archive -LiteralPath '{zip}' -DestinationPath '{extract}' -Force; \
         $deno = Get-ChildItem -LiteralPath '{extract}' -Recurse -Filter deno.exe | Select-Object -First 1; \
         if (-not $deno) {{ throw '未找到 deno.exe' }};",
        extract = extract_escaped,
        zip = zip_escaped,
    ));
    let mut extract_command = build_async_command("powershell");
    extract_command.args(["-NoProfile", "-Command", &extract_script]);
    let extract_output = TokioCommand::from(extract_command)
        .output()
        .await
        .map_err(|err| format!("解压 Deno 安装包失败: {err}"))?;
    if !extract_output.status.success() {
        let _ = tokio::fs::remove_dir_all(&extract_dir).await;
        let detail = summarize_command_output(&extract_output);
        return Err(if detail.is_empty() {
            "解压 Deno 安装包失败".to_string()
        } else {
            format!("解压 Deno 安装包失败: {detail}")
        });
    }

    let replace_script = build_powershell_utf8_script(&format!(
        "$ErrorActionPreference='Stop'; \
         $deno = Get-ChildItem -LiteralPath '{extract}' -Recurse -Filter deno.exe | Select-Object -First 1; \
         if (-not $deno) {{ throw '未找到 deno.exe' }}; \
         $target = '{target_deno}'; \
         $targetDir = Split-Path -Parent $target; \
         $staged = Join-Path $targetDir 'deno.exe.new'; \
         $backup = Join-Path $targetDir 'deno.exe.old'; \
         if (Test-Path -LiteralPath $staged) {{ Remove-Item -LiteralPath $staged -Force -ErrorAction SilentlyContinue }}; \
         if (Test-Path -LiteralPath $backup) {{ Remove-Item -LiteralPath $backup -Force -ErrorAction SilentlyContinue }}; \
         Copy-Item -LiteralPath $deno.FullName -Destination $staged -Force; \
         $hadTarget = Test-Path -LiteralPath $target; \
         if ($hadTarget) {{ \
             try {{ Move-Item -LiteralPath $target -Destination $backup -Force }} \
             catch {{ throw ('无法替换 Deno，可执行文件仍在被占用。请关闭占用 Deno 的任务后重试。原始错误: ' + $_.Exception.Message) }} \
         }}; \
         try {{ Move-Item -LiteralPath $staged -Destination $target -Force }} \
         catch {{ \
             if ($hadTarget -and (Test-Path -LiteralPath $backup)) {{ Move-Item -LiteralPath $backup -Destination $target -Force -ErrorAction SilentlyContinue }}; \
             throw \
         }}; \
         if (Test-Path -LiteralPath $backup) {{ Remove-Item -LiteralPath $backup -Force -ErrorAction SilentlyContinue }};",
        extract = extract_escaped,
        target_deno = target_escaped
    ));

    let mut last_error = String::new();
    for _ in 0..5 {
        let mut command = build_async_command("powershell");
        command.args(["-NoProfile", "-Command", &replace_script]);
        let output = TokioCommand::from(command)
            .output()
            .await
            .map_err(|err| format!("安装 Deno 失败: {err}"))?;

        if output.status.success() {
            let _ = tokio::fs::remove_dir_all(&extract_dir).await;
            return Ok(());
        }

        last_error = summarize_command_output(&output);
        tokio::time::sleep(Duration::from_millis(800)).await;
    }

    let _ = tokio::fs::remove_dir_all(&extract_dir).await;
    if last_error.is_empty() {
        Err("安装 Deno 失败".to_string())
    } else {
        Err(format!("安装 Deno 失败: {last_error}"))
    }
}

#[cfg(target_os = "macos")]
fn is_macos_app_bundle_exe_dir(exe_dir: &std::path::Path) -> bool {
    exe_dir.file_name().and_then(|n| n.to_str()) == Some("MacOS")
        && exe_dir
            .parent()
            .and_then(|p| p.file_name())
            .and_then(|n| n.to_str())
            == Some("Contents")
}

/// 解析当前项目中存放工具二进制文件的目录路径。
pub(super) fn resolve_tools_dir() -> PathBuf {
    #[cfg(target_os = "macos")]
    {
        if let Ok(current_exe) = env::current_exe() {
            if let Some(exe_dir) = current_exe.parent() {
                if is_macos_app_bundle_exe_dir(exe_dir) {
                    if let Ok(root) = crate::app::runtime::yb_root_dir() {
                        return root.join("tools");
                    }
                }
            }
        }
    }

    let platform_sub = crate::app::runtime::platform_tools_subpath();
    let resolve_dev_tools_subdir = |tools_root: PathBuf| -> PathBuf {
        if !platform_sub.as_os_str().is_empty() {
            let platform_dir = tools_root.join(&platform_sub);
            if platform_dir.is_dir() {
                return platform_dir;
            }
        }
        tools_root
    };

    if let Ok(current_dir) = env::current_dir() {
        let prefer_parent = current_dir
            .file_name()
            .and_then(|value| value.to_str())
            .map(|value| value.eq_ignore_ascii_case("src-tauri"))
            .unwrap_or(false);
        if prefer_parent {
            if let Some(parent) = current_dir.parent() {
                let candidate = parent.join("tools");
                if candidate.is_dir() {
                    return resolve_dev_tools_subdir(candidate);
                }
            }
        }
        let cwd_tools = current_dir.join("tools");
        if cwd_tools.is_dir() {
            return resolve_dev_tools_subdir(cwd_tools);
        }
    }

    #[cfg(target_os = "macos")]
    {
        if let Ok(root) = crate::app::runtime::yb_root_dir() {
            return root.join("tools");
        }
    }

    if let Ok(current_exe) = env::current_exe() {
        if let Some(exe_dir) = current_exe.parent() {
            let exe_tools = exe_dir.join("tools");
            if exe_tools.is_dir() {
                return exe_tools;
            }
            let exe_resources_tools = exe_dir.join("resources").join("tools");
            if exe_resources_tools.is_dir() {
                return exe_resources_tools;
            }
            let in_cargo_target = exe_dir.components().any(|component| {
                component
                    .as_os_str()
                    .to_str()
                    .map(|name| name.eq_ignore_ascii_case("target"))
                    .unwrap_or(false)
            });
            if !in_cargo_target {
                return exe_tools;
            }
        }
    }

    if let Ok(current_dir) = env::current_dir() {
        let prefer_parent = current_dir
            .file_name()
            .and_then(|value| value.to_str())
            .map(|value| value.eq_ignore_ascii_case("src-tauri"))
            .unwrap_or(false);
        if prefer_parent {
            if let Some(parent) = current_dir.parent() {
                return parent.join("tools");
            }
        }
        return current_dir.join("tools");
    }

    PathBuf::from("tools")
}

/// 确保工具目录存在，并返回该目录路径。
pub(super) fn ensure_tools_dir() -> Result<PathBuf, String> {
    let dir = resolve_tools_dir();
    std::fs::create_dir_all(&dir).map_err(|err| format!("创建 tools 目录失败: {err}"))?;
    Ok(dir)
}

/// 向前端发送工具更新进度事件。
pub(super) async fn emit_tool_update_progress(
    app: &AppHandle,
    tool: &str,
    channel: Option<&str>,
    progress: f64,
    message: &str,
) {
    let _ = app.emit(
        "tool-update://progress",
        serde_json::json!({
            "tool": tool,
            "channel": channel,
            "progress": progress,
            "message": message
        }),
    );
}

/// 下载工具更新文件，并按阶段持续上报下载进度。
pub(super) async fn download_file(
    request: &ToolUpdateRequest,
    app: Option<&AppHandle>,
    tool: Option<&str>,
    channel: Option<&str>,
    url: &str,
    path: &PathBuf,
    progress_start: f64,
    progress_end: f64,
) -> Result<(), String> {
    let mut response = download_client(request)
        .await?
        .get(url)
        .header(ACCEPT_ENCODING, "identity")
        .header(ACCEPT, "*/*")
        .send()
        .await
        .map_err(|err| format!("下载更新文件失败: {err}"))?
        .error_for_status()
        .map_err(|err| format!("下载更新文件失败: {err}"))?;
    let total = response.content_length();
    if let (Some(app), Some(tool)) = (app, tool) {
        let connected_progress = (progress_start + 0.1).min(progress_end - 1.0);
        let connected_message = format_download_connected_message(tool, total);
        emit_tool_update_progress(app, tool, channel, connected_progress, &connected_message).await;
    }
    if let Some(parent) = path.parent() {
        tokio::fs::create_dir_all(parent)
            .await
            .map_err(|err| format!("创建更新目录失败: {err}"))?;
    }
    let mut file = tokio::fs::File::create(path)
        .await
        .map_err(|err| format!("写入更新文件失败: {err}"))?;
    let mut downloaded = 0u64;
    let mut chunk_count = 0u64;
    let mut stall_count = 0u32;
    let mut last_progress_emit = std::time::Instant::now()
        .checked_sub(Duration::from_millis(200))
        .unwrap_or_else(std::time::Instant::now);

    loop {
        let next_chunk = tokio::time::timeout(DOWNLOAD_CHUNK_WAIT_TIMEOUT, response.chunk()).await;
        let Some(chunk) = (match next_chunk {
            Ok(Ok(chunk)) => {
                stall_count = 0;
                chunk
            }
            Ok(Err(err)) => {
                drop(file);
                let _ = tokio::fs::remove_file(path).await;
                return Err(format!(
                    "读取更新文件失败: {err} (url: {url}, downloaded: {downloaded} bytes)"
                ));
            }
            Err(_) => {
                stall_count = stall_count.saturating_add(1);
                if let (Some(app), Some(tool)) = (app, tool) {
                    let waiting_ratio =
                        (stall_count as f64 / DOWNLOAD_MAX_STALL_COUNT as f64).clamp(0.0, 1.0);
                    let waiting_progress = (progress_start + 0.1)
                        + ((progress_end - progress_start) * 0.12 * waiting_ratio);
                    let waiting_message = if downloaded > 0 {
                        format!(
                            "{}，{}",
                            format_download_waiting_message(tool, total),
                            format_download_progress_message(tool, downloaded, total)
                        )
                    } else {
                        format_download_waiting_message(tool, total)
                    };
                    emit_tool_update_progress(
                        app,
                        tool,
                        channel,
                        waiting_progress.min(progress_end - 1.0),
                        &waiting_message,
                    )
                    .await;
                }

                if stall_count >= DOWNLOAD_MAX_STALL_COUNT {
                    drop(file);
                    let _ = tokio::fs::remove_file(path).await;
                    return Err("下载更新文件超时，长时间未收到下载数据".to_string());
                }

                continue;
            }
        }) else {
            break;
        };

        file.write_all(&chunk)
            .await
            .map_err(|err| format!("写入更新文件失败: {err}"))?;
        downloaded = downloaded.saturating_add(chunk.len() as u64);

        if let (Some(app), Some(tool), Some(total)) = (app, tool, total) {
            if total > 0
                && (downloaded >= total
                    || last_progress_emit.elapsed() >= Duration::from_millis(120))
            {
                last_progress_emit = std::time::Instant::now();
                let ratio = (downloaded as f64 / total as f64).clamp(0.0, 1.0);
                let progress = progress_start + (progress_end - progress_start) * ratio;
                let dynamic_message =
                    format_download_progress_message(tool, downloaded, Some(total));
                emit_tool_update_progress(app, tool, channel, progress, &dynamic_message).await;
            }
        } else if let (Some(app), Some(tool)) = (app, tool) {
            chunk_count = chunk_count.saturating_add(1);
            if chunk_count == 1 || last_progress_emit.elapsed() >= Duration::from_millis(150) {
                last_progress_emit = std::time::Instant::now();
                let pseudo_ratio = (chunk_count as f64 / 64.0).clamp(0.0, 0.98);
                let progress = progress_start + (progress_end - progress_start) * pseudo_ratio;
                let dynamic_message = format_download_progress_message(tool, downloaded, total);
                emit_tool_update_progress(app, tool, channel, progress, &dynamic_message).await;
            }
        }
    }

    if let Err(err) = file.flush().await {
        drop(file);
        let _ = tokio::fs::remove_file(path).await;
        return Err(format!("写入更新文件失败: {err}"));
    }
    if let Err(err) = file.sync_all().await {
        drop(file);
        let _ = tokio::fs::remove_file(path).await;
        return Err(format!("同步更新文件失败: {err}"));
    }
    drop(file);
    drop(response);

    if downloaded == 0 {
        let _ = tokio::fs::remove_file(path).await;
        return Err("下载更新文件失败：响应内容为空".to_string());
    }
    if let Some(expected_total) = total.filter(|value| *value > 0) {
        if downloaded != expected_total {
            let _ = tokio::fs::remove_file(path).await;
            return Err(format!(
                "下载更新文件不完整（已下载 {downloaded} / 预期 {expected_total} 字节），已中止覆盖"
            ));
        }
    }

    Ok(())
}

/// 计算指定通道的 yt-dlp 可执行文件目标路径。
pub(super) fn yt_dlp_target_path(channel: &str) -> Result<PathBuf, String> {
    let tools_dir = ensure_tools_dir()?;
    let channel_dir = if channel == "nightly" {
        "nightly"
    } else {
        "stable"
    };
    #[cfg(target_os = "macos")]
    let yt_dlp_base = {
        let is_mac_arch_dir = matches!(
            tools_dir.file_name().and_then(|n| n.to_str()),
            Some("arm64") | Some("x64")
        ) && tools_dir
            .parent()
            .and_then(|p| p.file_name())
            .and_then(|n| n.to_str())
            == Some("mac");
        if is_mac_arch_dir {
            tools_dir.parent().map(std::path::Path::to_path_buf).unwrap_or(tools_dir)
        } else {
            tools_dir
        }
    };
    #[cfg(not(target_os = "macos"))]
    let yt_dlp_base = tools_dir;

    let path = yt_dlp_base
        .join("yt-dlp")
        .join(channel_dir)
        .join(crate::app::runtime::executable_name("yt-dlp"));
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)
            .map_err(|err| format!("创建 yt-dlp 更新目录失败: {err}"))?;
    }
    Ok(path)
}

/// 计算 Deno 可执行文件目标路径。
pub(super) fn deno_target_path() -> Result<PathBuf, String> {
    let tools_dir = ensure_tools_dir()?;
    let path = tools_dir
        .join("deno")
        .join(crate::app::runtime::executable_name("deno"));
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(|err| format!("创建 Deno 更新目录失败: {err}"))?;
    }
    Ok(path)
}

#[cfg(any(unix, test))]
/// 递归查找解压目录中指定名称的可执行文件（优先检查顶层目录，最多深入 6 层）。
pub(super) fn find_extracted_binary(root: &Path, binary_name: &str) -> Option<PathBuf> {
    let direct = root.join(binary_name);
    if direct.is_file() {
        return Some(direct);
    }

    fn search(dir: &Path, target_name: &OsStr, depth: usize) -> Option<PathBuf> {
        if depth > 6 {
            return None;
        }
        let entries = std::fs::read_dir(dir).ok()?;
        let mut subdirs = Vec::new();
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_file() && path.file_name() == Some(target_name) {
                return Some(path);
            }
            if path.is_dir() {
                subdirs.push(path);
            }
        }
        for subdir in subdirs {
            if let Some(found) = search(&subdir, target_name, depth + 1) {
                return Some(found);
            }
        }
        None
    }

    search(root, OsStr::new(binary_name), 0)
}

#[cfg(target_os = "macos")]
/// 移除 macOS quarantine 标记并执行 ad-hoc 签名，避免替换后的二进制在 Apple Silicon 上被 SIGKILL。
pub(super) async fn adhoc_codesign_macos_binary(path: &Path) {
    let _ = TokioCommand::from(build_async_command("xattr"))
        .args(["-d", "com.apple.quarantine"])
        .arg(path)
        .output()
        .await;
    let _ = TokioCommand::from(build_async_command("codesign"))
        .args(["--force", "--sign", "-"])
        .arg(path)
        .output()
        .await;
}

#[cfg(unix)]
/// 在 macOS / Linux 上安全解压并原子替换 Deno 可执行文件。
pub(super) async fn install_deno_unix_safe(zip_path: &PathBuf) -> Result<(), String> {
    let target_deno = deno_target_path()?;
    let temp_root = env::temp_dir().join("yb-down-tool-update");
    tokio::fs::create_dir_all(&temp_root)
        .await
        .map_err(|err| format!("创建临时更新目录失败: {err}"))?;
    let extract_dir = temp_root.join("deno-extract-safe");
    let _ = tokio::fs::remove_dir_all(&extract_dir).await;
    tokio::fs::create_dir_all(&extract_dir)
        .await
        .map_err(|err| format!("创建 Deno 解压目录失败: {err}"))?;

    let mut unzip_cmd = build_async_command("unzip");
    unzip_cmd
        .arg("-o")
        .arg(zip_path)
        .arg("-d")
        .arg(&extract_dir);
    let output = TokioCommand::from(unzip_cmd)
        .output()
        .await
        .map_err(|err| format!("解压 Deno 安装包失败: {err}"))?;
    if !output.status.success() {
        let _ = tokio::fs::remove_dir_all(&extract_dir).await;
        let detail = summarize_command_output(&output);
        return Err(if detail.is_empty() {
            "解压 Deno 安装包失败".to_string()
        } else {
            format!("解压 Deno 安装包失败: {detail}")
        });
    }

    let Some(extracted_deno) = find_extracted_binary(&extract_dir, "deno") else {
        let _ = tokio::fs::remove_dir_all(&extract_dir).await;
        return Err("解压后的 Deno 安装包中未找到 deno 可执行文件".to_string());
    };
    let staged = PathBuf::from(format!("{}.new", target_deno.display()));
    tokio::fs::copy(&extracted_deno, &staged)
        .await
        .map_err(|err| format!("复制 Deno 可执行文件失败: {err}"))?;
    let replace_result = replace_binary_atomically(&staged, &target_deno, "deno").await;
    #[cfg(target_os = "macos")]
    if replace_result.is_ok() {
        adhoc_codesign_macos_binary(&target_deno).await;
    }
    let _ = tokio::fs::remove_dir_all(&extract_dir).await;
    replace_result
}

/// 安全原子替换二进制文件（通过 `.old` 备份与失败回滚，避免覆盖损坏原文件）。
pub(super) async fn replace_binary_atomically(
    staged: &std::path::Path,
    target: &std::path::Path,
    label: &str,
) -> Result<(), String> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        if let Ok(meta) = std::fs::metadata(staged) {
            let mut perms = meta.permissions();
            perms.set_mode(0o755);
            let _ = std::fs::set_permissions(staged, perms);
        }
    }

    let backup = PathBuf::from(format!("{}.old", target.display()));
    let mut last_error = String::new();

    for attempt in 0..5 {
        let _ = std::fs::remove_file(&backup);
        let had_existing = target.exists();
        if had_existing {
            if let Err(err) = std::fs::rename(target, &backup) {
                last_error = format!("无法替换 {label}，可执行文件可能正在被占用: {err}");
                if attempt < 4 {
                    tokio::time::sleep(Duration::from_millis(600)).await;
                }
                continue;
            }
        }

        match std::fs::rename(staged, target) {
            Ok(()) => {
                let _ = std::fs::remove_file(&backup);
                return Ok(());
            }
            Err(err) => {
                if had_existing && backup.exists() {
                    let _ = std::fs::rename(&backup, target);
                }
                last_error = format!("替换 {label} 失败: {err}");
                if attempt < 4 {
                    tokio::time::sleep(Duration::from_millis(600)).await;
                }
            }
        }
    }

    let _ = std::fs::remove_file(staged);
    Err(if last_error.is_empty() {
        format!("替换 {label} 失败")
    } else {
        last_error
    })
}

#[cfg(target_os = "macos")]
/// 在 macOS 上安全解压并原子替换 ffmpeg 与 ffprobe 可执行文件（含 ad-hoc 签名）。
pub(super) async fn install_ffmpeg_unix(zip_path: &PathBuf) -> Result<(), String> {
    let tools_dir = ensure_tools_dir()?;
    let temp_root = env::temp_dir().join("yb-down-tool-update");
    tokio::fs::create_dir_all(&temp_root)
        .await
        .map_err(|err| format!("创建临时更新目录失败: {err}"))?;
    let extract_dir = temp_root.join("ffmpeg-extract");
    let _ = tokio::fs::remove_dir_all(&extract_dir).await;
    tokio::fs::create_dir_all(&extract_dir)
        .await
        .map_err(|err| format!("创建 ffmpeg 解压目录失败: {err}"))?;

    let mut unzip_cmd = build_async_command("unzip");
    unzip_cmd
        .arg("-o")
        .arg(zip_path)
        .arg("-d")
        .arg(&extract_dir);
    let output = TokioCommand::from(unzip_cmd)
        .output()
        .await
        .map_err(|err| format!("解压 ffmpeg 安装包失败: {err}"))?;
    if !output.status.success() {
        let _ = tokio::fs::remove_dir_all(&extract_dir).await;
        let _ = tokio::fs::remove_file(zip_path).await;
        let detail = summarize_command_output(&output);
        return Err(if detail.is_empty() {
            "解压 ffmpeg 安装包失败".to_string()
        } else {
            format!("解压 ffmpeg 安装包失败: {detail}")
        });
    }

    let Some(extracted_ffmpeg) = find_extracted_binary(&extract_dir, "ffmpeg") else {
        let _ = tokio::fs::remove_dir_all(&extract_dir).await;
        let _ = tokio::fs::remove_file(zip_path).await;
        return Err("解压后的 ffmpeg 安装包中未找到 ffmpeg 可执行文件".to_string());
    };

    let target_ffmpeg = tools_dir.join("ffmpeg");
    let staged_ffmpeg = PathBuf::from(format!("{}.new", target_ffmpeg.display()));
    tokio::fs::copy(&extracted_ffmpeg, &staged_ffmpeg)
        .await
        .map_err(|err| format!("复制 ffmpeg 可执行文件失败: {err}"))?;
    let install_result = replace_binary_atomically(&staged_ffmpeg, &target_ffmpeg, "ffmpeg").await;
    if install_result.is_ok() {
        adhoc_codesign_macos_binary(&target_ffmpeg).await;

        if let Some(extracted_ffprobe) = find_extracted_binary(&extract_dir, "ffprobe") {
            let target_ffprobe = tools_dir.join("ffprobe");
            let staged_ffprobe = PathBuf::from(format!("{}.new", target_ffprobe.display()));
            if tokio::fs::copy(&extracted_ffprobe, &staged_ffprobe).await.is_ok()
                && replace_binary_atomically(&staged_ffprobe, &target_ffprobe, "ffprobe")
                    .await
                    .is_ok()
            {
                adhoc_codesign_macos_binary(&target_ffprobe).await;
            }
        }
    }

    let _ = tokio::fs::remove_dir_all(&extract_dir).await;
    let _ = tokio::fs::remove_file(zip_path).await;
    install_result
}

#[cfg(target_os = "windows")]
/// 在 Windows 上安全解压并原子替换 ffmpeg 与 ffprobe 可执行文件。
pub(super) async fn install_ffmpeg_windows(zip_path: &PathBuf) -> Result<(), String> {
    let tools_dir = ensure_tools_dir()?;
    let temp_root = env::temp_dir().join("yb-down-tool-update");
    tokio::fs::create_dir_all(&temp_root)
        .await
        .map_err(|err| format!("创建临时更新目录失败: {err}"))?;
    let extract_dir = temp_root.join("ffmpeg-extract");
    let target_ffmpeg = tools_dir.join("ffmpeg.exe");
    let target_ffprobe = tools_dir.join("ffprobe.exe");
    let script = format!(
        "$ErrorActionPreference='Stop'; \
         function Replace-ToolBinary([string]$src, [string]$dst, [string]$name) {{ \
             $dstDir = Split-Path -Parent $dst; \
             $staged = Join-Path $dstDir ($name + '.new'); \
             $backup = Join-Path $dstDir ($name + '.old'); \
             if (Test-Path -LiteralPath $staged) {{ Remove-Item -LiteralPath $staged -Force -ErrorAction SilentlyContinue }}; \
             if (Test-Path -LiteralPath $backup) {{ Remove-Item -LiteralPath $backup -Force -ErrorAction SilentlyContinue }}; \
             Copy-Item -LiteralPath $src -Destination $staged -Force; \
             $hadTarget = Test-Path -LiteralPath $dst; \
             if ($hadTarget) {{ \
                 try {{ Move-Item -LiteralPath $dst -Destination $backup -Force }} \
                 catch {{ \
                     if (Test-Path -LiteralPath $staged) {{ Remove-Item -LiteralPath $staged -Force -ErrorAction SilentlyContinue }}; \
                     throw ('无法替换 ' + $name + '，文件正在被占用，请等待当前任务完成后重试。原始错误: ' + $_.Exception.Message) \
                 }} \
             }}; \
             try {{ Move-Item -LiteralPath $staged -Destination $dst -Force }} \
             catch {{ \
                 if ($hadTarget -and (Test-Path -LiteralPath $backup)) {{ Move-Item -LiteralPath $backup -Destination $dst -Force -ErrorAction SilentlyContinue }}; \
                 if (Test-Path -LiteralPath $staged) {{ Remove-Item -LiteralPath $staged -Force -ErrorAction SilentlyContinue }}; \
                 throw \
             }}; \
             if (Test-Path -LiteralPath $backup) {{ Remove-Item -LiteralPath $backup -Force -ErrorAction SilentlyContinue }}; \
         }}; \
         if (Test-Path -LiteralPath '{extract}') {{ Remove-Item -LiteralPath '{extract}' -Recurse -Force -ErrorAction SilentlyContinue }}; \
         Expand-Archive -LiteralPath '{zip}' -DestinationPath '{extract}' -Force; \
         $ffmpeg = Get-ChildItem -LiteralPath '{extract}' -Recurse -Filter ffmpeg.exe | Select-Object -First 1; \
         if (-not $ffmpeg) {{ throw '未找到 ffmpeg.exe' }}; \
         Replace-ToolBinary $ffmpeg.FullName '{target_ffmpeg}' 'ffmpeg.exe'; \
         $ffprobe = Get-ChildItem -LiteralPath '{extract}' -Recurse -Filter ffprobe.exe | Select-Object -First 1; \
         if ($ffprobe) {{ Replace-ToolBinary $ffprobe.FullName '{target_ffprobe}' 'ffprobe.exe' }}",
        extract = escape_powershell_single_quoted(&extract_dir.display().to_string()),
        zip = escape_powershell_single_quoted(&zip_path.display().to_string()),
        target_ffmpeg = escape_powershell_single_quoted(&target_ffmpeg.display().to_string()),
        target_ffprobe = escape_powershell_single_quoted(&target_ffprobe.display().to_string())
    );
    let script = build_powershell_utf8_script(&script);

    let mut last_error = String::new();
    for _ in 0..5 {
        let mut command = build_async_command("powershell");
        command.args(["-NoProfile", "-Command", &script]);
        let output = TokioCommand::from(command)
            .output()
            .await
            .map_err(|err| format!("安装 ffmpeg 失败: {err}"))?;

        if output.status.success() {
            let _ = tokio::fs::remove_dir_all(&extract_dir).await;
            let _ = tokio::fs::remove_file(zip_path).await;
            return Ok(());
        }

        last_error = summarize_command_output(&output);

        tokio::time::sleep(Duration::from_millis(800)).await;
    }

    let _ = tokio::fs::remove_dir_all(&extract_dir).await;
    let _ = tokio::fs::remove_file(zip_path).await;
    if last_error.is_empty() {
        Err("安装 ffmpeg 失败".to_string())
    } else {
        Err(format!("安装 ffmpeg 失败: {last_error}"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn make_temp_dir(prefix: &str) -> PathBuf {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let dir = env::temp_dir().join(format!("{prefix}-{}-{nanos}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("create temp dir");
        dir
    }

    #[test]
    fn find_extracted_binary_handles_flat_nested_and_missing_layouts() {
        let flat = make_temp_dir("yb-down-find-flat");
        let flat_bin = flat.join("ffmpeg");
        std::fs::write(&flat_bin, b"bin").unwrap();
        assert_eq!(find_extracted_binary(&flat, "ffmpeg"), Some(flat_bin));
        assert_eq!(find_extracted_binary(&flat, "ffprobe"), None);
        let _ = std::fs::remove_dir_all(&flat);

        let nested = make_temp_dir("yb-down-find-nested");
        let nested_dir = nested.join("pkg").join("bin");
        std::fs::create_dir_all(&nested_dir).unwrap();
        let nested_bin = nested_dir.join("ffmpeg");
        std::fs::write(&nested_bin, b"bin").unwrap();
        assert_eq!(find_extracted_binary(&nested, "ffmpeg"), Some(nested_bin));
        let _ = std::fs::remove_dir_all(&nested);
    }

    #[test]
    fn replace_binary_atomically_installs_replaces_and_preserves_on_error() {
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_time()
            .build()
            .expect("build runtime");
        let dir = make_temp_dir("yb-down-replace-bin");
        let target = dir.join("tool");
        let staged1 = dir.join("tool.new");
        std::fs::write(&staged1, b"v1").unwrap();

        rt.block_on(async {
            replace_binary_atomically(&staged1, &target, "tool")
                .await
                .expect("fresh install");
            assert_eq!(std::fs::read(&target).unwrap(), b"v1");
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                let mode = std::fs::metadata(&target).unwrap().permissions().mode() & 0o777;
                assert_eq!(mode, 0o755);
            }

            let staged2 = dir.join("tool.new");
            std::fs::write(&staged2, b"v2").unwrap();
            replace_binary_atomically(&staged2, &target, "tool")
                .await
                .expect("replace install");
            assert_eq!(std::fs::read(&target).unwrap(), b"v2");
            assert!(!dir.join("tool.old").exists());

            let missing_staged = dir.join("missing.new");
            assert!(
                replace_binary_atomically(&missing_staged, &target, "tool")
                    .await
                    .is_err()
            );
            assert_eq!(std::fs::read(&target).unwrap(), b"v2");
        });

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn summarize_command_output_prefers_stderr_then_stdout() {
        #[cfg(unix)]
        let status = std::process::Command::new("sh")
            .args(["-c", "exit 0"])
            .status()
            .unwrap();
        #[cfg(windows)]
        let status = std::process::Command::new("cmd")
            .args(["/C", "exit 0"])
            .status()
            .unwrap();

        let output = Output {
            status,
            stdout: b"  out line \n".to_vec(),
            stderr: b" err line  \n".to_vec(),
        };
        assert_eq!(summarize_command_output(&output), "err line\nout line");
    }
}
