import { invoke } from "@tauri-apps/api/core";
import type {
  AppMemoryStats,
  BiliCollectionParseMode,
  BiliParseMode,
  GpuInfo,
  ToolUpdateMirror,
  YtDlpPoTokenDiagnostic,
  YtDlpPluginRuntimeInfo,
  YtDlpUpdateChannel
} from "../../features/downloader/types";

/**
 * 检查 yt-dlp 是否可用并获取其版本号。
 * 调用后端 `check_yt_dlp` 命令。
 *
 * @returns yt-dlp 版本号字符串，若不可用则返回错误信息
 */
export function checkYtDlp() {
  return invoke<string>("check_yt_dlp");
}

/**
 * 获取当前激活的 yt-dlp 更新通道（stable 或 nightly）。
 * 调用后端 `get_active_yt_dlp_channel` 命令。
 *
 * @returns 当前激活的 yt-dlp 更新通道
 */
export function getActiveYtDlpChannel() {
  return invoke<YtDlpUpdateChannel>("get_active_yt_dlp_channel");
}

/**
 * 获取工具更新镜像源配置。
 * 调用后端 `get_tool_update_mirror` 命令。
 *
 * @returns 当前配置的镜像源
 */
export function getToolUpdateMirror() {
  return invoke<ToolUpdateMirror>("get_tool_update_mirror");
}

/**
 * 获取哔哩哔哩视频解析模式配置（official 或 yt-dlp）。
 * 调用后端 `get_bili_parse_mode` 命令。
 *
 * @returns 当前哔哩哔哩解析模式
 */
export function getBiliParseMode() {
  return invoke<BiliParseMode>("get_bili_parse_mode");
}

/**
 * 获取哔哩哔哩合集解析模式配置（fast 或 detailed）。
 * 调用后端 `get_bili_collection_parse_mode` 命令。
 *
 * @returns 当前哔哩哔哩合集解析模式
 */
export function getBiliCollectionParseMode() {
  return invoke<BiliCollectionParseMode>("get_bili_collection_parse_mode");
}

/**
 * 获取当前 ffmpeg 支持的硬件加速模式列表。
 * 调用后端 `get_hardware_accels` 命令。
 *
 * @returns 可用的硬件加速模式字符串数组，如 ["cuda", "d3d11va"]
 */
export function getHardwareAccels() {
  return invoke<string[]>("get_hardware_accels");
}

/**
 * 获取系统 GPU 信息列表。
 * 调用后端 `get_gpu_infos` 命令，用于硬件加速模式推荐。
 *
 * @returns GPU 信息对象数组
 */
export function getGpuInfos() {
  return invoke<GpuInfo[]>("get_gpu_infos");
}

/**
 * 获取 YouTube WebView 登录窗口对应的 Cookie 文件路径。
 * 调用后端 `get_youtube_webview_cookie_file_path_command` 命令。
 *
 * @returns WebView Cookie 文件的路径字符串
 */
export function getYoutubeWebviewCookieFilePath() {
  return invoke<string>("get_youtube_webview_cookie_file_path_command");
}

/**
 * 获取应用默认使用的 YouTube Cookie 文件路径。
 * 调用后端 `get_youtube_cookie_file_path_command` 命令。
 *
 * @returns 应用默认 YouTube Cookie 文件路径
 */
export function getYoutubeCookieFilePath() {
  return invoke<string>("get_youtube_cookie_file_path_command");
}

/**
 * 获取内存信息。
 */
export function getMemoryStats() {
  return invoke<AppMemoryStats>("get_memory_stats_command");
}

/**
 * 获取yt-dlpplugin运行时。
 */
export function getYtDlpPluginRuntime() {
  return invoke<YtDlpPluginRuntimeInfo>("get_yt_dlp_plugin_runtime");
}

/**
 * 调用后端诊断 YouTube PO Token provider 的运行状态。
 */
export function diagnoseYoutubePoTokenProvider() {
  return invoke<YtDlpPoTokenDiagnostic>("diagnose_youtube_po_token_provider");
}

/**
 * 设置YouTubePOToken提供器启用状态command。
 */
export function setYoutubePoTokenProviderEnabledCommand(enabled: boolean) {
  return invoke<void>("set_youtube_po_token_provider_enabled_command", { enabled });
}
