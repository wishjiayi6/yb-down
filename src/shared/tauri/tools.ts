import { invoke } from "@tauri-apps/api/core";
import type {
  ProxyMode,
  ToolUpdateInfo,
  ToolUpdateMirror,
  ToolUpdateTarget,
  YtDlpUpdateChannel
} from "../../features/downloader/types";

/** 工具更新请求参数 */
interface ToolUpdateRequest {
  tool: ToolUpdateTarget;
  channel?: YtDlpUpdateChannel;
  mirror: ToolUpdateMirror;
  proxyMode?: ProxyMode;
  proxyAddress?: string;
  proxyPort?: string;
  proxyUsername?: string;
  proxyPassword?: string;
}

/**
 * 检查指定工具的更新信息。
 * 调用后端 `check_tool_update` 命令，获取已安装版本和最新版本信息。
 *
 * @参数 request - 工具更新请求，包含工具名、更新通道和镜像源
 * @returns 工具更新信息，包含版本号和是否有更新
 */
export function checkToolUpdate(request: ToolUpdateRequest) {
  return invoke<ToolUpdateInfo>("check_tool_update", { request });
}

/**
 * 安装指定工具的更新。
 * 调用后端 `install_tool_update` 命令，下载并安装最新版本。
 *
 * @参数 request - 工具更新请求，包含工具名、更新通道和镜像源
 * @returns 更新后的工具信息
 */
export function installToolUpdate(request: ToolUpdateRequest) {
  return invoke<ToolUpdateInfo>("install_tool_update", { request });
}

/** 软件本体检查更新返回结果 */
export interface AppUpdateInfo {
  currentVersion: string;
  latestVersion: string;
  updateAvailable: boolean;
  downloadUrl?: string | null;
  sha256?: string | null;
  directInstaller: boolean;
  notes?: string | null;
  platform: string;
  message: string;
}

/** 软件本体更新下载进度事件 */
export interface AppUpdateProgressEvent {
  stage: "connecting" | "downloading" | "verifying" | "launching" | "completed" | "cancelled" | "failed";
  downloadedBytes: number;
  totalBytes?: number | null;
  percent: number;
  speedBytesPerSec: number;
  message: string;
}

/** 软件本体更新下载与安装结果 */
export interface AppUpdateDownloadResult {
  filePath: string;
  launched: boolean;
  shouldExit: boolean;
  message: string;
}

/**
 * 检查软件本体是否有新版本（从 Cloudflare R2 清单拉取）。
 */
export function checkAppUpdate() {
  return invoke<AppUpdateInfo>("check_app_update");
}

/**
 * 在软件内流式下载新版本安装包并自动启动安装程序。
 */
export function downloadAndInstallAppUpdate(params: {
  url: string;
  version: string;
  expectedSha256?: string | null;
}) {
  return invoke<AppUpdateDownloadResult>("download_and_install_app_update", {
    url: params.url,
    version: params.version,
    expectedSha256: params.expectedSha256 ?? null
  });
}

/**
 * 取消正在进行的软件本体更新下载。
 */
export function cancelAppUpdateDownload() {
  return invoke<void>("cancel_app_update_download");
}

/**
 * 使用系统默认浏览器打开外部 HTTP/HTTPS 链接。
 */
export function openExternalUrl(url: string) {
  return invoke<void>("open_external_url", { url });
}

/**
 * 设置当前激活的 yt-dlp 更新通道。
 * 调用后端 `set_active_yt_dlp_channel_command` 命令。
 *
 * @参数 channel - 要激活的 yt-dlp 更新通道（stable 或 nightly）
 */
export function setActiveYtDlpChannel(channel: YtDlpUpdateChannel) {
  return invoke("set_active_yt_dlp_channel_command", { channel });
}

/**
 * 设置工具更新下载镜像源。
 * 调用后端 `set_tool_update_mirror` 命令。
 *
 * @参数 mirror - 镜像源选项
 */
export function setToolUpdateMirror(mirror: ToolUpdateMirror) {
  return invoke("set_tool_update_mirror", { mirror });
}

/**
 * 设置哔哩哔哩视频解析模式。
 * 调用后端 `set_bili_parse_mode_command` 命令。
 *
 * @参数 mode - 解析模式，"official" 或 "yt-dlp"
 */
export function setBiliParseMode(mode: string) {
  return invoke("set_bili_parse_mode_command", { mode });
}

/**
 * 设置哔哩哔哩合集解析模式。
 * 调用后端 `set_bili_collection_parse_mode_command` 命令。
 *
 * @参数 mode - 合集解析模式，"fast" 或 "detailed"
 */
export function setBiliCollectionParseMode(mode: string) {
  return invoke("set_bili_collection_parse_mode_command", { mode });
}

/**
 * 弹出文件选择对话框让用户选择 YouTube cookies.txt 文件。
 * 调用后端 `choose_youtube_cookies_file_command` 命令。
 *
 * @returns 选择的文件路径，若取消则返回 null
 */
