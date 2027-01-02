<script setup lang="ts">
import { listen, type UnlistenFn } from "../../../shared/tauri/events";
import { computed, onMounted, onUnmounted, ref, watch } from "vue";
import bilibiliLogo from "../../../assets/bilibili-logo.svg";
import youtubeLogo from "../../../assets/youtube-logo.svg";
import bilibiliLogLogo from "../../../assets/settings/name/bilibili.png";
import youtubeLogLogo from "../../../assets/settings/name/youtube.png";
import {
  runNetworkDiagnosticItem as requestNetworkDiagnosticItem,
  type NetworkDiagnosticRequest,
  type NetworkDiagnosticItem,
  type NetworkDiagnosticTarget
} from "../../../shared/tauri/tools";
import CenteredSelect from "../../download/components/CenteredSelect.vue";
import ProgressNetworkDiagnosticDialog from "./ProgressNetworkDiagnosticDialog.vue";
import ProgressFailedRetryDialog from "./ProgressFailedRetryDialog.vue";
import ProgressPacingAndFragmentDialogs from "./ProgressPacingAndFragmentDialogs.vue";
import ProgressConfirmAndPromptDialogs from "./ProgressConfirmAndPromptDialogs.vue";
import ProgressHistoryFilterDialog from "./ProgressHistoryFilterDialog.vue";
import { sharedCollectionStopwatch } from "../utils/collectionGrouping";
import ProgressDeleteAndCleanupDialogs from "./ProgressDeleteAndCleanupDialogs.vue";
import ProgressHistoryList from "./ProgressHistoryList.vue";
import ProgressParseTaskList from "./ProgressParseTaskList.vue";
import ProgressTaskList from "./ProgressTaskList.vue";
import { useProgressHistoryState } from "../composables/useProgressHistoryState";
import { resolveActiveProxySettings } from "../../downloader/composables/previewFlowRequestBuilders";
import {
  computeDisplayedRunningElapsedSeconds,
  resolveNonRunningDisplayedElapsedSeconds
} from "../../downloader/utils/elapsedTiming";
import { isBilibiliSourceUrl, isYoutubeSourceUrl } from "../../downloader/utils/sourceUrls";
import { formatElapsedDuration } from "../../downloader/utils/formatters";
import { pickProgressContextBindings, useProgressPageContext } from "../context/progressPageContext";
import {
  biliFailedRetryCountOptions,
  biliFailedRetryErrorTypeOptions,
  concurrencyOptions,
  fragmentOptions,
  historyCleanupStrategyOptions,
  historyCleanupStrategyTriggerOptions,
  historyPageSizeOptions,
  isPostDownloadAssetStageMessage,
  normalizeFragmentSettingValue,
  previewWindowModeOptions,
  speedLimitOptions,
  youtubeCollectionPacingOptions,
  youtubeFailedRetryErrorTypeOptions
} from "../constants/progressPageOptions";
import type {
  CompletedPromptWindowMode,
  CompletedPromptSoundMode,
  ConcurrentFragmentsSettingOption,
  DownloadConcurrencyOption,
  DownloadSpeedLimitOption,
  DownloadTask,
  ParseTaskItem,
  PreviewWindowMode,
  ProgressSection,
  YoutubeCollectionRequestPacingMode
} from "../../downloader/types";

const props = useProgressPageContext();
const {
  completedAutoShutdownEnabled,
  completedPromptSoundEnabled,
  completedPromptWindowEnabled,
  completedTasks,
  disableDownloadRecordWrite,
  downloadMaxConcurrency,
  downloadSpeedLimit,
  downloadingTasks,
  failedTasks,
  formatBytes,
  formatDuration,
  formatTime,
  isTaskParsing,
  normalizeThumbnailUrl,
  onCancelTask,
  onDeleteHistoryTaskFilesAndRecord,
  onDeleteHistoryTaskRecord,
  onDeleteTaskFilesAndRecord,
  onDeleteTaskRecord,
  onNavigateToSearch,
  onOpenCompletedVideo,
  onOpenOutputDir,
  onParseTaskContextMenu,
  onSelectTask,
  onTaskContextMenu,
  onTestCompletedSound,
  onTogglePauseResume,
  onUpdateDisableDownloadRecordWrite,
  onUpdateDownloadMaxConcurrency,
  onUpdateDownloadSpeedLimit,
  onUpdatePreviewWindowMode,
  outputDir,
  parseTasks,
  previewWindowMode,
  progressSection,
  progressText,
  selectedTaskId,
  statusLabel,
  visibleTasks
} = pickProgressContextBindings(props, [
  "completedAutoShutdownEnabled",
  "completedPromptSoundEnabled",
  "completedPromptWindowEnabled",
  "completedTasks",
  "disableDownloadRecordWrite",
  "downloadMaxConcurrency",
  "downloadSpeedLimit",
  "downloadingTasks",
  "failedTasks",
  "formatBytes",
  "formatDuration",
  "formatTime",
  "isTaskParsing",
  "normalizeThumbnailUrl",
  "onCancelTask",
  "onDeleteHistoryTaskFilesAndRecord",
  "onDeleteHistoryTaskRecord",
  "onDeleteTaskFilesAndRecord",
  "onDeleteTaskRecord",
  "onNavigateToSearch",
  "onOpenCompletedVideo",
  "onOpenOutputDir",
  "onParseTaskContextMenu",
  "onSelectTask",
  "onTaskContextMenu",
  "onTestCompletedSound",
  "onTogglePauseResume",
  "onUpdateDisableDownloadRecordWrite",
  "onUpdateDownloadMaxConcurrency",
  "onUpdateDownloadSpeedLimit",
  "onUpdatePreviewWindowMode",
  "outputDir",
  "parseTasks",
  "previewWindowMode",
  "progressSection",
  "progressText",
  "selectedTaskId",
  "statusLabel",
  "visibleTasks"
] as const);


const confirmPromptDialogsRef = ref<InstanceType<typeof ProgressConfirmAndPromptDialogs> | null>(null);
const showDeleteAllDownloadingDialog = ref(false);
const showDeleteFilesDialog = ref(false);
const deleteFilesDialogSection = ref<ProgressSection>("completed");
const showFailedRetryDialog = ref(false);
const failedRetryDialogPlatform = ref<"bilibili" | "youtube">("bilibili");
import {
  NETWORK_DIAGNOSTIC_TARGETS,
  type NetworkDiagnosticDisplayItem,
  createInitialNetworkDiagnosticItems,
  historyGroupPlatformCount,
  historyGroupSummaryText,
  historyTaskPlatform,
  historyTaskPlatformLabel,
  normalizeHistoryTimestampMs
} from "./progressPageHelpers";

const failedRetryDialogRef = ref<HTMLElement | null>(null);
const failedRetryDialogPosition = ref<{ x: number; y: number } | null>(null);
const showFragmentSettingsDialog = ref(false);
const showYoutubeCollectionPacingDialog = ref(false);
const pendingYoutubeCollectionRequestPacingMode = ref<YoutubeCollectionRequestPacingMode>("steady");

let networkDiagnosticProgressTimer: number | null = null;

function stopNetworkDiagnosticProgressTimer() {
  if (networkDiagnosticProgressTimer !== null) {
    window.clearInterval(networkDiagnosticProgressTimer);
    networkDiagnosticProgressTimer = null;
  }
}

function startNetworkDiagnosticProgressTimer(runId: number, targetKey: NetworkDiagnosticTarget) {
  stopNetworkDiagnosticProgressTimer();
  networkDiagnosticProgressTimer = window.setInterval(() => {
    if (runId !== networkDiagnosticRunId) {
      stopNetworkDiagnosticProgressTimer();
      return;
    }
    networkDiagnosticItems.value = networkDiagnosticItems.value.map((entry) => {
      if (entry.key !== targetKey || entry.status !== "checking") {
        return entry;
      }
      const remaining = Math.max(0, 92 - entry.progress);
      const step = remaining > 30 ? 7 : remaining > 12 ? 4 : remaining > 4 ? 2 : 1;
      const nextProgress = Math.min(92, entry.progress + step);
      return nextProgress === entry.progress ? entry : { ...entry, progress: nextProgress };
    });
  }, 240);
}

