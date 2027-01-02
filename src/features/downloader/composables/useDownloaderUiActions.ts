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
  type?: LogType;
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
  "验证",
  "已删除",
  "已清空",
  "清空记录",
  "清空列表",
  "删除本地文件",
  "已取消",
  "已暂停",
  "已恢复",
  "已切换",
  "自动关机",
  "系统通知",
  "网络检测",
  "提示音"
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
  "任务"
];

const downloadPrefixPattern = /^(?:b站|bilibili|youtube)(?:音视频|视频|音频)\s+/i;

/**
 * 推断logtype。
 */
function inferLogType(message: string, options?: AppendLogOptions): LogType {
  if (options?.type) {
    return options.type;
  }

  const normalized = message.trim().toLowerCase();

  // 带平台图标或以平台媒体前缀/下载结果结尾的日志一定是下载日志，避免视频标题含“浏览器/登录”等词误判为操作日志。
  if (
    options?.iconSrc
    || downloadPrefixPattern.test(normalized)
    || normalized.endsWith("下载成功")
    || normalized.endsWith("下载失败")
    || normalized.endsWith("下载完成")
  ) {
    return "download";
  }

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
        type: inferLogType(normalized, options)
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
