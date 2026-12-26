use std::path::PathBuf;
#[cfg(any(target_os = "windows", target_os = "macos"))]
use std::process::Stdio;
use std::time::Duration;

#[cfg(target_os = "windows")]
use dirs::download_dir;
#[cfg(any(target_os = "windows", target_os = "macos"))]
use reqwest::Url;
use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Manager};
#[cfg(any(target_os = "windows", target_os = "macos"))]
use tokio::process::Command as TokioCommand;

#[cfg(target_os = "windows")]
use crate::app::toolchain_commands::youtube_window_icon;
use crate::app::toolchain_commands::ExportYoutubeCookiesRequest;
use crate::app::{
    app_state_dir, export_youtube_browser_cookies_with_logs, has_youtube_auth_cookies_in_file,
    imported_youtube_cookie_file_path, load_youtube_auth_source_state,
    save_youtube_auth_source_state, sync_youtube_webview_cookies_from_app,
    youtube_cookie_file_path, youtube_webview_account_hint_path, youtube_webview_cookie_file_path,
    youtube_webview_data_dir,
};
#[cfg(any(target_os = "windows", target_os = "macos"))]
use crate::app::{export_youtube_browser_cookies, suggested_youtube_cookie_export_file_name};
#[cfg(not(all(target_os = "windows", target_os = "macos")))]
use super::build_async_command;