const showNetworkDiagnosticDialog = ref(false);
const networkDiagnosticLoading = ref(false);
const networkDiagnosticError = ref("");
const networkDiagnosticItems = ref<NetworkDiagnosticDisplayItem[]>(createInitialNetworkDiagnosticItems());
const networkDiagnosticCheckedAt = ref("");
const youtubeCollectionPacingDialogRef = ref<HTMLElement | null>(null);
const youtubeCollectionPacingPosition = ref<{ x: number; y: number } | null>(null);
let youtubeCollectionPacingPointerId: number | null = null;
let youtubeCollectionPacingDragOffsetX = 0;
let youtubeCollectionPacingDragOffsetY = 0;
let failedRetryDialogPointerId: number | null = null;
let failedRetryDialogDragOffsetX = 0;
let failedRetryDialogDragOffsetY = 0;
const fragmentSettingsDialogRef = ref<HTMLElement | null>(null);
const fragmentSettingsPosition = ref<{ x: number; y: number } | null>(null);
let fragmentSettingsPointerId: number | null = null;
let fragmentSettingsDragOffsetX = 0;
let fragmentSettingsDragOffsetY = 0;
const networkDiagnosticDialogRef = ref<HTMLElement | null>(null);
const networkDiagnosticPosition = ref<{ x: number; y: number } | null>(null);
let networkDiagnosticRunId = 0;
let networkDiagnosticPointerId: number | null = null;
let networkDiagnosticDragOffsetX = 0;
let networkDiagnosticDragOffsetY = 0;
const historyFilterDialogComponentRef = ref<InstanceType<typeof ProgressHistoryFilterDialog> | null>(null);
const deleteFilesSubmitting = ref(false);
const deleteFilesFeedback = ref("");
const {
  historyMode,
  historySearch,
  historyDateFilter,
  historyStatusFilter,
  historyPlatformFilter,
  historyGroupBy,
  historySortBy,
  historyPage,
  historyPageSize,
  historyCleanupStrategy,
  historyCleanupFeedback,
  historyCleanupSubmitting,
  showHistoryCleanupDialog,
  showHistoryFilterDialog,
  historyPageTotal,
  historyPageLoading,
  historyPageError,
  historyContextMenu,
  historyActiveFilterCount,
  historyTotalPages,
  paginatedHistoryTasks,
  historyGroups,
  historyCleanupDescription,
  historyTaskDateLabel,
  closeHistoryContextMenu,
  openHistoryContextMenu,
  toggleHistoryMode,
  openTaskSection,
  resetHistoryFilters,
  openHistoryFilterDialog,
  closeHistoryFilterDialog,
  triggerHistoryRedownload,
  deleteHistoryPageRecord,
  openHistoryCleanupDialog,
  closeHistoryCleanupDialog,
  confirmHistoryCleanup,
  goToPreviousHistoryPage,
  goToNextHistoryPage
} = useProgressHistoryState({
  onOpenFilterDialog: () => historyFilterDialogComponentRef.value?.ensureInitialPosition()
});
const etaNow = ref(Date.now());
const etaDisplayState = new Map<string, { displayedSeconds: number; etaUpdatedAt?: number }>();
let etaTimer: ReturnType<typeof setInterval> | undefined;

const failedRetryDialogMeta = computed(() => {
  if (failedRetryDialogPlatform.value === "bilibili") {
    return {
      label: "B站下载失败重试",
      logo: bilibiliLogo,
      logoAlt: "B站 logo",
      enabled: props.biliFailedRetryEnabled
    };
  }

  return {
    label: "YouTube下载失败重试",
    logo: youtubeLogo,
    logoAlt: "YouTube logo",
    enabled: props.youtubeFailedRetryEnabled
  };
});

let unlistenBatchDeleteProgress: UnlistenFn | null = null;
let unmounted = false;

onMounted(() => {
  etaTimer = setInterval(() => {
    if (etaDisplayState.size > props.downloadingTasks.length) {
      const activeIds = new Set(props.downloadingTasks.map((item) => item.id));
      for (const id of etaDisplayState.keys()) {
        if (!activeIds.has(id)) {
          etaDisplayState.delete(id);
        }
      }
    }
    if (
      !historyMode.value
      && props.progressSection === "downloading"
      && props.downloadingTasks.some((item) => item.status === "running")
    ) {
      etaNow.value = Date.now();
    }
  }, 1000);
  void listen<{ scope: "completed" | "failed" | "completed-clear"; deleted: number; processed: number; total: number }>(
    "task-delete://progress",
    (event) => {
      if (event.payload.scope === "completed-clear") {
        if (!clearCompletedSubmitting.value) return;
        clearCompletedProgress.value = {
          deleted: event.payload.deleted,
          processed: event.payload.processed,
          total: event.payload.total
        };
        return;
      }
      if (!deleteFilesSubmitting.value) return;
      const expectedScope = deleteFilesDialogSection.value === "failed" ? "failed" : "completed";
      if (event.payload.scope !== expectedScope) return;
      deleteFilesProgress.value = {
        deleted: event.payload.deleted,
        processed: event.payload.processed,
        total: event.payload.total
      };
    }
  ).then((unlisten) => {
    if (unmounted) {
      unlisten();
      return;
    }
    unlistenBatchDeleteProgress = unlisten;
  });
});

onUnmounted(() => {
  unmounted = true;
  unlistenBatchDeleteProgress?.();
  unlistenBatchDeleteProgress = null;
  if (etaTimer) {
    clearInterval(etaTimer);
  }
  etaDisplayState.clear();
  networkDiagnosticRunId += 1;
  stopNetworkDiagnosticProgressTimer();
});

/**
 * 更新displayedeta状态。
 */
function updateDisplayedEtaState(taskId: string, nextSeconds: number, etaUpdatedAt?: number) {
  etaDisplayState.set(taskId, {
    displayedSeconds: nextSeconds,
    etaUpdatedAt
  });
}

/**
 * 清理displayedeta状态。
 */
function clearDisplayedEtaState(taskId: string) {
  etaDisplayState.delete(taskId);
}
const parseHeaderMessage = computed(() => {
  if (!props.parseTasks.length) {
    return "正在解析";
  }

  if (props.parseTasks.length === 1) {
    return props.parseTasks[0].message || "正在解析";
  }

  const latestMessage = props.parseTasks[0].message || "正在解析";
  return `${latestMessage}（${props.parseTasks.length} 个任务）`;
});

const canStartAll = computed(() =>
  props.downloadingTasks.some((item) => item.status === "paused")
);

const canPauseAll = computed(() =>
  props.downloadingTasks.some((item) => item.status === "running" || item.status === "idle")
);
const canDeleteRecords = computed(() => props.completedTasks.length > 0);
const totalDownloadSpeed = computed(() => {
  const totalBytesPerSecond = props.downloadingTasks
      .filter((item) => item.status === "running")
      .reduce((sum, item) => sum + parseSpeedToBytes(item.speed), 0);

  return totalBytesPerSecond > 0 ? formatSpeed(totalBytesPerSecond) : "-";
});

function downloadingTaskStatusText(task: DownloadTask) {
  const message = task.lastMessage?.trim();
  if (
    props.progressSection === "downloading"
    && task.status === "running"
    && message
    && isPostDownloadAssetStageMessage(message)
  ) {
    return message;
  }
  if (
    props.progressSection === "downloading"
    && task.status === "running"
    && task.progress <= 0
    && !task.speed
    && !task.eta
    && message
  ) {
    return message;
  }

  return null;
}

