use std::env;
use std::sync::OnceLock;

use crate::app::models::ToolUpdateInfo;
use crate::app::runtime::{
    active_yt_dlp_channel, cache_active_yt_dlp_channel, configure_background_command,
    current_bgutil_provider_proxy, ensure_bgutil_provider_started,
    ensure_bgutil_provider_started_with_proxy, is_bgutil_provider_running,
    is_youtube_po_token_provider_enabled_async, resolve_yt_dlp_command_for_channel,
    stop_bgutil_provider_if_managed,
};
use serde::Deserialize;
use std::process::{Command, Stdio};
use std::time::Duration;
use tauri::{AppHandle, Emitter};
use tokio::process::Command as TokioCommand;

#[path = "toolchain/installer.rs"]
mod installer;
#[path = "toolchain/po_token_diag.rs"]
mod po_token_diag;
#[path = "toolchain/release_api.rs"]
mod release_api;
#[path = "toolchain/system_commands.rs"]
mod system_commands;
#[path = "toolchain/version_probe.rs"]
mod version_probe;
#[path = "toolchain/youtube_hint.rs"]
mod youtube_hint;
use installer::*;
pub(in crate::app) use po_token_diag::*;
use release_api::*;
pub(in crate::app) use system_commands::*;
use version_probe::*;
pub(super) use youtube_hint::*;

#[cfg_attr(not(target_os = "windows"), allow(dead_code))]
const YOUTUBE_WINDOW_ICON_SIZE: u32 = 64;

#[derive(Debug, Deserialize)]
struct GithubRelease {
    tag_name: String,
    assets: Vec<GithubReleaseAsset>,
}

#[derive(Debug, Deserialize)]
struct GithubReleaseAsset {
    name: String,
    browser_download_url: String,
}

const GITHUB_API_USER_AGENT: &str = "yb-down/1.0";
const YT_DLP_STABLE_REPO: &str = "yt-dlp/yt-dlp";
const YT_DLP_NIGHTLY_REPO: &str = "yt-dlp/yt-dlp-nightly-builds";
#[cfg(target_os = "windows")]
const YT_DLP_PLATFORM_ASSET_NAME: &str = "yt-dlp.exe";
#[cfg(target_os = "macos")]
const YT_DLP_PLATFORM_ASSET_NAME: &str = "yt-dlp_macos";
#[cfg(all(not(target_os = "windows"), not(target_os = "macos")))]
const YT_DLP_PLATFORM_ASSET_NAME: &str = "yt-dlp";
const YT_DLP_STABLE_RELEASE_API: &str =
    "https://api.github.com/repos/yt-dlp/yt-dlp/releases/latest";
const YT_DLP_NIGHTLY_RELEASE_API: &str =
    "https://api.github.com/repos/yt-dlp/yt-dlp-nightly-builds/releases/latest";
const DENO_REPO: &str = "denoland/deno";
const DENO_RELEASE_API: &str = "https://api.github.com/repos/denoland/deno/releases/latest";
#[cfg(target_os = "windows")]
const DENO_PLATFORM_ASSET_NAME: &str = "deno-x86_64-pc-windows-msvc.zip";
#[cfg(all(target_os = "macos", target_arch = "aarch64"))]
const DENO_PLATFORM_ASSET_NAME: &str = "deno-aarch64-apple-darwin.zip";
#[cfg(all(target_os = "macos", not(target_arch = "aarch64")))]
const DENO_PLATFORM_ASSET_NAME: &str = "deno-x86_64-apple-darwin.zip";
#[cfg(all(not(target_os = "windows"), not(target_os = "macos")))]
const DENO_PLATFORM_ASSET_NAME: &str = "deno-x86_64-unknown-linux-gnu.zip";
const FFMPEG_GITHUB_REPO: &str = "GyanD/codexffmpeg";
const APP_R2_LATEST_JSON_URL: &str =
    "https://updates.ybxzonline.top/releases/app/latest.json";
const FFMPEG_R2_LATEST_JSON_URL: &str =
    "https://updates.ybxzonline.top/releases/ffmpeg/latest.json";