#[derive(Debug, Serialize)]
pub(in crate::app::command_registry) struct YoutubeBrowserCookieImportResult {
    path: String,
    logs: Vec<String>,
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(in crate::app::command_registry) struct YoutubeAuthSourcePayload {
    source: String,
}

#[cfg(any(target_os = "macos", test))]
pub(super) fn ensure_cookie_export_txt_extension(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    if trimmed.to_ascii_lowercase().ends_with(".txt") {
        Some(trimmed.to_string())
    } else {
        Some(format!("{trimmed}.txt"))
    }
}

/// 打开文件选择对话框，让用户选择 YouTube cookies.txt 文件，并将其导入到应用数据目录。
#[tauri::command]
/// 打开文件选择器并导入用户选中的 YouTube Cookie 文件。
pub(in crate::app::command_registry) async fn choose_youtube_cookies_file_command(
) -> Result<Option<String>, String> {
    #[cfg(target_os = "windows")]
    {
        let initial_directory = download_dir().unwrap_or_else(std::env::temp_dir);
        let initial_directory = initial_directory.to_string_lossy().replace("'", "''");
        let script = format!(
            concat!(
                "Add-Type -AssemblyName System.Windows.Forms; ",
                "$dialog = New-Object System.Windows.Forms.OpenFileDialog; ",
                "$dialog.Title = '选择 YouTube cookies.txt'; ",
                "$dialog.Filter = 'Cookie 文件 (*.txt)|*.txt|所有文件 (*.*)|*.*'; ",
                "$dialog.InitialDirectory = '{initial_directory}'; ",
                "if ($dialog.ShowDialog() -eq [System.Windows.Forms.DialogResult]::OK) {{ ",
                "  [Console]::OutputEncoding = [System.Text.Encoding]::UTF8; ",
                "  Write-Output $dialog.FileName; ",
                "}}"
            ),
            initial_directory = initial_directory
        );
        let output = TokioCommand::from(build_async_command("powershell"))
            .args(["-NoProfile", "-STA", "-Command", &script])
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .output()
            .await
            .map_err(|err| format!("打开 YouTube cookies.txt 选择器失败: {err}"))?;
        let selected = String::from_utf8_lossy(&output.stdout).trim().to_string();
        if selected.is_empty() {
            return Ok(None);
        }
        return import_youtube_cookies_file_to_app_data(&selected)
            .await
            .map(Some);
    }

    #[cfg(target_os = "macos")]
    {
        let output = TokioCommand::from(build_async_command("osascript"))
            .args([
                "-e",
                "POSIX path of (choose file of type {\"public.plain-text\", \"txt\"} with prompt \"选择 YouTube cookies.txt\")",
            ])
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .output()
            .await
            .map_err(|err| format!("打开 YouTube cookies.txt 选择器失败: {err}"))?;
        if !output.status.success() {
            return Ok(None);
        }
        let selected = String::from_utf8_lossy(&output.stdout).trim().to_string();
        if selected.is_empty() {
            return Ok(None);
        }
        return import_youtube_cookies_file_to_app_data(&selected)
            .await
            .map(Some);
    }

    #[cfg(all(not(target_os = "windows"), not(target_os = "macos")))]
    {
        Ok(None)
    }
}

#[tauri::command]
/// 打开文件选择器并导入用户选中的 B 站 Cookie 文件。
pub(in crate::app::command_registry) async fn choose_bili_cookies_file_command(
) -> Result<Option<String>, String> {
    #[cfg(target_os = "windows")]
    {
        let initial_directory = download_dir().unwrap_or_else(std::env::temp_dir);
        let initial_directory = initial_directory.to_string_lossy().replace("'", "''");
        let script = format!(
            concat!(
                "Add-Type -AssemblyName System.Windows.Forms; ",
                "$dialog = New-Object System.Windows.Forms.OpenFileDialog; ",
                "$dialog.Title = '选择 B站 cookies.txt'; ",
                "$dialog.Filter = 'Cookie 文件 (*.txt)|*.txt|所有文件 (*.*)|*.*'; ",
                "$dialog.InitialDirectory = '{initial_directory}'; ",
                "if ($dialog.ShowDialog() -eq [System.Windows.Forms.DialogResult]::OK) {{ ",
                "  [Console]::OutputEncoding = [System.Text.Encoding]::UTF8; ",
                "  Write-Output $dialog.FileName; ",
                "}}"
            ),
            initial_directory = initial_directory
        );
        let output = TokioCommand::from(build_async_command("powershell"))
            .args(["-NoProfile", "-STA", "-Command", &script])
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .output()
            .await
            .map_err(|err| format!("打开 B站 cookies.txt 选择器失败: {err}"))?;
        let selected = String::from_utf8_lossy(&output.stdout).trim().to_string();
        if selected.is_empty() {
            return Ok(None);
        }
        return crate::app::auth::import_bili_cookies_file_to_app_data(&selected)
            .await
            .map(Some);
    }

    #[cfg(target_os = "macos")]
    {
        let output = TokioCommand::from(build_async_command("osascript"))
            .args([
                "-e",
                "POSIX path of (choose file of type {\"public.plain-text\", \"txt\"} with prompt \"选择 B站 cookies.txt\")",
            ])
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .output()
            .await
            .map_err(|err| format!("打开 B站 cookies.txt 选择器失败: {err}"))?;
        if !output.status.success() {
            return Ok(None);
        }
        let selected = String::from_utf8_lossy(&output.stdout).trim().to_string();
        if selected.is_empty() {
            return Ok(None);
        }
        return crate::app::auth::import_bili_cookies_file_to_app_data(&selected)
            .await
            .map(Some);
    }

    #[cfg(all(not(target_os = "windows"), not(target_os = "macos")))]
    {
        Ok(None)
    }
}

/// 根据指定路径导入 YouTube cookies.txt 文件到应用数据目录。
#[tauri::command]
/// 将指定路径的 YouTube Cookie 文件导入到应用数据目录。
pub(in crate::app::command_registry) async fn import_youtube_cookies_file_command(
    path: String,
) -> Result<String, String> {
    let imported = import_youtube_cookies_file_to_app_data(&path).await?;
    save_youtube_auth_source_state("file").await?;
    Ok(imported)
}

#[tauri::command]
/// 将指定路径的 B 站 Cookie 文件导入到应用数据目录。
pub(in crate::app::command_registry) async fn import_bili_cookies_file_command(
    path: String,
) -> Result<String, String> {
    crate::app::auth::import_bili_cookies_file_to_app_data(&path).await
}

/// 将指定路径的 YouTube cookies.txt 文件导入（复制）到应用数据目录中。
async fn import_youtube_cookies_file_to_app_data(path: &str) -> Result<String, String> {
    let selected = path.trim();
    if selected.is_empty() {
        return Err("请先选择 YouTube cookies.txt".to_string());
    }

    let source_path = PathBuf::from(selected);
    if !tokio::fs::try_exists(&source_path)
        .await
        .map_err(|err| format!("检查 YouTube cookies.txt 失败: {err}"))?
    {
        return Err("选择的 YouTube cookies.txt 不存在".to_string());
    }

    tokio::fs::create_dir_all(app_state_dir())
        .await
        .map_err(|err| format!("创建 YouTube Cookie 数据目录失败: {err}"))?;
    let import_path = youtube_cookie_file_path();
    tokio::fs::copy(&source_path, &import_path)
        .await
        .map_err(|err| format!("复制 YouTube cookies.txt 到数据目录失败: {err}"))?;
    Ok(import_path.to_string_lossy().to_string())
}

/// 获取 YouTube WebView Cookie 文件的路径。
#[tauri::command]
/// 返回本地 YouTube WebView Cookie 文件路径。
pub(in crate::app::command_registry) async fn get_youtube_webview_cookie_file_path_command(
) -> Result<String, String> {
    Ok(youtube_webview_cookie_file_path()
        .to_string_lossy()
        .to_string())
}

/// 获取应用内默认 YouTube Cookie 文件的路径。
#[tauri::command]
/// 返回本地 YouTube Cookie 文件路径。
pub(in crate::app::command_registry) async fn get_youtube_cookie_file_path_command(
) -> Result<String, String> {
    Ok(youtube_cookie_file_path().to_string_lossy().to_string())
}

#[tauri::command]
pub(in crate::app::command_registry) async fn get_youtube_auth_source_command(
) -> Result<YoutubeAuthSourcePayload, String> {
    Ok(YoutubeAuthSourcePayload {
        source: load_youtube_auth_source_state().await,
    })
}

#[tauri::command]
pub(in crate::app::command_registry) async fn set_youtube_auth_source_command(
    source: String,
) -> Result<(), String> {
    save_youtube_auth_source_state(&source).await
}

/// 从指定浏览器导出 YouTube Cookie 到用户选择的文件路径。
#[tauri::command]
/// 导出对应的数据或 Cookie 文件。
pub(in crate::app::command_registry) async fn export_youtube_browser_cookies_command(
    request: ExportYoutubeCookiesRequest,
) -> Result<Option<String>, String> {
    let browser = request.browser.trim();
    if browser.is_empty() {
        return Err("请先选择需要导出的 YouTube Cookie 浏览器".to_string());
    }
    #[cfg_attr(all(not(target_os = "windows"), not(target_os = "macos")), allow(unused_variables))]
    let profile = request
        .profile
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty());