/**
 * 返回历史任务平台对应的图标资源。
 */
function historyTaskPlatformLogo(task: DownloadTask) {
  const platform = historyTaskPlatform(task);
  if (platform === "youtube") {
    return { src: youtubeLogo, alt: "YouTube logo" };
  }
  if (platform === "bilibili") {
    return { src: bilibiliLogo, alt: "B站 logo" };
  }
  return null;
}

const pacingFragmentDialogsRef = ref<InstanceType<typeof ProgressPacingAndFragmentDialogs> | null>(null);

function openYoutubeCollectionPacingDialog() {
  void pacingFragmentDialogsRef.value?.openYoutubeCollectionPacingDialog();
}

function closeYoutubeCollectionPacingDialog() {
  pacingFragmentDialogsRef.value?.closeYoutubeCollectionPacingDialog();
}

const VISIBLE_TASK_RENDER_BATCH = 80;
const visibleTaskRenderLimit = ref(VISIBLE_TASK_RENDER_BATCH);
const renderedVisibleTasks = computed(() =>
  props.visibleTasks.slice(0, visibleTaskRenderLimit.value)
);
const remainingVisibleTaskCount = computed(() =>
  Math.max(0, props.visibleTasks.length - renderedVisibleTasks.value.length)
);

function loadMoreVisibleTasks() {
  visibleTaskRenderLimit.value += VISIBLE_TASK_RENDER_BATCH;
}

watch(
  () => props.progressSection,
  () => {
    visibleTaskRenderLimit.value = VISIBLE_TASK_RENDER_BATCH;
  }
);

/**
 * 解析progresspercent。
 */
function parseProgressPercent(task: ParseTaskItem) {
  return Math.min(100, Math.max(0, Math.round(task.progress || 0)));
}

/**
 * 解析任务platformlogo。
 */
function parseTaskPlatformLogo(url: string) {
  if (isYoutubeSourceUrl(url)) {
    return { src: youtubeLogo, alt: "YouTube logo" };
  }

  if (isBilibiliSourceUrl(url)) {
    return { src: bilibiliLogo, alt: "B站 logo" };
  }

  return null;
}

/**
 * 格式化downloaded字节大小。
 */
function formatDownloadedBytes(task: DownloadTask) {
  const downloadedBytes = taskProgressDownloadedBytes(task);
  if (downloadedBytes === undefined || !task.totalBytes || task.totalBytes <= 0) {
    return "";
  }

  return `${props.formatBytes(downloadedBytes)} / ${props.formatBytes(task.totalBytes)}`;
}

/**
 * 计算任务当前已下载的字节数。
 */
function taskProgressDownloadedBytes(task: DownloadTask) {
  if (task.downloadedBytes !== undefined && task.downloadedBytes >= 0) {
    if (!task.totalBytes || task.totalBytes <= 0) {
      return task.downloadedBytes;
    }
    return Math.min(task.totalBytes, task.downloadedBytes);
  }

  if (!task.totalBytes || task.totalBytes <= 0) {
    return undefined;
  }

  const progress = Math.min(100, Math.max(0, task.progress || 0));
  return Math.min(task.totalBytes, Math.round(task.totalBytes * (progress / 100)));
}

/**
 * 估算任务按平均速度下载的总字节数。
 */
function taskAverageDownloadedBytes(task: DownloadTask) {
  if (task.status === "finished") {
    const baseTotalBytes = task.totalBytes ?? task.videoTotalBytes;
    if (!baseTotalBytes || baseTotalBytes <= 0) {
      return undefined;
    }
    return baseTotalBytes;
  }

  return taskProgressDownloadedBytes(task);
}

/**
 * 判断运行中的任务是否处于下载后的合并/封装阶段。
 */
function isPostDownloadMergeStage(task: DownloadTask) {
  const message = task.lastMessage?.trim() ?? "";
  return message.startsWith("FFmpeg ")
    || message.includes("合并")
    || message.includes("封装")
    || message.includes("转码")
    || message.includes("转换")
    || message.includes("收尾")
    || message.includes("正在处理")
    || isPostDownloadAssetStageMessage(message);
}

/**
 * 返回用于计算平均速度的下载耗时秒数。
 */
function taskAverageSpeedElapsedSeconds(task: DownloadTask) {
  if (task.status === "running") {
    if (isPostDownloadMergeStage(task)) {
      if (task.downloadElapsedSeconds !== undefined && task.downloadElapsedSeconds > 0) {
        return task.downloadElapsedSeconds;
      }
      if (task.videoDownloadElapsedSeconds !== undefined && task.videoDownloadElapsedSeconds > 0) {
        return task.videoDownloadElapsedSeconds;
      }
    }
    return taskElapsedSeconds(task);
  }
  return taskDownloadElapsedSeconds(task);
}

/**
 * 计算任务累计耗时秒数。
 */
function shouldFreezeRunningElapsed(task: DownloadTask) {
  if (task.status !== "running") {
    return false;
  }
  if (isPostDownloadMergeStage(task)) {
    return true;
  }

  const hasRealTransferSignal = Boolean(task.speed?.trim())
    || (task.downloadedBytes ?? 0) > 0
    || (task.downloadElapsedSeconds ?? 0) > 0
    || (task.videoDownloadElapsedSeconds ?? 0) > 0
    || (task.progress ?? 0) > 0;
  return !hasRealTransferSignal;
}

function taskElapsedSeconds(task: DownloadTask) {
  return computeDisplayedRunningElapsedSeconds(
    task,
    etaNow.value,
    shouldFreezeRunningElapsed(task)
  );
}

/**
 * 格式化任务累计耗时文本。
 */
function taskElapsedText(task: DownloadTask) {
  return formatElapsedDuration(taskElapsedSeconds(task));
}

/**
 * 计算任务下载阶段的耗时秒数。
 */
function taskDownloadElapsedSeconds(task: DownloadTask) {
  if (task.downloadElapsedSeconds !== undefined && task.downloadElapsedSeconds > 0) {
    return task.downloadElapsedSeconds;
  }
  if (task.videoDownloadElapsedSeconds !== undefined && task.videoDownloadElapsedSeconds > 0) {
    return task.videoDownloadElapsedSeconds;
  }
  if (task.downloadedBytes === undefined || task.downloadedBytes <= 0) {
    return undefined;
  }
  const elapsedSeconds = taskElapsedSeconds(task);
  return elapsedSeconds !== undefined && elapsedSeconds > 0 ? elapsedSeconds : undefined;
}

/**
 * 格式化任务下载阶段的耗时文本。
 */
function taskDownloadElapsedText(task: DownloadTask) {
  return formatElapsedDuration(taskDownloadElapsedSeconds(task));
}

/**
 * 计算任务当前运行中的耗时秒数。
 */
function taskRunningElapsedSeconds(task: DownloadTask) {
  if (
    task.status === "running"
    && isPostDownloadMergeStage(task)
    && task.downloadElapsedSeconds !== undefined
    && task.downloadElapsedSeconds >= 0
  ) {
    return task.downloadElapsedSeconds;
  }
  return taskElapsedSeconds(task);
}

/**
 * 格式化任务当前运行耗时文本。
 */
function taskRunningElapsedText(task: DownloadTask) {
  return formatElapsedDuration(taskRunningElapsedSeconds(task) ?? 0);
}

/**
 * 返回任务列表统一使用的耗时文本。
 */
function taskDisplayedElapsedText(task: DownloadTask) {
  if (task.status === "running") {
    return taskRunningElapsedText(task);
  }
  const seconds = resolveNonRunningDisplayedElapsedSeconds(task) ?? taskElapsedSeconds(task);
  return formatElapsedDuration(seconds);
}

/**
 * 判断任务是否记录了独立的下载阶段耗时。
 */
