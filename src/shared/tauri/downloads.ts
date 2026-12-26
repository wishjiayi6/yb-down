import { invoke } from "@tauri-apps/api/core";
import type { DownloadTask, HistoryPageQuery, HistoryPageResult } from "../../features/downloader/types";

/**
 * 获取当前活跃下载任务列表。
 */
export function getActiveDownloads() {
  return invoke<DownloadTask[]>("get_active_downloads");
}

/**
 * 获取下载历史任务列表。
 * 调用后端 `get_history` 命令，返回所有已记录的下载任务。
 *
 * @returns 下载任务数组
 */
export function getHistory() {
  return invoke<DownloadTask[]>("get_history");
}

/**
 * 获取历史记录分页。
 */
export function getHistoryPage(request: HistoryPageQuery) {
  return invoke<HistoryPageResult>("get_history_page", { request });
}

/**
 * 获取completed历史记录。
 */
export function getCompletedHistory() {
  return invoke<DownloadTask[]>("get_completed_history");
}

/**
 * 启动单个视频下载任务。
 * 调用后端 `start_download` 命令，根据请求参数创建并启动下载。
 *
 * @参数 request - 下载请求参数，包含 URL、输出目录、选项等
 * @returns 新创建的下载任务对象
 */
export function startDownload(request: Record<string, unknown>) {
  return invoke<DownloadTask>("start_download", { request });
}

/**
 * 启动合集/播放列表批量下载任务。
 * 调用后端 `start_download_collection` 命令，为合集中的每个视频创建下载任务。
 *
 * @参数 request - 合集下载请求参数，包含 URL、选中的条目列表等
 * @returns 新创建的下载任务数组
 */
export function startDownloadCollection(request: Record<string, unknown>) {
  return invoke<DownloadTask[]>("start_download_collection", { request });
}

export function setBiliFailedRetryConfig(request: {
  enabled: boolean;
  errorTypes: string[];
  retryCount: number;
}) {
  return invoke("set_bili_failed_retry_config", { request });
}

export function setYoutubeFailedRetryConfig(request: {
  enabled: boolean;
  errorTypes: string[];
  retryCount: number;
}) {
  return invoke("set_youtube_failed_retry_config", { request });
}

/**
 * 取消指定 ID 的下载任务。
 * 调用后端 `cancel_download` 命令。
 *
 * @参数 id - 要取消的下载任务 ID
 */
export function cancelDownload(id: string) {
  return invoke("cancel_download", { id });
}

/**
 * 取消下载anddelete。
 */
export function cancelDownloadAndDelete(id: string) {
  return invoke<number>("cancel_download_and_delete", { id });
}

/**
 * 暂停指定 ID 的下载任务。
 * 调用后端 `pause_download` 命令。
 *
 * @参数 id - 要暂停的下载任务 ID
 */
export function pauseDownload(id: string) {
  return invoke("pause_download", { id });
}

/**
 * 恢复（断点续传）指定 ID 的暂停/失败/取消任务。
 * 调用后端 `resume_download` 命令。
 *
 * @参数 id - 要恢复的下载任务 ID
 */
export function resumeDownload(id: string) {
  return invoke("resume_download", { id });
}

/**
 * 删除所有已完成状态的历史记录。
 * 调用后端 `delete_completed_history` 命令。
 *
 * @returns 被删除的记录数量
 */
export function deleteCompletedHistory() {
  return invoke<number>("delete_completed_history");
}

/**
 * 删除指定的已完成任务记录。
 */
export function deleteCompletedTask(id: string) {
  return invoke("delete_completed_task", { id });
}

/**
 * 删除指定的已完成任务及其输出文件。
 */
export function deleteCompletedTaskAndFiles(id: string) {
  return invoke<number>("delete_completed_task_and_files", { id });
}

/**
 * 删除所有已完成状态的历史记录及其对应的本地文件。
 * 调用后端 `delete_completed_files_and_history` 命令。
 *
 * @returns 被删除的本地文件数量
 */
export function deleteCompletedFilesAndHistory() {
  return invoke<number>("delete_completed_files_and_history");
}

/**
 * 删除失败任务的输出文件及历史记录。
 */
export function deleteFailedFilesAndHistory() {
  return invoke<number>("delete_failed_files_and_history");
}

/**
 * 删除指定 ID 的单条历史记录。
 * 调用后端 `delete_history_task` 命令。
 *
 * @参数 id - 要删除的历史记录 ID
 */
export function deleteHistoryTask(id: string) {
  return invoke("delete_history_task", { id });
}
/**
 * 删除指定历史任务及其输出文件。
 */
export function deleteHistoryTaskAndFiles(id: string) {
  return invoke<number>("delete_history_task_and_files", { id });
}

/**
 * 删除指定任务在输出目录下生成的文件。
 */
export function deleteTaskFiles(task: DownloadTask) {
  return invoke<number>("delete_task_files", { task });
}

/**
 * 按策略批量清理历史记录（单次事务，不影响运行中或已暂停任务）。
 */
export function cleanupHistoryRecords(strategy: string, ids?: string[]) {
  return invoke<number>("cleanup_history_records", { strategy, ids });
}

/**
 * 清空全部历史记录。
 * 调用后端 `clear_history` 命令。
 */
export function clearHistory() {
  return invoke("clear_history");
}