    #[cfg(target_os = "windows")]
    {
        let initial_directory = download_dir().unwrap_or_else(std::env::temp_dir);
        let initial_directory = initial_directory
            .to_string_lossy()
            .replace('\'', "''");
        let suggested_name =
            suggested_youtube_cookie_export_file_name(browser, profile).replace('\'', "''");
        let script = format!(
            concat!(
                "Add-Type -AssemblyName System.Windows.Forms; ",
                "$dialog = New-Object System.Windows.Forms.SaveFileDialog; ",
                "$dialog.Title = 'Export YouTube cookies.txt'; ",
                "$dialog.Filter = 'Cookie Files (*.txt)|*.txt|All Files (*.*)|*.*'; ",
                "$dialog.OverwritePrompt = $true; ",
                "$dialog.AddExtension = $true; ",
                "$dialog.DefaultExt = 'txt'; ",
                "$dialog.InitialDirectory = '{initial_directory}'; ",
                "$dialog.FileName = '{suggested_name}'; ",
                "if ($dialog.ShowDialog() -eq [System.Windows.Forms.DialogResult]::OK) {{ ",
                "  [Console]::OutputEncoding = [System.Text.Encoding]::UTF8; ",
                "  Write-Output $dialog.FileName; ",
                "}}"
            ),
            initial_directory = initial_directory,
            suggested_name = suggested_name
        );
        let output = TokioCommand::from(build_async_command("powershell"))
            .args(["-NoProfile", "-STA", "-Command", &script])
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .output()
            .await
            .map_err(|err| format!("打开 YouTube cookies.txt 导出保存框失败: {err}"))?;
        let selected = String::from_utf8_lossy(&output.stdout).trim().to_string();
        if selected.is_empty() {
            return Ok(None);
        }
        let export_path = PathBuf::from(&selected);
        export_youtube_browser_cookies(browser, profile, &export_path).await?;
        return Ok(Some(selected));
    }

