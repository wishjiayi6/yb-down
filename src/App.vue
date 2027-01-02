<script setup lang="ts">
import { computed, defineAsyncComponent, nextTick, onBeforeUnmount, onMounted, ref, watch } from "vue";
import AppSidebar from "./features/app/components/AppSidebar.vue";
import AppTitleBar from "./features/app/components/AppTitleBar.vue";
import AutoShutdownDialog from "./features/app/components/AutoShutdownDialog.vue";
import FirstLaunchNoticeDialog from "./features/app/components/FirstLaunchNoticeDialog.vue";
import SpeedSwitchToast from "./features/app/components/SpeedSwitchToast.vue";
import YoutubeVerificationDialog from "./features/app/components/YoutubeVerificationDialog.vue";
import { useAppSettingsActions } from "./features/app/composables/useAppSettingsActions";
import { useAppShellPreferences } from "./features/app/composables/useAppShellPreferences";
import { useAppTooling } from "./features/app/composables/useAppTooling";
import { useYoutubeVerificationBanner } from "./features/app/composables/useYoutubeVerificationBanner";
import { getMemoryStats } from "./shared/tauri/environment";
import { getAppSettings, setAppSettings } from "./shared/tauri/settings";
import CollectionChoiceDialog from "./features/search/components/CollectionChoiceDialog.vue";
import DownloadDialog from "./features/download/components/DownloadDialog.vue";
import {
  provideDownloadDialogHostActions,
  type DownloadDialogPreviewSummary
} from "./features/download/context/downloadDialogContext";
import ProgressPage from "./features/progress/components/ProgressPage.vue";
import SearchPage from "./features/search/components/SearchPageRealtimeClean.vue";
const LogsPage = defineAsyncComponent(() => import("./features/logs/components/LogsPage.vue"));
const SettingsPage = defineAsyncComponent(() => import("./features/settings/components/SettingsPage.vue"));
const StatsPage = defineAsyncComponent(() => import("./features/stats/components/DownloadStatsDialog.vue"));
import { useAppPageContexts } from "./features/app/composables/useAppPageContexts";
import TaskContextMenu from "./features/progress/components/TaskContextMenu.vue";
import { useDownloaderApp } from "./features/downloader/composables/useDownloaderApp";
import type { AppMemoryStats } from "./features/downloader/types";

type AccountTab = "bilibili" | "youtube";
type BiliLoginDialogRequestType = "qr" | "sms" | null;

const activeAccountTab = ref<AccountTab>("bilibili");
const biliCookieDialogRequestId = ref(0);
const youtubeCookieDialogRequestId = ref(0);
const youtubeAccountDialogRequestId = ref(0);
const biliLoginDialogRequestType = ref<BiliLoginDialogRequestType>(null);
const biliQrLoginRequestId = ref(0);
const biliSmsLoginRequestId = ref(0);
const FIRST_LAUNCH_NOTICE_STORAGE_KEY = "video_downloader.first_launch_notice_accepted";
const firstLaunchNoticeVisible = ref(false);
const appUpdateAvailable = ref(false);
const contentShellRef = ref<HTMLElement | null>(null);
const tabScrollTopMap = new Map<string, number>();
const memoryStats = ref<AppMemoryStats | null>(null);
const memoryStatsRefreshing = ref(false);