export function chooseYoutubeCookiesFile() {
  return invoke<string | null>("choose_youtube_cookies_file_command");
}
/**
 * 选择Bilibilicookies文件。
 */
export function chooseBiliCookiesFile() {
  return invoke<string | null>("choose_bili_cookies_file_command");
}

/**
 * 导入指定路径的 YouTube cookies.txt 文件到应用数据目录。
 * 调用后端 `import_youtube_cookies_file_command` 命令。
 *
 * @参数 path - 原始 cookies.txt 文件路径
 * @returns 导入后的文件路径
 */
export function importYoutubeCookiesFile(path: string) {
  return invoke<string>("import_youtube_cookies_file_command", { path });
}
/**
 * 调用后端导入指定路径的 B 站 Cookie 文件。
 */
export function importBiliCookiesFile(path: string) {
  return invoke<string>("import_bili_cookies_file_command", { path });
}

/**
 * 从本地浏览器中提取 YouTube Cookie 并保存为文件。
 * 调用后端 `import_youtube_browser_cookies_command` 命令。
 *
 * @参数 request - 包含浏览器名称和可选配置文件名的请求对象
 * @returns 导入后的 Cookie 文件路径
 */
export function importYoutubeBrowserCookies(request: { browser: string; profile?: string }) {
  return invoke<{ path: string; logs: string[] }>("import_youtube_browser_cookies_command", { request });
}

export function getYoutubeAuthSource() {
  return invoke<{ source: "none" | "file" | "browser" | "webview" }>(
    "get_youtube_auth_source_command"
  );
}

export function setYoutubeAuthSource(source: "none" | "file" | "browser" | "webview") {
  return invoke("set_youtube_auth_source_command", { source });
}

/**
 * 检查 Windows 上的 chrome.exe 是否仍在运行。
 * 调用后端 `is_chrome_process_running_command` 命令。
 */
export function isChromeProcessRunning() {
  return invoke<boolean>("is_chrome_process_running_command");
}

/**
 * 强制关闭 Windows 上的 chrome.exe 及其子进程。
 * 调用后端 `force_close_chrome_processes_command` 命令。
 */
export function forceCloseChromeProcesses() {
  return invoke("force_close_chrome_processes_command");
}

/**
 * 重新启动 Chrome，并尝试恢复关闭前的窗口和标签页。
 * 调用后端 `restart_chrome_with_restore_command` 命令。
 */
export function restartChromeWithRestore() {
  return invoke("restart_chrome_with_restore_command");
}

/**
 * 同步 YouTube WebView 登录窗口的 Cookie 到本地文件。
 * 调用后端 `sync_youtube_webview_cookies_command` 命令。
 *
 * @returns 同步后的 Cookie 文件路径
 */
export function syncYoutubeWebviewCookies() {
  return invoke<string>("sync_youtube_webview_cookies_command");
}

/**
 * 打开 YouTube 登录窗口页面。
 * 调用后端 `open_youtube_login_page_command` 命令，在 WebView 中打开登录页面。
 *
 * @参数 target - 登录页面目标，"youtube"、"google" 或 "studio"
 */
export function openYoutubeLoginPage(
    target: "youtube" | "google" | "studio" | "verify",
    url?: string
) {
  return invoke("open_youtube_login_page_command", { target, url });
}

/**
 * 退出 YouTube WebView 登录并清除相关认证信息。
 * 调用后端 `logout_youtube_webview_auth_command` 命令。
 */
export function logoutYoutubeWebviewAuth() {
  return invoke("logout_youtube_webview_auth_command");
}

/**
 * 清除本地保存的 YouTube Cookie 文件。
 * 调用后端 `clear_youtube_local_cookies_command` 命令。
 */
export function clearYoutubeLocalCookies() {
  return invoke("clear_youtube_local_cookies_command");
}

export interface NetworkDiagnosticItem {
  key: NetworkDiagnosticTarget;
  label: string;
  ok: boolean;
  message: string;
  detail?: string;
}

export interface NetworkDiagnosticResult {
  items: NetworkDiagnosticItem[];
  checkedAt: string;
}

export interface NetworkDiagnosticRequest {
  proxyMode?: ProxyMode;
  proxyAddress?: string;
  proxyPort?: string;
  proxyUsername?: string;
  proxyPassword?: string;
}

export type NetworkDiagnosticTarget =
  | "bilibiliAccess"
  | "bilibiliDownload"
  | "youtubeAccess"
  | "youtubeDownload"
  | "youtubeBotCheck";

/**
 * 检测当前网络是否可访问 B 站 / YouTube，以及是否可通过 yt-dlp 探测下载。
 */
export function runNetworkDiagnostic(request: NetworkDiagnosticRequest) {
  return invoke<NetworkDiagnosticResult>("run_network_diagnostic", { request });
}

export function runNetworkDiagnosticItem(
  request: NetworkDiagnosticRequest,
  target: NetworkDiagnosticTarget
) {
  return invoke<NetworkDiagnosticItem>("run_network_diagnostic_item", { request, target });
}
