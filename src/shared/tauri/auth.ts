import { invoke } from "@tauri-apps/api/core";
import type {
  BiliAuthStatus,
  BiliQrLoginPollResult,
  BiliQrLoginStart,
  BiliSmsPrepare,
  YoutubeAuthStatus
} from "../../features/downloader/types";

/** 代理端点信息，包含地址和端口 */
export interface ProxyEndpoint {
  address: string;
  port: string;
}

/**
 * 获取系统代理端点信息。
 * 调用后端 `get_system_proxy_endpoint` 命令，根据代理模式读取系统配置。
 *
 * @param proxyMode - 代理模式，"http" 或 "socket"
 * @returns 代理端点信息，包含地址和端口
 */
export function getSystemProxyEndpoint(proxyMode: "http" | "socket") {
  return invoke<ProxyEndpoint>("get_system_proxy_endpoint", { proxyMode });
}

/**
 * 获取哔哩哔哩登录认证状态。
 * 调用后端 `get_bili_auth_status` 命令。
 *
 * @returns 哔哩哔哩认证状态对象，包含是否已登录、用户名、头像等
 */
export function getBiliAuthStatus() {
  return invoke<BiliAuthStatus>("get_bili_auth_status");
}

/**
 * 强制校验当前 B 站 Cookie，并返回最新认证状态。
 * 调用后端 `refresh_bili_auth_status` 命令。
 *
 * @returns 哔哩哔哩认证状态对象，包含是否已登录、用户名、头像等
 */
export function refreshBiliAuthStatus() {
  return invoke<BiliAuthStatus>("refresh_bili_auth_status");
}
/**
 * 获取Bilibili浏览器认证状态。
 */
export function getBiliBrowserAuthStatus(request: Record<string, unknown>) {
  return invoke<BiliAuthStatus>("get_bili_browser_auth_status", { request });
}

/**
 * 获取BilibiliCookie文件路径。
 */
export function getBiliCookieFilePath() {
  return invoke<string>("get_bili_cookie_file_path");
}

/**
 * 使用本地 Cookie 文件校验 YouTube 登录状态。
 * 调用后端 `get_youtube_cookie_file_auth_status` 命令。
 *
 * @param request - 包含 Cookie 文件路径和代理配置的请求对象
 * @returns YouTube 认证状态对象
 */
export function getYoutubeCookieFileAuthStatus(request: Record<string, unknown>) {
  return invoke<YoutubeAuthStatus>("get_youtube_cookie_file_auth_status", { request });
}

/**
 * 启动哔哩哔哩二维码登录流程，获取二维码信息和轮询密钥。
 * 调用后端 `start_bili_qr_login` 命令。
 *
 * @returns 二维码登录启动数据，包含 qrcodeKey 和二维码 URL
 */
export function startBiliQrLogin() {
  return invoke<BiliQrLoginStart>("start_bili_qr_login");
}

/**
 * 轮询哔哩哔哩二维码登录状态。
 * 调用后端 `poll_bili_qr_login` 命令，检查二维码是否已被扫描/确认/过期。
 *
 * @param qrcodeKey - 二维码登录的轮询密钥
 * @returns 轮询结果，包含状态（pending/scanned/confirmed/expired）和认证信息
 */
export function pollBiliQrLogin(qrcodeKey: string) {
  return invoke<BiliQrLoginPollResult>("poll_bili_qr_login", { qrcodeKey });
}

/**
 * 准备哔哩哔哩短信登录的前置验证参数（极验人机验证）。
 * 调用后端 `prepare_bili_sms_login` 命令。
 *
 * @returns 短信登录前置验证参数，包含 token、challenge 和 gt
 */
export function prepareBiliSmsLogin() {
  return invoke<BiliSmsPrepare>("prepare_bili_sms_login");
}

/**
 * 发送哔哩哔哩短信验证码。
 * 调用后端 `send_bili_sms_code` 命令，需要先完成极验人机验证。
 *
 * @param request - 包含手机号、国家码、极验验证参数等的请求对象
 * @returns 包含 captchaKey 和发送结果消息的对象
 */
export function sendBiliSmsCode(request: Record<string, unknown>) {
  return invoke<{ captchaKey: string; message: string }>("send_bili_sms_code", { request });
}

/**
 * 使用短信验证码登录哔哩哔哩。
 * 调用后端 `login_bili_with_sms` 命令。
 *
 * @param request - 包含手机号、国家码、短信验证码和 captchaKey 的请求对象
 * @returns 登录成功后的哔哩哔哩认证状态
 */
export function loginBiliWithSms(request: Record<string, unknown>) {
  return invoke<BiliAuthStatus>("login_bili_with_sms", { request });
}

/**
 * 退出哔哩哔哩登录，清除本地保存的认证信息。
 * 调用后端 `logout_bili_auth` 命令。
 */
export function logoutBiliAuth() {
  return invoke("logout_bili_auth");
}