function taskHasSeparateDownloadElapsed(task: DownloadTask) {
  const totalElapsedSeconds = taskElapsedSeconds(task);
  const downloadElapsedSeconds = taskDownloadElapsedSeconds(task);
  return totalElapsedSeconds !== undefined
      && downloadElapsedSeconds !== undefined
      && totalElapsedSeconds > downloadElapsedSeconds;
}

/**
 * 返回任务平均速度的展示文本。
 */
function taskAverageSpeedText(task: DownloadTask) {
  const persistedAverageSpeed = task.averageSpeed?.trim()
    ? normalizeSpeedUnitText(task.averageSpeed)
    : "";
  if (persistedAverageSpeed && persistedAverageSpeed !== "-") {
    return persistedAverageSpeed;
  }
  const elapsedSeconds = taskAverageSpeedElapsedSeconds(task);
  const downloadedBytes = taskAverageDownloadedBytes(task);
  const fallbackAverageSpeed = "-";
  const computedAverageSpeed = (
    downloadedBytes !== undefined
    && elapsedSeconds !== undefined
    && elapsedSeconds > 0
  )
    ? formatSpeed(downloadedBytes / elapsedSeconds)
    : fallbackAverageSpeed;
  if (downloadedBytes === undefined || elapsedSeconds === undefined || elapsedSeconds <= 0) {
    return fallbackAverageSpeed;
  }
  return computedAverageSpeed;
}

/**
 * 返回已完成/失败任务平均速度文本。
 */
function taskCompletedAverageSpeedText(task: DownloadTask) {
  const persistedAverageSpeed = task.averageSpeed?.trim()
    ? normalizeSpeedUnitText(task.averageSpeed)
    : "";
  if (persistedAverageSpeed && persistedAverageSpeed !== "-") {
    return persistedAverageSpeed;
  }
  return taskAverageSpeedText(task);
}

/**
 * 返回任务峰值速度的展示文本。
 */
function taskMaxSpeedText(task: DownloadTask) {
  return normalizeSpeedUnitText(task.maxSpeed);
}

/**
 * 规范化etatext。
 */
function normalizeEtaText(value?: string) {
  if (!value) return "-";

  const normalized = value.trim();
  if (!normalized) return "-";

  const segments = normalized.split(":").map((part) => part.trim());
  if (segments.length === 2) {
    const left = Number(segments[0]);
    const right = segments[1];
    if (Number.isFinite(left)) {
      if (/^\d{1,2}$/.test(right)) {
        return `${String(left).padStart(2, "0")}:${String(Number(right)).padStart(2, "0")}`;
      }
      if (/^\d{3,}$/.test(right)) {
        return props.formatDuration(Math.round(Number(`${left}.${right}`)));
      }
      if (/^\d{1,2}\.\d+$/.test(right)) {
        return props.formatDuration(left * 60 + Math.round(Number(right)));
      }
    }
  }
  if (segments.length === 3) {
    const hours = Number(segments[0]);
    const minutes = Number(segments[1]);
    const seconds = Number(segments[2]);
    if (
        Number.isFinite(hours)
        && Number.isFinite(minutes)
        && Number.isFinite(seconds)
    ) {
      return props.formatDuration(hours * 3600 + minutes * 60 + Math.round(seconds));
    }
  }

  const hhmmssMatch = normalized.match(/^(\d{1,2}):(\d{2})(?::(\d{2}(?:\.\d+)?))?$/);
  if (hhmmssMatch) {
    const first = Number(hhmmssMatch[1]);
    const second = Number(hhmmssMatch[2]);
    const third = hhmmssMatch[3] !== undefined ? Number(hhmmssMatch[3]) : undefined;
    if (
        Number.isFinite(first)
        && Number.isFinite(second)
        && (third === undefined || Number.isFinite(third))
    ) {
      const totalSeconds = third === undefined
          ? first * 60 + Math.round(second)
          : first * 3600 + second * 60 + Math.round(third);
      return props.formatDuration(totalSeconds);
    }
  }

  const secondsMatch = normalized.match(/^(\d+(?:\.\d+)?)\s*s(?:ec(?:onds?)?)?$/i);
  if (secondsMatch) {
    return props.formatDuration(Math.round(Number(secondsMatch[1])));
  }

  const plainNumberMatch = normalized.match(/^\d+(?:\.\d+)?$/);
  if (plainNumberMatch) {
    return props.formatDuration(Math.round(Number(normalized)));
  }

  return normalized;
}

/**
 * 解析etatexttoseconds。
 */
function parseEtaTextToSeconds(value?: string) {
  if (!value) return undefined;

  const normalized = value.trim();
  if (!normalized) return undefined;

  const segments = normalized.split(":").map((part) => part.trim());
  if (segments.length === 2) {
    const left = Number(segments[0]);
    const right = Number(segments[1]);
    if (Number.isFinite(left) && Number.isFinite(right)) {
      return left * 60 + Math.round(right);
    }
  }
  if (segments.length === 3) {
    const hours = Number(segments[0]);
    const minutes = Number(segments[1]);
    const seconds = Number(segments[2]);
    if (Number.isFinite(hours) && Number.isFinite(minutes) && Number.isFinite(seconds)) {
      return hours * 3600 + minutes * 60 + Math.round(seconds);
    }
  }

  const secondsMatch = normalized.match(/^(\d+(?:\.\d+)?)\s*s(?:ec(?:onds?)?)?$/i);
  if (secondsMatch) {
    return Math.round(Number(secondsMatch[1]));
  }

  const plainNumberMatch = normalized.match(/^\d+(?:\.\d+)?$/);
  if (plainNumberMatch) {
    return Math.round(Number(normalized));
  }

  return undefined;
}

/**
 * 返回任务剩余时间的展示文本。
 */
function taskEtaText(task: DownloadTask) {
  const etaSeconds = parseEtaTextToSeconds(task.eta);
  if (etaSeconds === undefined) {
    clearDisplayedEtaState(task.id);
    return normalizeEtaText(task.eta);
  }

  if (task.status !== "running" || task.etaUpdatedAt === undefined) {
    clearDisplayedEtaState(task.id);
    return props.formatDuration(etaSeconds);
  }

  const elapsedWallSeconds = Math.max(0, Math.floor((etaNow.value - task.etaUpdatedAt) / 1000));
  const rawRemainingSeconds = Math.max(0, etaSeconds - elapsedWallSeconds);
  const cachedState = etaDisplayState.get(task.id);

  if (!cachedState || cachedState.etaUpdatedAt !== task.etaUpdatedAt) {
    const nextDisplayedSeconds = cachedState
        ? (
            rawRemainingSeconds <= cachedState.displayedSeconds
                ? rawRemainingSeconds
                : (
                    rawRemainingSeconds - cachedState.displayedSeconds <= 5
                        ? cachedState.displayedSeconds
                        : Math.min(rawRemainingSeconds, cachedState.displayedSeconds + 2)
                )
        )
        : rawRemainingSeconds;
    updateDisplayedEtaState(task.id, nextDisplayedSeconds, task.etaUpdatedAt);
    return props.formatDuration(nextDisplayedSeconds);
  }

  const nextDisplayedSeconds = rawRemainingSeconds >= cachedState.displayedSeconds
      ? cachedState.displayedSeconds
      : rawRemainingSeconds;
  if (nextDisplayedSeconds !== cachedState.displayedSeconds) {
    updateDisplayedEtaState(task.id, nextDisplayedSeconds, task.etaUpdatedAt);
  }
  return props.formatDuration(nextDisplayedSeconds);
}

/**
 * 解析speedto字节大小。
 */
