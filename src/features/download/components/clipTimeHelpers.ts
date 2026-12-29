/**
 * 解析时间片输入字符串，支持：
 * - 纯秒数（如 "90"、"12.5"）
 * - MM:SS / MM:SS.mmm（如 "01:30"、"01:30.5"）
 * - HH:MM:SS / HH:MM:SS.mmm（如 "01:02:03"、"00:01:23.450"）
 */
export function parseClipTimeInput(raw: string): number | null {
  const trimmed = raw.trim().replace(/：/g, ":");
  if (!trimmed) {
    return null;
  }

  const parts = trimmed.split(":");
  if (parts.length === 1) {
    if (!/^\d+(\.\d+)?$/.test(parts[0])) {
      return null;
    }
    const seconds = Number(parts[0]);
    return Number.isFinite(seconds) && seconds >= 0 ? seconds : null;
  }

  if (parts.length === 2) {
    if (!/^\d+$/.test(parts[0]) || !/^\d+(\.\d+)?$/.test(parts[1])) {
      return null;
    }
    const minutes = Number(parts[0]);
    const seconds = Number(parts[1]);
    if (!Number.isFinite(minutes) || !Number.isFinite(seconds) || seconds >= 60) {
      return null;
    }
    return minutes * 60 + seconds;
  }

  if (parts.length === 3) {
    if (!/^\d+$/.test(parts[0]) || !/^\d+$/.test(parts[1]) || !/^\d+(\.\d+)?$/.test(parts[2])) {
      return null;
    }
    const hours = Number(parts[0]);
    const minutes = Number(parts[1]);
    const seconds = Number(parts[2]);
    if (!Number.isFinite(hours) || !Number.isFinite(minutes) || !Number.isFinite(seconds) || minutes >= 60 || seconds >= 60) {
      return null;
    }
    return hours * 3600 + minutes * 60 + seconds;
  }

  return null;
}

/**
 * 将秒数格式化为适合输入框与摘要展示的时间文本（HH:MM:SS 或 MM:SS，带小数时保留毫秒并去掉多余尾零）。
 */
export function formatClipTimeDisplay(seconds?: number | null, forceHours = false): string {
  if (seconds === undefined || seconds === null || !Number.isFinite(seconds) || seconds < 0) {
    return "";
  }
  const totalMs = Math.round(seconds * 1000);
  const ms = totalMs % 1000;
  const totalSecs = Math.floor(totalMs / 1000);
  const hours = Math.floor(totalSecs / 3600);
  const minutes = Math.floor((totalSecs % 3600) / 60);
  const secs = totalSecs % 60;

  const base = hours > 0 || forceHours
    ? `${String(hours).padStart(2, "0")}:${String(minutes).padStart(2, "0")}:${String(secs).padStart(2, "0")}`
    : `${String(minutes).padStart(2, "0")}:${String(secs).padStart(2, "0")}`;

  if (ms === 0) {
    return base;
  }
  const msText = String(ms).padStart(3, "0").replace(/0+$/, "");
  return `${base}.${msText}`;
}

/**
 * 校验起止时间片是否合法，合法返回 null，非法返回中文错误提示。
 */
export function validateClipRange(
  startSeconds: number | null,
  endSeconds: number | null,
  totalDuration?: number
): string | null {
  if (startSeconds === null) {
    return "请输入有效的开始时间（格式如 00:10 或 00:01:20.5）";
  }
  if (endSeconds === null) {
    return "请输入有效的结束时间（格式如 01:30 或 00:02:45）";
  }
  if (startSeconds < 0) {
    return "开始时间不能小于 0";
  }
  if (endSeconds <= startSeconds) {
    return "结束时间必须大于开始时间";
  }
  if (totalDuration && totalDuration > 0 && startSeconds >= totalDuration) {
    return `开始时间不能超过视频总时长 (${formatClipTimeDisplay(totalDuration)})`;
  }
  if (totalDuration && totalDuration > 0 && endSeconds > totalDuration + 0.5) {
    return `结束时间不能超过视频总时长 (${formatClipTimeDisplay(totalDuration)})`;
  }
  return null;
}