const {
  currentTab,
  ytDlpVersion,
  history,
  logs,
  logPrintingEnabled,
  actionMessage,
  selectedTaskId,
  progressSection,
  contextMenu,
  searchForm,
  settings,
  runtimeDownloadPreferences,
  toolUpdates,
  biliAuthStatus,
  youtubeAuthStatus,
  biliQrLogin,
  biliSmsPrepare,
  biliSmsForm,
  navItems,
  downloadingTasks,
  completedTasks,
  failedTasks,
  visibleTasks,
  parseTasks,
  downloadDialogs,
  youtubeVerificationPrompt,
  collectionChoice,
  autoClipboardParsingEnabled,
  clearLogs,
  appendLog,
  statusLabel,
  progressText,
  isTaskParsing,
  formatTime,
  formatBytes,
  formatDuration,
  normalizeThumbnailUrl,
  switchTab,
  refreshEnvironment,
  refreshYtDlpEnvironment,
  refreshBiliAuthStatus,
  importBiliBrowserCookies,
  pickBiliCookiesFile,
  importBiliCookiesFile,
  refreshYoutubeAuthStatus,
  invalidatePendingYoutubeAuthRefresh,
  startBiliQrLogin,
  cancelBiliQrLogin,
  prepareBiliSmsLogin,
  updateBiliSmsField,
  sendBiliSmsCode,
  loginBiliWithSms,
  logoutBiliAuth,
  pickOutputDir,
  useDefaultOutputDir,
  openOutputDir,
  openCompletedVideoFile,
  refreshToolUpdate,
  installToolUpdate,
  startPreviewFlow,
  pasteAndStartPreviewJob,
  closeCollectionChoice,
  confirmCollectionChoice,
  confirmYoutubeChannelChoice,
  confirmBilibiliSpaceChoice,
  confirmBilibiliFavoriteChoice,
  setAutoClipboardParsingEnabled,
  cancelPreviewJob,
  cancelTask,
  togglePauseResume,
  redownloadTask,
  startAllTasks,
  resumeFailedTasks,
  pauseAllTasks,
  selectTask,
  handleTaskContextMenu,
  handleContextCancel,
  handleContextPause,
  handleContextCancelParse,
  handleContextResume,
  handleContextDelete,
  handleContextOpenOutputDir,
  handleContextPlayVideo,
  cancelAllTasks,
  deleteAllDownloadingTasks,
  cancelAllParseTasks,
  dismissYoutubeVerificationPrompt,
  startDownloadForDialog,
  reparseDialogPreview,
  closeDownloadDialog,
  focusDownloadDialog,
  dialogPreviewResolution,
  dialogPreviewContainer,
  dialogPreviewThumbnailFormat,
  dialogPreviewBytesFor,
  updateDialogTitle,
  updateDialogMediaMode,
  updateDialogResolution,
  updateDialogContainer,
  updateDialogAudioQuality,
  updateDialogCodec,
  updateDialogAudioCodec,
  updateDialogAudioTrack,
  updateDialogThumbnailFormat,
  toggleDialogThumbnail,
  updateDialogDownloadDanmaku,
  updateDialogSubtitleFormat,
  updateDialogEmbedSubtitlesMode,
  toggleDialogSubtitle,
  updateDialogSubtitleValue,
  updateDialogClipSettings,
  handleDialogCollectionSelectAllChange,
  handleDialogCollectionEntryChange,
  handleDialogCollectionEntriesChange,
  deleteTaskRecord,
  deleteCompletedRecords,
  deleteCompletedFilesAndRecords,
  deleteFailedFilesAndRecords,
  deleteTaskFilesAndRecord,
  deleteHistoryTaskRecord,
  deleteHistoryTaskFilesAndRecord,
  clearAllRecords,
  clearCompletedTasks,
  markDeletedTaskIds,
  refreshHistory,
  canResumeTask,
  setRuntimeDownloadPreferences,
  playCompletionBeep,
  autoShutdownCountdownVisible,
  autoShutdownCountdownSeconds,
  cancelAutoShutdownCountdown,
  executeAutoShutdownNow
} = useDownloaderApp();

const canPlayCompletedVideoFromContextMenu = computed(() => {
  if (progressSection.value !== "completed" || !contextMenu.value.taskId) {
    return false;
  }

  return completedTasks.value.some((item) => item.id === contextMenu.value.taskId && item.status === "finished");
});

const showPauseCurrentTaskFromContextMenu = computed(() => {
  if (progressSection.value !== "downloading" || !contextMenu.value.taskId) {
    return false;
  }

  return downloadingTasks.value.some((item) => item.id === contextMenu.value.taskId && item.status === "running");
});

const showResumeCurrentTaskFromContextMenu = computed(() => {
  if (progressSection.value !== "downloading" || !contextMenu.value.taskId) {
    return false;
  }

  return downloadingTasks.value.some((item) => item.id === contextMenu.value.taskId && item.status === "paused");
});

function updateClipboardRecordMode(value: "all" | "bilibili" | "youtube" | "none") {
  settings.clipboardRecordMode = value;
}

const {
  youtubeVerificationDialogDragging,
  youtubeLoginWindowOpening,
  currentYoutubeVerificationUrl,
  showYoutubeVerificationBanner,
  youtubeVerificationDialogStyle,
  startYoutubeVerificationDrag,
  closeYoutubeVerificationBanner,
  openYoutubeAccountLoginFromBanner
} = useYoutubeVerificationBanner({
  parseTasks,
  visibleTasks,
  downloadingTasks,
  completedTasks,
  failedTasks,
  selectedTaskId,
  searchForm,
  youtubeVerificationPrompt,
  dismissYoutubeVerificationPrompt,
  openYoutubeLoginPage: (provider) => openYoutubeLoginPage(provider)
});

