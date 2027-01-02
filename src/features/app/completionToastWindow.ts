import { emitTo } from "../../shared/tauri/events";
import { isMacOS } from "../../shared/platform";
import {
  currentMonitor,
  getCurrentWindow,
  PhysicalPosition,
  primaryMonitor,
  WebviewWindow
} from "../../shared/tauri/window";
import type { DownloadTask } from "../downloader/types";

export const COMPLETION_TOAST_WINDOW_LABEL = "completion-toast-main";
export const COMPLETION_TOAST_UPDATE_EVENT = "completion-toast-update";
export const COMPLETION_TOAST_STORAGE_KEY = "video_downloader.completion_toast_payload";

export type CompletionToastKind = "single" | "all" | "failed";

export interface CompletionToastThemeTokens {
  cardBg?: string;
  cardBorder?: string;
  headingText?: string;
  softText?: string;
  mutedText?: string;
  secondaryBg?: string;
  secondaryText?: string;
  secondaryBorder?: string;
  primaryBg?: string;
  primaryText?: string;
  chipBg?: string;
  chipText?: string;
  chipBorder?: string;
  progressBg?: string;
}

export interface CompletionToastPayload {
  id: number;
  kind: CompletionToastKind;
  heading: string;
  fileName: string;
  detailLine: string;
  outputDir: string;
  task?: DownloadTask;
  themeMode: "light" | "dark";
  themeTokens?: CompletionToastThemeTokens;
}

// 卡片主体 384x176，外层预留透明边距（左右各 14px，上 10px / 下 18px）防止圆角阴影被窗口边界裁切
const TOAST_WIDTH = 412;
const TOAST_HEIGHT = 204;
const TOAST_MARGIN = 6;

let lastToastPayloadId = 0;
let creatingToastWindowPromise: Promise<WebviewWindow> | null = null;

function nextToastPayloadId(): number {
  const now = Date.now();
  lastToastPayloadId = now > lastToastPayloadId ? now : lastToastPayloadId + 1;
  return lastToastPayloadId;
}

function resolveCurrentThemeMode(): "light" | "dark" {
  try {
    const scheme = getComputedStyle(document.documentElement).colorScheme;
    if (scheme.includes("light") && !scheme.includes("dark")) {
      return "light";
    }
    if (document.documentElement.dataset.themeBackground === "light") {
      return "light";
    }
  } catch {
    // 忽略读取异常
  }
  return "dark";
}

function readThemeCssVar(styles: CSSStyleDeclaration, name: string): string | undefined {
  const val = styles.getPropertyValue(name).trim();
  return val || undefined;
}

function captureCurrentThemeTokens(): CompletionToastThemeTokens | undefined {
  try {
    const styles = getComputedStyle(document.documentElement);
    return {
      cardBg: readThemeCssVar(styles, "--panel-card-bg") || readThemeCssVar(styles, "--panel-bg"),
      cardBorder: readThemeCssVar(styles, "--panel-border"),
      headingText: readThemeCssVar(styles, "--heading-text"),
      softText: readThemeCssVar(styles, "--soft-text"),
      mutedText: readThemeCssVar(styles, "--muted-text"),
      secondaryBg: readThemeCssVar(styles, "--ghost-btn-bg"),
      secondaryText: readThemeCssVar(styles, "--ghost-btn-text"),
      secondaryBorder: readThemeCssVar(styles, "--ghost-btn-border"),
      primaryBg: readThemeCssVar(styles, "--search-icon-bg"),
      primaryText: readThemeCssVar(styles, "--search-icon-text"),
      chipBg: readThemeCssVar(styles, "--task-chip-bg"),
      chipText: readThemeCssVar(styles, "--task-chip-text"),
      chipBorder: readThemeCssVar(styles, "--task-chip-border"),
      progressBg: readThemeCssVar(styles, "--parse-progress-fill-bg")
    };
  } catch {
    return undefined;
  }
}

async function resolveToastPosition() {
  const mac = isMacOS();
  try {
    const monitor = (await currentMonitor()) ?? (await primaryMonitor());
    if (monitor) {
      const scale = monitor.scaleFactor || 1;
      const workArea = monitor.workArea ?? {
        position: monitor.position,
        size: monitor.size
      };
      const physicalWidth = Math.round(TOAST_WIDTH * scale);
      const physicalHeight = Math.round(TOAST_HEIGHT * scale);
      const physicalMargin = Math.round(TOAST_MARGIN * scale);
      const x = workArea.position.x + Math.max(0, workArea.size.width - physicalWidth - physicalMargin);
      const y = mac
        ? workArea.position.y + physicalMargin
        : workArea.position.y + Math.max(0, workArea.size.height - physicalHeight - physicalMargin);
      return new PhysicalPosition(x, y).toLogical(scale);
    }
  } catch {
    // 回退到主窗口边缘附近
  }

  const appWindow = getCurrentWindow();
  const [outerPosition, outerSize, scaleFactor] = await Promise.all([
    appWindow.outerPosition(),
    appWindow.outerSize(),
    appWindow.scaleFactor()
  ]);
  const x = outerPosition.x + Math.max(0, outerSize.width - Math.round((TOAST_WIDTH + TOAST_MARGIN) * scaleFactor));
  const y = mac
    ? outerPosition.y + Math.round(TOAST_MARGIN * scaleFactor)
    : outerPosition.y + Math.max(0, outerSize.height - Math.round((TOAST_HEIGHT + TOAST_MARGIN) * scaleFactor));
  return new PhysicalPosition(x, y).toLogical(scaleFactor);
}

/**
 * 在桌面右下角弹出仿 Ghost Downloader 风格的下载完成/失败悬浮提示窗。
 */
export async function showCompletionToastWindow(
  input: Omit<CompletionToastPayload, "id" | "themeMode" | "themeTokens">
) {
  const payload: CompletionToastPayload = {
    ...input,
    id: nextToastPayloadId(),
    themeMode: resolveCurrentThemeMode(),
    themeTokens: captureCurrentThemeTokens()
  };

  try {
    window.localStorage.setItem(COMPLETION_TOAST_STORAGE_KEY, JSON.stringify(payload));
  } catch {
    // 忽略本地存储写入异常
  }

  if (creatingToastWindowPromise) {
    try {
      const created = await creatingToastWindowPromise;
      await emitTo(COMPLETION_TOAST_WINDOW_LABEL, COMPLETION_TOAST_UPDATE_EVENT, payload);
      return created;
    } catch {
      // 上一次创建失败时继续尝试新建
    }
  }

  const creation = (async () => {
    const existing = await WebviewWindow.getByLabel(COMPLETION_TOAST_WINDOW_LABEL);
    if (existing) {
      await emitTo(COMPLETION_TOAST_WINDOW_LABEL, COMPLETION_TOAST_UPDATE_EVENT, payload);
      return existing;
    }

    const pos = await resolveToastPosition();
    return new WebviewWindow(COMPLETION_TOAST_WINDOW_LABEL, {
      url: "/completion-toast.html",
      title: payload.heading,
      x: pos.x,
      y: pos.y,
      width: TOAST_WIDTH,
      height: TOAST_HEIGHT,
      resizable: false,
      decorations: false,
      transparent: true,
      shadow: false,
      focus: false,
      skipTaskbar: true,
      alwaysOnTop: true
    });
  })();

  creatingToastWindowPromise = creation;
  try {
    return await creation;
  } finally {
    if (creatingToastWindowPromise === creation) {
      creatingToastWindowPromise = null;
    }
  }
}