    #[cfg(target_os = "macos")]
    {
        let suggested_name =
            suggested_youtube_cookie_export_file_name(browser, profile).replace('"', "\\\"");
        let script = format!(
            "POSIX path of (choose file name with prompt \"导出 YouTube cookies.txt\" default name \"{suggested_name}\")"
        );
        let output = TokioCommand::from(build_async_command("osascript"))
            .args(["-e", "activate", "-e", &script])
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .output()
            .await
            .map_err(|err| format!("打开 YouTube cookies.txt 导出保存框失败: {err}"))?;
        if !output.status.success() {
            return Ok(None);
        }
        let Some(selected) =
            ensure_cookie_export_txt_extension(&String::from_utf8_lossy(&output.stdout))
        else {
            return Ok(None);
        };
        let export_path = PathBuf::from(&selected);
        export_youtube_browser_cookies(browser, profile, &export_path).await?;
        return Ok(Some(selected));
    }

    #[cfg(all(not(target_os = "windows"), not(target_os = "macos")))]
    {
        Err("当前平台暂不支持导出 YouTube cookies.txt".to_string())
    }
}

/// 从指定浏览器导入 YouTube Cookie 到应用数据目录。
#[tauri::command]
/// 从指定浏览器导入 YouTube Cookie 到应用数据目录。
pub(in crate::app::command_registry) async fn import_youtube_browser_cookies_command(
    request: ExportYoutubeCookiesRequest,
) -> Result<YoutubeBrowserCookieImportResult, String> {
    let browser = request.browser.trim();
    if browser.is_empty() {
        return Err("请先选择需要导入的 YouTube Cookie 浏览器".to_string());
    }
    #[cfg_attr(all(not(target_os = "windows"), not(target_os = "macos")), allow(unused_variables))]
    let profile = request
        .profile
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty());
    let export_path = imported_youtube_cookie_file_path(browser, profile);
    let import_path = youtube_cookie_file_path();
    let logs = export_youtube_browser_cookies_with_logs(browser, profile, &export_path).await?;
    let path = if has_youtube_auth_cookies_in_file(&export_path).await {
        tokio::fs::create_dir_all(app_state_dir())
            .await
            .map_err(|err| format!("创建 YouTube Cookie 数据目录失败: {err}"))?;
        tokio::fs::copy(&export_path, &import_path)
            .await
            .map_err(|err| format!("保存浏览器导出的 YouTube Cookie 失败: {err}"))?;
        save_youtube_auth_source_state("browser").await?;
        import_path.to_string_lossy().to_string()
    } else {
        let _ = tokio::fs::remove_file(&export_path).await;
        String::new()
    };
    Ok(YoutubeBrowserCookieImportResult { path, logs })
}

/// 从 YouTube 登录 WebView 窗口同步 Cookie 到本地 Cookie 文件。
#[tauri::command]
/// 同步YouTubewebviewcookiescommand。
pub(in crate::app::command_registry) async fn sync_youtube_webview_cookies_command(
    app: AppHandle,
) -> Result<String, String> {
    let cookie_path = sync_youtube_webview_cookies_from_app(&app)
        .await
        .map(|cookie_path| cookie_path.to_string_lossy().to_string())?;
    save_youtube_auth_source_state("webview").await?;
    Ok(cookie_path)
}

/// 判断给定的 URL 是否为 YouTube 登录相关的 URL。
fn is_youtube_login_related_url(url: &str) -> bool {
    let normalized = url.trim().to_ascii_lowercase();
    normalized.starts_with("https://www.youtube.com/")
        || normalized == "https://www.youtube.com"
        || normalized.starts_with("https://m.youtube.com/")
        || normalized == "https://m.youtube.com"
        || normalized.starts_with("https://studio.youtube.com/")
        || normalized == "https://studio.youtube.com"
        || normalized.starts_with("https://accounts.google.com/")
        || normalized == "https://accounts.google.com"
        || normalized.starts_with("https://www.google.com/")
        || normalized == "https://www.google.com"
}