async function refreshMemoryStats() {
  if (memoryStatsRefreshing.value) return;
  memoryStatsRefreshing.value = true;
  try {
    memoryStats.value = await getMemoryStats();
  } catch (_) {
    // 偶发读取失败时保留上一次有效数据，避免顶部栏闪烁成 --。
  } finally {
    memoryStatsRefreshing.value = false;
  }
}

onMounted(() => {
  void refreshMemoryStats();
});

onBeforeUnmount(() => {
  if (speedSwitchToastTimer !== null) {
    window.clearTimeout(speedSwitchToastTimer);
    speedSwitchToastTimer = null;
  }
});

const sidebarNavItems = computed(() => navItems);
const currentYtDlpUpdateState = computed(() => (
  settings.ytDlpUpdateChannel === "nightly" ? ytDlpNightlyUpdate.value : ytDlpStableUpdate.value
));
const ytDlpUpdateCount = computed(() => (
  Number(ytDlpStableUpdate.value.updateAvailable) + Number(ytDlpNightlyUpdate.value.updateAvailable)
));
const settingsUpdateCount = computed(() => {
  let count = 0;
  count += ytDlpUpdateCount.value;
  if (toolUpdates.ffmpeg.updateAvailable) count += 1;
  if (toolUpdates.deno.updateAvailable) count += 1;
  if (appUpdateAvailable.value) count += 1;
  return count;
});
const showSettingsPage = computed(() => currentTab.value === "settings");

/**
 * 打开账号tab。
 */
function openAccountTab(tab: AccountTab, action?: "bili-cookie" | "youtube-cookie" | "youtube-account") {
  activeAccountTab.value = tab;
  if (action === "bili-cookie") {
    biliCookieDialogRequestId.value += 1;
  } else if (action === "youtube-cookie") {
    youtubeCookieDialogRequestId.value += 1;
  } else if (action === "youtube-account") {
    youtubeAccountDialogRequestId.value += 1;
  }
}

/**
 * 打开Bilibili二维码login。
 */
function openBiliQrLogin() {
  activeAccountTab.value = "bilibili";
  biliLoginDialogRequestType.value = "qr";
  biliQrLoginRequestId.value += 1;
}

/**
 * 打开Bilibili短信login。
 */
function openBiliSmsLogin() {
  activeAccountTab.value = "bilibili";
  biliLoginDialogRequestType.value = "sms";
  biliSmsLoginRequestId.value += 1;
}

function refreshSidebarAccountStatuses() {
  void Promise.allSettled([
    refreshBiliAuthStatus(),
    refreshYoutubeAuthStatus()
  ]);
}

const speedSwitchToastMessage = ref("");
let speedSwitchToastTimer: number | null = null;

function showSpeedSwitchToast(label: string) {
  speedSwitchToastMessage.value = `已切换下载限速：${label}`;
  if (speedSwitchToastTimer !== null) {
    window.clearTimeout(speedSwitchToastTimer);
  }
  speedSwitchToastTimer = window.setTimeout(() => {
    speedSwitchToastMessage.value = "";
    speedSwitchToastTimer = null;
  }, 3000);
}

function showConcurrencySwitchToast(value: number, decreased: boolean) {
  speedSwitchToastMessage.value = decreased
    ? `已切换最大并发数：${value}（当前任务完成后生效）`
    : `已切换最大并发数：${value}`;
  if (speedSwitchToastTimer !== null) {
    window.clearTimeout(speedSwitchToastTimer);
  }
  speedSwitchToastTimer = window.setTimeout(() => {
    speedSwitchToastMessage.value = "";
    speedSwitchToastTimer = null;
  }, 3000);
}

