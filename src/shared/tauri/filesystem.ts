import { invoke } from "@tauri-apps/api/core";
import type { DownloadTask } from "../../features/downloader/types";

/**
 * 获取系统默认下载输出目录。
 * 调用后端 `get_default_output_dir` 命令。
 *
 * @returns 默认输出目录路径字符串
 */
export function getDefaultOutputDir() {
  return invoke<string>("get_default_output_dir");
}

/**
 * 弹出系统目录选择对话框，让用户选择下载输出目录。
 * 调用后端 `choose_output_dir` 命令。
 *
 * @returns 用户选择的目录路径，若取消选择则返回 null
 */
export function chooseOutputDir() {
  return invoke<string | null>("choose_output_dir");
}

/**
 * 弹出系统文件选择对话框，让用户选择主题背景图片。
 * 调用后端 `choose_theme_background_image` 命令。
 *
 * @returns 用户选择的图片路径，若取消选择则返回 null
 */
export function chooseThemeBackgroundImage() {
  return invoke<string | null>("choose_theme_background_image");
}

/**
 * 弹出系统文件选择对话框，让用户选择自定义下载完成提示音（.mp3 / .wav / .ogg / .m4a）。
 * 调用后端 `choose_sound_file` 命令。
 */
export function chooseSoundFile() {
  return invoke<string | null>("choose_sound_file");
}

/**
 * 读取本地自定义提示音文件并返回 Data URL。
 * 调用后端 `read_audio_file_data_url` 命令。
 */
export function readAudioFileDataUrl(path: string) {
  return invoke<string>("read_audio_file_data_url", { path });
}

/**
 * 将一条日志追加到当天日期命名的日志文件。
 * 调用后端 `append_daily_log` 命令。
 */
export function appendDailyLog(line: string) {
  return invoke("append_daily_log", { line });
}

/**
 * 清空本地日志文件（清空当天日志内容并删除历史 .log 文件）。
 * 调用后端 `clear_daily_log_files` 命令。
 */
export function clearDailyLogFiles() {
  return invoke<number>("clear_daily_log_files");
}

/**
 * 获取当天日志文件的完整路径。
 * 调用后端 `get_current_daily_log_path` 命令。
 */
export function getCurrentDailyLogPath() {
  return invoke<string>("get_current_daily_log_path");
}

/**
 * 确保当天日志文件存在并返回完整路径。
 * 调用后端 `ensure_current_daily_log_path` 命令。
 */
export function ensureCurrentDailyLogPath() {
  return invoke<string>("ensure_current_daily_log_path");
}

export interface DiagnosticBundleResult {
  path: string;
  fileCount: number;
  crashLogCount: number;
  sizeBytes: number;
}

/**
 * 一键导出脱敏后的诊断包（含环境信息、脱敏配置、工具版本、近期日志与崩溃报告）。
 * 调用后端 `export_diagnostic_bundle` 命令。
 */
export function exportDiagnosticBundle() {
  return invoke<DiagnosticBundleResult>("export_diagnostic_bundle");
}

/**
 * 在系统文件管理器中打开指定目录。
 * 调用后端 `open_output_dir` 命令。
 *
 * @param path - 要打开的目录路径
 */
export function openOutputDir(path: string) {
  return invoke("open_output_dir", { path });
}

/**
 * 使用系统默认程序打开指定日志文件。
 * 调用后端 `open_log_file` 命令。
 *
 * @param path - 要打开的日志文件路径
 */
export function openLogFile(path: string) {
  return invoke("open_log_file", { path });
}

/**
 * 打开系统通知设置界面。
 * 调用后端 `open_notification_settings` 命令。
 */
export function openNotificationSettings() {
  return invoke("open_notification_settings");
}

/**
 * 播放系统提示音。
 * 调用后端 `play_system_notification_sound` 命令。
 */
export function playSystemNotificationSound() {
  return invoke("play_system_notification_sound");
}

/**
 * 执行系统关机。
 * 调用后端 `shutdown_system` 命令。
 */
export function shutdownSystem() {
  return invoke("shutdown_system");
}

/**
 * 在系统默认播放器中打开已完成下载的视频文件。
 * 调用后端 `open_completed_video_file` 命令。
 *
 * @param task - 已完成下载的任务对象，包含输出目录等信息
 */
export function openCompletedVideoFile(task: DownloadTask) {
  return invoke("open_completed_video_file", { task });
}