/// 打开 YouTube 登录页面。
#[tauri::command]
/// 打开指定目标的 YouTube 或 Google 登录页面。
pub(in crate::app::command_registry) async fn open_youtube_login_page_command(
    #[cfg_attr(all(not(target_os = "windows"), not(target_os = "macos")), allow(unused_variables))]
    app: AppHandle,
    target: String,
    url: Option<String>,
) -> Result<(), String> {
    let normalized = target.trim().to_ascii_lowercase();
    #[cfg_attr(all(not(target_os = "windows"), not(target_os = "macos")), allow(unused_variables))]
    let (target_url, title, label) = match normalized.as_str() {
        "youtube" => (
            "https://www.youtube.com",
            "YouTube 登录",
            "youtube-login-youtube",
        ),
        "google" => (
            "https://accounts.google.com/ServiceLogin?service=youtube&continue=https%3A%2F%2Fwww.youtube.com%2F",
            "YouTube 账号登录",
            "youtube-login-google",
        ),
        "studio" => (
            "https://studio.youtube.com",
            "YouTube Studio",
            "youtube-login-studio",
        ),
        "verify" => {
            let requested_url = url
                .as_deref()
                .map(str::trim)
                .filter(|value| !value.is_empty())
                .ok_or_else(|| "当前没有可用的 YouTube 链接，无法打开验证窗口".to_string())?;
            if !is_youtube_login_related_url(requested_url) {
                return Err("验证窗口仅支持 YouTube / Google 相关链接".to_string());
            }
            (requested_url, "YouTube 验证", "youtube-login-verify")
        }
        _ => return Err("不支持的 YouTube 登录目标".to_string()),
    };

    #[cfg(any(target_os = "windows", target_os = "macos"))]
    {
        if let Some(window) = app.get_webview_window(label) {
            let external_url =
                Url::parse(target_url).map_err(|err| format!("解析 {title} 地址失败: {err}"))?;
            window
                .navigate(external_url)
                .map_err(|err| format!("切换到 {title} 页面失败: {err}"))?;
            window
                .unminimize()
                .map_err(|err| format!("恢复 {title} 窗口失败: {err}"))?;
            window
                .show()
                .map_err(|err| format!("显示 {title} 窗口失败: {err}"))?;
            window
                .set_focus()
                .map_err(|err| format!("聚焦 {title} 窗口失败: {err}"))?;
            return Ok(());
        }
        let external_url =
            Url::parse(target_url).map_err(|err| format!("解析 {title} 地址失败: {err}"))?;
        let mut builder =
            tauri::WebviewWindowBuilder::new(&app, label, tauri::WebviewUrl::External(external_url))
                .title(title)
                .inner_size(1180.0, 860.0)
                .center()
                .resizable(true)
                .focused(true);
        #[cfg(target_os = "windows")]
        {
            builder = builder
                .icon(youtube_window_icon())
                .map_err(|err| format!("设置 {title} 窗口图标失败: {err}"))?
                .data_directory(youtube_webview_data_dir())
                .skip_taskbar(true);
        }
        builder
            .build()
            .map_err(|err| format!("打开 {title} 登录窗口失败: {err}"))?;
        return Ok(());
    }

    #[cfg(all(unix, not(target_os = "macos")))]
    {
        build_async_command("xdg-open")
            .arg(target_url)
            .spawn()
            .map_err(|err| format!("打开 {title} 失败: {err}"))?;
        Ok(())
    }
}

/// 退出 YouTube WebView 登录状态。
#[tauri::command]
/// 退出当前 YouTube WebView 登录状态。
pub(in crate::app::command_registry) async fn logout_youtube_webview_auth_command(
    app: AppHandle,
) -> Result<(), String> {
    let logout_url = "https://accounts.google.com/Logout?continue=https://www.youtube.com";

    #[cfg(any(target_os = "windows", target_os = "macos"))]
    {
        let label = "youtube-login-logout";
        if let Some(window) = app.get_webview_window(label) {
            let _ = window.unminimize();
            let _ = window.show();
            let _ = window.set_focus();
        } else {
            let external_url = Url::parse(logout_url)
                .map_err(|err| format!("解析 YouTube 退出地址失败: {err}"))?;
            let mut builder = tauri::WebviewWindowBuilder::new(
                &app,
                label,
                tauri::WebviewUrl::External(external_url),
            )
            .title("YouTube 退出登录")
            .inner_size(980.0, 720.0)
            .center()
            .resizable(true)
            .focused(true);
            #[cfg(target_os = "windows")]
            {
                builder = builder
                    .icon(youtube_window_icon())
                    .map_err(|err| format!("设置 YouTube 退出窗口图标失败: {err}"))?
                    .data_directory(youtube_webview_data_dir())
                    .skip_taskbar(true);
            }
            builder
                .build()
                .map_err(|err| format!("打开 YouTube 退出窗口失败: {err}"))?;
        }
    }

    #[cfg(all(unix, not(target_os = "macos")))]
    {
        build_async_command("xdg-open")
            .arg(logout_url)
            .spawn()
            .map_err(|err| format!("打开 YouTube 退出页面失败: {err}"))?;
    }

    tokio::time::sleep(Duration::from_secs(3)).await;
    close_youtube_webview_windows(&app);
    tokio::time::sleep(Duration::from_millis(500)).await;
    clear_youtube_local_cookie_state().await?;
    save_youtube_auth_source_state("none").await
}