const {
  updateSearchUrl,
  updateOutputDir,
  updateThemeBackground,
  updateCustomThemePreset,
  updateCustomThemeBackgroundSource,
  updateCustomThemeBackgroundLocalPath,
  updateCustomThemeBackgroundRemoteUrl,
  updateCustomThemeBackgroundFit,
  updateCustomThemeBackgroundPositionX,
  updateCustomThemeBackgroundPositionY,
  updateCustomThemeBackgroundPositionXPercent,
  updateCustomThemeBackgroundPositionYPercent,
  clearCustomThemeBackground,
  updateDefaultMediaMode,
  updateDefaultResolutionPreset,
  updateDefaultContainerPreset,
  updateDefaultAudioQualityPreset,
  updateDefaultVideoCodecPreset,
  updateDefaultAudioCodecPreset,
  updateDefaultParameterPresetEnabled,
  updateIsolatedDefaultMediaMode,
  updateIsolatedDefaultResolutionPreset,
  updateIsolatedDefaultContainerPreset,
  updateIsolatedDefaultThumbnailPreset,
  updateIsolatedDefaultSubtitlePreset,
  updateIsolatedDefaultSubtitleFormat,
  updateDefaultSubtitlePreset,
  updateDefaultSubtitleFormat,
  updateIsolatedDefaultAudioQualityPreset,
  updateIsolatedDefaultVideoCodecPreset,
  updateIsolatedDefaultAudioCodecPreset,
  updateIsolatedParameterPresetEnabled,
  updateDefaultDownloadThumbnail,
  updateDefaultDownloadSubtitle,
  updateDefaultDownloadDanmaku,
  updateBiliNamingOuterFolder,
  updateBiliNamingSubFolder,
  updateBiliNamingFileName,
  updateDownloadNamingTemplates,
  updateBiliCookieMode,
  updateBiliCookiesFromBrowser,
  updateBiliCookiesFromBrowserProfile,
  updateBiliCookiesFile,
  updateYoutubeCookieMode,
  updateYoutubeCookiesFromBrowser,
  updateYoutubeCookiesFromBrowserProfile,
  updateYoutubeCookiesFile,
  updateYoutubePoTokenProviderEnabled,
  updatePreviewWindowMode,
  updateCompletedPromptWindowEnabled,
  updateCompletedPromptWindowMode,
  updateCompletedPromptSoundEnabled,
  updateCompletedPromptSoundMode,
  updateCompletedPromptSoundPreset,
  updateCompletedPromptSoundVolume,
  updateCompletedPromptSoundCustomPath,
  updateCompletedAutoShutdownEnabled,
  updateYoutubeNamingOuterFolder,
  updateYoutubeNamingSubFolder,
  updateYoutubeNamingFileName,
  updateProxyMode,
  updateProxyField,
  updateBiliCdnMode,
  updateBiliCommercialCdnHost,
  updateBiliCustomCdnHost,
  updateExtraArgs,
  updateBiliDirectConcurrentFragments,
  updateYtDlpConcurrentFragments,
  updateYoutubeCollectionRequestPacingMode,
  updateBiliFailedRetryEnabled,
  updateBiliFailedRetryErrorTypes,
  updateBiliFailedRetryCount,
  updateYoutubeFailedRetryEnabled,
  updateYoutubeFailedRetryErrorTypes,
  updateYoutubeFailedRetryCount,
  setProgressSection,
  updateDownloadSpeedLimit,
  updateDownloadMaxConcurrency,
  updateWriteHistoryEnabled,
  updateLogPrintingEnabled
} = useAppSettingsActions({
  searchForm,
  settings,
  progressSection,
  logPrintingEnabled,
  runtimeDownloadPreferences,
  setRuntimeDownloadPreferences,
  onSpeedLimitSwitched: showSpeedSwitchToast,
  onConcurrencySwitched: showConcurrencySwitchToast
});

const { sidebarWidth, startSidebarResize } = useAppShellPreferences({
  searchForm,
  settings,
  logPrintingEnabled,
  autoClipboardParsingEnabled,
  setAutoClipboardParsingEnabled,
  runtimeDownloadPreferences,
  setRuntimeDownloadPreferences
});

const embeddedDownloadDialogs = computed(() => (
    settings.previewWindowMode === "embedded"
        ? downloadDialogs.value.filter((item) => item.open)
        : []
));

function buildDialogPreviewSummary(dialog: typeof embeddedDownloadDialogs.value[number]): DownloadDialogPreviewSummary {
  return {
    resolution: dialogPreviewResolution(dialog),
    container: dialogPreviewContainer(dialog),
    thumbnailFormat: dialogPreviewThumbnailFormat(dialog),
    bytes: dialogPreviewBytesFor(dialog)
  };
}

