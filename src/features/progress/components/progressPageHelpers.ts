import type { DownloadTask } from "../../downloader/types";
import type {
  NetworkDiagnosticItem,
  NetworkDiagnosticTarget
} from "../../../shared/tauri/tools";
import {
  isBilibiliSourceUrl,
  isYoutubeSourceUrl
} from "../../downloader/utils/sourceUrls";

export type NetworkDiagnosticDisplayStatus = "pending" | "checking" | "ok" | "failed";
export type NetworkDiagnosticDisplayItem = NetworkDiagnosticItem & {
  key: NetworkDiagnosticTarget;
  status: NetworkDiagnosticDisplayStatus;
  progress: number;
};

export const NETWORK_DIAGNOSTIC_TARGETS: Array<{
  key: NetworkDiagnosticTarget;
  label: string;
  checkingMessage: string;
}> = [
  {
    key: "bilibiliAccess",
    label: "能否访问 B站",
    checkingMessage: "正在检测 B站网络连通性..."
  },
  {
    key: "bilibiliDownload",
    label: "能否下载 B站视频",
    checkingMessage: "正在检测 B站视频下载能力..."
  },
  {
    key: "youtubeAccess",
    label: "能否访问 YouTube",
    checkingMessage: "正在检测 YouTube 网络连通性..."
  },
  {
    key: "youtubeDownload",
    label: "能否下载 YouTube 视频",
    checkingMessage: "正在检测 YouTube 视频下载能力..."
  },
  {
    key: "youtubeBotCheck",
    label: "YouTube 人机验证检测",
    checkingMessage: "正在检测当前网络是否触发 YouTube 人机验证..."
  }
];

export function createInitialNetworkDiagnosticItems(): NetworkDiagnosticDisplayItem[] {
  return NETWORK_DIAGNOSTIC_TARGETS.map((target) => ({
    key: target.key,
    label: target.label,
    ok: false,
    status: "pending",
    progress: 0,
    message: "等待依次检测..."
  }));
}

export function historyTaskPlatform(task: DownloadTask) {
  if (isYoutubeSourceUrl(task.url)) return "youtube";
  if (isBilibiliSourceUrl(task.url)) return "bilibili";
  return "other";
}

export function historyTaskPlatformLabel(task: DownloadTask) {
  const platform = historyTaskPlatform(task);
  if (platform === "youtube") return "YouTube";
  if (platform === "bilibili") return "B站";
  return "其他";
}

export function historyTaskMatchesKeyword(task: DownloadTask, keyword: string) {
  const normalizedKeyword = keyword.trim().toLowerCase();
  if (!normalizedKeyword) {
    return true;
  }

  return [
    task.title,
    task.url,
    task.outputDir,
    task.lastMessage,
    task.lastErrorMessage
  ]
    .filter((value): value is string => typeof value === "string" && value.trim().length > 0)
    .some((value) => value.toLowerCase().includes(normalizedKeyword));
}

export function historyGroupPlatformCount(tasks: DownloadTask[], platform: "youtube" | "bilibili") {
  return tasks.filter((task) => historyTaskPlatform(task) === platform).length;
}

export function historyGroupSummaryText(tasks: DownloadTask[]) {
  const total = tasks.length;
  const youtubeCount = historyGroupPlatformCount(tasks, "youtube");
  const bilibiliCount = historyGroupPlatformCount(tasks, "bilibili");
  return `共 ${total} 条，YouTube ${youtubeCount} 条，B站 ${bilibiliCount} 条`;
}

export function normalizeHistoryTimestampMs(value?: string | number) {
  if (value === undefined || value === null) return undefined;

  if (typeof value === "number") {
    if (!Number.isFinite(value) || value <= 0) return undefined;
    return value < 1_000_000_000_000 ? value * 1000 : value;
  }

  const trimmed = value.trim();
  if (!trimmed) return undefined;

  if (/^\d+$/.test(trimmed)) {
    const numericValue = Number(trimmed);
    if (!Number.isFinite(numericValue) || numericValue <= 0) return undefined;
    return numericValue < 1_000_000_000_000 ? numericValue * 1000 : numericValue;
  }

  const parsed = Date.parse(trimmed);
  return Number.isFinite(parsed) ? parsed : undefined;
}

export function historyTaskTimestamp(task: DownloadTask) {
  return normalizeHistoryTimestampMs(task.finishedAt) ?? normalizeHistoryTimestampMs(task.startedAt);
}
