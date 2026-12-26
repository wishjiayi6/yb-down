import type { Ref } from "vue";
import { appendDailyLog } from "../../../shared/tauri/filesystem";
import type {
  ContextMenuState,
  LogEntry,
  LogType,
  ParseTaskItem,
  ProgressSection,
  ViewTab
} from "../types";
import { MAX_LOG_LINES } from "../constants";

interface UseDownloaderUiActionsOptions {
  currentTab: Ref<ViewTab>;
  logs: Ref<LogEntry[]>;
  logPrintingEnabled: Ref<boolean>;
  progressSection: Ref<ProgressSection>;
  contextMenu: Ref<ContextMenuState>;
  parseTasks: Ref<ParseTaskItem[]>;
}

interface AppendLogOptions {
  rawLine?: string;
  iconSrc?: string;
  iconAlt?: string;
}

const operationLogKeywords = [
  "cookie",
  "cookies",
  "登录",
  "登出",
  "认证",
  "auth",
  "sms",
  "二维码",
  "qrcode",
  "qr",
  "webview",
  "浏览器",
  "导入",
  "导出",
  "同步 youtube",
  "同步 cookie",
  "验证"
];

const downloadLogKeywords = [
  "下载",
  "yt-dlp",
  "ffmpeg",
  "progress",
  "fragment",
  "merge",
  "destination",
  "queue",
  "resume",
  "pause",
  "speed",
  "eta",
  "文件",
  "任务"
];

/**
 * 推断logtype。
 */
function inferLogType(message: string): LogType {
  const normalized = message.trim().toLowerCase();

  if (operationLogKeywords.some((keyword) => normalized.includes(keyword))) {
    return "operation";
  }

  if (downloadLogKeywords.some((keyword) => normalized.includes(keyword))) {
    return "download";
  }

  return "operation";
}

/** 封装日志、右键菜单和标签切换等界面操作。 */
export function useDownloaderUiActions(options: UseDownloaderUiActionsOptions) {
  const {
    currentTab,
    logs,
    logPrintingEnabled,
    progressSection,
    contextMenu,
    parseTasks
  } = options;

  /** 追加一条可展示的日志，并限制日志数量。 */
  function appendLog(line: string, options?: AppendLogOptions) {
    if (!logPrintingEnabled.value) {
      return;
    }
    const normalized = line.trim();
    const rawNormalized = options?.rawLine?.trim() || normalized;
    if (!normalized || /^\?+$/.test(normalized) || logs.value[0]?.message === normalized) {
      return;
    }
    const now = new Date();
    const timestamp = [now.getHours(), now.getMinutes(), now.getSeconds()]
      .map((part) => String(part).padStart(2, "0"))
      .join(":");
    logs.value = [
      {
        message: normalized,
        rawMessage: rawNormalized,
        timestamp,
        iconSrc: options?.iconSrc,
        iconAlt: options?.iconAlt,
        type: inferLogType(normalized)
      },
      ...logs.value
    ].slice(0, MAX_LOG_LINES);
    void appendDailyLog(rawNormalized).catch(() => {
      // Ignore persistence failures to avoid recursive log writes.
    });
  }

  /** 清空当前日志列表。 */
  function clearLogs() {
    logs.value = [];
  }

  /** 隐藏任务右键菜单。 */
  function hideContextMenu() {
    contextMenu.value.visible = false;
  }

  /** 切换页面标签，并在任务页同步默认分区。 */
  function switchTab(tab: ViewTab) {
    currentTab.value = tab;
    if (tab === "progress") {
      progressSection.value = parseTasks.value.length > 0 ? "parsing" : "downloading";
    }
  }

  return {
    appendLog,
    clearLogs,
    hideContextMenu,
    switchTab
  };
}
