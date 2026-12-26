import { invoke } from "@tauri-apps/api/core";
import type {
  CollectionProbeResult,
  RuntimeDownloadPreferences,
  VideoPreview
} from "../../features/downloader/types";

/**
 * 读取系统剪贴板中的文本内容。
 * 调用后端 `get_clipboard_text` 命令。
 *
 * @returns 剪贴板中的文本内容
 */
export function getClipboardText() {
  return invoke<string>("get_clipboard_text");
}

/**
 * 获取运行时下载偏好设置（速度限制和最大并发下载数）。
 * 调用后端 `get_runtime_download_preferences` 命令。
 *
 * @returns 运行时下载偏好设置对象
 */
export function getRuntimeDownloadPreferences() {
  return invoke<RuntimeDownloadPreferences>("get_runtime_download_preferences");
}

/**
 * 保存运行时下载偏好设置（速度限制和最大并发下载数）到后端。
 * 调用后端 `set_runtime_download_preferences` 命令。
 *
 * @param request - 包含速度限制和最大并发下载数的偏好设置对象
 */
export function setRuntimeDownloadPreferences(request: RuntimeDownloadPreferences) {
  return invoke("set_runtime_download_preferences", { request });
}

/**
 * 同步更新排队中、暂停中及失败待重试任务的分片配置。
 */
export function setRuntimeConcurrentFragments(request: {
  biliDirectConcurrentFragments: number | null;
  ytDlpConcurrentFragments: number | null;
}) {
  return invoke("set_runtime_concurrent_fragments", { request });
}

/**
 * 同步更新排队中、暂停中及失败待重试任务的代理与 B 站 CDN 配置。
 */
export function setRuntimeNetworkSettings(request: {
  proxyMode?: string;
  proxyAddress?: string;
  proxyPort?: string;
  proxyUsername?: string;
  proxyPassword?: string;
  biliCdnHost?: string;
}) {
  return invoke("set_runtime_network_settings", { request });
}

/**
 * 同步更新排队中、暂停中及失败待重试的 YouTube 任务请求流节流档位。
 */
export function setRuntimeYoutubeCollectionPacingMode(request: {
  mode: string;
}) {
  return invoke("set_runtime_youtube_collection_pacing_mode", { request });
}

/**
 * 取消指定会话 ID 的视频预览/解析任务。
 * 调用后端 `cancel_preview_session` 命令。
 *
 * @param sessionId - 要取消的预览会话 ID
 */
export function cancelPreviewSession(sessionId: string) {
  return invoke("cancel_preview_session", { sessionId });
}

/**
 * 同步获取视频预览信息（阻塞式，等待解析完成后返回）。
 * 调用后端 `get_video_preview` 命令。
 *
 * @param request - 预览请求参数，包含 URL、代理配置、下载选项等
 * @returns 视频预览信息对象
 */
export function getVideoPreview(request: Record<string, unknown>) {
  return invoke<VideoPreview>("get_video_preview", { request });
}

/**
 * 异步启动视频预览解析任务，返回会话 ID 用于后续监听进度事件。
 * 调用后端 `start_video_preview` 命令，通过事件推送解析进度和结果。
 *
 * @param request - 预览请求参数
 * @returns 预览会话 ID，用于匹配进度/完成/错误事件
 */
export function startVideoPreview(request: Record<string, unknown>) {
  return invoke<string>("start_video_preview", { request });
}

/**
 * 启动合集/播放列表的异步解析任务。
 * 调用后端 `start_collection_preview` 命令，通过事件逐条推送合集条目。
 *
 * @param request - 预览请求参数
 * @param sessionId - 合集解析会话 ID
 * @returns 合集解析会话 ID
 */
export function startCollectionPreview(request: Record<string, unknown>, sessionId: string) {
  return invoke<string>("start_collection_preview", { request, sessionId });
}

/**
 * 探测链接是否为合集/播放列表，并获取合集基本信息。
 * 调用后端 `probe_collection_link` 命令。
 *
 * @param request - 探测请求参数
 * @returns 合集探测结果，包含是否为合集、标题和条目数量
 */
export function probeCollectionLink(request: Record<string, unknown>) {
  return invoke<CollectionProbeResult>("probe_collection_link", { request });
}

