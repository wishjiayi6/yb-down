import type { DownloadStatus, DownloadTask } from "../types";

const FFMPEG_PROGRESS_LABEL_PREFIX = "FFmpeg ";

/**
 * 根据下载状态返回对应的中文标签。
 *
 * @param status - 下载任务的状态值
 * @returns 状态对应的中文显示文本，如"等待中"、"进行中"等
 */
export function statusLabel(status: DownloadStatus) {
  switch (status) {
    case "idle":
      return "等待中";
    case "running":
      return "进行中";
    case "finished":
      return "已完成";
    case "paused":
      return "已暂停";
    case "failed":
      return "失败";
    case "cancelled":
      return "已取消";
    default:
      return "空闲";
  }
}

/**
 * 判断任务是否处于"解析中"阶段。
 * 当任务状态为 running、进度为 0、无速度/剩余时间信息，且最后消息包含"解析"、"等待"或"开始下载"时，
 * 视为仍在解析链接而非真正下载。
 *
 * @param taskItem - 下载任务对象
 * @returns 如果任务处于解析阶段返回 true，否则返回 false
 */
export function isTaskParsing(taskItem: DownloadTask) {
  if (taskItem.status !== "running") return false;
  if (taskItem.progress > 0) return false;
  if (taskItem.speed || taskItem.eta) return false;

  const message = taskItem.lastMessage?.trim() || "";
  if (!message) return true;

  return message.includes("解析") || message.includes("等待") || message.includes("开始下载");
}

/**
 * 根据任务状态和进度生成进度显示文本。
 * 对不同状态返回不同的中文描述，对正在运行的任务返回百分比字符串，
 * 对解析中的任务返回"解析中"。
 *
 * @param taskItem - 下载任务对象
 * @returns 适合在界面上展示的进度文本，如"等待下载"、"下载完成"、"45.2%"等
 */
export interface FailedAccessBadgeInfo {
  label: string;
  badgeClass:
    | "task-failed-access-badge-charging"
    | "task-failed-access-badge-paid"
    | "task-failed-access-badge-youtube-member";
  hint: string;
}

/** 识别下载失败列表中的 B 站/YouTube 会员、充电、付费专属任务，返回与解析窗口同款的徽章与简短提示。 */
export function resolveFailedAccessBadge(taskItem: DownloadTask): FailedAccessBadgeInfo | null {
  if (taskItem.status !== "failed") {
    return null;
  }
  const trimmed = taskItem.lastMessage?.trim();
  if (!trimmed) {
    return null;
  }
  const lower = trimmed.toLowerCase();
  const lowerUrl = (taskItem.url || "").trim().toLowerCase();
  if (trimmed.includes("B 站充电专属内容")) {
    return {
      label: "充电专属",
      badgeClass: "task-failed-access-badge-charging",
      hint: "需充电后下载"
    };
  }
  if (
    trimmed.includes("B 站付费课程内容")
    || (lowerUrl.includes("/cheese/")
      && (trimmed.includes("访问权限不足") || trimmed.includes("(-403)") || trimmed.includes("-10403")))
  ) {
    return {
      label: "付费",
      badgeClass: "task-failed-access-badge-paid",
      hint: "需购买课程后下载"
    };
  }
  if (
    trimmed.includes("B 站大会员专享")
    || (lowerUrl.includes("/bangumi/")
      && (trimmed.includes("访问权限不足") || trimmed.includes("(-403)") || trimmed.includes("-10403")))
  ) {
    return {
      label: "会员专享",
      badgeClass: "task-failed-access-badge-paid",
      hint: "需大会员或切换地区"
    };
  }
  if (
    trimmed.includes("YouTube 频道会员专享内容")
    || lower.includes("members-only")
    || lower.includes("join this channel")
  ) {
    return {
      label: "会员专享",
      badgeClass: "task-failed-access-badge-youtube-member",
      hint: "需加入会员后下载"
    };
  }
  if (trimmed.includes("YouTube 付费专享内容")) {
    return {
      label: "付费",
      badgeClass: "task-failed-access-badge-paid",
      hint: "需购买后下载"
    };
  }
  return null;
}

/** 将失败列表卡片中的会员/充电/付费类长提示压缩为简短文案（日志仍保留完整文案）。 */
function formatCompactFailedCardMessage(message?: string, taskUrl?: string): string {
  const trimmed = message?.trim();
  if (!trimmed) {
    return "下载失败";
  }
  const lower = trimmed.toLowerCase();
  const lowerUrl = (taskUrl || "").trim().toLowerCase();
  if (trimmed.includes("B 站充电专属内容")) {
    return "充电专属视频，无法下载";
  }
  if (
    trimmed.includes("B 站付费课程内容")
    || (lowerUrl.includes("/cheese/")
      && (trimmed.includes("访问权限不足") || trimmed.includes("(-403)") || trimmed.includes("-10403")))
  ) {
    return "付费课程视频，无法下载";
  }
  if (
    trimmed.includes("B 站大会员专享")
    || (lowerUrl.includes("/bangumi/")
      && (trimmed.includes("访问权限不足") || trimmed.includes("(-403)") || trimmed.includes("-10403")))
  ) {
    return "大会员或地区受限，无法下载";
  }
  if (
    trimmed.includes("YouTube 频道会员专享内容")
    || lower.includes("members-only")
    || lower.includes("join this channel")
  ) {
    return "频道会员专享，无法下载";
  }
  if (trimmed.includes("YouTube 付费专享内容")) {
    return "付费专享视频，无法下载";
  }
  return trimmed;
}