#[cfg(target_os = "windows")]
const FFMPEG_R2_PLATFORM_KEY: &str = "windows-x64";
#[cfg(all(target_os = "macos", target_arch = "aarch64"))]
const FFMPEG_R2_PLATFORM_KEY: &str = "macos-arm64";
#[cfg(all(target_os = "macos", not(target_arch = "aarch64")))]
const FFMPEG_R2_PLATFORM_KEY: &str = "macos-x64";
#[cfg(all(not(target_os = "windows"), not(target_os = "macos")))]
const FFMPEG_R2_PLATFORM_KEY: &str = "linux-x64";
const FFMPEG_RELEASE_VERSION_URL: &str =
    "https://www.gyan.dev/ffmpeg/builds/ffmpeg-release-essentials.zip.ver";
#[cfg(any(target_os = "windows", test))]
const FFMPEG_RELEASE_DOWNLOAD_URL_GYAN: &str =
    "https://www.gyan.dev/ffmpeg/builds/ffmpeg-release-essentials.zip";
const DOWNLOAD_CHUNK_WAIT_TIMEOUT: Duration = Duration::from_secs(6);
const YOUTUBE_WINDOW_HINT_PREFIX: &str = "__YOUTUBE_ACCOUNT_HINT__";

/// 构建带后台执行配置的命令对象。
pub(super) fn build_async_command(program: impl AsRef<std::ffi::OsStr>) -> Command {
    let mut command = Command::new(program);
    configure_background_command(&mut command);
    command
}

#[tauri::command]
/// 检查当前激活通道的 yt-dlp 是否可用并返回版本号。
pub(super) async fn check_yt_dlp() -> Result<String, String> {
    let channel = active_yt_dlp_channel();
    let (version, error_message) = detect_yt_dlp_installed_version_for_channel(&channel).await;
    if let Some(version) = version {
        return Ok(version);
    }
    if let Some(err) = error_message {
        return Err(err);
    }

    let mut command = build_async_command(resolve_yt_dlp_command_for_channel(&channel));
    command
        .args(["--ignore-config", "--version"])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let mut tokio_command = TokioCommand::from(command);
    tokio_command.kill_on_drop(true);
    let output = tokio::time::timeout(std::time::Duration::from_secs(15), tokio_command.output())
        .await
        .map_err(|_| "检查 yt-dlp 版本超时（15秒）".to_string())?
        .map_err(|err| format!("启动 yt-dlp 失败: {err}"))?;

    if output.status.success() {
        Ok(String::from_utf8_lossy(&output.stdout).trim().to_string())
    } else {
        let stderr = String::from_utf8_lossy(&output.stderr).trim().to_string();
        Err(if stderr.is_empty() {
            "运行 yt-dlp 失败，未返回错误信息".to_string()
        } else {
            stderr
        })
    }
}

#[tauri::command]
/// 读取当前启用的 yt-dlp 更新通道。
pub(super) async fn get_active_yt_dlp_channel() -> Result<String, String> {
    Ok(load_manifest_value("yt-dlp-active-channel", &active_yt_dlp_channel()).await)
}

#[tauri::command]
/// 设置并保存当前启用的 yt-dlp 更新通道。
pub(super) async fn set_active_yt_dlp_channel_command(channel: String) -> Result<String, String> {
    let normalized = cache_active_yt_dlp_channel(Some(channel.trim()));
    save_manifest_value("yt-dlp-active-channel", &normalized).await?;
    Ok(normalized.to_string())
}

#[tauri::command]
/// 读取当前工具更新所使用的镜像线路配置。
pub(super) async fn get_tool_update_mirror() -> Result<String, String> {
    let stored = load_manifest_value("tool-update-mirror", "cloudflare").await;
    let normalized = match stored.trim() {
        "github" => "github",
        "cloudflare_v4" => "cloudflare_v4",
        "cloudflare_v6" => "cloudflare_v6",
        _ => "cloudflare",
    };
    Ok(normalized.to_string())
}

#[tauri::command]
/// 设置并保存工具更新所使用的镜像线路配置。
pub(super) async fn set_tool_update_mirror(mirror: String) -> Result<String, String> {
    let normalized = match mirror.trim() {
        "github" => "github",
        "cloudflare_v4" => "cloudflare_v4",
        "cloudflare_v6" => "cloudflare_v6",
        _ => "cloudflare",
    };
    save_manifest_value("tool-update-mirror", normalized).await?;
    Ok(normalized.to_string())
}

#[tauri::command]
/// 读取当前 B 站单视频解析模式配置。
pub(super) async fn get_bili_parse_mode() -> Result<String, String> {
    Ok(load_manifest_value("bili-parse-mode", "official").await)
}

