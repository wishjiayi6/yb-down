export interface ClipboardHistoryItem {
  text: string;
  recordedAt: number;
}

export type ClipboardRecordMode = "all" | "bilibili" | "youtube" | "none";

const CLIPBOARD_HISTORY_LIMIT = 200;
const INTERNAL_COPY_SUPPRESS_TTL_MS = 3500;
const clipboardHistoryStore = (
  globalThis as typeof globalThis & {
    __videoDownloaderClipboardHistory__?: ClipboardHistoryItem[];
    __videoDownloaderInternalCopy__?: { text: string; expiresAt: number } | null;
  }
);

/** 标记刚刚由应用内部触发的剪贴板写入，避免立即触发“自动读取剪贴板链接”循环解析。 */
export function markInternalClipboardCopy(text: string) {
  const normalized = text.trim();
  if (!normalized) {
    return;
  }
  clipboardHistoryStore.__videoDownloaderInternalCopy__ = {
    text: normalized,
    expiresAt: Date.now() + INTERNAL_COPY_SUPPRESS_TTL_MS
  };
}

/** 若传入文本匹配最近的内部复制标记则消费并返回 true。 */
export function consumeInternalClipboardCopy(text: string) {
  const normalized = text.trim();
  const marker = clipboardHistoryStore.__videoDownloaderInternalCopy__;
  if (!marker) {
    return false;
  }
  if (Date.now() > marker.expiresAt) {
    clipboardHistoryStore.__videoDownloaderInternalCopy__ = null;
    return false;
  }
  if (marker.text === normalized) {
    clipboardHistoryStore.__videoDownloaderInternalCopy__ = null;
    return true;
  }
  return false;
}

function historyStore() {
  if (!Array.isArray(clipboardHistoryStore.__videoDownloaderClipboardHistory__)) {
    clipboardHistoryStore.__videoDownloaderClipboardHistory__ = [];
  }
  return clipboardHistoryStore.__videoDownloaderClipboardHistory__;
}

export function shouldRecordClipboardHistory(text: string, mode: ClipboardRecordMode) {
  const normalized = text.trim().toLowerCase();
  if (!normalized || mode === "none") {
    return false;
  }
  if (mode === "all") {
    return true;
  }
  if (mode === "bilibili") {
    return normalized.includes("bilibili.com") || normalized.includes("b23.tv");
  }
  return normalized.includes("youtube.com") || normalized.includes("youtu.be");
}

export function recordClipboardHistory(text: string) {
  const normalized = text.trim();
  if (!normalized) {
    return;
  }

  const nextItem: ClipboardHistoryItem = {
    text: normalized,
    recordedAt: Date.now()
  };
  const current = historyStore().filter((item) => item.text !== normalized);
  current.unshift(nextItem);
  clipboardHistoryStore.__videoDownloaderClipboardHistory__ = current.slice(0, CLIPBOARD_HISTORY_LIMIT);
}

export function listClipboardHistory() {
  return [...historyStore()];
}

export function removeClipboardHistory(text: string) {
  const normalized = text.trim();
  if (!normalized) {
    return;
  }

  clipboardHistoryStore.__videoDownloaderClipboardHistory__ = historyStore().filter(
    (item) => item.text !== normalized
  );
}

export function clearAllClipboardHistory() {
  clipboardHistoryStore.__videoDownloaderClipboardHistory__ = [];
}