provideDownloadDialogHostActions({
  onClose: (dialogId, source) => closeDownloadDialog(dialogId, `main-dialog.close:${source || "unknown-source"}`),
  onFocus: (dialogId) => focusDownloadDialog(dialogId),
  onStartDownload: (dialogId) => startDownloadForDialog(dialogId),
  onRefreshPreview: (dialogId) => reparseDialogPreview(dialogId),
  onTitleChange: (dialogId, value) => updateDialogTitle(dialogId, value),
  onMediaModeChange: (dialogId, value) => updateDialogMediaMode(dialogId, value),
  onResolutionChange: (dialogId, value) => updateDialogResolution(dialogId, value),
  onContainerChange: (dialogId, value) => updateDialogContainer(dialogId, value),
  onAudioQualityChange: (dialogId, value) => updateDialogAudioQuality(dialogId, value),
  onCodecChange: (dialogId, value) => updateDialogCodec(dialogId, value),
  onAudioCodecChange: (dialogId, value) => updateDialogAudioCodec(dialogId, value),
  onAudioTrackChange: (dialogId, value) => updateDialogAudioTrack(dialogId, value),
  onDownloadThumbnailChange: (dialogId, value) => toggleDialogThumbnail(dialogId, value),
  onDownloadDanmakuChange: (dialogId, value) => updateDialogDownloadDanmaku(dialogId, value),
  onThumbnailFormatChange: (dialogId, value) => updateDialogThumbnailFormat(dialogId, value),
  onSubtitleEnabledChange: (dialogId, value) => toggleDialogSubtitle(dialogId, value),
  onSubtitleChange: (dialogId, value) => updateDialogSubtitleValue(dialogId, value),
  onSubtitleFormatChange: (dialogId, value) => updateDialogSubtitleFormat(dialogId, value),
  onEmbedSubtitlesModeChange: (dialogId, value) => updateDialogEmbedSubtitlesMode(dialogId, value),
  onClipSettingsChange: (dialogId, value) => updateDialogClipSettings(dialogId, value),
  onCollectionSelectAllChange: (dialogId, event) => handleDialogCollectionSelectAllChange(dialogId, event),
  onCollectionEntryChange: (dialogId, event, url) => handleDialogCollectionEntryChange(dialogId, event, url),
  onCollectionEntriesChange: (dialogId, checked, entryKeys) => handleDialogCollectionEntriesChange(dialogId, checked, entryKeys)
});

const {
  ytDlpStableUpdate,
  ytDlpNightlyUpdate,
  youtubeWebviewSyncing,
  youtubeCookieSource,
  clearYoutubeCookies,
  pickYoutubeCookiesFile,
  importYoutubeCookiesFile,
  importYoutubeBrowserCookies,
  exportYoutubeCookiesTxt,
  syncYoutubeWebviewCookies,
  openYoutubeLoginPage,
  openYoutubeVerificationWindow,
  logoutYoutubeWebviewAuth,
  fillProxyFromSystem,
  refreshYtDlpChannelUpdate,
  installYtDlpChannelUpdate,
  updateYtDlpUpdateChannel,
  updateToolUpdateMirror,
  updateBiliParseMode,
  updateBiliCollectionParseMode
} = useAppTooling({
  settings,
  getCurrentUrl: () => currentYoutubeVerificationUrl.value,
  actionMessage,
  youtubeAuthStatus,
  toolUpdates,
  refreshYoutubeAuthStatus,
  invalidatePendingYoutubeAuthRefresh,
  refreshYtDlpEnvironment,
  refreshToolUpdate,
  appendLog
});


function acceptFirstLaunchNotice() {
  firstLaunchNoticeVisible.value = false;
  try {
    window.localStorage.setItem(FIRST_LAUNCH_NOTICE_STORAGE_KEY, "1");
  } catch {
    // 忽略本地存储写入异常
  }
  void setAppSettings({ firstLaunchNoticeAccepted: true }).catch(() => {});
}

function openAboutFromFirstLaunchNotice() {
  acceptFirstLaunchNotice();
  switchTab("settings");
}

function handleAppUpdateAvailableEvent(event: Event) {
  const detail = (event as CustomEvent<{ available?: boolean }>).detail;
  appUpdateAvailable.value = Boolean(detail?.available);
}

watch(currentTab, (nextTab, prevTab) => {
  const shell = contentShellRef.value;
  if (!shell) return;
  if (prevTab) {
    tabScrollTopMap.set(prevTab, shell.scrollTop);
  }
  const targetTop = tabScrollTopMap.get(nextTab) ?? 0;
  void nextTick(() => {
    if (contentShellRef.value) {
      contentShellRef.value.scrollTop = targetTop;
    }
  });
});

