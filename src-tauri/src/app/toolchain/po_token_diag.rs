use std::process::Stdio;
use std::time::Duration;

use crate::app::configure_yt_dlp_command_with_plugins;
use crate::app::models::{YtDlpPluginRuntimeInfo, YtDlpPoTokenDiagnostic};
use crate::app::runtime::{
    active_yt_dlp_channel, ensure_bgutil_provider_started, is_bgutil_provider_running,
    is_youtube_po_token_provider_enabled_async, resolve_bgutil_server_home, resolve_deno_command,
    resolve_persisted_proxy_url, resolve_yt_dlp_command_for_channel,
    set_youtube_po_token_provider_enabled_cache, stop_bgutil_provider_if_managed,
    yt_dlp_plugin_dir_for_channel,
};
use super::{build_async_command, save_manifest_value};

#[tauri::command]
/// 返回当前 yt-dlp 插件运行时的路径和服务状态信息。
pub(in crate::app) async fn get_yt_dlp_plugin_runtime() -> Result<YtDlpPluginRuntimeInfo, String> {
    let channel = active_yt_dlp_channel();
    let command_path = resolve_yt_dlp_command_for_channel(&channel);
    let plugin_dir = yt_dlp_plugin_dir_for_channel(&channel);
    let deno_path = resolve_deno_command()
        .map(|path| path.to_string_lossy().to_string())
        .unwrap_or_default();
    let bgutil_server_home = resolve_bgutil_server_home()
        .map(|path| path.to_string_lossy().to_string())
        .unwrap_or_default();
    let bgutil_server_ready = resolve_bgutil_server_home()
        .map(|path| path.join("node_modules").is_dir())
        .unwrap_or(false);
    let _ = std::fs::create_dir_all(&plugin_dir);

    let mut provider_error = None;
    let bgutil_provider_running = if is_youtube_po_token_provider_enabled_async().await {
        match ensure_bgutil_provider_started().await {
            Ok(()) => is_bgutil_provider_running().await,
            Err(err) => {
                provider_error = Some(err);
                false
            }
        }
    } else {
        is_bgutil_provider_running().await
    };

    Ok(YtDlpPluginRuntimeInfo {
        channel,
        command_path: command_path.to_string_lossy().to_string(),
        plugin_dir: plugin_dir.to_string_lossy().to_string(),
        deno_path,
        bgutil_server_home,
        bgutil_server_ready,
        bgutil_provider_running,
        provider_server_url_hint: "http://127.0.0.1:4416".to_string(),
        provider_error,
    })
}