/// 清除本地存储的 YouTube Cookie 文件。
#[tauri::command]
/// 清理本地保存的 YouTube Cookie 文件和相关状态。
pub(in crate::app::command_registry) async fn clear_youtube_local_cookies_command(
) -> Result<(), String> {
    clear_youtube_local_cookie_files().await?;
    save_youtube_auth_source_state("none").await?;
    Ok(())
}

/// 关闭所有 YouTube 登录相关的 WebView 窗口。
fn close_youtube_webview_windows(app: &AppHandle) {
    for (label, window) in app.webview_windows() {
        if label.starts_with("youtube-login-") {
            let _ = window.close();
        }
    }
}

/// 清除本地存储的 YouTube Cookie 相关文件。
async fn clear_youtube_local_cookie_files() -> Result<(), String> {
    remove_file_if_exists(youtube_cookie_file_path(), "YouTube Cookie 文件").await?;
    remove_file_if_exists(
        youtube_webview_cookie_file_path(),
        "YouTube WebView Cookie 文件",
    )
    .await?;
    remove_file_if_exists(
        youtube_webview_account_hint_path(),
        "YouTube WebView 账号信息文件",
    )
    .await?;
    remove_file_if_exists(
        app_state_dir().join("youtube-webview-cookies.sqlite"),
        "YouTube WebView Cookie 数据库副本",
    )
    .await?;

    let imported_files = tokio::fs::read_dir(app_state_dir()).await;
    if let Ok(mut entries) = imported_files {
        while let Some(entry) = entries
            .next_entry()
            .await
            .map_err(|err| format!("读取 YouTube Cookie 目录失败: {err}"))?
        {
            let file_name = entry.file_name().to_string_lossy().to_string();
            if file_name.contains("-youtube-imported.cookies.txt")
                || file_name.contains("-youtube-status.cookies.txt")
                || file_name.starts_with("yt-dlp-cookies-")
            {
                remove_file_if_exists(entry.path(), "YouTube Cookie 文件").await?;
            }
        }
    }

    Ok(())
}

/// 完全清除本地 YouTube Cookie 状态，包括 Cookie 文件和 WebView 数据目录。
async fn clear_youtube_local_cookie_state() -> Result<(), String> {
    clear_youtube_local_cookie_files().await?;

    let data_dir = youtube_webview_data_dir();
    if tokio::fs::try_exists(&data_dir)
        .await
        .map_err(|err| format!("检查 YouTube WebView 数据目录失败: {err}"))?
    {
        tokio::fs::remove_dir_all(&data_dir)
            .await
            .map_err(|err| format!("删除 YouTube WebView 数据目录失败: {err}"))?;
    }

    Ok(())
}

/// 如果指定路径的文件存在，则删除该文件；如果文件不存在则不做任何操作。
async fn remove_file_if_exists(path: PathBuf, context: &str) -> Result<(), String> {
    if tokio::fs::try_exists(&path)
        .await
        .map_err(|err| format!("检查 {context} 失败: {err}"))?
    {
        tokio::fs::remove_file(&path)
            .await
            .map_err(|err| format!("删除 {context} 失败: {err}"))?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ensure_cookie_export_txt_extension_appends_when_missing() {
        assert_eq!(
            ensure_cookie_export_txt_extension("/tmp/youtube-cookies\n"),
            Some("/tmp/youtube-cookies.txt".to_string())
        );
        assert_eq!(
            ensure_cookie_export_txt_extension("/tmp/youtube-cookies.TXT"),
            Some("/tmp/youtube-cookies.TXT".to_string())
        );
        assert_eq!(ensure_cookie_export_txt_extension("   "), None);
    }
}