function parseSpeedToBytes(speed?: string) {
  if (!speed) return 0;

  const normalized = speed.trim().replace(/\s+/g, "");
  const matched = normalized.match(/^([\d.]+)([a-zA-Z]+)(?:\/s|ps)?$/i);
  if (!matched) return 0;

  const value = Number(matched[1]);
  if (!Number.isFinite(value) || value <= 0) return 0;

  const unit = matched[2].toUpperCase();
  const multipliers: Record<string, number> = {
    B: 1,
    KB: 1000,
    KIB: 1024,
    MB: 1000 ** 2,
    MIB: 1024 ** 2,
    GB: 1000 ** 3,
    GIB: 1024 ** 3,
    TB: 1000 ** 4,
    TIB: 1024 ** 4
  };

  return value * (multipliers[unit] ?? 0);
}

/**
 * 格式化speed。
 */
function formatSpeed(bytesPerSecond: number) {
  const units = ["B/s", "KB/s", "MB/s", "GB/s", "TB/s"];
  let value = bytesPerSecond;
  let unitIndex = 0;

  while (value >= 1024 && unitIndex < units.length - 1) {
    value /= 1024;
    unitIndex += 1;
  }

  const digits = value >= 100 ? 0 : value >= 10 ? 1 : 2;
  return `${value.toFixed(digits)} ${units[unitIndex]}`;
}

/**
 * 规范化speedunittext。
 */
function normalizeSpeedUnitText(value?: string) {
  if (!value) return "-";

  const normalized = value.trim();
  if (!normalized) return "-";

  return normalized
      .replace(/KiB\/s/g, "KB/s")
      .replace(/MiB\/s/g, "MB/s")
      .replace(/GiB\/s/g, "GB/s")
      .replace(/TiB\/s/g, "TB/s")
      .replace(/KB\/S/g, "KB/s")
      .replace(/MB\/S/g, "MB/s")
      .replace(/GB\/S/g, "GB/s")
      .replace(/TB\/S/g, "TB/s")
      .replace(/KB\/s/g, "KB/s")
      .replace(/MB\/s/g, "MB/s");
}

function requestCancelTask(task: ParseTaskItem) {
  confirmPromptDialogsRef.value?.requestCancelTask(task);
}

function openCancelAllParseDialog() {
  confirmPromptDialogsRef.value?.openCancelAllParseDialog();
}

/**
 * 打开删除全部下载中任务对话框。
 */
function openDeleteAllDownloadingDialog() {
  deleteDownloadingProgress.value = null;
  showDeleteAllDownloadingDialog.value = true;
}

/**
 * 关闭删除全部下载中任务对话框。
 */
function closeDeleteAllDownloadingDialog() {
  if (deleteDownloadingSubmitting.value) return;
  deleteDownloadingProgress.value = null;
  showDeleteAllDownloadingDialog.value = false;
}

const deleteDownloadingSubmitting = ref(false);
const deleteDownloadingProgress = ref<{ deleted: number; processed: number; total: number } | null>(null);
const deleteFilesProgress = ref<{ deleted: number; processed: number; total: number } | null>(null);
const showClearCompletedDialog = ref(false);
const clearCompletedProgress = ref<{ deleted: number; processed: number; total: number } | null>(null);
const batchStartSubmitting = ref(false);
const batchPauseSubmitting = ref(false);
const batchResumeFailedSubmitting = ref(false);
const clearCompletedSubmitting = ref(false);

const batchDownloadControlBusy = computed(() => (
  batchStartSubmitting.value
  || batchPauseSubmitting.value
  || batchResumeFailedSubmitting.value
  || deleteDownloadingSubmitting.value
));

async function handleStartAllTasks() {
  if (batchDownloadControlBusy.value) return;
  batchStartSubmitting.value = true;
  try {
    await props.onStartAllTasks();
  } finally {
    batchStartSubmitting.value = false;
  }
}

async function handlePauseAllTasks() {
  if (batchDownloadControlBusy.value) return;
  batchPauseSubmitting.value = true;
  try {
    await props.onPauseAllTasks();
  } finally {
    batchPauseSubmitting.value = false;
  }
}

async function handleStartFailedTasks() {
  if (batchDownloadControlBusy.value) return;
  batchResumeFailedSubmitting.value = true;
  try {
    await props.onStartFailedTasks();
  } finally {
    batchResumeFailedSubmitting.value = false;
  }
}

function openClearCompletedDialog() {
  clearCompletedProgress.value = null;
  showClearCompletedDialog.value = true;
}

function closeClearCompletedDialog() {
  if (clearCompletedSubmitting.value) return;
  clearCompletedProgress.value = null;
  showClearCompletedDialog.value = false;
}

async function confirmClearCompletedDialog() {
  if (clearCompletedSubmitting.value || deleteFilesSubmitting.value) return;
  clearCompletedSubmitting.value = true;
  clearCompletedProgress.value = {
    deleted: 0,
    processed: 0,
    total: props.completedTasks.length
  };
  try {
    await props.onDeleteRecords();
    showClearCompletedDialog.value = false;
  } finally {
    clearCompletedSubmitting.value = false;
    clearCompletedProgress.value = null;
  }
}

function handleOpenSectionOutputDir() {
  const sectionTasks = props.progressSection === "failed"
    ? props.failedTasks
    : props.completedTasks;
  const selectedTask = props.selectedTaskId
    ? sectionTasks.find((item) => item.id === props.selectedTaskId)
    : undefined;
  const targetDir = selectedTask?.outputDir?.trim();
  props.onOpenOutputDir(targetDir || undefined);
}

/**
 * 确认删除全部下载中任务。
 */
async function confirmDeleteAllDownloadingTasks() {
  if (deleteDownloadingSubmitting.value) return;
  deleteDownloadingSubmitting.value = true;
  deleteDownloadingProgress.value = {
    deleted: 0,
    processed: 0,
    total: props.downloadingTasks.length
  };
  try {
    await props.onDeleteAllDownloadingTasks((progress) => {
      deleteDownloadingProgress.value = progress;
    });
    showDeleteAllDownloadingDialog.value = false;
  } finally {
    deleteDownloadingSubmitting.value = false;
    deleteDownloadingProgress.value = null;
  }
}

/**
 * 打开deletefiles对话框。
 */
function openDeleteFilesDialog() {
  deleteFilesFeedback.value = "";
  deleteFilesProgress.value = null;
  deleteFilesDialogSection.value = props.progressSection;
  showDeleteFilesDialog.value = true;
}

function openFragmentSettingsDialog() {
  void pacingFragmentDialogsRef.value?.openFragmentSettingsDialog();
}

function closeFragmentSettingsDialog() {
  pacingFragmentDialogsRef.value?.closeFragmentSettingsDialog();
}

/**
 * 处理completedprompt窗口change。
 * 已勾选时再次点击直接取消；未勾选时打开设置弹窗，点击确定后才启用。
 */
function handleCompletedPromptWindowChange(event: Event) {
  const input = event.target as HTMLInputElement | null;
  if (props.completedPromptWindowEnabled) {
    props.onUpdateCompletedPromptWindowEnabled(false);
    return;
  }
  if (input) {
    input.checked = false;
  }
  confirmPromptDialogsRef.value?.openCompletedWindowDialog();
}

/**
 * 处理completedprompt声音change。
 * 已勾选时再次点击直接取消；未勾选时打开设置弹窗，点击确定后才启用。
 */
function handleCompletedPromptSoundChange(event: Event) {
  const input = event.target as HTMLInputElement | null;
  if (props.completedPromptSoundEnabled) {
    props.onUpdateCompletedPromptSoundEnabled(false);
    return;
  }
  if (input) {
    input.checked = false;
  }
  confirmPromptDialogsRef.value?.openCompletedSoundDialog();
}

/**
 * 处理completedautoshutdownchange。
 */
function handleCompletedAutoShutdownChange(event: Event) {
  const checked = (event.target as HTMLInputElement | null)?.checked ?? false;
  props.onUpdateCompletedAutoShutdownEnabled(checked);
}

/**
 * 关闭deletefiles对话框。
 */
function closeDeleteFilesDialog() {
  if (deleteFilesSubmitting.value) return;
  showDeleteFilesDialog.value = false;
}

