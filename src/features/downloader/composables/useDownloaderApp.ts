import { onBeforeUnmount, ref, watch } from "vue";
import bilibiliNotificationLogo from "../../../assets/settings/name/bilibili.png";
import youtubeNotificationLogo from "../../../assets/settings/name/youtube.png";
import {
  showCompletionToastWindow,
  type CompletionToastKind
} from "../../app/completionToastWindow";
import {
  isPermissionGranted,
  requestPermission,
  sendNotification
} from "@tauri-apps/plugin-notification";
import {
  shutdownSystem
} from "../../../shared/tauri/filesystem";
import { playCompletionSound } from "../../../utils/soundPlayer";
import type {
  CompletedPromptSoundPreset,
  DownloadTask,
  HardwareAccelMode,
  HardwareAccelOption
} from "../types";
import { buildHardwareAccelOptions } from "../utils/hardwareAccel";
import {
  formatBytes,
  formatDuration,
  formatTime,
  isTaskParsing,
  normalizeThumbnailUrl,
  progressText,
  statusLabel
} from "../utils/formatters";
import {
  extractSupportedClipboardUrl,
  isBilibiliSourceUrl,
  isYoutubeSourceUrl
} from "../utils/sourceUrls";
import { useClipboardMonitor } from "./useClipboardMonitor";
import { useDownloaderAuth } from "./useDownloaderAuth";
import { useDownloaderEnvironment } from "./useDownloaderEnvironment";
import { useDownloaderFileActions } from "./useDownloaderFileActions";
import { useDownloaderLifecycle } from "./useDownloaderLifecycle";
import { useDownloaderPreviewFlow } from "./useDownloaderPreviewFlow";
import { useDownloaderRuntimePreferences } from "./useDownloaderRuntimePreferences";
import { createDownloaderState } from "./useDownloaderState";
import { useDownloaderTaskActions } from "./useDownloaderTaskActions";
import { useDownloaderTaskStore } from "./useDownloaderTaskStore";
import { useDownloaderToolUpdates } from "./useDownloaderToolUpdates";
import { useDownloaderUiActions } from "./useDownloaderUiActions";

