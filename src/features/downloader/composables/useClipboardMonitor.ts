import { listen, type UnlistenFn } from "../../../shared/tauri/events";
import { ref } from "vue";
import {
  consumeInternalClipboardCopy,
  recordClipboardHistory,
  shouldRecordClipboardHistory,
  type ClipboardRecordMode
} from "../../../shared/clipboardHistory";

const AUTO_CLIPBOARD_PARSING_STORAGE_KEY = "video_downloader.auto_clipboard_parsing_enabled";

function readAutoClipboardParsingEnabled() {
  try {
    return window.localStorage.getItem(AUTO_CLIPBOARD_PARSING_STORAGE_KEY) === "true";
  } catch {
    return false;
  }
}

interface UseClipboardMonitorOptions {
  readClipboardText: () => Promise<string>;
  extractSupportedClipboardUrl: (text: string) => string | null | undefined;
  getClipboardRecordMode: () => ClipboardRecordMode;
  onDetectedUrl: (url: string) => Promise<void> | void;
  onReadError: (message: string) => void;
}

const CLIPBOARD_MONITOR_INTERVAL_MS = 1500;
const CLIPBOARD_CHANGED_EVENT = "clipboard://changed";

/** 创建自动检测剪贴板链接的监控逻辑。 */
export function useClipboardMonitor(options: UseClipboardMonitorOptions) {
  const {
    readClipboardText,
    extractSupportedClipboardUrl,
    getClipboardRecordMode,
    onDetectedUrl,
    onReadError
  } = options;

  const autoClipboardParsingEnabled = ref(readAutoClipboardParsingEnabled());
  let clipboardMonitorTimer: number | null = null;
  let clipboardChangedUnlisten: UnlistenFn | null = null;
  let clipboardMonitorSession = 0;
  let clipboardMonitoringActive = false;
  let lastAutoParsedClipboard = "";
  let lastRecordedClipboard = "";
  let lastClipboardReadError = "";

  /** 返回当前是否需要实际启动剪贴板轮询。 */
  function shouldMonitorClipboard() {
    return autoClipboardParsingEnabled.value || getClipboardRecordMode() !== "none";
  }

  /** 停止当前的剪贴板轮询监控。 */
  function stopClipboardMonitoring() {
    clipboardMonitoringActive = false;
    clipboardMonitorSession += 1;
    clipboardChangedUnlisten?.();
    clipboardChangedUnlisten = null;
    if (clipboardMonitorTimer !== null) {
      window.clearInterval(clipboardMonitorTimer);
      clipboardMonitorTimer = null;
    }
  }

  /** 处理一段新的剪贴板文本，并在需要时记录历史或触发自动解析。 */
  async function processClipboardText(text: string, sessionId: number) {
    if (!clipboardMonitoringActive || sessionId !== clipboardMonitorSession) return;
    try {
      const url = extractSupportedClipboardUrl(text);
      if (!clipboardMonitoringActive || sessionId !== clipboardMonitorSession) return;

      const isInternalCopy = Boolean(url && consumeInternalClipboardCopy(url))
        || consumeInternalClipboardCopy(text);
      if (isInternalCopy) {
        if (url) {
          lastAutoParsedClipboard = url;
          lastRecordedClipboard = url;
        }
        lastClipboardReadError = "";
        return;
      }

      if (url && url !== lastRecordedClipboard && shouldRecordClipboardHistory(url, getClipboardRecordMode())) {
        recordClipboardHistory(url);
        lastRecordedClipboard = url;
      }

      if (!autoClipboardParsingEnabled.value) {
        lastClipboardReadError = "";
        return;
      }

      if (sessionId !== clipboardMonitorSession) return;
      lastClipboardReadError = "";

      if (!url || url === lastAutoParsedClipboard) {
        return;
      }

      lastAutoParsedClipboard = url;
      await onDetectedUrl(url);
    } catch (error) {
      if (!clipboardMonitoringActive || sessionId !== clipboardMonitorSession) return;
      if (!autoClipboardParsingEnabled.value) {
        return;
      }
      const message = String(error);
      if (message !== lastClipboardReadError) {
        onReadError(message);
        lastClipboardReadError = message;
      }
    }
  }

  /** 主动读取一次系统剪贴板并交给统一处理流程。 */
  async function readAndProcessClipboard(sessionId: number) {
    try {
      const clipboardText = await readClipboardText();
      await processClipboardText(clipboardText, sessionId);
    } catch (error) {
      if (!clipboardMonitoringActive || sessionId !== clipboardMonitorSession) {
        return;
      }
      const message = String(error);
      if (message !== lastClipboardReadError) {
        onReadError(message);
        lastClipboardReadError = message;
      }
    }
  }

  /** 在事件监听不可用时，退回低频轮询以保持功能可用。 */
  function startClipboardPollingFallback(sessionId: number) {
    if (!clipboardMonitoringActive || sessionId !== clipboardMonitorSession) {
      return;
    }

    if (clipboardMonitorTimer !== null) {
      window.clearInterval(clipboardMonitorTimer);
      clipboardMonitorTimer = null;
    }
    void readAndProcessClipboard(sessionId);
    clipboardMonitorTimer = window.setInterval(() => {
      void readAndProcessClipboard(sessionId);
    }, CLIPBOARD_MONITOR_INTERVAL_MS);
  }

  /** 开始后台剪贴板轮询，用于记录历史与可选自动解析。 */
  function startClipboardMonitoring() {
    if (clipboardMonitoringActive || !shouldMonitorClipboard()) {
      return;
    }

    clipboardMonitoringActive = true;
    clipboardMonitorSession += 1;
    const sessionId = clipboardMonitorSession;
    void readAndProcessClipboard(sessionId);
    void listen<string>(CLIPBOARD_CHANGED_EVENT, (event) => {
      void processClipboardText(event.payload ?? "", sessionId);
    }).then((unlisten) => {
      if (!clipboardMonitoringActive || sessionId !== clipboardMonitorSession) {
        unlisten();
        return;
      }
      clipboardChangedUnlisten = unlisten;
    }).catch(() => {
      startClipboardPollingFallback(sessionId);
    });
  }

  /** 根据当前设置同步剪贴板监控状态。 */
  function syncClipboardMonitoring() {
    if (shouldMonitorClipboard()) {
      startClipboardMonitoring();
      return;
    }

    stopClipboardMonitoring();
  }

  /** 开启或关闭自动读取剪贴板并触发解析。 */
  function setAutoClipboardParsingEnabled(value: boolean) {
    autoClipboardParsingEnabled.value = value;
    try {
      window.localStorage.setItem(
        AUTO_CLIPBOARD_PARSING_STORAGE_KEY,
        value ? "true" : "false"
      );
    } catch {
      // Ignore storage failures and keep in-memory state.
    }

    if (!value) {
      lastClipboardReadError = "";
      lastAutoParsedClipboard = "";
      syncClipboardMonitoring();
      return;
    }

    if (!clipboardMonitoringActive) {
      startClipboardMonitoring();
      return;
    }

    const sessionId = clipboardMonitorSession;
    void readAndProcessClipboard(sessionId);
  }

  return {
    autoClipboardParsingEnabled,
    startClipboardMonitoring,
    syncClipboardMonitoring,
    stopClipboardMonitoring,
    setAutoClipboardParsingEnabled
  };
}