const draftFailedRetryErrorTypes = ref<string[]>([]);
const draftFailedRetryCount = ref<"1" | "3" | "5">("3");

const failedRetryDialogComponentRef = ref<InstanceType<typeof ProgressFailedRetryDialog> | null>(null);

function openFailedRetryDialog(platform: "bilibili" | "youtube") {
  failedRetryDialogComponentRef.value?.open(platform);
}

function closeFailedRetryDialog() {
  failedRetryDialogComponentRef.value?.close();
}

function handleFailedRetryToggle(platform: "bilibili" | "youtube") {
  const isCurrentlyEnabled = platform === "bilibili"
    ? props.biliFailedRetryEnabled
    : props.youtubeFailedRetryEnabled;
  if (isCurrentlyEnabled) {
    if (platform === "bilibili") {
      props.onUpdateBiliFailedRetryEnabled(false);
    } else {
      props.onUpdateYoutubeFailedRetryEnabled(false);
    }
    return;
  }
  openFailedRetryDialog(platform);
}

const networkDiagnosticComponentRef = ref<InstanceType<typeof ProgressNetworkDiagnosticDialog> | null>(null);

function openNetworkDiagnosticDialog() {
  networkDiagnosticComponentRef.value?.open();
}

function closeNetworkDiagnosticDialog() {
  networkDiagnosticComponentRef.value?.close();
}

async function confirmDeleteFilesDialog() {
  if (deleteFilesSubmitting.value) return;

  deleteFilesSubmitting.value = true;
  deleteFilesFeedback.value = "";
  deleteFilesProgress.value = {
    deleted: 0,
    processed: 0,
    total: deleteFilesDialogSection.value === "failed"
      ? props.failedTasks.length
      : props.completedTasks.length
  };

  try {
    const result = deleteFilesDialogSection.value === "failed"
        ? await props.onDeleteFailedFilesAndRecords()
        : await props.onDeleteFilesAndRecords();
    if (result.ok) {
      showDeleteFilesDialog.value = false;
      return;
    }
    deleteFilesFeedback.value = result.message;
  } finally {
    deleteFilesSubmitting.value = false;
    deleteFilesProgress.value = null;
  }
}

const deleteDialogTitle = computed(() => (
    deleteFilesDialogSection.value === "failed"
        ? "删除全部失败记录，并删除本地视频文件"
        : "清空全部列表，并删除已下载的本地文件"
));

const deleteDialogTitleEmoji = computed(() => "🗑️");

const historyCleanupTitleEmoji = computed(() => {
    switch (historyCleanupStrategy.value) {
        case "allRecords":
            return "🗑️";
        case "failedRecords":
            return "⚠️";
        case "filteredRecords":
            return "🔍";
        case "completedRecords":
        default:
            return "🧹";
    }
});

const deleteDialogDescription = computed(() => (
    deleteFilesDialogSection.value === "failed"
        ? "确定后会删除“下载失败”列表中的所有视频，并把对应本地文件一并删除。"
        : "确定后会删除“已完成下载”列表对应的本地文件，并清空当前列表。"
));

const allCollectionPeerTasks = computed(() => {
  const seen = new Set<string>();
  const combined: DownloadTask[] = [];
  for (const item of [...downloadingTasks.value, ...completedTasks.value, ...failedTasks.value]) {
    if (seen.has(item.id)) continue;
    seen.add(item.id);
    combined.push(item);
  }
  return combined;
});

watch(
  () => allCollectionPeerTasks.value.map((item) => (
    `${item.id}:${item.collectionGroupId || ""}:${item.status}:${item.downloadedBytes ?? 0}:${item.speed || ""}:${item.lastMessage || ""}`
  )).join("|"),
  () => {
    sharedCollectionStopwatch.syncAll(
      allCollectionPeerTasks.value,
      Date.now(),
      taskDownloadElapsedSeconds
    );
  },
  { immediate: true }
);

</script>

