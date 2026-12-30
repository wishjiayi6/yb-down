import type { Ref } from "vue";
import type {
  DownloadTask,
  ProgressPayload
} from "../types";
import { MAX_HISTORY_TASKS } from "../constants";
import { getActiveDownloads, getCompletedHistory, getHistory } from "../../../shared/tauri/downloads";
import {
  resolveFrozenMergeDownloadElapsed,
  resolveMonotonicPausedElapsedSeconds,
  resolveRunningElapsedAnchor
} from "../utils/elapsedTiming";
import {
  DISPLAY_FFMPEG_PROGRESS_PREFIX,
  buildDownloadResultLog,
  isRetryProgressMessage,
  buildRetryProgressLog,
  normalizeProgressMessageValue,
  parseEtaToSeconds,
  buildEtaSamples,
  stabilizeEta,
  parseSpeedToBytesPerSecond,
  maxSpeedValue,
  formatAverageSpeedValue,
  isRuntimeSpeedLimitRestartMessage,
  isExplicitResumeStatusTransition,
  shouldResumeElapsedLocally,
  sanitizeRunningStartedAt,
  sanitizeElapsedSecondsValue,
} from "./taskStoreHelpers";

interface SearchFormState {
  outputDir: string;
}

interface UseDownloaderTaskStoreOptions {
  task: Ref<DownloadTask | null>;
  activeTasks: Ref<DownloadTask[]>;
  history: Ref<DownloadTask[]>;
  completedHistory: Ref<DownloadTask[]>;
  selectedTaskId: Ref<string | null>;
  searchForm: SearchFormState;
  appendLog: (line: string, options?: {
    rawLine?: string;
    iconSrc?: string;
    iconAlt?: string;
  }) => void;
}

interface ElapsedSecondsNormalizationContext {
  currentElapsedSeconds?: number;
  startedAt?: number;
  duration?: number;
}

type TerminalTaskStatus = "finished" | "failed" | "cancelled";