#[tauri::command]
/// 设置并保存 B 站单视频解析模式配置。
pub(super) async fn set_bili_parse_mode_command(mode: String) -> Result<String, String> {
    let normalized = if mode.trim() == "yt-dlp" {
        "yt-dlp"
    } else {
        "official"
    };
    save_manifest_value("bili-parse-mode", normalized).await?;
    Ok(normalized.to_string())
}

#[tauri::command]
/// 读取当前 B 站合集解析模式配置。
pub(super) async fn get_bili_collection_parse_mode() -> Result<String, String> {
    Ok(load_manifest_value("bili-collection-parse-mode", "detailed").await)
}

#[tauri::command]
/// 设置并保存 B 站合集解析模式配置。
pub(super) async fn set_bili_collection_parse_mode_command(mode: String) -> Result<String, String> {
    let normalized = if mode.trim() == "fast" {
        "fast"
    } else {
        "detailed"
    };
    save_manifest_value("bili-collection-parse-mode", normalized).await?;
    Ok(normalized.to_string())
}

#[tauri::command]
/// 检查指定工具是否有可用更新，并返回更新信息。
pub(super) async fn check_tool_update(
    app: AppHandle,
    request: ToolUpdateRequest,
) -> Result<ToolUpdateInfo, String> {
    let tool = request.tool.trim().to_ascii_lowercase();
    let channel = normalize_update_channel(&tool, request.channel.as_deref());
    let channel_opt = (tool == "yt-dlp").then_some(channel.as_str());
    let display_label = match tool.as_str() {
        "yt-dlp" => format!("yt-dlp {channel}"),
        "deno" => "Deno".to_string(),
        _ => tool.clone(),
    };

    emit_tool_update_progress(
        &app,
        &tool,
        channel_opt,
        15.0,
        &format!("正在检测本地 {display_label} 版本..."),
    )
    .await;

    let (installed_version, mut message_override) =
        detect_installed_tool_version(&tool, &channel).await?;

    emit_tool_update_progress(
        &app,
        &tool,
        channel_opt,
        50.0,
        &format!("正在连接更新源获取 {display_label} 最新版本..."),
    )
    .await;

    let latest_version_result: Result<Option<String>, String> = match tool.as_str() {
        "yt-dlp" => fetch_yt_dlp_release(&request, &channel, Some((&app, &tool, channel_opt)))
            .await
            .map(|release| Some(release.tag_name.trim_start_matches('v').to_string())),
        "ffmpeg" => fetch_ffmpeg_latest_version(&request).await.map(Some),
        "deno" => fetch_deno_release(&request, Some((&app, &tool, channel_opt)))
            .await
            .map(|release| Some(release.tag_name.trim_start_matches('v').to_string())),
        _ => Ok(None),
    };

    // 远端更新源失败时仍保留已检测到的本地版本号，避免界面退回“未安装 / 未识别”。
    let latest_version = match latest_version_result {
        Ok(version) => version,
        Err(err) => {
            if message_override.is_none() {
                message_override = Some(err);
            }
            None
        }
    };

    emit_tool_update_progress(&app, &tool, channel_opt, 90.0, "正在比对版本信息...").await;

    let info = build_tool_update_info(
        tool.clone(),
        display_label,
        installed_version,
        latest_version,
        message_override,
    );

    emit_tool_update_progress(&app, &tool, channel_opt, 100.0, "检查更新完成").await;
    Ok(info)
}

static TOOL_UPDATE_INSTALL_MUTEX: OnceLock<tokio::sync::Mutex<()>> = OnceLock::new();

