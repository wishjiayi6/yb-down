import type {
  DownloadTask,
  ProgressPayload
} from "../types";
import { isBilibiliSourceUrl, isYoutubeSourceUrl } from "../utils/sourceUrls";

export const INTERNAL_FFMPEG_PROGRESS_PREFIX = "__FFMPEG_MERGE_PROGRESS__:";
export const DISPLAY_FFMPEG_PROGRESS_PREFIX = "FFmpeg ";

export function downloadTaskPlatformLabel(task: Pick<DownloadTask, "url" | "mediaMode">) {
  const mediaLabel = task.mediaMode === "audio"
    ? "音频"
    : task.mediaMode === "video"
      ? "视频"
      : "音视频";

  if (isYoutubeSourceUrl(task.url)) {
    return `Youtube${mediaLabel}`;
  }
  if (isBilibiliSourceUrl(task.url)) {
    return `B站${mediaLabel}`;
  }
  return mediaLabel;
}

export function isRetryProgressMessage(message?: string) {
  const normalized = message?.trim();
  return Boolean(normalized && normalized.includes("正在重试"));
}

export function summarizeProgressPayload(payload: ProgressPayload, normalizedMessage?: string) {
  return [
    `id=${payload.id}`,
    `status=${payload.status || "-"}`,
    `progress=${payload.progress ?? "-"}`,
    `speed=${payload.speed || "-"}`,
    `eta=${payload.eta || "-"}`,
    `message=${normalizedMessage || "-"}`
  ].join(" ");
}

export function normalizeProgressMessageValue(message?: string) {
  if (!message) return message;
  const normalized = message.startsWith(INTERNAL_FFMPEG_PROGRESS_PREFIX)
    ? message.slice(INTERNAL_FFMPEG_PROGRESS_PREFIX.length)
    : message;
  const quotedYoutubeStage = normalized.match(/^\[youtube\]\s+[^:]+:\s+(.+)$/i);
  const stageText = quotedYoutubeStage?.[1] ?? normalized;

  if (
    stageText.includes("[pot:bgutil:http]")
    || stageText.includes("Error reaching GET http://127.0.0.1:4416/ping")
    || stageText.includes("TransportError")
    || stageText.includes("Please make sure that the server is reachable at http://127.0.0.1:4416")
  ) {
    return "正在检查 PO Token";
  }
  if (stageText.includes("Solving JS challenges using")) {
    return "正在处理脚本验证";
  }

  if (stageText.includes("Downloading webpage")) {
    return "正在获取页面";
  }
  if (stageText.includes("Downloading") && stageText.includes("JSON")) {
    return "正在获取数据";
  }
  if (/\bsleep/i.test(stageText)) {
    return "正在等待";
  }
  if (stageText.includes("Downloading")) {
    return "正在下载中";
  }
  if (stageText.includes("Extracting")) {
    return "正在解析";
  }
  if (stageText.includes("Merging")) {
    return "正在合并";
  }
  if (stageText.includes("Destination")) {
    return "正在写入文件";
  }

  return quotedYoutubeStage ? "处理中" : normalized;
}

/**
 * 解析 ETA 文本为秒数。
 */
export function parseEtaToSeconds(value?: string) {
  if (!value) return undefined;

  const normalized = value.trim();
  if (!normalized) return undefined;

  const parts = normalized.split(":").map((part) => part.trim());
  if (parts.length === 2) {
    const left = Number(parts[0]);
    const right = parts[1];
    if (Number.isFinite(left)) {
      if (/^\d{1,2}$/.test(right)) {
        return left * 60 + Number(right);
      }
      if (/^\d{3,}$/.test(right)) {
        return Math.round(Number(`${left}.${right}`));
      }
      if (/^\d{1,2}\.\d+$/.test(right)) {
        return left * 60 + Math.round(Number(right));
      }
    }
  }
  if (parts.length === 3) {
    const hours = Number(parts[0]);
    const minutes = Number(parts[1]);
    const seconds = Number(parts[2]);
    if (
      Number.isFinite(hours)
      && Number.isFinite(minutes)
      && Number.isFinite(seconds)
    ) {
      return hours * 3600 + minutes * 60 + Math.round(seconds);
    }
  }

  const secondsMatch = normalized.match(/^(\d+(?:\.\d+)?)\s*s(?:ec(?:onds?)?)?$/i);
  if (secondsMatch) {
    return Math.round(Number(secondsMatch[1]));
  }

  const plainNumberMatch = normalized.match(/^\d+(?:\.\d+)?$/);
  if (plainNumberMatch) {
    return Math.round(Number(normalized));
  }

  return undefined;
}

/**
 * 将剩余秒数格式化为 ETA 文本。
 */