export function progressText(taskItem: DownloadTask) {
  if (taskItem.status === "idle") return "等待下载";
  if (taskItem.status === "finished") return "下载完成";
  if (taskItem.status === "paused") return "任务已暂停";
  if (taskItem.status === "cancelled") return "任务已取消";
  if (taskItem.status === "failed") {
    return formatCompactFailedCardMessage(taskItem.lastMessage, taskItem.url);
  }
  if (isTaskParsing(taskItem)) {
    return "解析中";
  }
  if (
    taskItem.lastMessage?.startsWith(FFMPEG_PROGRESS_LABEL_PREFIX)
    || ((taskItem.lastMessage?.startsWith("正在下载视频 ")
      || taskItem.lastMessage?.startsWith("正在下载音频 "))
      && taskItem.lastMessage.includes("%"))
    || taskItem.lastMessage?.startsWith("精准剪辑")
    || taskItem.lastMessage?.startsWith("极速剪辑")
    || taskItem.lastMessage?.startsWith("正在分析编码")
    || taskItem.lastMessage?.startsWith("音频转换")
    || taskItem.lastMessage?.startsWith("音频转码")
    || taskItem.lastMessage?.startsWith("音频收尾")
  ) {
    return taskItem.lastMessage;
  }
  return `${taskItem.progress.toFixed(1)}%`;
}

const ZH_DATE_TIME_FORMATTER = new Intl.DateTimeFormat("zh-CN", {
  year: "numeric",
  month: "2-digit",
  day: "2-digit",
  hour: "2-digit",
  minute: "2-digit",
  second: "2-digit"
});

/**
 * 将 Unix 时间戳（秒）格式化为中文日期时间字符串。
 * 使用 zh-CN 区域设置，输出格式为 YYYY/MM/DD HH:mm:ss。
 *
 * @param value - Unix 时间戳（秒），若为空或无效则返回 "-"
 * @returns 格式化后的日期时间字符串，如"2024/01/15 14:30:00"；输入无效时返回 "-"
 */
export function formatTime(value?: string) {
  if (!value) return "-";
  const seconds = Number(value);
  if (Number.isNaN(seconds)) return value;

  return ZH_DATE_TIME_FORMATTER.format(new Date(seconds * 1000));
}

/**
 * 将字节数格式化为人类可读的大小字符串。
 * 自动选择合适的单位（B、KB、MB、GB、TB），并根据数值大小决定小数位数。
 *
 * @param value - 字节数，若为空、0 或负数则返回 "-"
 * @returns 格式化后的大小字符串，如"1.5 GB"、"256 KB"
 */
export function formatBytes(value?: number) {
  if (!value || value <= 0) return "-";
  const units = ["B", "KB", "MB", "GB", "TB"];
  let size = value;
  let unitIndex = 0;

  while (size >= 1024 && unitIndex < units.length - 1) {
    size /= 1024;
    unitIndex += 1;
  }

  const digits = size >= 100 || unitIndex === 0 ? 0 : size >= 10 ? 1 : 2;
  return `${size.toFixed(digits)} ${units[unitIndex]}`;
}

/**
 * 将秒数格式化为时长字符串。
 * 超过 1 小时时格式为 HH:MM:SS，否则为 MM:SS。各部分左侧补零。
 *
 * @param value - 时长秒数，若为 undefined 则返回 "-"
 * @returns 格式化后的时长字符串，如"01:23:45"或"05:30"
 */
export function formatDuration(value?: number) {
  if (value == null || !Number.isFinite(value)) return "-";
  const totalSeconds = Math.max(0, Math.floor(value));
  const hours = Math.floor(totalSeconds / 3600);
  const minutes = Math.floor((totalSeconds % 3600) / 60);
  const seconds = totalSeconds % 60;

  return hours > 0
    ? [hours, minutes, seconds].map((part) => String(part).padStart(2, "0")).join(":")
    : [minutes, seconds].map((part) => String(part).padStart(2, "0")).join(":");
}

/**
 * 将已用时间（秒）格式化为 `MM:SS` 时长字符串（分钟数超过 60 时继续累加显示）。
 * 专用于展示任务已耗时间。
 *
 * @param value - 已用秒数，若为 undefined 则返回 "-"
 * @returns 格式化后的时长字符串
 */
export function formatElapsedDuration(value?: number) {
  if (value == null || !Number.isFinite(value)) return "-";
  const totalSeconds = Math.max(0, Math.floor(value));
  const totalMinutes = Math.floor(totalSeconds / 60);
  const seconds = totalSeconds % 60;
  return `${String(totalMinutes).padStart(2, "0")}:${String(seconds).padStart(2, "0")}`;
}

/**
 * 规范化缩略图 URL，确保返回可用的 HTTPS 地址。
 * 处理三种情况：以 "//" 开头的协议相对 URL 补上 "https:"；
 * 以 "http://" 开头的 URL 替换为 "https://"；其他情况原样返回。
 *
 * @param value - 原始缩略图 URL，若为空则返回空字符串
 * @returns 规范化后的 HTTPS 缩略图 URL
 */
export function normalizeThumbnailUrl(value?: string) {
  if (!value) return "";
  if (value.startsWith("//")) {
    return `https:${value}`;
  }
  if (value.startsWith("http://")) {
    return `https://${value.slice("http://".length)}`;
  }
  return value;
}