<template>
  <section class="page-grid progress-page">
    <div class="progress-topbar">
      <div class="progress-nav progress-tab-bar">
        <button
            class="progress-nav-item"
            :class="{ active: !historyMode && progressSection === 'parsing' }"
            @click="openTaskSection('parsing')"
        >
          正在解析
          <span :class="{ 'has-items': parseTasks.length > 0 }">{{ parseTasks.length }}</span>
        </button>
        <button
            class="progress-nav-item"
            :class="{ active: !historyMode && progressSection === 'downloading' }"
            @click="openTaskSection('downloading')"
        >
          正在下载
          <span :class="{ 'has-items': downloadingTasks.length > 0 }">{{ downloadingTasks.length }}</span>
        </button>
        <button
            class="progress-nav-item"
            :class="{ active: !historyMode && progressSection === 'completed' }"
            @click="openTaskSection('completed')"
        >
          已完成下载
          <span :class="{ 'has-items': completedTasks.length > 0 }">{{ completedTasks.length }}</span>
        </button>
        <button
            class="progress-nav-item"
            :class="{ active: !historyMode && progressSection === 'failed' }"
            @click="openTaskSection('failed')"
        >
          下载失败
          <span :class="{ 'has-items': failedTasks.length > 0 }">{{ failedTasks.length }}</span>
        </button>
      </div>
      <button
          type="button"
          class="history-mode-btn"
          :class="{ active: historyMode }"
          :title="historyMode ? '返回任务视图' : '打开历史'"
          :aria-label="historyMode ? '返回任务视图' : '打开历史'"
          @click="toggleHistoryMode"
      >
        <svg viewBox="0 0 24 24" aria-hidden="true">
          <path d="M12 7v5l3 2"></path>
          <path d="M4 12a8 8 0 1 0 2.34-5.66"></path>
          <path d="M4 4v4h4"></path>
        </svg>
        <span>历史</span>
      </button>
    </div>

    <div class="progress-content" :class="{ 'is-history-mode': historyMode }">
      <ProgressHistoryList
          v-if="historyMode"
          :history-search="historySearch"
          :history-active-filter-count="historyActiveFilterCount"
          :disable-download-record-write="disableDownloadRecordWrite"
          :history-page-loading="historyPageLoading"
          :history-page-error="historyPageError"
          :paginated-history-tasks="paginatedHistoryTasks"
          :history-groups="historyGroups"
          :history-group-by="historyGroupBy"
          :selected-task-id="selectedTaskId"
          :normalize-thumbnail-url="normalizeThumbnailUrl"
          :format-bytes="formatBytes"
          :format-duration="formatDuration"
          :format-time="formatTime"
          :status-label="statusLabel"
          :history-group-summary-text="historyGroupSummaryText"
          :history-task-platform-logo="historyTaskPlatformLogo"
          :history-task-platform-label="historyTaskPlatformLabel"
          :history-task-date-label="historyTaskDateLabel"
          :task-download-elapsed-seconds="taskDownloadElapsedSeconds"
          :task-displayed-elapsed-text="taskDisplayedElapsedText"
          :task-completed-average-speed-text="taskCompletedAverageSpeedText"
          :task-max-speed-text="taskMaxSpeedText"
          :on-update-history-search="(value) => { historySearch = value; }"
          :on-open-history-filter-dialog="openHistoryFilterDialog"
          :on-update-disable-download-record-write="onUpdateDisableDownloadRecordWrite"
          :on-select-task="onSelectTask"
          :on-open-completed-video="onOpenCompletedVideo"
          :on-open-history-context-menu="openHistoryContextMenu"
          :on-trigger-history-redownload="triggerHistoryRedownload"
          :on-open-output-dir="onOpenOutputDir"
          :on-delete-history-page-record="deleteHistoryPageRecord"
          :on-reset-history-filters="resetHistoryFilters"
          :on-navigate-to-search="onNavigateToSearch"
      />
      <ProgressParseTaskList
          v-else-if="progressSection === 'parsing'"
          :parse-tasks="parseTasks"
          :parse-header-message="parseHeaderMessage"
          :parse-task-platform-logo="parseTaskPlatformLogo"
          :parse-progress-percent="parseProgressPercent"
          :on-parse-task-context-menu="onParseTaskContextMenu"
          :on-request-cancel-task="requestCancelTask"
          :on-navigate-to-search="onNavigateToSearch"
      />
      <ProgressTaskList
          v-else
          :progress-section="progressSection"
          :output-dir="outputDir"
          :visible-tasks="visibleTasks"
          :all-tasks="allCollectionPeerTasks"
          :rendered-visible-tasks="renderedVisibleTasks"
          :remaining-visible-task-count="remainingVisibleTaskCount"
          :selected-task-id="selectedTaskId"
          :normalize-thumbnail-url="normalizeThumbnailUrl"
          :format-bytes="formatBytes"
          :format-duration="formatDuration"
          :format-time="formatTime"
          :status-label="statusLabel"
          :progress-text="progressText"
          :is-task-parsing="isTaskParsing"
          :history-task-platform-logo="historyTaskPlatformLogo"
          :history-task-platform-label="historyTaskPlatformLabel"
          :task-download-elapsed-seconds="taskDownloadElapsedSeconds"
          :task-displayed-elapsed-text="taskDisplayedElapsedText"
          :task-max-speed-text="taskMaxSpeedText"
          :task-eta-text="taskEtaText"
          :downloading-task-status-text="downloadingTaskStatusText"
          :task-average-speed-text="taskAverageSpeedText"
          :format-downloaded-bytes="formatDownloadedBytes"
          :normalize-speed-unit-text="normalizeSpeedUnitText"
          :task-completed-average-speed-text="taskCompletedAverageSpeedText"
          :on-select-task="onSelectTask"
          :on-open-completed-video="onOpenCompletedVideo"
          :on-task-context-menu="onTaskContextMenu"
          :on-toggle-pause-resume="onTogglePauseResume"
          :on-open-output-dir="onOpenOutputDir"
          :on-cancel-task="onCancelTask"
          :on-delete-task-record="onDeleteTaskRecord"
          :on-delete-history-task-record="onDeleteHistoryTaskRecord"
          :on-delete-task-files-and-record="onDeleteTaskFilesAndRecord"
          :on-delete-history-task-files-and-record="onDeleteHistoryTaskFilesAndRecord"
          :on-load-more-visible-tasks="loadMoreVisibleTasks"
          :on-navigate-to-search="onNavigateToSearch"
      />
    </div>

    <div
        class="progress-bottom-bar"
        :class="{
          'progress-bottom-bar-parsing': !historyMode && progressSection === 'parsing',
          'progress-bottom-bar-completed': !historyMode && progressSection === 'completed',
          'progress-bottom-bar-failed': !historyMode && progressSection === 'failed',
          'progress-bottom-bar-history': historyMode
        }"
    >
      <template v-if="historyMode">
        <div class="history-pagination">
          <label class="progress-runtime-field history-cleanup-field">
            <span>每页</span>
            <CenteredSelect
                :model-value="historyPageSize"
                :options="historyPageSizeOptions"
                menu-placement="up"
                value-align="start"
                @update:model-value="historyPageSize = String($event)"
            />
          </label>
          <button type="button" class="ghost-btn batch-pause-btn" :disabled="historyPage <= 1" @click="goToPreviousHistoryPage">上一页</button>
          <button type="button" class="ghost-btn batch-start-btn" :disabled="historyPage >= historyTotalPages" @click="goToNextHistoryPage">下一页</button>
        </div>

        <div class="history-record-count">
          <span class="helper-text history-record-text">共 {{ historyPageTotal }} 条历史记录，上限1w条</span>
          <span class="helper-text history-record-text">第 {{ historyPage }} / {{ historyTotalPages }} 页</span>
        </div>

        <div class="history-cleanup-bar">
          <label class="progress-runtime-field history-cleanup-field">
            <span>清理策略</span>
            <CenteredSelect
                :model-value="historyCleanupStrategy"
                :options="historyCleanupStrategyOptions"
                :trigger-options="historyCleanupStrategyTriggerOptions"
                menu-placement="up"
                :menu-offset-x="-62"
                @update:model-value="historyCleanupStrategy = String($event)"
            />
          </label>
          <button type="button" class="ghost-btn completed-delete-btn" :disabled="historyPageTotal === 0" @click="openHistoryCleanupDialog">执行清理</button>
        </div>
      </template>
      <template v-else>
      <div
          v-if="progressSection === 'parsing' || progressSection === 'downloading' || progressSection === 'completed'"
          class="progress-runtime-toolbar"
      >
        <label v-if="progressSection === 'parsing'" class="progress-runtime-field progress-preview-window-field">
          <span>预览窗口</span>
          <CenteredSelect
              class="progress-runtime-select"
              :model-value="previewWindowMode"
              :options="previewWindowModeOptions"
              menu-placement="up"
              value-align="start"
              @update:model-value="onUpdatePreviewWindowMode($event as PreviewWindowMode)"
          />
        </label>
        <button
            v-if="progressSection === 'parsing'"
            type="button"
            class="ghost-btn progress-network-diagnostic-btn"
            @click="openNetworkDiagnosticDialog"
        >
          网络检测
        </button>
        <button
            v-if="progressSection === 'parsing'"
            type="button"
            class="ghost-btn progress-youtube-pacing-btn"
            @click="openYoutubeCollectionPacingDialog"
        >
          列表设置
        </button>

        <template v-if="progressSection === 'downloading'">
          <label class="progress-runtime-field progress-speed-field">
            <span>速度</span>
            <CenteredSelect
                class="progress-runtime-select progress-speed-select"
                :model-value="String(downloadSpeedLimit)"
                :options="speedLimitOptions"
                menu-placement="up"
                :menu-offset-x="-18"
                value-align="start"
                @update:model-value="onUpdateDownloadSpeedLimit($event as DownloadSpeedLimitOption)"
            />
          </label>

          <label class="progress-runtime-field progress-compact-field">
            <span>并发量</span>
            <CenteredSelect
                class="progress-runtime-select"
                :model-value="String(downloadMaxConcurrency)"
                :options="concurrencyOptions"
                menu-placement="up"
                @update:model-value="onUpdateDownloadMaxConcurrency(Number($event) as DownloadConcurrencyOption)"
            />
          </label>

          <div class="progress-runtime-field progress-fragment-field">
            <span>视频分片</span>
            <button
                type="button"
                class="history-filter-dialog-btn progress-fragment-dialog-btn"
                @click="openFragmentSettingsDialog"
            >
              <span>视频分片</span>
            </button>
          </div>
        </template>

        <template v-if="progressSection === 'completed'">
          <label class="search-auto-toggle progress-completed-toggle">
            <span class="search-auto-toggle-control">
              <input
                  :checked="completedPromptWindowEnabled"
                  type="checkbox"
                  @change="handleCompletedPromptWindowChange"
              />
            </span>
            <span class="search-auto-toggle-text">下载完成提示窗</span>
          </label>

          <label class="search-auto-toggle progress-completed-toggle">
            <span class="search-auto-toggle-control">
              <input
                  :checked="completedPromptSoundEnabled"
                  type="checkbox"
                  @change="handleCompletedPromptSoundChange"
              />
            </span>
            <span class="search-auto-toggle-text">下载完成提示音</span>
          </label>

          <label class="search-auto-toggle progress-completed-toggle">
            <span class="search-auto-toggle-control">
              <input
                  :checked="completedAutoShutdownEnabled"
                  type="checkbox"
                  @change="handleCompletedAutoShutdownChange"
              />
            </span>
            <span class="search-auto-toggle-text">下载完成自动关机</span>
          </label>
        </template>
      </div>

      <div v-if="progressSection === 'downloading'" class="progress-total-speed">
        <span>🚀 总速度</span>
        <strong>{{ totalDownloadSpeed }}</strong>
      </div>

      <div
          class="progress-batch-actions"
          :class="{ 'progress-batch-actions-failed': progressSection === 'failed' }"
      >
        <template v-if="progressSection === 'parsing'">
          <button type="button" class="ghost-btn batch-cancel-btn" :disabled="!parseTasks.length" @click="openCancelAllParseDialog">全部取消</button>
        </template>
        <template v-else-if="progressSection === 'downloading'">
          <button type="button" class="ghost-btn batch-start-btn" :disabled="!canStartAll || batchDownloadControlBusy" @click="handleStartAllTasks">{{ batchStartSubmitting ? "开始中..." : "全部开始" }}</button>
          <button type="button" class="ghost-btn batch-pause-btn" :disabled="!canPauseAll || batchDownloadControlBusy" @click="handlePauseAllTasks">{{ batchPauseSubmitting ? "暂停中..." : "全部暂停" }}</button>
          <button type="button" class="ghost-btn batch-cancel-btn" :disabled="!downloadingTasks.length || batchDownloadControlBusy" @click="openDeleteAllDownloadingDialog">全部删除</button>
        </template>
        <template v-else-if="progressSection === 'completed'">
          <button type="button" class="ghost-btn progress-open-dir-btn" @click="handleOpenSectionOutputDir">打开目录</button>
          <button type="button" class="ghost-btn completed-clear-btn" :disabled="!canDeleteRecords || clearCompletedSubmitting || deleteFilesSubmitting" @click="openClearCompletedDialog">{{ clearCompletedSubmitting ? "清空中..." : "清空列表" }}</button>
          <button type="button" class="ghost-btn completed-delete-btn" :disabled="!canDeleteRecords || clearCompletedSubmitting || deleteFilesSubmitting" @click="openDeleteFilesDialog">全部删除</button>
        </template>
        <template v-else-if="progressSection === 'failed'">
          <div class="progress-failed-retry-controls">
            <div class="search-auto-toggle progress-failed-toggle">
              <span
                  class="search-auto-toggle-control"
                  role="checkbox"
                  :aria-checked="props.biliFailedRetryEnabled"
                  tabindex="0"
                  :title="props.biliFailedRetryEnabled ? '关闭 B站下载失败重试' : '开启并配置 B站下载失败重试'"
                  @click="handleFailedRetryToggle('bilibili')"
                  @keydown.enter.space.prevent="handleFailedRetryToggle('bilibili')"
              >
                <input
                    :checked="props.biliFailedRetryEnabled"
                    type="checkbox"
                    tabindex="-1"
                    style="pointer-events: none"
                />
              </span>
              <span
                  class="search-auto-toggle-text-button progress-failed-toggle-button"
                  role="button"
                  tabindex="0"
                  title="配置 B站下载失败重试的错误类型与次数"
                  @click="openFailedRetryDialog('bilibili')"
                  @keydown.enter.space.prevent="openFailedRetryDialog('bilibili')"
              >
                B站下载失败重试
              </span>
            </div>

            <div class="search-auto-toggle progress-failed-toggle">
              <span
                  class="search-auto-toggle-control"
                  role="checkbox"
                  :aria-checked="props.youtubeFailedRetryEnabled"
                  tabindex="0"
                  :title="props.youtubeFailedRetryEnabled ? '关闭 YouTube下载失败重试' : '开启并配置 YouTube下载失败重试'"
                  @click="handleFailedRetryToggle('youtube')"
                  @keydown.enter.space.prevent="handleFailedRetryToggle('youtube')"
              >
                <input
                    :checked="props.youtubeFailedRetryEnabled"
                    type="checkbox"
                    tabindex="-1"
                    style="pointer-events: none"
                />
              </span>
              <span
                  class="search-auto-toggle-text-button progress-failed-toggle-button"
                  role="button"
                  tabindex="0"
                  title="配置 YouTube下载失败重试的错误类型与次数"
                  @click="openFailedRetryDialog('youtube')"
                  @keydown.enter.space.prevent="openFailedRetryDialog('youtube')"
              >
                YouTube下载失败重试
              </span>
            </div>
          </div>

          <div class="progress-failed-actions">
            <button type="button" class="ghost-btn progress-open-dir-btn" @click="handleOpenSectionOutputDir">打开目录</button>
            <button type="button" class="ghost-btn batch-start-btn" :disabled="!failedTasks.length || batchDownloadControlBusy || deleteFilesSubmitting" @click="handleStartFailedTasks">{{ batchResumeFailedSubmitting ? "恢复中..." : "继续下载" }}</button>
            <button type="button" class="ghost-btn completed-delete-btn" :disabled="!failedTasks.length || batchDownloadControlBusy || deleteFilesSubmitting" @click="openDeleteFilesDialog">全部删除</button>
          </div>
        </template>
      </div>
      </template>
    </div>
  </section>

  <ProgressFailedRetryDialog ref="failedRetryDialogComponentRef" />

  <ProgressHistoryFilterDialog
      ref="historyFilterDialogComponentRef"
      :visible="showHistoryFilterDialog"
      :active-count="historyActiveFilterCount"
      v-model:date-filter="historyDateFilter"
      v-model:status-filter="historyStatusFilter"
      v-model:platform-filter="historyPlatformFilter"
      v-model:group-by="historyGroupBy"
      v-model:sort-by="historySortBy"
      @close="closeHistoryFilterDialog"
      @reset="resetHistoryFilters"
  />

  <ProgressNetworkDiagnosticDialog ref="networkDiagnosticComponentRef" />

  <ProgressPacingAndFragmentDialogs ref="pacingFragmentDialogsRef" />
  <ProgressConfirmAndPromptDialogs ref="confirmPromptDialogsRef" />

  <ProgressDeleteAndCleanupDialogs
      :show-delete-all-downloading-dialog="showDeleteAllDownloadingDialog"
      :delete-downloading-submitting="deleteDownloadingSubmitting"
      :delete-downloading-progress="deleteDownloadingProgress"
      :show-clear-completed-dialog="showClearCompletedDialog"
      :clear-completed-submitting="clearCompletedSubmitting"
      :clear-completed-progress="clearCompletedProgress"
      :show-delete-files-dialog="showDeleteFilesDialog"
      :delete-dialog-title-emoji="deleteDialogTitleEmoji"
      :delete-dialog-title="deleteDialogTitle"
      :delete-dialog-description="deleteDialogDescription"
      :delete-files-submitting="deleteFilesSubmitting"
      :delete-files-progress="deleteFilesProgress"
      :delete-files-feedback="deleteFilesFeedback"
      :show-history-cleanup-dialog="showHistoryCleanupDialog"
      :history-cleanup-title-emoji="historyCleanupTitleEmoji"
      :history-cleanup-description="historyCleanupDescription"
      :history-cleanup-feedback="historyCleanupFeedback"
      :history-cleanup-submitting="historyCleanupSubmitting"
      :history-context-menu="historyContextMenu"
      @close-delete-all-downloading="closeDeleteAllDownloadingDialog"
      @confirm-delete-all-downloading="confirmDeleteAllDownloadingTasks"
      @close-clear-completed="closeClearCompletedDialog"
      @confirm-clear-completed="confirmClearCompletedDialog"
      @close-delete-files="closeDeleteFilesDialog"
      @confirm-delete-files="confirmDeleteFilesDialog"
      @close-history-cleanup="closeHistoryCleanupDialog"
      @confirm-history-cleanup="confirmHistoryCleanup"
      @close-history-context-menu="closeHistoryContextMenu"
      @trigger-history-redownload="triggerHistoryRedownload"
      @delete-history-record="deleteHistoryPageRecord"
  />
</template>

<style src="./ProgressPage.css"></style>
