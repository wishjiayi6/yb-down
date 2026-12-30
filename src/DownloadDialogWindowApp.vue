<script setup lang="ts">
import { computed, onBeforeUnmount, onMounted, ref } from "vue";
import { emitTo, listen, type UnlistenFn } from "./shared/tauri/events";
import { getCurrentWindow } from "./shared/tauri/window";
import DownloadDialog from "./features/download/components/DownloadDialog.vue";
import {
  provideDownloadDialogHostActions,
  type DownloadDialogPreviewSummary
} from "./features/download/context/downloadDialogContext";
import {
  DOWNLOAD_DIALOG_ACTION_EVENT,
  DOWNLOAD_DIALOG_READY_EVENT,
  DOWNLOAD_DIALOG_STATE_EVENT
} from "./features/download/dialogWindow";
import type {
  DownloadDialogWindowPayload,
  DownloadDialogWindowState,
  MediaMode
} from "./features/downloader/types";

const state = ref<DownloadDialogWindowState | null>(null);
const unlisteners: UnlistenFn[] = [];
const currentWindow = getCurrentWindow();
const dialogId = new URLSearchParams(window.location.search).get("id") || "";

const dialog = computed(() => state.value?.dialog ?? null);
const previewSummary = computed<DownloadDialogPreviewSummary>(() => ({
  resolution: state.value?.dialogPreviewResolution || "-",
  container: state.value?.dialogPreviewContainer || "-",
  thumbnailFormat: state.value?.dialogPreviewThumbnailFormat || "-",
  bytes: state.value?.dialogPreviewBytes
}));

type DownloadDialogWindowActionDraft = Omit<DownloadDialogWindowPayload, "id"> & {
  [key: string]: unknown;
};

/**
 * 向主窗口派发下载对话框动作事件。
 */
function emitAction(payload: DownloadDialogWindowPayload) {
  void emitTo("main", DOWNLOAD_DIALOG_ACTION_EVENT, payload);
}

/**
 * 为当前对话框补齐标识后派发窗口动作事件。
 */
function emitCurrentDialogAction(payload: DownloadDialogWindowActionDraft) {
  if (!dialogId) return;
  emitAction({ ...payload, id: dialogId } as DownloadDialogWindowPayload);
}

/**
 * 同步当前界面的主题背景标记。
 */
function syncThemeBackground(nextState: DownloadDialogWindowState) {
  if (nextState.themeBackground === "light") {
    document.documentElement.dataset.themeBackground = "custom";
    document.documentElement.dataset.themeCustomPalette = "sand";
    return;
  }
  if (nextState.themeBackground === "custom" && nextState.customThemePreset === "sand") {
    document.documentElement.dataset.themeBackground = "light";
    document.documentElement.dataset.themeCustomPalette = "";
    return;
  }
  document.documentElement.dataset.themeBackground = nextState.themeBackground;
  document.documentElement.dataset.themeCustomPalette = nextState.customThemePreset;
}

/**
 * 处理合集全选状态change。
 */
function handleCollectionSelectAllChange(event: Event) {
  const checked = Boolean((event.target as HTMLInputElement | null)?.checked);
  emitCurrentDialogAction({ action: "collectionSelectAllChange", value: checked });
}

/**
 * 处理合集条目change。
 */
function handleCollectionEntryChange(event: Event, entryKey: string) {
  const checked = Boolean((event.target as HTMLInputElement | null)?.checked);
  emitCurrentDialogAction({ action: "collectionEntryChange", entryKey, checked });
}

provideDownloadDialogHostActions({
  onClose: (_id, source) => emitCurrentDialogAction({ action: "close", source }),
  onFocus: () => emitCurrentDialogAction({ action: "focus" }),
  onStartDownload: () => emitCurrentDialogAction({ action: "startDownload" }),
  onRefreshPreview: () => emitCurrentDialogAction({ action: "refreshPreview" }),
  onTitleChange: (_id, value) => emitCurrentDialogAction({ action: "titleChange", value }),
  onMediaModeChange: (_id, value: MediaMode) => emitCurrentDialogAction({ action: "mediaModeChange", value }),
  onResolutionChange: (_id, value) => emitCurrentDialogAction({ action: "resolutionChange", value }),
  onContainerChange: (_id, value) => emitCurrentDialogAction({ action: "containerChange", value }),
  onAudioQualityChange: (_id, value) => emitCurrentDialogAction({ action: "audioQualityChange", value }),
  onCodecChange: (_id, value) => emitCurrentDialogAction({ action: "codecChange", value }),
  onAudioCodecChange: (_id, value) => emitCurrentDialogAction({ action: "audioCodecChange", value }),
  onAudioTrackChange: (_id, value) => emitCurrentDialogAction({ action: "audioTrackChange", value }),
  onDownloadThumbnailChange: (_id, value) => emitCurrentDialogAction({ action: "downloadThumbnailChange", value }),
  onDownloadDanmakuChange: (_id, value) => emitCurrentDialogAction({ action: "downloadDanmakuChange", value }),
  onThumbnailFormatChange: (_id, value) => emitCurrentDialogAction({ action: "thumbnailFormatChange", value }),
  onSubtitleEnabledChange: (_id, value) => emitCurrentDialogAction({ action: "subtitleEnabledChange", value }),
  onSubtitleChange: (_id, value) => emitCurrentDialogAction({ action: "subtitleChange", value }),
  onSubtitleFormatChange: (_id, value) => emitCurrentDialogAction({ action: "subtitleFormatChange", value }),
  onEmbedSubtitlesModeChange: (_id, value) => emitCurrentDialogAction({ action: "embedSubtitlesModeChange", value }),
  onClipSettingsChange: (_id, value) => emitCurrentDialogAction({ action: "clipSettingsChange", value }),
  onCollectionSelectAllChange: (_id, event) => handleCollectionSelectAllChange(event),
  onCollectionEntryChange: (_id, event, url) => handleCollectionEntryChange(event, url),
  onCollectionEntriesChange: (_id, checked, entryKeys) => emitCurrentDialogAction({ action: "collectionEntriesChange", checked, entryKeys })
});

let unmounted = false;

function registerUnlistener(unlisten: UnlistenFn) {
  if (unmounted) {
    unlisten();
    return;
  }
  unlisteners.push(unlisten);
}

onMounted(async () => {
  registerUnlistener(
    await listen<DownloadDialogWindowState>(DOWNLOAD_DIALOG_STATE_EVENT, (event) => {
      state.value = event.payload;
      syncThemeBackground(event.payload);
    })
  );

  registerUnlistener(
    await currentWindow.onCloseRequested((event) => {
      event.preventDefault();
      void emitCurrentDialogAction({ action: "close", source: "window-close-requested" });
    })
  );

  if (unmounted) {
    return;
  }
  await emitTo("main", DOWNLOAD_DIALOG_READY_EVENT, { id: dialogId });
});

onBeforeUnmount(() => {
  unmounted = true;
  unlisteners.forEach((unlisten) => unlisten());
  unlisteners.length = 0;
});
</script>

<template>
  <DownloadDialog
    v-if="dialog"
    :dialog="dialog"
    :preview-summary="previewSummary"
    window-mode
  />
</template>