#[tauri::command]
/// 下载并安装指定工具的更新，然后返回更新后的状态信息。
pub(super) async fn install_tool_update(
    app: AppHandle,
    request: ToolUpdateRequest,
) -> Result<ToolUpdateInfo, String> {
    let tool = request.tool.trim().to_ascii_lowercase();
    let channel = normalize_update_channel(&tool, request.channel.as_deref());
    let channel_opt = (tool == "yt-dlp").then_some(channel.as_str());
    let mutex = TOOL_UPDATE_INSTALL_MUTEX.get_or_init(|| tokio::sync::Mutex::new(()));
    let _install_guard = match mutex.try_lock() {
        Ok(guard) => guard,
        Err(_) => {
            emit_tool_update_progress(
                &app,
                &tool,
                channel_opt,
                2.0,
                "正在等待其他工具更新完成...",
            )
            .await;
            mutex.lock().await
        }
    };
    let _ = app.emit(
        "tool-update://progress",
        serde_json::json!({
            "tool": tool.clone(),
            "channel": channel.clone(),
            "progress": 5.0,
            "message": "准备更新..."
        }),
    );

    let fetched_latest_version = match tool.as_str() {
        "yt-dlp" => {
            let release = fetch_yt_dlp_release(&request, &channel, None).await?;
            let latest_version = release.tag_name.trim_start_matches('v').to_string();
            let asset = release
                .assets
                .iter()
                .find(|asset| asset.name.eq_ignore_ascii_case(YT_DLP_PLATFORM_ASSET_NAME))
                .ok_or_else(|| format!("未找到 {YT_DLP_PLATFORM_ASSET_NAME} 安装包"))?;
            let target = yt_dlp_target_path(&channel)?;
            let staged_target = std::path::PathBuf::from(format!("{}.new", target.display()));
            let _ = tokio::fs::remove_file(&staged_target).await;

            let mut yt_dlp_download_candidates: Vec<(String, String)> =
                build_github_request_urls(&asset.browser_download_url, request.mirror.as_deref())
                    .into_iter()
                    .map(|(_, url)| (describe_download_source(&url), url))
                    .collect();
            if tool_update_mirror_prefix(request.mirror.as_deref()).is_none() {
                let fallback_mirror_url =
                    apply_tool_update_mirror(&asset.browser_download_url, Some("cloudflare"));
                yt_dlp_download_candidates.push((
                    describe_download_source(&fallback_mirror_url),
                    fallback_mirror_url,
                ));
            }

            let mut last_error = None;
            for (index, (source_name, candidate_url)) in
                yt_dlp_download_candidates.iter().enumerate()
            {
                if index > 0 {
                    emit_tool_update_progress(
                        &app,
                        "yt-dlp",
                        Some(&channel),
                        10.0,
                        &format!("主线路失败，切换到 {source_name}..."),
                    )
                    .await;
                } else {
                    emit_tool_update_progress(
                        &app,
                        "yt-dlp",
                        Some(&channel),
                        15.0,
                        &format!("通过 {source_name} 下载 yt-dlp..."),
                    )
                    .await;
                }

                match download_file(
                    &request,
                    Some(&app),
                    Some("yt-dlp"),
                    Some(&channel),
                    candidate_url,
                    &staged_target,
                    15.0,
                    88.0,
                )
                .await
                {
                    Ok(()) => {
                        last_error = None;
                        break;
                    }
                    Err(err) => {
                        last_error = Some(format!("{source_name} ({candidate_url}): {err}"));
                    }
                }
            }

            if let Some(err) = last_error {
                let _ = tokio::fs::remove_file(&staged_target).await;
                return Err(format!("下载 yt-dlp 失败，所有下载源均不可用: {err}"));
            }

            emit_tool_update_progress(&app, "yt-dlp", Some(&channel), 94.0, "正在替换 yt-dlp...")
                .await;
            let yt_dlp_bin = crate::app::runtime::executable_name("yt-dlp");
            if let Err(err) = replace_binary_atomically(&staged_target, &target, &yt_dlp_bin).await
            {
                let _ = tokio::fs::remove_file(&staged_target).await;
                return Err(err);
            }
            #[cfg(target_os = "macos")]
            adhoc_codesign_macos_binary(&target).await;
            let _ = app.emit(
                "tool-update://progress",
                serde_json::json!({
                    "tool": "yt-dlp",
                    "channel": channel,
                    "progress": 100.0,
                    "message": "yt-dlp 更新完成"
                }),
            );
            Some(latest_version)
        }
        "ffmpeg" => {
            #[cfg(all(not(target_os = "windows"), not(target_os = "macos")))]
            {
                return Err("当前系统暂不支持自动安装 ffmpeg".to_string());
            }
            #[cfg(any(target_os = "windows", target_os = "macos"))]
            {
                let r2_release = fetch_ffmpeg_r2_release(&request).await.ok();
                let latest_version = match r2_release.as_ref() {
                    Some((version, _)) => version.clone(),
                    None => fetch_ffmpeg_latest_version(&request).await?,
                };
                let r2_url = r2_release.and_then(|(_, url)| url);

                emit_tool_update_progress(
                    &app,
                    "ffmpeg",
                    request.channel.as_deref(),
                    0.0,
                    "准备下载 ffmpeg...",
                )
                .await;
                let temp_zip_path = env::temp_dir()
                    .join("yb-down-tool-update")
                    .join(format!("ffmpeg-{FFMPEG_R2_PLATFORM_KEY}.zip"));
                let mut downloaded = false;
                let mut last_error = None;

                if let Some(primary_url) = r2_url {
                    for attempt in 0..3 {
                        if attempt > 0 {
                            emit_tool_update_progress(
                                &app,
                                "ffmpeg",
                                request.channel.as_deref(),
                                0.0,
                                &format!("官方更新源重试中（第 {} 次）...", attempt + 1),
                            )
                            .await;
                            tokio::time::sleep(Duration::from_millis(800)).await;
                        } else {
                            emit_tool_update_progress(
                                &app,
                                "ffmpeg",
                                request.channel.as_deref(),
                                0.0,
                                "通过 官方更新源 下载 ffmpeg...",
                            )
                            .await;
                        }

                        match download_file(
                            &request,
                            Some(&app),
                            Some("ffmpeg"),
                            request.channel.as_deref(),
                            &primary_url,
                            &temp_zip_path,
                            0.0,
                            92.0,
                        )
                        .await
                        {
                            Ok(()) => {
                                downloaded = true;
                                last_error = None;
                                break;
                            }
                            Err(err) => {
                                last_error = Some(err);
                            }
                        }
                    }
                }

                #[cfg(target_os = "windows")]
                if !downloaded {
                    let fallback_candidates = build_ffmpeg_download_candidates(
                        &latest_version,
                        request.mirror.as_deref(),
                    );
                    for (source_name, candidate_url) in fallback_candidates {
                        emit_tool_update_progress(
                            &app,
                            "ffmpeg",
                            request.channel.as_deref(),
                            0.0,
                            &format!("主线路失败，切换到 {source_name}..."),
                        )
                        .await;
                        match download_file(
                            &request,
                            Some(&app),
                            Some("ffmpeg"),
                            request.channel.as_deref(),
                            &candidate_url,
                            &temp_zip_path,
                            0.0,
                            92.0,
                        )
                        .await
                        {
                            Ok(()) => {
                                downloaded = true;
                                last_error = None;
                                break;
                            }
                            Err(err) => {
                                last_error = Some(format!("{source_name}: {err}"));
                            }
                        }
                    }
                }

                if !downloaded {
                    let _ = tokio::fs::remove_file(&temp_zip_path).await;
                    return Err(match last_error {
                        Some(err) => format!("下载 ffmpeg 失败，所有下载源均不可用: {err}"),
                        None => format!(
                            "未能从官方更新源获取当前平台 ({FFMPEG_R2_PLATFORM_KEY}) 的 ffmpeg 下载地址"
                        ),
                    });
                }

                emit_tool_update_progress(
                    &app,
                    "ffmpeg",
                    request.channel.as_deref(),
                    95.0,
                    "正在安装 ffmpeg...",
                )
                .await;
                #[cfg(target_os = "windows")]
                install_ffmpeg_windows(&temp_zip_path).await?;
                #[cfg(target_os = "macos")]
                install_ffmpeg_unix(&temp_zip_path).await?;

                let _ = app.emit(
                    "tool-update://progress",
                    serde_json::json!({
                        "tool": "ffmpeg",
                        "channel": request.channel,
                        "progress": 100.0,
                        "message": "ffmpeg 更新完成"
                    }),
                );
                Some(latest_version)
            }
        }
        "deno" => {
            let release = fetch_deno_release(&request, None).await?;
            let latest_version = release.tag_name.trim_start_matches('v').to_string();
            let asset = release
                .assets
                .iter()
                .find(|asset| asset.name.eq_ignore_ascii_case(DENO_PLATFORM_ASSET_NAME))
                .ok_or_else(|| "未找到 Deno 安装包".to_string())?;
            let temp_zip_path = env::temp_dir()
                .join("yb-down-tool-update")
                .join("deno-release.zip");
            let mut deno_download_candidates: Vec<(String, String)> =
                build_github_request_urls(&asset.browser_download_url, request.mirror.as_deref())
                    .into_iter()
                    .map(|(_, url)| (describe_download_source(&url), url))
                    .collect();
            if tool_update_mirror_prefix(request.mirror.as_deref()).is_none() {
                let fallback_mirror_url =
                    apply_tool_update_mirror(&asset.browser_download_url, Some("cloudflare"));
                deno_download_candidates.push((
                    describe_download_source(&fallback_mirror_url),
                    fallback_mirror_url,
                ));
            }

            emit_tool_update_progress(&app, "deno", None, 0.0, "准备下载 Deno...").await;
            let mut last_error = None;
            for (index, (source_name, candidate_url)) in
                deno_download_candidates.iter().enumerate()
            {
                if index > 0 {
                    emit_tool_update_progress(
                        &app,
                        "deno",
                        None,
                        0.0,
                        &format!("主线路失败，切换到 {source_name}..."),
                    )
                    .await;
                } else {
                    emit_tool_update_progress(
                        &app,
                        "deno",
                        None,
                        0.0,
                        &format!("通过 {source_name} 下载 Deno..."),
                    )
                    .await;
                }

                match download_file(
                    &request,
                    Some(&app),
                    Some("deno"),
                    None,
                    candidate_url,
                    &temp_zip_path,
                    0.0,
                    92.0,
                )
                .await
                {
                    Ok(()) => {
                        last_error = None;
                        break;
                    }
                    Err(err) => {
                        last_error = Some(format!("{source_name} ({candidate_url}): {err}"));
                    }
                }
            }
            if let Some(err) = last_error {
                let _ = tokio::fs::remove_file(&temp_zip_path).await;
                return Err(format!("下载 Deno 失败，所有下载源均不可用: {err}"));
            }

            let po_token_enabled = is_youtube_po_token_provider_enabled_async().await;
            let was_bgutil_running = is_bgutil_provider_running().await;
            let restart_bgutil_provider = po_token_enabled;
            let previous_bgutil_proxy = if po_token_enabled && was_bgutil_running {
                current_bgutil_provider_proxy()
            } else {
                None
            };
            if po_token_enabled && was_bgutil_running {
                emit_tool_update_progress(
                    &app,
                    "deno",
                    None,
                    93.0,
                    "正在停止 bgutil provider，释放 Deno 文件...",
                )
                .await;
                stop_bgutil_provider_if_managed().await?;
                tokio::time::sleep(Duration::from_millis(500)).await;
            }
            emit_tool_update_progress(&app, "deno", None, 95.0, "正在安装 Deno...").await;
            #[cfg(target_os = "windows")]
            {
                let install_result = install_deno_windows_safe(&temp_zip_path).await;
                let _ = tokio::fs::remove_file(&temp_zip_path).await;
                if restart_bgutil_provider {
                    let restart_result = match previous_bgutil_proxy {
                        Some(proxy) => {
                            ensure_bgutil_provider_started_with_proxy(proxy.as_deref()).await
                        }
                        None => ensure_bgutil_provider_started().await,
                    };
                    if let Err(err) = restart_result {
                        install_result?;
                        return Err(format!("Deno 已更新，但重启 bgutil provider 失败: {err}"));
                    }
                }
                install_result?;
            }
            #[cfg(unix)]
            {
                let install_result = install_deno_unix_safe(&temp_zip_path).await;
                let _ = tokio::fs::remove_file(&temp_zip_path).await;
                if restart_bgutil_provider {
                    let restart_result = match previous_bgutil_proxy {
                        Some(proxy) => {
                            ensure_bgutil_provider_started_with_proxy(proxy.as_deref()).await
                        }
                        None => ensure_bgutil_provider_started().await,
                    };
                    if let Err(err) = restart_result {
                        install_result?;
                        return Err(format!("Deno 已更新，但重启 bgutil provider 失败: {err}"));
                    }
                }
                install_result?;
            }
            #[cfg(all(not(target_os = "windows"), not(unix)))]
            {
                let _ = tokio::fs::remove_file(&temp_zip_path).await;
                return Err("当前系统暂不支持自动安装 Deno".to_string());
            }
            let _ = app.emit(
                "tool-update://progress",
                serde_json::json!({
                    "tool": "deno",
                    "progress": 100.0,
                    "message": "Deno 更新完成"
                }),
            );
            Some(latest_version)
        }
        _ => return Err("不支持的工具类型".to_string()),
    };

    let (installed_version, message_override) =
        detect_installed_tool_version(&tool, &channel).await?;
    let display_label = match tool.as_str() {
        "yt-dlp" => format!("yt-dlp {channel}"),
        "deno" => "Deno".to_string(),
        _ => tool.clone(),
    };
    Ok(build_tool_update_info(
        tool,
        display_label,
        installed_version,
        fetched_latest_version,
        message_override,
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn build_tool_update_info_enables_download_when_not_installed() {
        let info = build_tool_update_info(
            "yt-dlp".to_string(),
            "yt-dlp".to_string(),
            None,
            Some("2026.12.10".to_string()),
            None,
        );
        assert!(info.update_available);
        assert_eq!(info.message, "检测到可下载版本");
    }

    #[test]
    fn build_tool_update_info_does_not_flag_update_when_local_probe_failed() {
        let info = build_tool_update_info(
            "yt-dlp".to_string(),
            "yt-dlp stable".to_string(),
            None,
            Some("2026.12.10".to_string()),
            Some("检查 stable 通道的 yt-dlp 版本超时，请确认 yt-dlp.exe 未被拦截或损坏".to_string()),
        );
        assert!(!info.update_available);
        assert!(info.message.contains("超时"));
    }

    #[test]
    fn build_tool_update_info_reports_up_to_date_when_versions_match() {
        let info = build_tool_update_info(
            "deno".to_string(),
            "deno".to_string(),
            Some("2.3.1".to_string()),
            Some("v2.3.1".to_string()),
            None,
        );
        assert!(!info.update_available);
        assert_eq!(info.message, "当前已是最新版本");
    }

    #[test]
    fn ffmpeg_download_candidates_only_apply_github_mirror_to_github_url() {
        let candidates = build_ffmpeg_download_candidates("7.1.1", Some("cloudflare"));
        assert_eq!(candidates.len(), 2);
        assert!(candidates[0].1.starts_with("https://gh-proxy.org/https://github.com/"));
        assert_eq!(candidates[1].1, FFMPEG_RELEASE_DOWNLOAD_URL_GYAN);
    }

    #[test]
    fn github_request_urls_prioritize_selected_mirror() {
        let mirror_urls = build_github_request_urls(YT_DLP_STABLE_RELEASE_API, Some("cloudflare"));
        assert_eq!(mirror_urls.len(), 2);
        assert!(mirror_urls[0].0);
        assert!(mirror_urls[0].1.starts_with("https://gh-proxy.org/"));
        assert!(!mirror_urls[1].0);
        assert_eq!(mirror_urls[1].1, YT_DLP_STABLE_RELEASE_API);

        let direct_urls = build_github_request_urls(YT_DLP_STABLE_RELEASE_API, Some("github"));
        assert_eq!(direct_urls.len(), 1);
        assert!(!direct_urls[0].0);
        assert_eq!(direct_urls[0].1, YT_DLP_STABLE_RELEASE_API);
    }

    #[test]
    fn extract_release_tag_from_redirect_location_handles_full_and_relative_urls() {
        assert_eq!(
            extract_release_tag_from_redirect_location(
                "https://github.com/yt-dlp/yt-dlp/releases/tag/2026.12.10"
            ),
            Some("2026.12.10".to_string())
        );
        assert_eq!(
            extract_release_tag_from_redirect_location(
                "/denoland/deno/releases/tag/v2.3.1?from=latest"
            ),
            Some("v2.3.1".to_string())
        );
    }

    #[test]
    fn normalize_tool_version_handles_ffmpeg_n_prefix_and_yt_dlp_leading_zeros() {
        assert_eq!(
            normalize_tool_version_for_compare("ffmpeg", Some("n7.1.1-1-g123456")),
            normalize_tool_version_for_compare("ffmpeg", Some("7.1.1"))
        );
        assert_eq!(
            normalize_tool_version_for_compare("yt-dlp", Some("2025.03.01")),
            normalize_tool_version_for_compare("yt-dlp", Some("2025.3.1"))
        );
    }

    #[test]
    fn is_newer_semver_compares_versions_accurately() {
        assert!(is_newer_semver("0.1.0", "1.0.0"));
        assert!(is_newer_semver("1.0.0", "v1.0.1"));
        assert!(is_newer_semver("1.2.9", "1.10.0"));
        assert!(!is_newer_semver("1.0.0", "1.0.0"));
        assert!(!is_newer_semver("1.2.0", "1.1.9"));
    }

    #[cfg(target_os = "windows")]
    #[test]
    fn escape_powershell_single_quoted_doubles_apostrophes() {
        assert_eq!(
            escape_powershell_single_quoted(r"C:\Users\O'Brien\tools\deno.exe"),
            r"C:\Users\O''Brien\tools\deno.exe"
        );
    }
}
