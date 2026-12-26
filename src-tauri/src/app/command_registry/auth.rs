use crate::app::auth as app_auth;
use crate::app::models::{
    BiliAuthStatus, BiliBrowserAuthRequest, BiliQrLoginPollResult, BiliQrLoginStart,
    BiliSmsLoginRequest, BiliSmsPrepare, BiliSmsSendRequest, BiliSmsSendResult,
    YoutubeCookieFileAuthRequest,
};

/// 获取 B 站登录状态，返回当前缓存的账号信息。
#[tauri::command]
/// 返回当前保存的 B 站登录状态。
pub(super) async fn get_bili_auth_status() -> Result<BiliAuthStatus, String> {
    app_auth::get_bili_auth_status().await
}

#[tauri::command]
/// 强制刷新并返回当前保存的 B 站登录状态。
pub(super) async fn refresh_bili_auth_status() -> Result<BiliAuthStatus, String> {
    app_auth::refresh_bili_auth_status().await
}

/// 发起 B 站扫码登录，返回二维码链接和轮询用的 qrcode_key。
#[tauri::command]
/// 启动 B 站二维码登录流程。
pub(super) async fn start_bili_qr_login() -> Result<BiliQrLoginStart, String> {
    app_auth::start_bili_qr_login().await
}

/// 轮询 B 站扫码登录状态，用户确认后提取并持久化 Cookie。
#[tauri::command]
/// 轮询 B 站二维码登录结果。
pub(super) async fn poll_bili_qr_login(
    qrcode_key: String,
) -> Result<BiliQrLoginPollResult, String> {
    app_auth::poll_bili_qr_login(&qrcode_key).await
}

/// 请求 B 站短信登录的前置验证码参数（含极验 Geetest 信息）。
#[tauri::command]
/// 获取 B 站短信登录所需的前置验证信息。
pub(super) async fn prepare_bili_sms_login() -> Result<BiliSmsPrepare, String> {
    app_auth::prepare_bili_sms_login().await
}

/// 向指定手机号发送 B 站短信验证码，返回后续登录所需的 captcha_key。
#[tauri::command]
/// 发送 B 站短信登录验证码。
pub(super) async fn send_bili_sms_code(
    request: BiliSmsSendRequest,
) -> Result<BiliSmsSendResult, String> {
    app_auth::send_bili_sms_code(&request).await
}

/// 使用短信验证码完成 B 站登录，并保存登录状态到本地。
#[tauri::command]
/// 使用短信验证码完成 B 站登录。
pub(super) async fn login_bili_with_sms(
    request: BiliSmsLoginRequest,
) -> Result<BiliAuthStatus, String> {
    app_auth::login_bili_with_sms(&request).await
}

/// 删除本地保存的 B 站 Cookie 和登录状态文件。
#[tauri::command]
/// 清除本地保存的 B 站登录状态。
pub(super) async fn logout_bili_auth() -> Result<(), String> {
    app_auth::logout_bili_auth().await
}

/// 从指定浏览器导出 B 站 Cookie 并检测登录状态。
#[tauri::command]
/// 返回指定浏览器中的 B 站登录状态。
pub(super) async fn get_bili_browser_auth_status(
    request: BiliBrowserAuthRequest,
) -> Result<BiliAuthStatus, String> {
    app_auth::get_bili_browser_auth_status(&request.browser, request.profile.as_deref()).await
}

#[tauri::command]
/// 返回当前保存的 B 站 Cookie 文件路径。
pub(super) async fn get_bili_cookie_file_path() -> Result<String, String> {
    app_auth::get_bili_cookie_file_path().await
}

/// 从指定浏览器导出 YouTube Cookie 并检测登录状态。
#[tauri::command]
/// 返回指定浏览器中的 YouTube 登录状态。
pub(super) async fn get_youtube_browser_auth_status(
    request: BiliBrowserAuthRequest,
) -> Result<BiliAuthStatus, String> {
    app_auth::get_youtube_browser_auth_status(&request).await
}

/// 使用外部 cookies.txt 文件检测 YouTube 登录状态。
#[tauri::command]
/// 返回指定 YouTube Cookie 文件对应的登录状态。
pub(super) async fn get_youtube_cookie_file_auth_status(
    request: YoutubeCookieFileAuthRequest,
) -> Result<BiliAuthStatus, String> {
    app_auth::get_youtube_cookie_file_auth_status(&request).await
}
