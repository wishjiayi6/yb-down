import { onBeforeUnmount, onMounted, watch, type Ref } from "vue";
import { listen, type UnlistenFn } from "../../../shared/tauri/events";
import {
  closeDownloadDialogWindow,
  DOWNLOAD_DIALOG_ACTION_EVENT,
  DOWNLOAD_DIALOG_READY_EVENT
} from "../../download/dialogWindow";
import type { DownloadDialogItem, DownloadDialogWindowPayload } from "../types";

interface UseDownloadDialogWindowLifecycleOptions {
  watchThemePreferences: () => unknown;
  downloadDialogs: Ref<DownloadDialogItem[]>;
  syncDownloadDialog: (id: string) => void;
  handleDownloadDialogWindowAction: (payload: DownloadDialogWindowPayload) => void;
}

/** 管理下载设置子窗口的监听、同步和销毁生命周期。 */
export function useDownloadDialogWindowLifecycle(options: UseDownloadDialogWindowLifecycleOptions) {
  const {
    watchThemePreferences,
    downloadDialogs,
    syncDownloadDialog,
    handleDownloadDialogWindowAction
  } = options;

  const downloadDialogWindowUnlisteners: UnlistenFn[] = [];
  let unmounted = false;

  function registerUnlistener(unlisten: UnlistenFn) {
    if (unmounted) {
      unlisten();
      return;
    }
    downloadDialogWindowUnlisteners.push(unlisten);
  }

  /** 将最新状态同步到所有已经打开的下载设置子窗口。 */
  function syncOpenDownloadDialogs() {
    downloadDialogs.value.forEach((dialog) => {
      if (dialog.open) {
        syncDownloadDialog(dialog.id);
      }
    });
  }

  onMounted(async () => {
    registerUnlistener(
      await listen<DownloadDialogWindowPayload>(DOWNLOAD_DIALOG_ACTION_EVENT, (event) => {
        handleDownloadDialogWindowAction(event.payload);
      })
    );

    registerUnlistener(
      await listen<{ id: string }>(DOWNLOAD_DIALOG_READY_EVENT, (event) => {
        syncDownloadDialog(event.payload.id);
      })
    );
  });

  onBeforeUnmount(() => {
    unmounted = true;
    downloadDialogWindowUnlisteners.forEach((unlisten) => unlisten());
    downloadDialogWindowUnlisteners.length = 0;
    downloadDialogs.value.forEach((dialog) => {
      void closeDownloadDialogWindow(dialog.id);
    });
  });

  watch(
    watchThemePreferences,
    () => syncOpenDownloadDialogs()
  );
}