onMounted(async () => {
  window.addEventListener("yb-down:app-update-available", handleAppUpdateAvailableEvent);
  try {
    if (window.localStorage.getItem(FIRST_LAUNCH_NOTICE_STORAGE_KEY) === "1") {
      return;
    }
  } catch {
    // 忽略本地存储读取异常
  }
  try {
    const persisted = await getAppSettings();
    if (persisted && persisted.firstLaunchNoticeAccepted === true) {
      try {
        window.localStorage.setItem(FIRST_LAUNCH_NOTICE_STORAGE_KEY, "1");
      } catch {
        // 忽略本地存储写入异常
      }
      return;
    }
  } catch {
    // 忽略非 Tauri 环境读取异常
  }
  firstLaunchNoticeVisible.value = true;
});

onBeforeUnmount(() => {
  window.removeEventListener("yb-down:app-update-available", handleAppUpdateAvailableEvent);
});

useAppPageContexts({
  activeAccountTab,
  appendLog,
  biliAuthStatus,
  biliCookieDialogRequestId,
  biliLoginDialogRequestType,
  biliQrLogin,
  biliQrLoginRequestId,
  biliSmsForm,
  biliSmsLoginRequestId,
  biliSmsPrepare,
  cancelAllParseTasks,
  cancelAllTasks,
  cancelBiliQrLogin,
  cancelPreviewJob,
  cancelTask,
  clearAllRecords,
  clearCompletedTasks,
  markDeletedTaskIds,
  clearCustomThemeBackground,
  clearYoutubeCookies,
  completedTasks,
  deleteAllDownloadingTasks,
  deleteCompletedFilesAndRecords,
  deleteCompletedRecords,
  deleteFailedFilesAndRecords,
  deleteHistoryTaskFilesAndRecord,
  deleteHistoryTaskRecord,
  deleteTaskFilesAndRecord,
  deleteTaskRecord,
  downloadingTasks,
  exportYoutubeCookiesTxt,
  failedTasks,
  fillProxyFromSystem,
  formatBytes,
  formatDuration,
  formatTime,
  handleTaskContextMenu,
  history,
  importBiliBrowserCookies,
  importBiliCookiesFile,
  importYoutubeBrowserCookies,
  importYoutubeCookiesFile,
  installToolUpdate,
  installYtDlpChannelUpdate,
  isTaskParsing,
  loginBiliWithSms,
  logoutBiliAuth,
  logoutYoutubeWebviewAuth,
  normalizeThumbnailUrl,
  openCompletedVideoFile,
  openOutputDir,
  openYoutubeLoginPage,
  openYoutubeVerificationWindow,
  parseTasks,
  pauseAllTasks,
  pickBiliCookiesFile,
  pickOutputDir,
  pickYoutubeCookiesFile,
  playCompletionBeep,
  prepareBiliSmsLogin,
  progressSection,
  progressText,
  redownloadTask,
  refreshBiliAuthStatus,
  refreshHistory,
  refreshToolUpdate,
  refreshYoutubeAuthStatus,
  refreshYtDlpChannelUpdate,
  resumeFailedTasks,
  runtimeDownloadPreferences,
  searchForm,
  selectTask,
  selectedTaskId,
  sendBiliSmsCode,
  setProgressSection,
  settings,
  startAllTasks,
  startBiliQrLogin,
  statusLabel,
  switchTab,
  syncYoutubeWebviewCookies,
  togglePauseResume,
  toolUpdates,
  updateBiliCdnMode,
  updateBiliCollectionParseMode,
  updateBiliCommercialCdnHost,
  updateBiliCookieMode,
  updateBiliCookiesFile,
  updateBiliCookiesFromBrowser,
  updateBiliCustomCdnHost,
  updateBiliDirectConcurrentFragments,
  updateBiliFailedRetryCount,
  updateBiliFailedRetryEnabled,
  updateBiliFailedRetryErrorTypes,
  updateBiliNamingFileName,
  updateBiliNamingOuterFolder,
  updateBiliNamingSubFolder,
  updateBiliParseMode,
  updateBiliSmsField,
  updateCompletedAutoShutdownEnabled,
  updateCompletedPromptSoundEnabled,
  updateCompletedPromptSoundMode,
  updateCompletedPromptSoundPreset,
  updateCompletedPromptSoundVolume,
  updateCompletedPromptSoundCustomPath,
  updateCompletedPromptWindowEnabled,
  updateCompletedPromptWindowMode,
  updateCustomThemeBackgroundFit,
  updateCustomThemeBackgroundLocalPath,
  updateCustomThemeBackgroundPositionX,
  updateCustomThemeBackgroundPositionXPercent,
  updateCustomThemeBackgroundPositionY,
  updateCustomThemeBackgroundPositionYPercent,
  updateCustomThemeBackgroundRemoteUrl,
  updateCustomThemeBackgroundSource,
  updateCustomThemePreset,
  updateDefaultAudioCodecPreset,
  updateDefaultAudioQualityPreset,
  updateDefaultContainerPreset,
  updateDefaultDownloadDanmaku,
  updateDefaultDownloadSubtitle,
  updateDefaultDownloadThumbnail,
  updateDefaultMediaMode,
  updateDefaultParameterPresetEnabled,
  updateDefaultResolutionPreset,
  updateDefaultSubtitleFormat,
  updateDefaultSubtitlePreset,
  updateDefaultVideoCodecPreset,
  updateDownloadMaxConcurrency,
  updateDownloadNamingTemplates,
  updateDownloadSpeedLimit,
  updateIsolatedDefaultAudioCodecPreset,
  updateIsolatedDefaultAudioQualityPreset,
  updateIsolatedDefaultContainerPreset,
  updateIsolatedDefaultMediaMode,
  updateIsolatedDefaultResolutionPreset,
  updateIsolatedDefaultSubtitleFormat,
  updateIsolatedDefaultSubtitlePreset,
  updateIsolatedDefaultThumbnailPreset,
  updateIsolatedDefaultVideoCodecPreset,
  updateIsolatedParameterPresetEnabled,
  updateOutputDir,
  updatePreviewWindowMode,
  updateProxyField,
  updateProxyMode,
  updateThemeBackground,
  updateToolUpdateMirror,
  updateWriteHistoryEnabled,
  updateYoutubeCollectionRequestPacingMode,
  updateYoutubeCookieMode,
  updateYoutubeCookiesFile,
  updateYoutubeCookiesFromBrowser,
  updateYoutubeCookiesFromBrowserProfile,
  updateYoutubeFailedRetryCount,
  updateYoutubeFailedRetryEnabled,
  updateYoutubeFailedRetryErrorTypes,
  updateYoutubeNamingFileName,
  updateYoutubeNamingOuterFolder,
  updateYoutubeNamingSubFolder,
  updateYoutubePoTokenProviderEnabled,
  updateYtDlpConcurrentFragments,
  updateYtDlpUpdateChannel,
  useDefaultOutputDir,
  visibleTasks,
  youtubeAccountDialogRequestId,
  youtubeAuthStatus,
  youtubeCookieDialogRequestId,
  youtubeCookieSource,
  youtubeWebviewSyncing,
  ytDlpNightlyUpdate,
  ytDlpStableUpdate
});

