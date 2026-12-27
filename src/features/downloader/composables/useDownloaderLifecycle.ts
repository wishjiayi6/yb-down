import { onBeforeUnmount, onMounted } from "vue";
import { listen, type UnlistenFn } from "../../../shared/tauri/events";
import type {
  CollectionDoneEvent,
  CollectionEntryEvent,
  CollectionErrorEvent,
  CollectionProgressEvent,
  PreviewDoneEvent,
  PreviewErrorEvent,
  PreviewProgressEvent,
  ProgressPayload
} from "../types";

const HISTORY_LOADED_EVENT = "history://loaded";

const EDITABLE_CONTEXT_MENU_SELECTOR =
  'input:not([type="checkbox"]):not([type="radio"]):not([type="button"]):not([type="submit"]):not([type="reset"]):not([type="range"]):not([type="color"]), textarea, [contenteditable="true"], [contenteditable=""]';

function isEditableContextMenuTarget(target: EventTarget | null): boolean {
  return target instanceof Element && Boolean(target.closest(EDITABLE_CONTEXT_MENU_SELECTOR));
}

/** 下载器生命周期管理组合式函数的选项配置 */
interface UseDownloaderLifecycleOptions {
  hideContextMenu: () => void;
  stopClipboardMonitoring: () => void;
  stopTerminalStateRefresh?: () => void;
  cleanupAuth: () => void;
  appendLog: (line: string) => void;
  refreshEnvironment: () => Promise<void>;
  refreshYtDlpEnvironment: () => Promise<void>;
  syncRuntimeDownloadPreferences: () => Promise<void>;
  refreshHistory: () => Promise<void>;
  onDownloadProgress: (payload: ProgressPayload) => void;
  onCollectionEntry: (payload: CollectionEntryEvent) => void;
  onCollectionProgress: (payload: CollectionProgressEvent) => void;
  onCollectionDone: (payload: CollectionDoneEvent) => void;
  onCollectionError: (payload: CollectionErrorEvent) => void;
  onPreviewProgress: (payload: PreviewProgressEvent) => void;
  onPreviewDone: (payload: PreviewDoneEvent) => void;
  onPreviewError: (payload: PreviewErrorEvent) => void;
}

/**
 * 下载器生命周期管理组合式函数。
 * 在组件挂载时注册所有 Tauri 事件监听器（下载进度、合集事件、预览事件），
 * 并执行初始数据刷新（环境信息、运行时偏好、历史记录）。
 * 在组件卸载时清理剪贴板监控、认证轮询和所有事件监听器。
 *
 * @param options - 生命周期配置选项，包含各种事件回调和清理函数
 */
export function useDownloaderLifecycle(options: UseDownloaderLifecycleOptions) {
  const {
    hideContextMenu,
    stopClipboardMonitoring,
    stopTerminalStateRefresh,
    cleanupAuth,
    appendLog,
    refreshEnvironment,
    refreshYtDlpEnvironment,
    syncRuntimeDownloadPreferences,
    refreshHistory,
    onDownloadProgress,
    onCollectionEntry,
    onCollectionProgress,
    onCollectionDone,
    onCollectionError,
    onPreviewProgress,
    onPreviewDone,
    onPreviewError
  } = options;

  const unlisteners: UnlistenFn[] = [];
  let startupYtDlpCheckTimer: number | null = null;
  let unmounted = false;

  function registerUnlistener(unlisten: UnlistenFn) {
    if (unmounted) {
      unlisten();
      return;
    }
    unlisteners.push(unlisten);
  }

  function handleGlobalContextMenu(event: MouseEvent) {
    if (event.defaultPrevented) {
      return;
    }
    hideContextMenu();
    if (!isEditableContextMenuTarget(event.target)) {
      event.preventDefault();
    }
  }

  onMounted(async () => {
    window.addEventListener("click", hideContextMenu);
    window.addEventListener("contextmenu", handleGlobalContextMenu);

    registerUnlistener(
      await listen(HISTORY_LOADED_EVENT, () => {
        void refreshHistory();
      })
    );

    registerUnlistener(
      await listen<ProgressPayload>("download://progress", (event) => {
        onDownloadProgress(event.payload);
      })
    );

    registerUnlistener(
      await listen<CollectionEntryEvent>("collection://entry", (event) => {
        onCollectionEntry(event.payload);
      })
    );

    registerUnlistener(
      await listen<CollectionProgressEvent>("collection://progress", (event) => {
        onCollectionProgress(event.payload);
      })
    );

    registerUnlistener(
      await listen<CollectionDoneEvent>("collection://done", (event) => {
        onCollectionDone(event.payload);
      })
    );

    registerUnlistener(
      await listen<CollectionErrorEvent>("collection://error", (event) => {
        onCollectionError(event.payload);
      })
    );

    registerUnlistener(
      await listen<PreviewProgressEvent>("preview://progress", (event) => {
        onPreviewProgress(event.payload);
      })
    );

    registerUnlistener(
      await listen<PreviewDoneEvent>("preview://done", (event) => {
        onPreviewDone(event.payload);
      })
    );

    registerUnlistener(
      await listen<PreviewErrorEvent>("preview://error", (event) => {
        onPreviewError(event.payload);
      })
    );

    if (unmounted) {
      return;
    }

    await Promise.allSettled([
      refreshEnvironment(),
      syncRuntimeDownloadPreferences(),
      refreshHistory()
    ]);

    if (unmounted) {
      return;
    }

    startupYtDlpCheckTimer = window.setTimeout(() => {
      startupYtDlpCheckTimer = null;
      if (unmounted) {
        return;
      }
      void refreshYtDlpEnvironment();
    }, 0);
  });

  onBeforeUnmount(() => {
    unmounted = true;
    if (startupYtDlpCheckTimer !== null) {
      window.clearTimeout(startupYtDlpCheckTimer);
      startupYtDlpCheckTimer = null;
    }
    stopTerminalStateRefresh?.();
    stopClipboardMonitoring();
    cleanupAuth();
    window.removeEventListener("click", hideContextMenu);
    window.removeEventListener("contextmenu", handleGlobalContextMenu);
    unlisteners.forEach((unlisten) => unlisten());
    unlisteners.length = 0;
  });
}