export function formatEtaFromSeconds(totalSeconds: number, template?: string) {
  const normalized = Math.max(0, Math.floor(totalSeconds));
  const hours = Math.floor(normalized / 3600);
  const minutes = Math.floor((normalized % 3600) / 60);
  const seconds = normalized % 60;

  if (hours > 0 || template?.split(":").length === 3) {
    return `${String(hours).padStart(2, "0")}:${String(minutes).padStart(2, "0")}:${String(seconds).padStart(2, "0")}`;
  }

  return `${String(minutes).padStart(2, "0")}:${String(seconds).padStart(2, "0")}`;
}

/**
 * 维护最近 5 次 ETA 采样窗口。
 */
export function buildEtaSamples(
  existingSamples: number[] | undefined,
  incomingEtaSeconds: number | undefined
) {
  if (incomingEtaSeconds === undefined) {
    return existingSamples;
  }

  const nextSamples = [...(existingSamples ?? []), incomingEtaSeconds];
  return nextSamples.slice(-5);
}

/**
 * 根据多个 ETA 样本估算更保守的剩余时间。
 */
export function conservativeEtaFromSamples(
  samples: number[] | undefined,
  fallbackEtaSeconds: number
) {
  if (!samples?.length) {
    return fallbackEtaSeconds;
  }

  const sorted = [...samples].sort((a, b) => a - b);
  const upperHalf = sorted.slice(Math.floor((sorted.length - 1) / 2));
  const average = upperHalf.reduce((sum, value) => sum + value, 0) / upperHalf.length;
  return Math.max(fallbackEtaSeconds, Math.round(average));
}

/**
 * 平滑处理 ETA 文本，减少进度波动造成的跳变。
 */
export function stabilizeEta(
  incomingEta?: string,
  currentEta?: string,
  currentEtaUpdatedAt?: number,
  currentElapsedSeconds?: number,
  nextElapsedSeconds?: number,
  totalBytes?: number,
  existingSamples?: number[]
) {
  if (!incomingEta) return currentEta;

  const incomingEtaSeconds = parseEtaToSeconds(incomingEta);
  const currentEtaSeconds = parseEtaToSeconds(currentEta);
  if (incomingEtaSeconds === undefined) {
    return currentEta;
  }
  if (currentEtaSeconds === undefined) {
    return incomingEta;
  }

  const currentEtaAgeSeconds = currentEtaUpdatedAt === undefined
    ? 0
    : Math.max(0, Math.floor((Date.now() - currentEtaUpdatedAt) / 1000));
  const currentDisplayedEtaSeconds = Math.max(0, currentEtaSeconds - currentEtaAgeSeconds);
  const elapsedDelta = Math.max(
    0,
    Math.floor((nextElapsedSeconds ?? currentElapsedSeconds ?? 0) - (currentElapsedSeconds ?? 0))
  );
  const isLargeFile = (totalBytes ?? 0) >= 1024 * 1024 * 1024;
  const sampledIncomingEtaSeconds = isLargeFile
    ? conservativeEtaFromSamples(
        buildEtaSamples(existingSamples, incomingEtaSeconds),
        incomingEtaSeconds
      )
    : incomingEtaSeconds;

  if (elapsedDelta <= 0) {
    if (sampledIncomingEtaSeconds <= currentDisplayedEtaSeconds) {
      return formatEtaFromSeconds(sampledIncomingEtaSeconds, currentEta ?? incomingEta);
    }
    if (!isLargeFile) {
      return formatEtaFromSeconds(currentDisplayedEtaSeconds, currentEta ?? incomingEta);
    }
    const sameSecondSlack = Math.min(12, Math.max(3, Math.ceil(currentDisplayedEtaSeconds * 0.08)));
    const adjustedEtaSeconds = Math.min(sampledIncomingEtaSeconds, currentDisplayedEtaSeconds + sameSecondSlack);
    return formatEtaFromSeconds(adjustedEtaSeconds, currentEta ?? incomingEta);
  }

  if (sampledIncomingEtaSeconds <= currentDisplayedEtaSeconds) {
    return formatEtaFromSeconds(sampledIncomingEtaSeconds, currentEta ?? incomingEta);
  }

  const upwardSlack = isLargeFile
    ? Math.min(20, Math.max(4, elapsedDelta * 3, Math.ceil(currentDisplayedEtaSeconds * 0.12)))
    : Math.min(3, elapsedDelta + 1);
  const limitedRiseEtaSeconds = Math.min(sampledIncomingEtaSeconds, currentDisplayedEtaSeconds + upwardSlack);
  return formatEtaFromSeconds(limitedRiseEtaSeconds, currentEta ?? incomingEta);
}

/**
 * 解析速度文本为字节/秒。
 */