#[tauri::command]
/// 诊断当前 YouTube PO Token provider 的接入和连通状态。
pub(in crate::app) async fn diagnose_youtube_po_token_provider(
) -> Result<YtDlpPoTokenDiagnostic, String> {
    const TEST_URL: &str = "https://www.youtube.com/watch?v=dQw4w9WgXcQ";

    let channel = active_yt_dlp_channel();
    let command_path = resolve_yt_dlp_command_for_channel(&channel);
    let plugin_dir = yt_dlp_plugin_dir_for_channel(&channel);
    let provider_server_url_hint = "http://127.0.0.1:4416".to_string();
    let provider_enabled = is_youtube_po_token_provider_enabled_async().await;
    let mut provider_start_error = None;
    let provider_reachable = if provider_enabled {
        match ensure_bgutil_provider_started().await {
            Ok(()) => is_bgutil_provider_running().await,
            Err(err) => {
                provider_start_error = Some(err);
                false
            }
        }
    } else {
        is_bgutil_provider_running().await
    };

    let persisted_proxy = resolve_persisted_proxy_url().await;
    let mut command = build_async_command(&command_path);
    configure_yt_dlp_command_with_plugins(&mut command, true);
    command
        .env("NO_PROXY", "127.0.0.1,localhost,::1")
        .env("no_proxy", "127.0.0.1,localhost,::1");
    if let Some(proxy_url) = persisted_proxy.as_deref() {
        command.args(["--proxy", proxy_url]);
    }
    command
        .args([
            "--simulate",
            "--verbose",
            "--no-playlist",
            "--extractor-args",
            "youtube:fetch_pot=always",
            TEST_URL,
        ])
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());

    let mut tokio_command = tokio::process::Command::from(command);
    tokio_command.kill_on_drop(true);
    let output = tokio::time::timeout(Duration::from_secs(60), tokio_command.output())
        .await
        .map_err(|_| "PO Token 诊断超时，请稍后重试".to_string())?
        .map_err(|err| format!("启动 yt-dlp 诊断失败: {err}"))?;

    let stdout = String::from_utf8_lossy(&output.stdout).to_string();
    let stderr = String::from_utf8_lossy(&output.stderr).to_string();
    let combined = format!("{stdout}\n{stderr}");

    let plugin_discovered =
        combined.contains("Plugin directories:") && !combined.contains("Plugin directories: none");
    let provider_registered = combined.contains("PO Token Providers:")
        && !combined.contains("PO Token Providers: none")
        && combined.contains("bgutil:http");
    let provider_attempted = combined.contains("[pot:bgutil:http]");
    let provider_ping_failed = combined.contains("Error reaching GET http://127.0.0.1:4416/ping");
    let success = plugin_discovered
        && provider_registered
        && provider_reachable
        && provider_attempted
        && !provider_ping_failed;

    let mut details = Vec::new();
    details.push(if plugin_discovered {
        "✅ yt-dlp 已发现外部插件目录".to_string()
    } else {
        "❌ yt-dlp 未发现外部插件目录".to_string()
    });
    details.push(if provider_registered {
        "✅ bgutil:http 已注册为 PO Token provider".to_string()
    } else {
        "❌ bgutil:http 尚未注册到 yt-dlp".to_string()
    });
    details.push(if provider_reachable {
        "✅ 本地 provider 服务当前可连通".to_string()
    } else if !provider_enabled {
        "ℹ️ PO Token provider 开关当前已关闭，未自动启动本地服务".to_string()
    } else if let Some(err) = provider_start_error.as_deref() {
        format!("❌ 本地 provider 服务启动失败：{err}")
    } else {
        "❌ 本地 provider 服务当前不可连通".to_string()
    });
    details.push(if provider_attempted {
        "✅ 诊断时 yt-dlp 已尝试调用 bgutil:http".to_string()
    } else {
        "❌ 诊断时 yt-dlp 还没有实际尝试调用 bgutil:http".to_string()
    });
    if provider_ping_failed {
        details.push("❌ yt-dlp 访问 provider /ping 失败".to_string());
    }
    if !success && !output.status.success() {
        details.push(format!("❌ yt-dlp 诊断命令退出码: {}", output.status));
    }

    let summary = if success {
        "✅ PO Token provider 链路已打通".to_string()
    } else if !plugin_discovered {
        "yt-dlp 还没有发现插件目录".to_string()
    } else if !provider_registered {
        "插件已发现，但 bgutil:http 还没有注册成功".to_string()
    } else if !provider_enabled && !provider_reachable {
        "插件已接入，但 PO Token provider 开关当前已关闭（未启动本地服务）".to_string()
    } else if !provider_reachable || provider_ping_failed {
        "插件已接入，但本地 provider 服务当前不可用".to_string()
    } else if !provider_attempted {
        "插件已接入，但这次诊断里还没有走到 bgutil:http".to_string()
    } else {
        "PO Token provider 诊断未完全通过，请查看日志摘要".to_string()
    };

    Ok(YtDlpPoTokenDiagnostic {
        test_url: TEST_URL.to_string(),
        command_path: command_path.to_string_lossy().to_string(),
        plugin_dir: plugin_dir.to_string_lossy().to_string(),
        provider_server_url_hint,
        provider_reachable,
        plugin_discovered,
        provider_registered,
        provider_attempted,
        success,
        summary,
        details,
        log_excerpt: build_po_token_diagnostic_excerpt(&combined),
    })
}

/// 从完整诊断输出中提取关键日志摘要。
fn build_po_token_diagnostic_excerpt(output: &str) -> String {
    output
        .lines()
        .filter(|line| {
            line.contains("Plugin directories:")
                || line.contains("PO Token Providers:")
                || line.contains("[pot:bgutil:http]")
                || line.contains("/ping")
                || line.contains("yt-dlp version")
                || line.contains("Downloading webpage")
                || line.contains("WARNING:")
        })
        .take(16)
        .map(str::trim)
        .collect::<Vec<_>>()
        .join("\n")
}

#[tauri::command]
/// 设置 YouTube PO Token provider 的启用状态，并按需启动或停止本地服务。
pub(in crate::app) async fn set_youtube_po_token_provider_enabled_command(
    enabled: bool,
) -> Result<(), String> {
    if enabled {
        ensure_bgutil_provider_started().await?;
        save_manifest_value("youtube-po-token-provider-enabled", "true").await?;
        set_youtube_po_token_provider_enabled_cache(true);
    } else {
        save_manifest_value("youtube-po-token-provider-enabled", "false").await?;
        set_youtube_po_token_provider_enabled_cache(false);
        stop_bgutil_provider_if_managed().await?;
    }

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::build_po_token_diagnostic_excerpt;

    #[test]
    fn build_po_token_diagnostic_excerpt_filters_relevant_lines() {
        let raw = "\
unrelated line 1
[debug] Plugin directories: ['/tmp/plugins']
[debug] PO Token Providers: bgutil:http
unrelated line 2
[pot:bgutil:http] /ping ok
WARNING: sample warning
";
        let excerpt = build_po_token_diagnostic_excerpt(raw);
        assert!(excerpt.contains("Plugin directories:"));
        assert!(excerpt.contains("PO Token Providers:"));
        assert!(excerpt.contains("[pot:bgutil:http]"));
        assert!(excerpt.contains("WARNING:"));
        assert!(!excerpt.contains("unrelated line"));
    }
}