</script>

<template>
  <div class="app-frame">
    <AppTitleBar
        :app-cpu-percent="memoryStats?.appCpuPercent"
        :process-memory-bytes="memoryStats?.processMemoryBytes"
        :total-system-memory-bytes="memoryStats?.totalSystemMemoryBytes"
        :available-system-memory-bytes="memoryStats?.availableSystemMemoryBytes"
        :refreshing-memory-stats="memoryStatsRefreshing"
        :format-bytes="formatBytes"
        :on-refresh-memory-stats="refreshMemoryStats"
    />

    <main
        class="app-shell"
        :style="{ gridTemplateColumns: `${sidebarWidth}px 10px minmax(0, 1fr)` }"
    >
      <div class="app-shell-glow app-shell-glow-left" aria-hidden="true"></div>
      <div class="app-shell-glow app-shell-glow-right" aria-hidden="true"></div>

      <AppSidebar
          :current-tab="currentTab"
          :nav-items="sidebarNavItems"
          :downloading-count="downloadingTasks.length"
          :settings-update-count="settingsUpdateCount"
          :bili-auth-status="biliAuthStatus"
            :youtube-auth-status="youtubeAuthStatus"
            :youtube-cookies-file="settings.youtubeCookiesFile"
            :youtube-cookie-source="youtubeCookieSource"
          :on-switch-tab="switchTab"
          :on-refresh-account-statuses="refreshSidebarAccountStatuses"
          :on-open-account-tab="openAccountTab"
          :on-open-bili-qr-login="openBiliQrLogin"
          :on-open-bili-sms-login="openBiliSmsLogin"
          :on-logout-bili-auth="logoutBiliAuth"
          :on-clear-youtube-cookies="clearYoutubeCookies"
          :on-logout-youtube-webview-auth="logoutYoutubeWebviewAuth"
          :on-open-youtube-login-page="openYoutubeLoginPage"
      />
      <div
          class="app-shell-resizer"
          role="separator"
          aria-orientation="vertical"
          title="拖动调整导航栏宽度"
          @pointerdown.prevent="startSidebarResize"
      ></div>

      <section ref="contentShellRef" class="content-shell">
        <YoutubeVerificationDialog
          :visible="showYoutubeVerificationBanner"
          :dragging="youtubeVerificationDialogDragging"
          :dialog-style="youtubeVerificationDialogStyle"
          :login-window-opening="youtubeLoginWindowOpening"
          :on-close="closeYoutubeVerificationBanner"
          :on-start-drag="startYoutubeVerificationDrag"
          :on-open-verification-window="openYoutubeVerificationWindow"
          :on-open-account-login="openYoutubeAccountLoginFromBanner"
          :on-open-cookie-import="() => openAccountTab('youtube', 'youtube-cookie')"
        />

        <SearchPage
            v-if="currentTab === 'search'"
            :url="searchForm.url"
            :auto-clipboard-parsing-enabled="autoClipboardParsingEnabled"
            :clipboard-record-mode="settings.clipboardRecordMode"
            :on-update-url="updateSearchUrl"
            :on-open-download-dialog="startPreviewFlow"
            :on-paste-and-parse="pasteAndStartPreviewJob"
            :on-toggle-auto-clipboard-parsing="setAutoClipboardParsingEnabled"
            :on-update-clipboard-record-mode="updateClipboardRecordMode"
        />

        <ProgressPage v-else-if="currentTab === 'progress'" />

        <StatsPage v-else-if="currentTab === 'stats'" page-mode />

        <SettingsPage
            v-show="showSettingsPage"
            :page-mode="'settings'"
        />

        <LogsPage
            v-if="currentTab === 'logs'"
            :logs="logs"
            :log-printing-enabled="logPrintingEnabled"
            :on-clear-logs="clearLogs"
            :on-update-log-printing-enabled="updateLogPrintingEnabled"
        />
      </section>
    </main>
  </div>

  <TaskContextMenu
      :visible="contextMenu.visible"
      :x="contextMenu.x"
      :y="contextMenu.y"
      :section="progressSection"
      :show-play-video="canPlayCompletedVideoFromContextMenu"
      :show-pause-current-task="showPauseCurrentTaskFromContextMenu"
      :show-resume-current-task="showResumeCurrentTaskFromContextMenu"
      :on-cancel="progressSection === 'parsing' ? handleContextCancelParse : handleContextCancel"
      :on-cancel-all="progressSection === 'parsing' ? cancelAllParseTasks : cancelAllTasks"
      :on-pause-current-task="handleContextPause"
      :on-resume-current-task="handleContextResume"
      :on-delete="handleContextDelete"
      :on-delete-all="deleteCompletedRecords"
      :on-play-video="handleContextPlayVideo"
      :on-open-output-dir="handleContextOpenOutputDir"
  />

  <DownloadDialog
      v-for="dialog in embeddedDownloadDialogs"
      :key="dialog.id"
      :dialog="dialog"
      :preview-summary="buildDialogPreviewSummary(dialog)"
  />

  <CollectionChoiceDialog
      :open="collectionChoice.open"
      :url="collectionChoice.url"
      :mode="collectionChoice.mode"
      :title="collectionChoice.title"
      :entry-count="collectionChoice.entryCount"
      :probing="collectionChoice.probing"
      :on-close="closeCollectionChoice"
      :on-confirm-single="() => confirmCollectionChoice(false)"
      :on-confirm-collection="() => confirmCollectionChoice(true)"
      :on-confirm-youtube-channel-scope="confirmYoutubeChannelChoice"
      :on-confirm-bilibili-space-scope="confirmBilibiliSpaceChoice"
      :on-confirm-bilibili-favorite-scope="confirmBilibiliFavoriteChoice"
  />

  <AutoShutdownDialog
    :visible="autoShutdownCountdownVisible"
    :seconds="autoShutdownCountdownSeconds"
    :on-cancel="cancelAutoShutdownCountdown"
    :on-execute-now="executeAutoShutdownNow"
  />

  <FirstLaunchNoticeDialog
    :visible="firstLaunchNoticeVisible"
    :on-confirm="acceptFirstLaunchNotice"
    :on-open-about="openAboutFromFirstLaunchNotice"
  />

  <SpeedSwitchToast :message="speedSwitchToastMessage" />
</template>