/** 管理下载任务历史和实时进度状态。 */
export function useDownloaderTaskStore(options: UseDownloaderTaskStoreOptions) {
  const {
    task,
    activeTasks,
    history,
    completedHistory,
    selectedTaskId,
    searchForm,
    appendLog
  } = options;

  const deletedTaskIds = new Set<string>();
  const terminalTaskStatusById = new Map<string, TerminalTaskStatus>();
  let terminalRefreshQueued = false;
  let terminalRefreshLoopRunning = false;
  let terminalRefreshTimerId: ReturnType<typeof setTimeout> | null = null;
  let terminalRefreshDisposed = false;

  function markTerminalTaskStatus(id: string, status: TerminalTaskStatus) {
    terminalTaskStatusById.set(id, status);
  }

  function clearTerminalTaskStatus(id: string) {
    terminalTaskStatusById.delete(id);
  }

  function clearTaskTerminalState(id: string) {
    clearTerminalTaskStatus(id);
  }

  function stopTerminalStateRefresh() {
    terminalRefreshDisposed = true;
    terminalRefreshQueued = false;
    if (terminalRefreshTimerId !== null) {
      clearTimeout(terminalRefreshTimerId);
      terminalRefreshTimerId = null;
    }
  }

  async function runTerminalStateRefreshLoop() {
    if (terminalRefreshLoopRunning || terminalRefreshDisposed) {
      return;
    }

    terminalRefreshLoopRunning = true;
    try {
      while (terminalRefreshQueued && !terminalRefreshDisposed) {
        terminalRefreshQueued = false;
        await new Promise<void>((resolve) => {
          terminalRefreshTimerId = setTimeout(() => {
            terminalRefreshTimerId = null;
            resolve();
          }, 300);
        });
        if (terminalRefreshDisposed) {
          break;
        }
        try {
          await refreshHistory();
        } catch {
          // Ignore transient refresh errors during teardown or IPC failures.
        }
      }
    } finally {
      terminalRefreshLoopRunning = false;
    }
  }

  function scheduleTerminalStateRefresh(taskId: string, status: "finished" | "failed" | "cancelled") {
    const _ = { taskId, status };
    if (terminalRefreshDisposed) {
      return;
    }
    terminalRefreshQueued = true;
    void runTerminalStateRefreshLoop();
  }

  function shouldHideHistorySnapshotTask(taskId: string) {
    return terminalTaskStatusById.get(taskId) === "finished";
  }

  /**
   * 清理legacycompleted历史记录storage。
   */
  function clearLegacyCompletedHistoryStorage() {
    if (typeof window === "undefined") {
      return;
    }

    try {
      window.localStorage.removeItem("video_downloader.completed_tasks");
      window.localStorage.removeItem("video_downloader.completed_tasks_hidden_ids");
    } catch {
      // Ignore storage failures and keep runtime state usable.
    }
  }

  clearLegacyCompletedHistoryStorage();

  /**
   * 替换completed历史记录。
   */
  function replaceCompletedHistory(nextTasks: DownloadTask[]) {
    completedHistory.value = nextTasks;
  }

  /**
   * 将任务写入已完成列表，已存在时覆盖旧值。
   */
  function upsertCompletedTask(taskItem: DownloadTask) {
    if (taskItem.status !== "finished") {
      return;
    }

    const normalizedTask = normalizeTaskElapsedSeconds(taskItem);
    markTerminalTaskStatus(normalizedTask.id, "finished");
    const nextTasks = [...completedHistory.value];
    const existingIndex = nextTasks.findIndex((item) => item.id === normalizedTask.id);
    if (existingIndex >= 0) {
      nextTasks[existingIndex] = normalizedTask;
    } else {
      nextTasks.unshift(normalizedTask);
    }
    replaceCompletedHistory(nextTasks);
  }

  /**
   * 同步completed历史记录fromcompletedsnapshot。
   */
  function syncCompletedHistoryFromCompletedSnapshot(snapshot: DownloadTask[]) {
    const snapshotItems = snapshot
      .filter((item) => item.status === "finished" && !deletedTaskIds.has(item.id))
      .map((item) => normalizeTaskElapsedSeconds(item));
    const snapshotFinishedIds = new Set(snapshotItems.map((item) => item.id));
    for (const item of snapshotItems) {
      markTerminalTaskStatus(item.id, "finished");
    }
    const localFinishedItems = completedHistory.value
      .filter(
        (item) =>
          !deletedTaskIds.has(item.id)
          && terminalTaskStatusById.get(item.id) === "finished"
          && !snapshotFinishedIds.has(item.id)
      )
      .map((item) => normalizeTaskElapsedSeconds(item));
    replaceCompletedHistory([...snapshotItems, ...localFinishedItems]);
  }

  /**
   * 移除对应的数据、状态或占用记录。
   */
  function removeCompletedTask(id: string) {
    const nextTasks = completedHistory.value.filter((item) => item.id !== id);
    completedHistory.value = nextTasks;
    clearTerminalTaskStatus(id);
    if (selectedTaskId.value === id) {
      selectedTaskId.value = null;
    }
  }

  /**
   * 清理completedtasks。
   */
  function clearCompletedTasks() {
    const completedIds = new Set(completedHistory.value.map((item) => item.id));
    completedHistory.value = [];
    for (const id of completedIds) {
      clearTerminalTaskStatus(id);
    }
    if (selectedTaskId.value && completedIds.has(selectedTaskId.value)) {
      selectedTaskId.value = null;
    } else if (
      task.value?.status !== "running"
      && selectedTaskId.value
      && !activeTasks.value.some((item) => item.id === selectedTaskId.value)
      && !history.value.some((item) => item.id === selectedTaskId.value)
    ) {
      selectedTaskId.value = null;
    }
  }

  /** 清理内部 ffmpeg 进度前缀，转换为界面可展示的消息。 */
  function normalizeProgressMessage(message?: string) {
    return normalizeProgressMessageValue(message);
  }

  /**
   * 判断FFmpegprogress提示文案是否成立。
   */
  function isFfmpegProgressMessage(message?: string) {
    return Boolean(message?.startsWith(DISPLAY_FFMPEG_PROGRESS_PREFIX));
  }

  /**
   * 判断下载stage提示文案是否成立。
   */
  function isDownloadStageMessage(message?: string) {
    if (!message) return false;
    return message.includes("download")
      || message.includes("Downloading")
      || message.includes("Resuming");
  }

  /**
   * 判断是否应执行cleartransienttransfer状态。
   */
  function isClipProgressMessage(message?: string) {
    if (!message) return false;
    return message.startsWith("精准剪辑") || message.startsWith("极速剪辑");
  }

  function shouldClearTransientTransferState(message?: string) {
    if (!message) return false;
    return isFfmpegProgressMessage(message)
      || message.startsWith("精准剪辑")
      || message.startsWith("极速剪辑")
      || message.startsWith("正在继续剪辑")
      || message.startsWith("正在分析编码")
      || message.includes("音频转码")
      || message.includes("音频转换")
      || message.includes("音频收尾")
      || message.includes("正在处理附加资源")
      || message.startsWith("[ExtractAudio]")
      || message.startsWith("Deleting original file ");
  }

  /**
   * 判断是否存在transferactuallystarted。
   */
function isPreTransferStatusMessage(message?: string) {
    const normalized = message?.trim();
    if (!normalized) {
      return false;
    }
    return (
      normalized === "正在断点续传"
      || normalized === "正在补全视频信息"
      || normalized === "正在开始下载"
      || normalized === "正在建立 B 站直链下载"
      || normalized === "正在探测 YouTube 直链加速通道"
      || normalized === "使用原生下载通道"
      || normalized === "等待下载"
      || normalized === "等待下载槽位"
      || normalized === "等待解析"
      || normalized === "Resuming"
      || normalized === "Queued"
      || normalized.startsWith("等待下载")
    );
  }

function hasTransferActuallyStarted(
    payload: ProgressPayload,
    message?: string,
    currentTask?: DownloadTask | null
  ) {
    if (payload.status === "finished") {
      return true;
    }
    if (shouldClearTransientTransferState(message)) {
      return true;
    }
    if (message?.includes("正在下载音频")) {
      return true;
    }
    if (parseSpeedToBytesPerSecond(payload.speed) !== undefined) {
      return true;
    }
    if (Boolean(payload.eta?.trim()) && typeof payload.progress === "number" && payload.progress > 0) {
      return true;
    }
    // 断点续传/补全信息/排队等准备阶段的事件会携带暂停前已下载的旧 downloadedBytes，
    // 在尚未出现实时速度或字节增长前，不应提前启动前端计时器，否则与后端首帧进度对齐时会回跳。
    if (isPreTransferStatusMessage(message)) {
      return false;
    }
    if (typeof payload.downloadedBytes === "number" && payload.downloadedBytes > 0) {
      const awaitingResumeTransfer = Boolean(
        currentTask
        && currentTask.startedAt === undefined
        && currentTask.elapsedSecondsUpdatedAt === undefined
      );
      if (awaitingResumeTransfer) {
        const previousBytes = currentTask?.downloadedBytes ?? 0;
        return payload.downloadedBytes > previousBytes;
      }
      return true;
    }
    return false;
  }

  /**
   * 规范化elapsedseconds。
   */
  function normalizeElapsedSeconds(
    value?: number,
    context: ElapsedSecondsNormalizationContext = {}
  ) {
    const rawValue = sanitizeElapsedSecondsValue(value);
    if (rawValue === undefined) {
      return sanitizeElapsedSecondsValue(context.currentElapsedSeconds);
    }
    const nowSeconds = Math.floor(Date.now() / 1000);
    const sanitizedCurrentElapsedSeconds = sanitizeElapsedSecondsValue(context.currentElapsedSeconds);
    const plausibleElapsedFromStartedAt = context.startedAt !== undefined
      ? Math.max(0, nowSeconds - context.startedAt)
      : undefined;
    const candidateValues = rawValue >= 100
      ? [
          rawValue,
          rawValue / 100,
          rawValue / 1000
        ]
      : [rawValue];

    let bestCandidate = candidateValues[0];
    let bestScore = Number.POSITIVE_INFINITY;

    for (const candidate of candidateValues) {
      let score = 0;

      if (plausibleElapsedFromStartedAt !== undefined && sanitizedCurrentElapsedSeconds === undefined) {
        score += Math.abs(candidate - plausibleElapsedFromStartedAt);
        if (candidate > plausibleElapsedFromStartedAt + 300) {
          score += (candidate - plausibleElapsedFromStartedAt - 300) * 5;
        }
      }

      if (sanitizedCurrentElapsedSeconds !== undefined) {
        score += Math.abs(candidate - sanitizedCurrentElapsedSeconds) * 0.5;
        if (candidate < sanitizedCurrentElapsedSeconds) {
          score += (sanitizedCurrentElapsedSeconds - candidate) * 4;
        }
        if (candidate > sanitizedCurrentElapsedSeconds + 30) {
          score += (candidate - sanitizedCurrentElapsedSeconds - 30) * 3;
        }
      }

      if (context.duration !== undefined && context.duration > 0 && candidate > context.duration * 2) {
        score += (candidate - context.duration * 2) * 2;
      }

      if (candidate >= 86400) {
        score += candidate;
      }

      if (score < bestScore) {
        bestScore = score;
        bestCandidate = candidate;
      }
    }

    return Math.floor(bestCandidate);
  }

  /**
   * 规范化任务elapsedseconds。
   */
  function normalizeTaskElapsedSeconds(taskItem: DownloadTask): DownloadTask {
    const sanitizedStartedAt = sanitizeRunningStartedAt(taskItem.startedAt);
    const normalizedElapsedSeconds = normalizeElapsedSeconds(taskItem.elapsedSeconds, {
      startedAt: sanitizedStartedAt,
      duration: taskItem.duration
    });
    return {
      ...taskItem,
      elapsedSeconds: normalizedElapsedSeconds,
      elapsedSecondsUpdatedAt: taskItem.status === "running"
        && normalizedElapsedSeconds !== undefined
        && taskItem.elapsedSecondsUpdatedAt !== undefined
        && Number.isFinite(taskItem.elapsedSecondsUpdatedAt)
          ? taskItem.elapsedSecondsUpdatedAt
          : undefined,
      downloadElapsedSeconds: normalizeElapsedSeconds(taskItem.downloadElapsedSeconds, {
        duration: taskItem.duration
      }),
      videoDownloadElapsedSeconds: normalizeElapsedSeconds(taskItem.videoDownloadElapsedSeconds, {
        duration: taskItem.duration
      }),
      startedAt: taskItem.status === "running" ? sanitizedStartedAt : undefined
    };
  }

  /**
   * 合并任务快照时保留前端派生出的显示字段。
   */
  function mergeTaskSnapshotPreservingDerivedFields(
    snapshotTask: DownloadTask,
    currentTask?: DownloadTask
  ): DownloadTask {
    const normalizedSnapshotTask = normalizeTaskElapsedSeconds(snapshotTask);
    if (!currentTask) {
      return normalizedSnapshotTask;
    }

    const normalizedCurrentTask = normalizeTaskElapsedSeconds(currentTask);
    return {
      ...normalizedCurrentTask,
      ...normalizedSnapshotTask,
      downloadedBytes: normalizedSnapshotTask.downloadedBytes ?? normalizedCurrentTask.downloadedBytes,
      progress: normalizedSnapshotTask.progress || normalizedCurrentTask.progress || 0,
      totalBytes: normalizedSnapshotTask.totalBytes ?? normalizedCurrentTask.totalBytes,
      mediaMode: normalizedSnapshotTask.mediaMode ?? normalizedCurrentTask.mediaMode,
      speed: normalizedSnapshotTask.speed ?? normalizedCurrentTask.speed,
      maxSpeed: maxSpeedValue(normalizedCurrentTask.maxSpeed, normalizedSnapshotTask.maxSpeed),
      averageSpeed: normalizedSnapshotTask.averageSpeed ?? normalizedCurrentTask.averageSpeed,
      eta: normalizedSnapshotTask.eta ?? normalizedCurrentTask.eta,
      etaUpdatedAt: normalizedSnapshotTask.eta ? normalizedSnapshotTask.etaUpdatedAt : normalizedCurrentTask.etaUpdatedAt,
      etaSamples: normalizedSnapshotTask.eta ? normalizedSnapshotTask.etaSamples : normalizedCurrentTask.etaSamples,
      lastMessage: normalizedSnapshotTask.lastMessage ?? normalizedCurrentTask.lastMessage,
      lastErrorMessage: normalizedSnapshotTask.lastErrorMessage ?? normalizedCurrentTask.lastErrorMessage,
      elapsedSecondsUpdatedAt: normalizedSnapshotTask.elapsedSecondsUpdatedAt
        ?? normalizedCurrentTask.elapsedSecondsUpdatedAt
    };
  }

  /**
   * 合并历史任务快照与本地状态，保留必要的派生字段。
   */
  function mergeHistorySnapshotItem(snapshotTask: DownloadTask, currentTask?: DownloadTask): DownloadTask {
    const normalizedSnapshotTask = mergeTaskSnapshotPreservingDerivedFields(snapshotTask, currentTask);
    if (
      currentTask
      && normalizedSnapshotTask.status === "running"
      && ["paused", "cancelled"].includes(currentTask.status)
      && !isExplicitResumeStatusTransition(
        normalizedSnapshotTask.status,
        normalizedSnapshotTask.lastMessage
      )
    ) {
      return {
        ...normalizedSnapshotTask,
        status: currentTask.status,
        speed: undefined,
        eta: undefined,
        startedAt: undefined,
        lastMessage: currentTask.lastMessage ?? normalizedSnapshotTask.lastMessage
      };
    }
    if (!currentTask || normalizedSnapshotTask.status !== "running") {
      if (
        currentTask
        && ["paused", "cancelled", "failed"].includes(normalizedSnapshotTask.status)
      ) {
        const normalizedCurrentTask = normalizeTaskElapsedSeconds(currentTask);
        const mergedElapsed = resolveMonotonicPausedElapsedSeconds(
          normalizedSnapshotTask.elapsedSeconds,
          normalizedCurrentTask
        );
        return {
          ...normalizedSnapshotTask,
          elapsedSeconds: mergedElapsed ?? normalizedSnapshotTask.elapsedSeconds,
          elapsedSecondsUpdatedAt: undefined,
          startedAt: undefined
        };
      }
      return normalizedSnapshotTask;
    }

    const normalizedCurrentTask = normalizeTaskElapsedSeconds(currentTask);
    const currentStartedAt = sanitizeRunningStartedAt(normalizedCurrentTask.startedAt);
    const snapshotStartedAt = sanitizeRunningStartedAt(normalizedSnapshotTask.startedAt);

    const mergedTask = {
      ...normalizedCurrentTask,
      ...normalizedSnapshotTask,
      downloadedBytes: normalizedSnapshotTask.downloadedBytes ?? normalizedCurrentTask.downloadedBytes,
      speed: normalizedSnapshotTask.speed ?? normalizedCurrentTask.speed,
      maxSpeed: maxSpeedValue(normalizedCurrentTask.maxSpeed, normalizedSnapshotTask.maxSpeed),
      eta: normalizedSnapshotTask.eta ?? normalizedCurrentTask.eta,
      etaUpdatedAt: normalizedSnapshotTask.eta ? normalizedSnapshotTask.etaUpdatedAt : normalizedCurrentTask.etaUpdatedAt,
      etaSamples: normalizedSnapshotTask.eta ? normalizedSnapshotTask.etaSamples : normalizedCurrentTask.etaSamples,
      lastMessage: normalizedSnapshotTask.lastMessage ?? normalizedCurrentTask.lastMessage,
      startedAt: snapshotStartedAt ?? currentStartedAt,
      elapsedSecondsUpdatedAt: normalizedSnapshotTask.elapsedSecondsUpdatedAt
        ?? normalizedCurrentTask.elapsedSecondsUpdatedAt,
      elapsedSeconds: Math.max(
        normalizedSnapshotTask.elapsedSeconds ?? 0,
        normalizedCurrentTask.elapsedSeconds ?? 0
      ),
      downloadElapsedSeconds: (
        Math.max(
          normalizedSnapshotTask.downloadElapsedSeconds ?? 0,
          normalizedCurrentTask.downloadElapsedSeconds ?? 0
        ) || undefined
      ),
      videoDownloadElapsedSeconds: (
        Math.max(
          normalizedSnapshotTask.videoDownloadElapsedSeconds ?? 0,
          normalizedCurrentTask.videoDownloadElapsedSeconds ?? 0
        ) || undefined
      )
    };
    return mergedTask;
  }

  let refreshHistorySeq = 0;

  /** 从后端重新拉取任务历史并同步选中状态。 */
  async function refreshHistory() {
    const seq = ++refreshHistorySeq;
    const [activeSnapshot, historySnapshot, completedHistorySnapshot] = await Promise.all([
      getActiveDownloads(),
      getHistory(),
      getCompletedHistory()
    ]);
    if (seq !== refreshHistorySeq) {
      return;
    }
    // 在 await 返回之后再捕获当前内存快照，避免覆盖请求在途期间到达的进度或状态更新。
    const previousActiveById = new Map(activeTasks.value.map((item) => [item.id, item]));
    const previousHistoryById = new Map(history.value.map((item) => [item.id, item]));
    const previousCompletedHistoryById = new Map(completedHistory.value.map((item) => [item.id, item]));
    const rawSnapshotIds = new Set<string>([
      ...activeSnapshot.map((item) => item.id),
      ...historySnapshot.map((item) => item.id),
      ...completedHistorySnapshot.map((item) => item.id)
    ]);
    const filteredCompletedSnapshot = completedHistorySnapshot.filter((item) => !deletedTaskIds.has(item.id));
    const completedSnapshotIds = new Set(
      filteredCompletedSnapshot
        .filter((item) => item.status === "finished")
        .map((item) => item.id)
    );
    activeTasks.value = activeSnapshot
      .filter((item) => !deletedTaskIds.has(item.id) && !completedSnapshotIds.has(item.id) && !terminalTaskStatusById.has(item.id))
      .map((item) => mergeHistorySnapshotItem(item, previousActiveById.get(item.id)));
    history.value = historySnapshot
      .filter((item) => !deletedTaskIds.has(item.id) && !completedSnapshotIds.has(item.id) && !shouldHideHistorySnapshotTask(item.id))
      .map((item) => mergeHistorySnapshotItem(item, previousHistoryById.get(item.id)));
    syncCompletedHistoryFromCompletedSnapshot(
      filteredCompletedSnapshot.map((item) => (
        mergeTaskSnapshotPreservingDerivedFields(item, previousCompletedHistoryById.get(item.id))
      ))
    );
    for (const id of [...deletedTaskIds]) {
      if (!rawSnapshotIds.has(id)) {
        deletedTaskIds.delete(id);
      }
    }
    if (selectedTaskId.value
      && !activeTasks.value.some((item) => item.id === selectedTaskId.value)
      && !history.value.some((item) => item.id === selectedTaskId.value)
    ) {
      if (!completedHistory.value.some((item) => item.id === selectedTaskId.value)) {
        selectedTaskId.value = null;
      }
    }
  }

  /** 标记已经被删除的任务，避免旧进度再次写回。 */
  function markDeletedTaskIds(ids: string[]) {
    for (const id of ids) {
      deletedTaskIds.add(id);
      clearTerminalTaskStatus(id);
    }
  }

  /** 将后端推送的进度事件合并到本地任务列表。 */
  function applyProgress(payload: ProgressPayload) {
    const normalizedMessage = normalizeProgressMessage(payload.message);
    const existingIndex = activeTasks.value.findIndex((item) => item.id === payload.id);
    const terminalStatus = terminalTaskStatusById.get(payload.id);
    const alreadyCompleted = terminalStatus === "finished"
      || completedHistory.value.some((item) => item.id === payload.id);
    if (deletedTaskIds.has(payload.id)) {
      return;
    }
    if (terminalStatus && payload.status !== terminalStatus) {
      return;
    }
    if (alreadyCompleted && payload.status !== "finished") {
      return;
    }

    const currentTask = existingIndex >= 0 ? activeTasks.value[existingIndex] : null;
    const previousStatus = currentTask?.status;
    const currentMessage = currentTask?.lastMessage;
    const currentInMergeStage = shouldClearTransientTransferState(currentMessage);
    const incomingWantsToRollbackStage = currentInMergeStage
      && !shouldClearTransientTransferState(normalizedMessage)
      && isDownloadStageMessage(normalizedMessage);
    const isExplicitResumeTransition = payload.status === "running" && (
      isExplicitResumeStatusTransition(payload.status, normalizedMessage)
    );
    const isStalePausedPayloadDuringRuntimeSpeedLimitRestart = Boolean(
      currentTask?.status === "running"
      && isRuntimeSpeedLimitRestartMessage(currentTask?.lastMessage)
      && payload.status === "paused"
      && !isRuntimeSpeedLimitRestartMessage(normalizedMessage)
    );
    const shouldResumeElapsedImmediately = shouldResumeElapsedLocally(
      payload.status,
      normalizedMessage
    );
    const isStaleRunningPayload = Boolean(
      currentTask
      && (currentTask.status === "paused" || currentTask.status === "cancelled")
      && !isExplicitResumeTransition
      && !shouldResumeElapsedImmediately
      && (!payload.status || payload.status === "running")
    );
    const transferActuallyStarted = shouldResumeElapsedImmediately
      || hasTransferActuallyStarted(payload, normalizedMessage, currentTask);
    const nextStatus = (() => {
      if (!currentTask) return payload.status ?? "running";
      if (currentTask.status === "finished" && payload.status && payload.status !== "finished") {
        return currentTask.status;
      }
      if (isStalePausedPayloadDuringRuntimeSpeedLimitRestart) {
        return currentTask.status;
      }
      if (isStaleRunningPayload) {
        return currentTask.status;
      }
      return payload.status ?? currentTask.status;
    })();
    const shouldPreserveFinishedSnapshot = Boolean(
      currentTask?.status === "finished" && payload.status !== "finished"
    );

    const currentStartedAt = sanitizeRunningStartedAt(currentTask?.startedAt);
    const rawNormalizedElapsedSeconds = normalizeElapsedSeconds(payload.elapsedSeconds, {
      currentElapsedSeconds: currentTask?.elapsedSeconds,
      startedAt: currentStartedAt,
      duration: payload.duration ?? currentTask?.duration
    });
    const isNonRunningTerminalOrPausedPayload = payload.status === "paused"
      || payload.status === "cancelled"
      || payload.status === "failed";
    const normalizedElapsedSeconds = transferActuallyStarted
      || isExplicitResumeTransition
      || isNonRunningTerminalOrPausedPayload
      ? rawNormalizedElapsedSeconds
      : currentTask?.elapsedSeconds;
    const existingElapsedSeconds = activeTasks.value[existingIndex]?.elapsedSeconds;
    const monotonicElapsedSeconds = isNonRunningTerminalOrPausedPayload
      ? resolveMonotonicPausedElapsedSeconds(
          normalizedElapsedSeconds,
          activeTasks.value[existingIndex]
        )
      : (() => {
          if (normalizedElapsedSeconds === undefined) {
            return existingElapsedSeconds;
          }
          if (existingElapsedSeconds === undefined) {
            return normalizedElapsedSeconds;
          }
          return Math.max(existingElapsedSeconds, normalizedElapsedSeconds);
        })();
    const nextElapsedSeconds = shouldPreserveFinishedSnapshot
      ? activeTasks.value[existingIndex]?.elapsedSeconds
      : isStaleRunningPayload
      ? activeTasks.value[existingIndex]?.elapsedSeconds
      : (monotonicElapsedSeconds ?? activeTasks.value[existingIndex]?.elapsedSeconds);
    const rawNormalizedDownloadElapsedSeconds = normalizeElapsedSeconds(payload.downloadElapsedSeconds, {
      currentElapsedSeconds: currentTask?.downloadElapsedSeconds,
      duration: payload.duration ?? currentTask?.duration
    });
    const normalizedDownloadElapsedSeconds = transferActuallyStarted
      ? rawNormalizedDownloadElapsedSeconds
      : currentTask?.downloadElapsedSeconds;
    const rawNormalizedVideoDownloadElapsedSeconds = normalizeElapsedSeconds(payload.videoDownloadElapsedSeconds, {
      currentElapsedSeconds: currentTask?.videoDownloadElapsedSeconds,
      duration: payload.duration ?? currentTask?.duration
    });
    const normalizedVideoDownloadElapsedSeconds = transferActuallyStarted
      ? rawNormalizedVideoDownloadElapsedSeconds
      : currentTask?.videoDownloadElapsedSeconds;
    const existingDownloadElapsedSeconds = activeTasks.value[existingIndex]?.downloadElapsedSeconds;
    const existingVideoDownloadElapsedSeconds = activeTasks.value[existingIndex]?.videoDownloadElapsedSeconds;
    const monotonicDownloadElapsedSeconds = (() => {
      if (normalizedDownloadElapsedSeconds === undefined) {
        return existingDownloadElapsedSeconds;
      }
      if (existingDownloadElapsedSeconds === undefined) {
        return normalizedDownloadElapsedSeconds;
      }
      return Math.max(existingDownloadElapsedSeconds, normalizedDownloadElapsedSeconds);
    })();
    const enteringPostDownloadStage = shouldClearTransientTransferState(normalizedMessage);
    const frozenDownloadElapsedSeconds = resolveFrozenMergeDownloadElapsed({
      enteringPostDownloadStage,
      alreadyInMergeStage: currentInMergeStage,
      existingDownloadElapsed: existingDownloadElapsedSeconds,
      incomingDownloadElapsed: normalizedDownloadElapsedSeconds,
      currentTask
    });
    const nextDownloadElapsedSeconds = shouldPreserveFinishedSnapshot
      ? existingDownloadElapsedSeconds
      : isStaleRunningPayload
      ? existingDownloadElapsedSeconds
      : isExplicitResumeTransition
      ? undefined
      : (
          (frozenDownloadElapsedSeconds !== undefined
            ? frozenDownloadElapsedSeconds
            : undefined)
          ?? monotonicDownloadElapsedSeconds
          ?? existingDownloadElapsedSeconds
        );
    const monotonicVideoDownloadElapsedSeconds = (() => {
      if (normalizedVideoDownloadElapsedSeconds === undefined) {
        return existingVideoDownloadElapsedSeconds;
      }
      if (existingVideoDownloadElapsedSeconds === undefined) {
        return normalizedVideoDownloadElapsedSeconds;
      }
      return Math.max(existingVideoDownloadElapsedSeconds, normalizedVideoDownloadElapsedSeconds);
    })();
    const frozenVideoDownloadElapsedSeconds = enteringPostDownloadStage
      ? (
          (existingVideoDownloadElapsedSeconds !== undefined && existingVideoDownloadElapsedSeconds > 0)
            ? existingVideoDownloadElapsedSeconds
            : (
                normalizedVideoDownloadElapsedSeconds
                ?? (
                  (existingDownloadElapsedSeconds !== undefined && existingDownloadElapsedSeconds > 0)
                    ? existingDownloadElapsedSeconds
                    : normalizedDownloadElapsedSeconds
                )
              )
        )
      : undefined;
    const nextVideoDownloadElapsedSeconds = shouldPreserveFinishedSnapshot
      ? existingVideoDownloadElapsedSeconds
      : isStaleRunningPayload
      ? existingVideoDownloadElapsedSeconds
      : isExplicitResumeTransition
      ? undefined
      : (
          (frozenVideoDownloadElapsedSeconds !== undefined
            ? frozenVideoDownloadElapsedSeconds
            : undefined)
          ?? monotonicVideoDownloadElapsedSeconds
          ?? existingVideoDownloadElapsedSeconds
        );
    const shouldResetStartedAt = nextStatus === "running" && (
      (isExplicitResumeTransition && transferActuallyStarted)
      || (
        transferActuallyStarted
        && (
          currentTask?.status !== "running"
          || currentStartedAt === undefined
        )
          )
    );
    const nextStartedAt = shouldPreserveFinishedSnapshot
      ? activeTasks.value[existingIndex]?.startedAt
      : isStaleRunningPayload
      ? activeTasks.value[existingIndex]?.startedAt
      : nextStatus === "running"
        ? (
            shouldResetStartedAt
              ? Math.floor(Date.now() / 1000)
              : currentStartedAt
          )
        : undefined;
    const runningElapsedAnchor = nextStatus === "running"
      && transferActuallyStarted
      && !enteringPostDownloadStage
      && nextStartedAt !== undefined
      && !isStaleRunningPayload
      && !shouldPreserveFinishedSnapshot
      ? resolveRunningElapsedAnchor({
          incomingElapsed: nextElapsedSeconds,
          currentElapsed: activeTasks.value[existingIndex]?.elapsedSeconds,
          currentUpdatedAt: activeTasks.value[existingIndex]?.elapsedSecondsUpdatedAt,
          currentStartedAt: activeTasks.value[existingIndex]?.startedAt
        })
      : null;
    const finalElapsedSeconds = runningElapsedAnchor
      ? runningElapsedAnchor.elapsedSeconds
      : nextElapsedSeconds;
    const nextElapsedSecondsUpdatedAt = enteringPostDownloadStage
      ? undefined
      : runningElapsedAnchor
        ? runningElapsedAnchor.elapsedSecondsUpdatedAt
        : (isExplicitResumeTransition && !transferActuallyStarted)
          ? undefined
          : activeTasks.value[existingIndex]?.elapsedSecondsUpdatedAt;
    const nextEta = nextStatus === "finished" || isStaleRunningPayload || shouldClearTransientTransferState(normalizedMessage) || incomingWantsToRollbackStage
      ? undefined
        : stabilizeEta(
          payload.eta ?? activeTasks.value[existingIndex]?.eta,
          activeTasks.value[existingIndex]?.eta,
          currentTask?.etaUpdatedAt,
          currentTask?.downloadElapsedSeconds ?? currentTask?.elapsedSeconds,
          nextDownloadElapsedSeconds ?? nextElapsedSeconds,
          payload.totalBytes ?? currentTask?.totalBytes,
          currentTask?.etaSamples
        );
    const nextEtaSamples = nextEta === undefined
      ? undefined
      : buildEtaSamples(currentTask?.etaSamples, parseEtaToSeconds(payload.eta));
    const nextEtaUpdatedAt = nextEta === undefined
      ? undefined
      : payload.eta !== undefined
        ? Date.now()
        : activeTasks.value[existingIndex]?.etaUpdatedAt;
    const shouldFreezeAverageSpeed = currentTask?.mediaMode !== "audio"
      && currentTask?.averageSpeed === undefined
      && currentTask?.videoTotalBytes !== undefined
      && nextVideoDownloadElapsedSeconds !== undefined
      && (
        nextStatus === "finished"
        || shouldClearTransientTransferState(normalizedMessage)
        || (
          nextDownloadElapsedSeconds !== undefined
          && nextDownloadElapsedSeconds > nextVideoDownloadElapsedSeconds
        )
      );
    const frozenAverageSpeed = shouldFreezeAverageSpeed
      ? formatAverageSpeedValue(
          currentTask?.videoTotalBytes,
          nextVideoDownloadElapsedSeconds
        )
      : currentTask?.averageSpeed;

    const previousMessage = existingIndex >= 0
      ? activeTasks.value[existingIndex].lastMessage?.trim()
      : undefined;
    const nextTask: DownloadTask = existingIndex >= 0
        ? {
          ...activeTasks.value[existingIndex],
          mediaMode: payload.mediaMode ?? activeTasks.value[existingIndex].mediaMode,
          progress: isStaleRunningPayload
            ? activeTasks.value[existingIndex].progress
            : currentTask?.status === "finished"
              ? Math.max(payload.progress ?? activeTasks.value[existingIndex].progress, activeTasks.value[existingIndex].progress)
              : (payload.progress ?? activeTasks.value[existingIndex].progress),
          status: nextStatus,
          title: payload.title ?? activeTasks.value[existingIndex].title,
          thumbnail: payload.thumbnail ?? activeTasks.value[existingIndex].thumbnail,
          resolution: payload.resolution ?? activeTasks.value[existingIndex].resolution,
          container: payload.container ?? activeTasks.value[existingIndex].container,
          audioQuality: payload.audioQuality ?? activeTasks.value[existingIndex].audioQuality,
          codec: payload.codec ?? activeTasks.value[existingIndex].codec,
          audioCodec: payload.audioCodec ?? activeTasks.value[existingIndex].audioCodec,
          duration: payload.duration ?? activeTasks.value[existingIndex].duration,
          totalBytes: payload.totalBytes ?? activeTasks.value[existingIndex].totalBytes,
          downloadedBytes: payload.downloadedBytes ?? activeTasks.value[existingIndex].downloadedBytes,
          videoTotalBytes: payload.videoTotalBytes ?? activeTasks.value[existingIndex].videoTotalBytes,
          maxSpeed: maxSpeedValue(
            activeTasks.value[existingIndex].maxSpeed,
            payload.maxSpeed ?? payload.speed
          ),
          averageSpeed: payload.averageSpeed
            ?? frozenAverageSpeed
            ?? activeTasks.value[existingIndex].averageSpeed,
          speed: nextStatus === "finished" || isStaleRunningPayload || incomingWantsToRollbackStage
            ? undefined
            : shouldClearTransientTransferState(normalizedMessage)
              ? (isClipProgressMessage(normalizedMessage) ? payload.speed : undefined)
              : (payload.speed ?? activeTasks.value[existingIndex].speed),
          eta: nextEta,
          etaUpdatedAt: nextEtaUpdatedAt,
          etaSamples: nextEtaSamples,
          lastMessage: isStaleRunningPayload || isStalePausedPayloadDuringRuntimeSpeedLimitRestart
            ? activeTasks.value[existingIndex].lastMessage
            : (
                incomingWantsToRollbackStage
                  ? activeTasks.value[existingIndex].lastMessage
                  : (normalizedMessage ?? activeTasks.value[existingIndex].lastMessage)
              ),
          startedAt: nextStartedAt,
          elapsedSeconds: finalElapsedSeconds,
          elapsedSecondsUpdatedAt: nextElapsedSecondsUpdatedAt,
          downloadElapsedSeconds: nextDownloadElapsedSeconds,
          videoDownloadElapsedSeconds: nextVideoDownloadElapsedSeconds,
          finishedAt: payload.finishedAt ?? activeTasks.value[existingIndex].finishedAt,
          outputDir: payload.outputDir ?? activeTasks.value[existingIndex].outputDir,
          url: payload.url ?? activeTasks.value[existingIndex].url
        }
      : {
          id: payload.id,
          mediaMode: payload.mediaMode,
          url: payload.url ?? "",
          outputDir: payload.outputDir ?? searchForm.outputDir,
          progress: payload.progress ?? 0,
          status: nextStatus,
          title: payload.title,
          thumbnail: payload.thumbnail,
          resolution: payload.resolution,
          container: payload.container,
          audioQuality: payload.audioQuality,
          codec: payload.codec,
          audioCodec: payload.audioCodec,
          duration: payload.duration,
          totalBytes: payload.totalBytes,
          downloadedBytes: payload.downloadedBytes,
          videoTotalBytes: payload.videoTotalBytes,
          maxSpeed: maxSpeedValue(undefined, payload.maxSpeed ?? payload.speed),
          averageSpeed: payload.averageSpeed,
          speed: payload.speed,
          eta: stabilizeEta(
            payload.eta,
            undefined,
            undefined,
            undefined,
            nextDownloadElapsedSeconds ?? normalizedElapsedSeconds,
            payload.totalBytes,
            undefined
          ),
          etaUpdatedAt: payload.eta ? Date.now() : undefined,
          etaSamples: buildEtaSamples(undefined, parseEtaToSeconds(payload.eta)),
          lastMessage: normalizedMessage,
          startedAt: nextStartedAt,
          elapsedSeconds: normalizedElapsedSeconds,
          elapsedSecondsUpdatedAt: nextStatus === "running"
            && transferActuallyStarted
            && nextStartedAt !== undefined
            && normalizedElapsedSeconds !== undefined
              ? Date.now()
              : undefined,
          downloadElapsedSeconds: nextDownloadElapsedSeconds ?? normalizedDownloadElapsedSeconds,
          videoDownloadElapsedSeconds: nextVideoDownloadElapsedSeconds ?? normalizedVideoDownloadElapsedSeconds,
          finishedAt: payload.finishedAt
        };
    task.value = nextTask;

    if (nextTask.status === "finished") {
      markTerminalTaskStatus(nextTask.id, "finished");
      if (existingIndex >= 0) {
        activeTasks.value.splice(existingIndex, 1);
      }
      history.value = history.value.filter((item) => item.id !== nextTask.id);
      upsertCompletedTask(nextTask);
    } else if (nextTask.status === "failed" || nextTask.status === "cancelled") {
      markTerminalTaskStatus(nextTask.id, nextTask.status);
      if (existingIndex >= 0) {
        activeTasks.value.splice(existingIndex, 1);
      }
      const historyIndex = history.value.findIndex((item) => item.id === nextTask.id);
      if (historyIndex >= 0) {
        history.value[historyIndex] = nextTask;
      } else {
        history.value = [nextTask, ...history.value.filter((item) => item.id !== nextTask.id)].slice(0, MAX_HISTORY_TASKS);
      }
    } else if (existingIndex >= 0) {
      activeTasks.value[existingIndex] = nextTask;
    } else {
      activeTasks.value = [nextTask, ...activeTasks.value.filter((item) => item.id !== nextTask.id)];
    }

    if (nextTask.status === "finished" && previousStatus !== "finished") {
      const resultLog = buildDownloadResultLog(nextTask, "finished");
      appendLog(resultLog.display, {
        rawLine: resultLog.raw,
        iconSrc: resultLog.iconSrc,
        iconAlt: resultLog.iconAlt
      });
      scheduleTerminalStateRefresh(nextTask.id, "finished");
    } else if (nextTask.status === "failed" && previousStatus !== "failed") {
      const resultLog = buildDownloadResultLog(nextTask, "failed");
      appendLog(resultLog.display, {
        rawLine: resultLog.raw,
        iconSrc: resultLog.iconSrc,
        iconAlt: resultLog.iconAlt
      });
      scheduleTerminalStateRefresh(nextTask.id, "failed");
    } else if (nextTask.status === "cancelled" && previousStatus !== "cancelled") {
      scheduleTerminalStateRefresh(nextTask.id, "cancelled");
    } else if (
      nextTask.status === "running"
      && typeof nextTask.lastMessage === "string"
      && isRetryProgressMessage(nextTask.lastMessage)
      && nextTask.lastMessage?.trim() !== previousMessage
    ) {
      const retryMessage = nextTask.lastMessage.trim();
      const retryLog = buildRetryProgressLog(nextTask, retryMessage);
      appendLog(retryLog.display, {
        rawLine: retryLog.raw,
        iconSrc: retryLog.iconSrc,
        iconAlt: retryLog.iconAlt
      });
    }

    if (!selectedTaskId.value) {
      selectedTaskId.value = payload.id;
    }
  }

  return {
    refreshHistory,
    stopTerminalStateRefresh,
    markDeletedTaskIds,
    clearTaskTerminalState,
    applyProgress,
    removeCompletedTask,
    clearCompletedTasks
  };
}