/** 组装下载器主界面的状态、行为和生命周期逻辑。 */
export function useDownloaderApp() {
  const state = createDownloaderState();
  const {
    currentTab,
    ytDlpVersion,
    task,
    activeTasks,
    history,
    completedHistory,
    logs,
    logPrintingEnabled,
    submitting,
    actionMessage,
    selectedTaskId,
    progressSection,
    contextMenu,
    searchForm,
    settings,
    runtimeDownloadPreferences,
    hardwareAccelOptions,
    gpuInfos,
    toolUpdates,
    biliAuthStatus,
    youtubeAuthStatus,
    biliLoginMethod,
    biliQrLogin,
    biliSmsPrepare,
    biliSmsForm,
    downloadOptions,
    navItems,
    displayTasks,
    downloadingTasks,
    completedTasks,
    failedTasks,
    visibleTasks
  } = state;

  let appendLogImpl: (
    line: string,
    options?: { rawLine?: string; iconSrc?: string; iconAlt?: string }
  ) => void = () => {};
  let hideContextMenuImpl: () => void = () => {};
  const notifiedFinishedTaskIds = new Set<string>();
  const notifiedFailedTaskIds = new Set<string>();
  let completionNotificationHydrated = false;
  let failureNotificationHydrated = false;
  let lastAllCompletedWindowSignature = "";
  let lastAllCompletedSoundSignature = "";
  let lastAllCompletedShutdownSignature = "";
  const AUTO_SHUTDOWN_COUNTDOWN_SECONDS = 60;
  const autoShutdownCountdownVisible = ref(false);
  const autoShutdownCountdownSeconds = ref(AUTO_SHUTDOWN_COUNTDOWN_SECONDS);
  let autoShutdownTimerId: number | null = null;

  function clearAutoShutdownTimer() {
    if (autoShutdownTimerId !== null) {
      window.clearInterval(autoShutdownTimerId);
      autoShutdownTimerId = null;
    }
  }

  async function playCompletionBeep(
    force = false,
    override?: {
      preset?: CompletedPromptSoundPreset;
      volume?: number;
      customPath?: string;
    }
  ) {
    const preset = override?.preset ?? settings.completedPromptSoundPreset ?? "chime";
    const volume = override?.volume ?? settings.completedPromptSoundVolume ?? 60;
    const customPath = override?.customPath ?? settings.completedPromptSoundCustomPath ?? "";
    try {
      await playCompletionSound({
        preset,
        volume,
        customPath,
        force
      });
    } catch (error) {
      appendLogImpl(`[提示音] 播放下载完成提示音失败: ${String(error)}`);
    }
  }

  async function executeAutoShutdownNow() {
    clearAutoShutdownTimer();
    autoShutdownCountdownVisible.value = false;
    settings.completedAutoShutdownEnabled = false;
    appendLogImpl("[自动关机] 正在执行系统关机...");
    try {
      await shutdownSystem();
    } catch (error) {
      const errorText = String(error);
      actionMessage.value = `自动关机失败：${errorText}`;
      appendLogImpl(`[自动关机] 执行关机失败: ${errorText}`);
    }
  }

  function cancelAutoShutdownCountdown() {
    if (!autoShutdownCountdownVisible.value && autoShutdownTimerId === null) {
      return;
    }
    clearAutoShutdownTimer();
    autoShutdownCountdownVisible.value = false;
    appendLogImpl("[自动关机] 已取消自动关机。");
  }

  function triggerAutoShutdown() {
    // 一次性生效：进入关机倒计时前先关闭开关，防止重复触发。
    settings.completedAutoShutdownEnabled = false;
    clearAutoShutdownTimer();
    autoShutdownCountdownSeconds.value = AUTO_SHUTDOWN_COUNTDOWN_SECONDS;
    autoShutdownCountdownVisible.value = true;
    appendLogImpl(`[自动关机] 所有下载任务已完成，将在 ${AUTO_SHUTDOWN_COUNTDOWN_SECONDS} 秒后自动关机（可随时取消）。`);
    autoShutdownTimerId = window.setInterval(() => {
      if (autoShutdownCountdownSeconds.value <= 1) {
        void executeAutoShutdownNow();
        return;
      }
      autoShutdownCountdownSeconds.value -= 1;
    }, 1000);
  }

  function resolveTaskToastFileName(task: DownloadTask) {
    const rawTitle = (task.title || "").trim();
    const container = (task.container || "").trim().replace(/^\./, "");
    if (rawTitle) {
      if (container && !rawTitle.toLowerCase().endsWith(`.${container.toLowerCase()}`)) {
        return `${rawTitle}.${container}`;
      }
      return rawTitle;
    }
    return task.url || "任务已完成";
  }

  function resolveTaskToastDetailLine(task: DownloadTask) {
    const sizeBytes = task.totalBytes || task.downloadedBytes || 0;
    const sizeText = sizeBytes > 0 ? formatBytes(sizeBytes) : "";
    const dir = (task.outputDir || searchForm.outputDir || "").trim();
    if (sizeText && dir) {
      return `大小 ${sizeText}，保存于 ${dir}`;
    }
    if (sizeText) {
      return `大小 ${sizeText}`;
    }
    if (dir) {
      return `保存于 ${dir}`;
    }
    return "";
  }

  async function showCompletionPopup(options: {
    kind: CompletionToastKind;
    heading: string;
    fileName: string;
    detailLine: string;
    outputDir: string;
    task?: DownloadTask;
    fallbackIcon?: string;
  }) {
    try {
      await showCompletionToastWindow({
        kind: options.kind,
        heading: options.heading,
        fileName: options.fileName,
        detailLine: options.detailLine,
        outputDir: options.outputDir,
        task: options.task
      });
      return;
    } catch {
      // 非 Tauri 环境或弹窗创建失败时回退到系统通知
    }
    await showTaskNotification(options.heading, options.fileName, options.fallbackIcon);
  }

  async function showTaskNotification(statusTitle: string, taskTitle: string, icon?: string) {
    try {
      let granted = await isPermissionGranted();
      if (!granted) {
        granted = (await requestPermission()) === "granted";
      }
      if (!granted) {
        appendLogImpl(`[系统通知] 未获得系统通知权限，已跳过提示窗：${statusTitle}`);
        return;
      }

      const body = taskTitle || "未获取到视频标题";
      try {
        await sendNotification({
          title: statusTitle,
          body,
          icon
        });
      } catch (iconError) {
        if (!icon) {
          throw iconError;
        }
        await sendNotification({
          title: statusTitle,
          body
        });
      }
    } catch (error) {
      appendLogImpl(`[系统通知] 发送提示窗失败: ${String(error)}`);
    }
  }

  /**
   * 返回当前平台通知所使用的图标资源。
   */
  function platformNotificationIcon(url?: string) {
    if (url && isBilibiliSourceUrl(url)) {
      return bilibiliNotificationLogo;
    }

    if (url && isYoutubeSourceUrl(url)) {
      return youtubeNotificationLogo;
    }

    return undefined;
  }

  const { syncRuntimeDownloadPreferences, setRuntimeDownloadPreferences } = useDownloaderRuntimePreferences({
    runtimeDownloadPreferences,
    actionMessage,
    appendLog: (line) => appendLogImpl(line)
  });

  const {
    loadCachedBiliAuthStatus,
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
    recommendHardwareAccel,
    cleanupAuth
  } = useDownloaderAuth({
    settings,
    biliAuthStatus,
    youtubeAuthStatus,
    biliQrLogin,
    biliSmsPrepare,
    biliSmsForm,
    hardwareAccelOptions,
    gpuInfos,
    actionMessage
  });

  let refreshEnvironmentImpl: () => Promise<void> = async () => {};

  const { refreshToolUpdate, installToolUpdate } = useDownloaderToolUpdates({
    toolUpdates,
    settings,
    actionMessage,
    appendLog: (line) => appendLogImpl(line),
    refreshEnvironment: () => refreshEnvironmentImpl()
  });

  const { refreshEnvironment, refreshYtDlpEnvironment } = useDownloaderEnvironment({
    settings,
    ytDlpVersion,
    hardwareAccelOptions,
    gpuInfos,
    buildHardwareAccelOptions,
    refreshToolUpdate,
    loadCachedBiliAuthStatus,
    refreshBiliAuthStatus,
    refreshYoutubeAuthStatus
  });
  refreshEnvironmentImpl = refreshEnvironment;

  const {
    refreshHistory,
    stopTerminalStateRefresh,
    markDeletedTaskIds,
    clearTaskTerminalState,
    applyProgress,
    removeCompletedTask,
    clearCompletedTasks
  } = useDownloaderTaskStore({
    task,
    activeTasks,
    history,
    completedHistory,
    selectedTaskId,
    searchForm,
    appendLog: (line, options) => appendLogImpl(line, options)
  });

  const { useDefaultOutputDir, pickOutputDir, openOutputDir, openCompletedVideoFile } = useDownloaderFileActions({
    searchForm,
    task,
    actionMessage
  });

  const {
    parseTasks,
    downloadDialogs,
    collectionChoice,
    youtubeVerificationPrompt,
    readClipboardText,
    buildExtraArgs,
    buildDownloadArgs,
    startPreviewFlow,
    pasteAndStartPreviewJob,
    closeCollectionChoice,
    confirmCollectionChoice,
    confirmYoutubeChannelChoice,
    confirmBilibiliSpaceChoice,
    confirmBilibiliFavoriteChoice,
    cancelPreviewJob,
    cancelAllParseTasks,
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
    onCollectionEntry,
    onCollectionProgress,
    onCollectionDone,
    onCollectionError,
    onPreviewProgress,
    onPreviewDone,
    onPreviewError,
    dismissYoutubeVerificationPrompt
  } = useDownloaderPreviewFlow({
    currentTab,
    task,
    activeTasks,
    history,
    selectedTaskId,
    progressSection,
    searchForm,
    settings,
    runtimeDownloadPreferences,
    downloadOptions,
    actionMessage,
    appendLog: (line) => appendLogImpl(line),
    hideContextMenu: () => hideContextMenuImpl(),
    recommendHardwareAccel
  });

  const {
    appendLog,
    clearLogs,
    hideContextMenu,
    switchTab
  } = useDownloaderUiActions({
    currentTab,
    logs,
    logPrintingEnabled,
    progressSection,
    contextMenu,
    parseTasks
  });
  appendLogImpl = appendLog;
  hideContextMenuImpl = hideContextMenu;

  watch(actionMessage, (message) => {
    appendLog(message);
  });

  onBeforeUnmount(() => {
    clearAutoShutdownTimer();
  });

  let historyInitialHydrated = false;
  let hasPendingAllCompletedBatch = false;

  function hydrateNotificationBaselines() {
    const finished = completedTasks.value;
    notifiedFinishedTaskIds.clear();
    finished.forEach((item) => notifiedFinishedTaskIds.add(item.id));
    const finishedSignature = finished.map((item) => item.id).sort().join("|");
    lastAllCompletedWindowSignature = finishedSignature;
    lastAllCompletedSoundSignature = finishedSignature;
    lastAllCompletedShutdownSignature = finishedSignature;
    completionNotificationHydrated = true;

    const failedOnly = failedTasks.value.filter((item) => item.status === "failed");
    notifiedFailedTaskIds.clear();
    failedOnly.forEach((item) => notifiedFailedTaskIds.add(item.id));
    failureNotificationHydrated = true;
    historyInitialHydrated = true;
  }

  async function refreshHistoryAndHydrateNotifications() {
    await refreshHistory();
    if (!historyInitialHydrated) {
      hydrateNotificationBaselines();
    }
  }

  watch(
    completedTasks,
    (tasks) => {
      const currentTaskIds = new Set(tasks.map((item) => item.id));
      for (const id of [...notifiedFinishedTaskIds]) {
        if (!currentTaskIds.has(id)) {
          notifiedFinishedTaskIds.delete(id);
        }
      }

      if (!historyInitialHydrated || !completionNotificationHydrated) {
        tasks.forEach((item) => notifiedFinishedTaskIds.add(item.id));
        const signature = tasks.map((item) => item.id).sort().join("|");
        lastAllCompletedWindowSignature = signature;
        lastAllCompletedSoundSignature = signature;
        lastAllCompletedShutdownSignature = signature;
        return;
      }

      const newFinishedTasks = tasks.filter((item) => !notifiedFinishedTaskIds.has(item.id));
      newFinishedTasks.forEach((item) => notifiedFinishedTaskIds.add(item.id));
      const signature = tasks.map((item) => item.id).sort().join("|");
      const currentDownloadingCount = downloadingTasks.value.length;

      for (const item of newFinishedTasks) {
        if (settings.completedPromptWindowEnabled && settings.completedPromptWindowMode === "single") {
          void showCompletionPopup({
            kind: "single",
            heading: "下载完成",
            fileName: resolveTaskToastFileName(item),
            detailLine: resolveTaskToastDetailLine(item),
            outputDir: item.outputDir || searchForm.outputDir || "",
            task: item,
            fallbackIcon: platformNotificationIcon(item.url)
          });
        }
        if (settings.completedPromptSoundEnabled && settings.completedPromptSoundMode === "single") {
          void playCompletionBeep();
        }
      }

      if (newFinishedTasks.length > 0 && currentDownloadingCount > 0) {
        hasPendingAllCompletedBatch = true;
      }

      if (settings.completedPromptWindowEnabled && settings.completedPromptWindowMode === "all" && newFinishedTasks.length > 0) {
        if (currentDownloadingCount === 0 && signature && signature !== lastAllCompletedWindowSignature) {
          const latestTask = newFinishedTasks[0];
          const targetDir = latestTask?.outputDir || searchForm.outputDir || "";
          void showCompletionPopup({
            kind: "all",
            heading: "全部下载完成",
            fileName: `共完成 ${tasks.length} 个下载任务`,
            detailLine: targetDir ? `保存于 ${targetDir}` : "所有下载任务已完成",
            outputDir: targetDir
          });
          lastAllCompletedWindowSignature = signature;
          hasPendingAllCompletedBatch = false;
        }
      } else if (currentDownloadingCount === 0) {
        lastAllCompletedWindowSignature = signature;
      }

      if (settings.completedPromptSoundEnabled && settings.completedPromptSoundMode === "all" && newFinishedTasks.length > 0) {
        if (currentDownloadingCount === 0 && signature && signature !== lastAllCompletedSoundSignature) {
          void playCompletionBeep();
          lastAllCompletedSoundSignature = signature;
          hasPendingAllCompletedBatch = false;
        }
      } else if (currentDownloadingCount === 0) {
        lastAllCompletedSoundSignature = signature;
      }

      if (settings.completedAutoShutdownEnabled && newFinishedTasks.length > 0) {
        if (currentDownloadingCount === 0 && signature && signature !== lastAllCompletedShutdownSignature) {
          void triggerAutoShutdown();
          lastAllCompletedShutdownSignature = signature;
          hasPendingAllCompletedBatch = false;
        }
      } else if (currentDownloadingCount === 0) {
        lastAllCompletedShutdownSignature = signature;
      }
    },
    { immediate: true }
  );

  watch(
    () => downloadingTasks.value.length,
    (nextCount, prevCount) => {
      if (!historyInitialHydrated || !completionNotificationHydrated) {
        return;
      }
      if (nextCount !== 0 || (prevCount ?? 0) <= 0 || !hasPendingAllCompletedBatch) {
        return;
      }
      hasPendingAllCompletedBatch = false;
      const signature = completedTasks.value.map((item) => item.id).sort().join("|");
      if (
        settings.completedPromptWindowEnabled
        && settings.completedPromptWindowMode === "all"
        && signature
        && signature !== lastAllCompletedWindowSignature
      ) {
        const latestTask = completedTasks.value[0];
        const targetDir = latestTask?.outputDir || searchForm.outputDir || "";
        void showCompletionPopup({
          kind: "all",
          heading: "全部下载完成",
          fileName: `共完成 ${completedTasks.value.length} 个下载任务`,
          detailLine: targetDir ? `保存于 ${targetDir}` : "所有下载任务已完成",
          outputDir: targetDir
        });
        lastAllCompletedWindowSignature = signature;
      }
      if (
        settings.completedPromptSoundEnabled
        && settings.completedPromptSoundMode === "all"
        && signature
        && signature !== lastAllCompletedSoundSignature
      ) {
        void playCompletionBeep();
        lastAllCompletedSoundSignature = signature;
      }
      if (
        settings.completedAutoShutdownEnabled
        && signature
        && signature !== lastAllCompletedShutdownSignature
      ) {
        void triggerAutoShutdown();
        lastAllCompletedShutdownSignature = signature;
      }
    }
  );

  watch(
    failedTasks,
    (tasks, prevTasks) => {
      if (historyInitialHydrated && tasks.length > (prevTasks?.length ?? 0)) {
        hasPendingAllCompletedBatch = false;
      }
      const failedOnlyTasks = tasks.filter((item) => item.status === "failed");
      const currentTaskIds = new Set(failedOnlyTasks.map((item) => item.id));
      for (const id of [...notifiedFailedTaskIds]) {
        if (!currentTaskIds.has(id)) {
          notifiedFailedTaskIds.delete(id);
        }
      }

      if (!historyInitialHydrated || !failureNotificationHydrated) {
        failedOnlyTasks.forEach((item) => notifiedFailedTaskIds.add(item.id));
        return;
      }

      const newFailedTasks = failedOnlyTasks.filter((item) => !notifiedFailedTaskIds.has(item.id));
      newFailedTasks.forEach((item) => notifiedFailedTaskIds.add(item.id));

      if (!settings.completedPromptWindowEnabled || settings.completedPromptWindowMode !== "single") {
        return;
      }

      for (const item of newFailedTasks) {
        void showCompletionPopup({
          kind: "failed",
          heading: "下载失败",
          fileName: item.title || item.url || "下载任务失败",
          detailLine: item.lastErrorMessage || item.lastMessage || "下载过程中出现异常",
          outputDir: item.outputDir || searchForm.outputDir || "",
          task: item,
          fallbackIcon: platformNotificationIcon(item.url)
        });
      }
    },
    { immediate: true }
  );

  const {
    autoClipboardParsingEnabled,
    syncClipboardMonitoring,
    stopClipboardMonitoring,
    setAutoClipboardParsingEnabled
  } = useClipboardMonitor({
    readClipboardText,
    extractSupportedClipboardUrl,
    getClipboardRecordMode: () => settings.clipboardRecordMode,
    onDetectedUrl: async (url) => {
      searchForm.url = url;
      await startPreviewFlow();
    },
    onReadError: (message) => {
      actionMessage.value = `自动读取剪贴板失败: ${message}`;
    }
  });

  watch(
    () => settings.clipboardRecordMode,
    () => {
      syncClipboardMonitoring();
    },
    { immediate: true }
  );

  const {
    cancelTask,
    pauseTask,
    resumeTask,
    redownloadTask,
    togglePauseResume,
    canResumeTask,
    cancelAllTasks,
    deleteAllDownloadingTasks,
    startAllTasks,
    resumeFailedTasks,
    pauseAllTasks,
    deleteCompletedRecords,
    deleteCompletedFilesAndRecords,
    deleteFailedFilesAndRecords,
    deleteTaskRecord,
    deleteTaskFilesAndRecord,
    deleteHistoryTaskRecord,
    deleteHistoryTaskFilesAndRecord,
    clearAllRecords,
    selectTask,
    handleTaskContextMenu,
    handleContextCancel,
    handleContextPause,
    handleContextDelete: handleContextDeleteFromActions,
    handleContextOpenOutputDir: handleContextOpenOutputDirFromActions,
    handleContextResume
  } = useDownloaderTaskActions({
    displayTasks,
    completedTasks,
    failedTasks,
    activeTasks,
    history,
    completedHistory,
    progressSection,
    task,
    selectedTaskId,
    contextMenu,
    actionMessage,
    appendLog,
    refreshHistory,
    markDeletedTaskIds,
    clearTaskTerminalState,
    removeCompletedTask,
    clearCompletedTasks,
    hideContextMenu,
    openOutputDir
  });

  /** 取消右键菜单中选中的解析任务。 */
  async function handleContextCancelParse() {
    if (!contextMenu.value.taskId) return;
    await cancelPreviewJob(contextMenu.value.taskId);
    hideContextMenu();
  }

  /** 播放右键菜单中选中的已完成视频。 */
  async function handleContextPlayVideo() {
    if (!contextMenu.value.taskId) {
      return;
    }

    const targetTask = activeTasks.value.find((item) => item.id === contextMenu.value.taskId)
      ?? completedHistory.value.find((item) => item.id === contextMenu.value.taskId)
      ?? history.value.find((item) => item.id === contextMenu.value.taskId);
    if (!targetTask || targetTask.status !== "finished") {
      hideContextMenu();
      return;
    }

    await openCompletedVideoFile(targetTask);
    hideContextMenu();
  }

  async function handleContextDelete() {
    if (!contextMenu.value.taskId) {
      return;
    }

    if (progressSection.value === "completed") {
      await deleteTaskRecord(contextMenu.value.taskId);
      return;
    }

    if (progressSection.value === "failed") {
      await deleteHistoryTaskRecord(contextMenu.value.taskId);
      return;
    }

    await handleContextDeleteFromActions();
  }

  async function handleContextOpenOutputDir() {
    if (!contextMenu.value.taskId) {
      return;
    }

    const targetTask = activeTasks.value.find((item) => item.id === contextMenu.value.taskId)
      ?? completedHistory.value.find((item) => item.id === contextMenu.value.taskId)
      ?? history.value.find((item) => item.id === contextMenu.value.taskId);
    if (targetTask?.outputDir) {
      await openOutputDir(targetTask.outputDir);
      hideContextMenu();
      return;
    }

    await handleContextOpenOutputDirFromActions();
  }

  useDownloaderLifecycle({
    hideContextMenu,
    stopClipboardMonitoring,
    stopTerminalStateRefresh,
    cleanupAuth,
    appendLog: (line) => appendLogImpl(line),
    refreshEnvironment,
    refreshYtDlpEnvironment,
    syncRuntimeDownloadPreferences,
    refreshHistory: refreshHistoryAndHydrateNotifications,
    onDownloadProgress: applyProgress,
    onCollectionEntry,
    onCollectionProgress,
    onCollectionDone,
    onCollectionError,
    onPreviewProgress,
    onPreviewDone,
    onPreviewError
  });

  return {
    currentTab,
    ytDlpVersion,
    task,
    history,
    completedHistory,
    logs,
    logPrintingEnabled,
    submitting,
    actionMessage,
    selectedTaskId,
    progressSection,
    contextMenu,
    searchForm,
    settings,
    runtimeDownloadPreferences,
    hardwareAccelOptions,
    gpuInfos,
    toolUpdates,
    biliAuthStatus,
    youtubeAuthStatus,
    biliLoginMethod,
    biliQrLogin,
    biliSmsPrepare,
    biliSmsForm,
    downloadOptions,
    navItems,
    downloadingTasks,
    completedTasks,
    failedTasks,
    visibleTasks,
    parseTasks,
    downloadDialogs,
    collectionChoice,
    youtubeVerificationPrompt,
    autoClipboardParsingEnabled,
    appendLog,
    clearLogs,
    hideContextMenu,
    statusLabel,
    progressText,
    isTaskParsing,
    formatTime,
    formatBytes,
    formatDuration,
    normalizeThumbnailUrl,
    switchTab,
    buildExtraArgs,
    buildDownloadArgs,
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
    refreshEnvironment,
    refreshYtDlpEnvironment,
    refreshToolUpdate,
    installToolUpdate,
    syncRuntimeDownloadPreferences,
    setRuntimeDownloadPreferences,
    refreshHistory,
    markDeletedTaskIds,
    clearCompletedTasks,
    applyProgress,
    pickOutputDir,
    useDefaultOutputDir,
    openOutputDir,
    openCompletedVideoFile,
    startPreviewFlow,
    pasteAndStartPreviewJob,
    closeCollectionChoice,
    confirmCollectionChoice,
    confirmYoutubeChannelChoice,
    confirmBilibiliSpaceChoice,
    confirmBilibiliFavoriteChoice,
    setAutoClipboardParsingEnabled,
    cancelPreviewJob,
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
    cancelTask,
    pauseTask,
    resumeTask,
    redownloadTask,
    togglePauseResume,
    startAllTasks,
    resumeFailedTasks,
    pauseAllTasks,
    handleContextCancel,
    handleContextPause,
    handleContextCancelParse,
    handleContextResume,
    handleContextDelete,
    handleContextOpenOutputDir,
    handleContextPlayVideo,
    handleTaskContextMenu,
    cancelAllTasks,
    deleteAllDownloadingTasks,
    deleteTaskRecord,
    deleteTaskFilesAndRecord,
    deleteHistoryTaskRecord,
    deleteHistoryTaskFilesAndRecord,
    deleteCompletedRecords,
    deleteCompletedFilesAndRecords,
    deleteFailedFilesAndRecords,
    clearAllRecords,
    selectTask,
    canResumeTask,
    playCompletionBeep,
    autoShutdownCountdownVisible,
    autoShutdownCountdownSeconds,
    cancelAutoShutdownCountdown,
    executeAutoShutdownNow
  };
}