export function parseSpeedToBytesPerSecond(speed?: string) {
  if (!speed) return undefined;

  const normalized = speed.trim().replace(/\s+/g, "");
  const matched = normalized.match(/^([\d.]+)([a-zA-Z]+)(?:\/s|ps)?$/i);
  if (!matched) return undefined;

  const value = Number(matched[1]);
  if (!Number.isFinite(value) || value <= 0) return undefined;

  const unit = matched[2].toUpperCase();
  const multipliers: Record<string, number> = {
    B: 1,
    KB: 1000,
    KIB: 1024,
    MB: 1000 ** 2,
    MIB: 1024 ** 2,
    GB: 1000 ** 3,
    GIB: 1024 ** 3,
    TB: 1000 ** 4,
    TIB: 1024 ** 4
  };
  const multiplier = multipliers[unit];
  if (!multiplier) return undefined;

  return value * multiplier;
}

/**
 * 返回当前任务记录中的峰值速度文本。
 */
export function maxSpeedValue(current?: string, incoming?: string) {
  const currentBytes = parseSpeedToBytesPerSecond(current);
  const incomingBytes = parseSpeedToBytesPerSecond(incoming);

  if (incomingBytes === undefined) return current;
  if (currentBytes === undefined || incomingBytes > currentBytes) return incoming;
  return current;
}

/**
 * 格式化平均速度文本。
 */
export function formatAverageSpeedValue(bytes?: number, elapsedSeconds?: number) {
  if (!bytes || bytes <= 0 || !elapsedSeconds || elapsedSeconds <= 0) {
    return undefined;
  }

  const bytesPerSecond = bytes / elapsedSeconds;
  if (!Number.isFinite(bytesPerSecond) || bytesPerSecond <= 0) {
    return undefined;
  }

  const units = ["B/s", "KB/s", "MB/s", "GB/s", "TB/s"];
  let value = bytesPerSecond;
  let unitIndex = 0;

  while (value >= 1024 && unitIndex < units.length - 1) {
    value /= 1024;
    unitIndex += 1;
  }

  const digits = value >= 100 || unitIndex === 0 ? 0 : value >= 10 ? 1 : 2;
  return `${value.toFixed(digits)}${units[unitIndex]}`;
}

export function isRuntimeSpeedLimitRestartMessage(message?: string) {
  const normalized = message?.trim() ?? "";
  return normalized === "正在应用新的限速设置";
}

export function isExplicitResumeStatusTransition(status?: string, message?: string) {
  const normalizedMessage = normalizeProgressMessageValue(message)?.trim();
  return status === "running" && (
    normalizedMessage === "Resuming"
    || normalizedMessage === "Downloading"
    || normalizedMessage === "Queued"
    || normalizedMessage === "正在断点续传"
    || isRuntimeSpeedLimitRestartMessage(normalizedMessage)
  );
}

export function shouldResumeElapsedLocally(status?: string, message?: string) {
  const normalizedMessage = normalizeProgressMessageValue(message)?.trim();
  return status === "running" && (
    isRuntimeSpeedLimitRestartMessage(normalizedMessage)
    || normalizedMessage === "正在继续剪辑..."
  );
}

/**
 * 规范化运行开始时间戳，过滤异常值。
 */
export function sanitizeRunningStartedAt(value?: number) {
  if (value === undefined || value === null) return undefined;
  if (!Number.isFinite(value)) return undefined;
  const normalized = Math.floor(value);
  const nowSeconds = Math.floor(Date.now() / 1000);
  if (normalized <= 1) return undefined;
  if (normalized > nowSeconds + 300) return undefined;
  if (normalized < nowSeconds - 30 * 86400) return undefined;
  return normalized;
}

/**
 * 规范化耗时秒数字段，过滤异常值。
 */
export function sanitizeElapsedSecondsValue(value?: number) {
  if (value === undefined || value === null) return undefined;
  if (!Number.isFinite(value)) return undefined;
  const normalized = Math.max(0, Math.floor(value));
  const nowSeconds = Math.floor(Date.now() / 1000);
  if (normalized >= nowSeconds - 86400 && normalized <= nowSeconds + 86400) {
    return undefined;
  }
  if (normalized > 30 * 86400) {
    return undefined;
  }
  return normalized;
}

/**
 * 计算前端本地推导出的运行耗时秒数。
 */
export function computeLocalRunningElapsedSeconds(taskItem?: DownloadTask) {
  if (!taskItem || taskItem.status !== "running") {
    return undefined;
  }

  const startedAt = sanitizeRunningStartedAt(taskItem.startedAt);
  const elapsedSeconds = sanitizeElapsedSecondsValue(taskItem.elapsedSeconds) ?? 0;
  if (startedAt === undefined) {
    return elapsedSeconds > 0 ? elapsedSeconds : undefined;
  }

  const nowSeconds = Math.floor(Date.now() / 1000);
  return Math.max(elapsedSeconds, elapsedSeconds + Math.max(0, nowSeconds - startedAt));
}
