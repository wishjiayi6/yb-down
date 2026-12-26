import { emitTo } from "../../shared/tauri/events";
import { getCurrentWindow, PhysicalPosition, WebviewWindow } from "../../shared/tauri/window";
import type { DownloadDialogItem, DownloadDialogWindowState } from "../downloader/types";

export const DOWNLOAD_DIALOG_STATE_EVENT = "download-dialog-state";
export const DOWNLOAD_DIALOG_ACTION_EVENT = "download-dialog-action";
export const DOWNLOAD_DIALOG_READY_EVENT = "download-dialog-ready";

/** 生成下载设置子窗口的唯一标签。 */
export function downloadDialogWindowLabel(id: string) {
  return `download-dialog-${id.replace(/[^a-zA-Z0-9-/:_]/g, "_")}`;
}

/** 判断给定标签是否属于下载设置子窗口。 */
export function isDownloadDialogWindowLabel(label: string) {
  return label.startsWith("download-dialog-");
}

const DOWNLOAD_DIALOG_WIDTH = 860;
const DOWNLOAD_DIALOG_HEIGHT = 500;
const DOWNLOAD_DIALOG_MIN_WIDTH = 720;
const DOWNLOAD_DIALOG_MIN_HEIGHT = 500;

/** 计算下载设置子窗口相对主窗口的居中位置。 */
async function resolveDownloadDialogPosition() {
  const appWindow = getCurrentWindow();
  const [outerPosition, outerSize, scaleFactor] = await Promise.all([
    appWindow.outerPosition(),
    appWindow.outerSize(),
    appWindow.scaleFactor()
  ]);

  const dialogWidthPhysical = DOWNLOAD_DIALOG_WIDTH * scaleFactor;
  const dialogHeightPhysical = DOWNLOAD_DIALOG_HEIGHT * scaleFactor;
  const x = outerPosition.x + Math.max(0, Math.round((outerSize.width - dialogWidthPhysical) / 2));
  const y = outerPosition.y + Math.max(0, Math.round((outerSize.height - dialogHeightPhysical) / 2));

  return new PhysicalPosition(x, y).toLogical(scaleFactor);
}

/** 打开下载设置子窗口，若已存在则直接聚焦已有窗口。 */
export async function openDownloadDialogWindow(dialog: DownloadDialogItem) {
  const label = downloadDialogWindowLabel(dialog.id);
  const existing = await WebviewWindow.getByLabel(label);

  if (existing) {
    await existing.setFocus();
    return existing;
  }

  const url = `/download-dialog.html?id=${encodeURIComponent(dialog.id)}`;
  const dialogPosition = await resolveDownloadDialogPosition();
  const webview = new WebviewWindow(label, {
    url,
    title: dialog.videoPreview?.title || "下载设置",
    x: dialogPosition.x,
    y: dialogPosition.y,
    width: DOWNLOAD_DIALOG_WIDTH,
    height: DOWNLOAD_DIALOG_HEIGHT,
    minWidth: DOWNLOAD_DIALOG_MIN_WIDTH,
    minHeight: DOWNLOAD_DIALOG_MIN_HEIGHT,
    resizable: true,
    decorations: false,
    shadow: true,
    focus: true,
    skipTaskbar: true,
    alwaysOnTop: true
  });

  return webview;
}

/** 向指定下载设置子窗口同步最新状态。 */
export async function syncDownloadDialogWindow(
  dialog: DownloadDialogItem,
  state: DownloadDialogWindowState
) {
  await emitTo(downloadDialogWindowLabel(dialog.id), DOWNLOAD_DIALOG_STATE_EVENT, state);
}

/** 关闭指定的下载设置子窗口。 */
export async function closeDownloadDialogWindow(id: string) {
  const win = await WebviewWindow.getByLabel(downloadDialogWindowLabel(id));
  await win?.destroy();
}
