import type { DownloadTask } from "../types";

export type ElapsedTimingTaskLike = Pick<
  DownloadTask,
  | "status"
  | "elapsedSeconds"
  | "elapsedSecondsUpdatedAt"
  | "startedAt"
  | "downloadElapsedSeconds"
  | "videoDownloadElapsedSeconds"
  | "downloadedBytes"
>;

/** 计算任务当前（含本地墙钟推进）的实时耗时秒数，用于暂停瞬间冻结或单调比较。 */
export function computeDisplayedRunningElapsedSeconds(
  task: ElapsedTimingTaskLike,
  nowMs = Date.now(),
  freezeRunning = false
): number | undefined {
  const base = task.elapsedSeconds;
  if (
    task.status === "running"
    && !freezeRunning
    && base !== undefined
    && task.startedAt !== undefined
    && Number.isFinite(task.startedAt)
    && task.elapsedSecondsUpdatedAt !== undefined
    && Number.isFinite(task.elapsedSecondsUpdatedAt)
  ) {
    const wallElapsed = Math.max(0, Math.floor((nowMs - task.elapsedSecondsUpdatedAt) / 1000));
    return base + wallElapsed;
  }
  return base;
}

/** 计算暂停/取消/失败状态合并后的单调耗时，防止暂停瞬间闪回前一秒（如 30 -> 29 -> 31）。 */
export function resolveMonotonicPausedElapsedSeconds(
  incomingElapsed: number | undefined,
  currentTask: ElapsedTimingTaskLike | null | undefined,
  nowMs = Date.now()
): number | undefined {
  const currentDisplayed = currentTask
    ? computeDisplayedRunningElapsedSeconds(currentTask, nowMs)
    : undefined;
  if (incomingElapsed === undefined) {
    return currentDisplayed;
  }
  if (currentDisplayed === undefined) {
    return incomingElapsed;
  }
  return Math.max(currentDisplayed, incomingElapsed);
}

/** 计算非运行状态下任务卡片应显示的耗时秒数：仅 finished 优先取纯下载耗时，paused/failed/cancelled 取 elapsedSeconds。 */
export function resolveNonRunningDisplayedElapsedSeconds(
  task: ElapsedTimingTaskLike
): number | undefined {
  if (task.status === "finished") {
    if (task.downloadElapsedSeconds !== undefined && task.downloadElapsedSeconds > 0) {
      return task.downloadElapsedSeconds;
    }
    if (task.videoDownloadElapsedSeconds !== undefined && task.videoDownloadElapsedSeconds > 0) {
      return task.videoDownloadElapsedSeconds;
    }
  }
  return task.elapsedSeconds;
}

export interface RunningElapsedAnchor {
  elapsedSeconds: number | undefined;
  elapsedSecondsUpdatedAt: number | undefined;
}

/**
 * 为运行中任务计算平滑、单调的计时锚点，避免高频进度推送（每 200ms 重复推相同秒数）
 * 反复重置 `elapsedSecondsUpdatedAt` 导致计时器停滞后又突然跳 2 秒。
 */
export function resolveRunningElapsedAnchor(options: {
  incomingElapsed: number | undefined;
  currentElapsed: number | undefined;
  currentUpdatedAt: number | undefined;
  currentStartedAt: number | undefined;
  nowMs?: number;
}): RunningElapsedAnchor {
  const nowMs = options.nowMs ?? Date.now();
  const { incomingElapsed, currentElapsed, currentUpdatedAt, currentStartedAt } = options;

  // 尚无有效运行锚点时，使用当前上报值建立初始锚点
  if (
    currentElapsed === undefined
    || currentUpdatedAt === undefined
    || !Number.isFinite(currentUpdatedAt)
    || currentStartedAt === undefined
  ) {
    if (incomingElapsed === undefined) {
      return {
        elapsedSeconds: currentElapsed,
        elapsedSecondsUpdatedAt: currentUpdatedAt
      };
    }
    return {
      elapsedSeconds: currentElapsed === undefined
        ? incomingElapsed
        : Math.max(currentElapsed, incomingElapsed),
      elapsedSecondsUpdatedAt: nowMs
    };
  }

  const wallElapsed = Math.max(0, Math.floor((nowMs - currentUpdatedAt) / 1000));
  const displayedNow = currentElapsed + wallElapsed;

  if (incomingElapsed === undefined) {
    return {
      elapsedSeconds: currentElapsed,
      elapsedSecondsUpdatedAt: currentUpdatedAt
    };
  }

  // 后端上报值 <= 当前本地墙钟显示值（或仅领先不到 2 秒的正常抖动内）：
  // 保持原有锚点不变，让本地墙钟按整秒平滑推进，绝不反复清零 wallElapsed。
  if (incomingElapsed <= displayedNow) {
    return {
      elapsedSeconds: currentElapsed,
      elapsedSecondsUpdatedAt: currentUpdatedAt
    };
  }

  // 仅当后端上报值明显超前（>= 2 秒，如长时间休眠唤醒或网络恢复）时才向前纠偏锚点；
  // 若仅超前 1 秒，保持平滑推进：将基准推进到 incomingElapsed 并重置锚点。
  return {
    elapsedSeconds: incomingElapsed,
    elapsedSecondsUpdatedAt: nowMs
  };
}

/**
 * 计算进入/处于合并与后处理阶段时的冻结下载耗时：
 * - 首次进入合并阶段（!alreadyInMergeStage）时，冻结当前实时下载秒数；
 * - 已处于合并阶段（alreadyInMergeStage）时，严格保持已冻结的 downloadElapsedSeconds，
 *   绝不被后端在合并阶段继续递增的 total elapsedSeconds 推高。
 */
export function resolveFrozenMergeDownloadElapsed(options: {
  enteringPostDownloadStage: boolean;
  alreadyInMergeStage: boolean;
  existingDownloadElapsed: number | undefined;
  incomingDownloadElapsed: number | undefined;
  currentTask: ElapsedTimingTaskLike | null | undefined;
  nowMs?: number;
}): number | undefined {
  if (!options.enteringPostDownloadStage) {
    return undefined;
  }
  if (
    options.existingDownloadElapsed !== undefined
    && options.existingDownloadElapsed > 0
    && (
      options.alreadyInMergeStage
      || options.incomingDownloadElapsed === options.existingDownloadElapsed
    )
  ) {
    return options.existingDownloadElapsed;
  }
  const currentDisplayed = options.currentTask
    ? computeDisplayedRunningElapsedSeconds(options.currentTask, options.nowMs)
    : undefined;
  const frozen = Math.max(
    options.existingDownloadElapsed ?? 0,
    options.incomingDownloadElapsed ?? 0,
    currentDisplayed ?? 0
  );
  return frozen > 0 ? frozen : undefined;
}
