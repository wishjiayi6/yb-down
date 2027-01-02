import type { DownloadTask } from "../../downloader/types";
import { formatBytes } from "../../downloader/utils/formatters";

function parseSpeedToBytesPerSec(speed?: string): number {
  if (!speed) return 0;
  const match = speed.trim().match(/([\d.]+)\s*(b|kb|kib|mb|mib|gb|gib|tb|tib)\s*\/\s*s/i);
  if (!match) return 0;
  const value = Number(match[1]);
  if (!Number.isFinite(value) || value <= 0) return 0;
  const unit = match[2].toLowerCase();
  if (unit === "b") return value;
  if (unit === "kb" || unit === "kib") return value * 1024;
  if (unit === "mb" || unit === "mib") return value * 1024 * 1024;
  if (unit === "gb" || unit === "gib") return value * 1024 * 1024 * 1024;
  if (unit === "tb" || unit === "tib") return value * 1024 * 1024 * 1024 * 1024;
  return 0;
}

function formatSpeedBytes(bytesPerSec: number): string {
  if (!Number.isFinite(bytesPerSec) || bytesPerSec <= 0) return "";
  return `${formatBytes(bytesPerSec)}/s`;
}

export interface CollectionGroupDisplayRow {
  kind: "collection";
  key: string;
  groupId: string;
  title: string;
  tasks: DownloadTask[];
  /** 选中的第一个视频（按 collectionOrder 排序），用于提供合集参数标签与封面 */
  leadTask: DownloadTask;
  totalCount: number;
  inSectionCount: number;
  finishedCount: number;
  runningCount: number;
  pausedCount: number;
  failedCount: number;
  idleCount: number;
  aggregateProgress: number;
  totalBytes: number;
  downloadedBytes: number;
  totalSpeedBytesPerSec: number;
  totalSpeedText: string;
  /** 合集实际经过的活跃总耗时（秒），多并发重叠区间去重，全部暂停/结束时冻结 */
  totalElapsedSeconds: number | undefined;
  outputDir: string;
}

export interface SingleTaskDisplayRow {
  kind: "single";
  key: string;
  task: DownloadTask;
}

export type ProgressDisplayRow = CollectionGroupDisplayRow | SingleTaskDisplayRow;

const MAX_PLAUSIBLE_ELAPSED_SECONDS = 30 * 86400;

/**
 * 将 Unix 秒或毫秒时间戳统一规范为秒；非法值返回 null。
 */
function normalizeEpochSeconds(value?: number): number | null {
  if (typeof value !== "number" || !Number.isFinite(value) || value <= 0) {
    return null;
  }
  // 大于 1e11 视为毫秒时间戳，否则视为秒时间戳（Rust now_seconds() 返回秒）
  const sec = value >= 1e11 ? value / 1000 : value;
  return Number.isFinite(sec) && sec > 1_000_000_000 ? sec : null;
}

/**
 * 过滤掉误传为 Unix 时间戳或超长异常值的耗时秒数。
 */
function sanitizeElapsedSec(value?: number): number | null {
  if (typeof value !== "number" || !Number.isFinite(value) || value < 0) {
    return null;
  }
  if (value > MAX_PLAUSIBLE_ELAPSED_SECONDS) {
    return null;
  }
  return value;
}

function parseFinishedAtMs(value?: string): number | null {
  if (!value) return null;
  const trimmed = value.trim();
  if (!trimmed) return null;
  const normalized = trimmed.includes("T") ? trimmed : trimmed.replace(" ", "T");
  const parsed = Date.parse(normalized);
  return Number.isFinite(parsed) ? parsed : null;
}

/**
 * 计算单任务有效活跃耗时（秒）。
 * - 严格区分秒/毫秒时间戳（Rust 的 startedAt 为 Unix 秒，前端 elapsedSecondsUpdatedAt 为毫秒）；
 * - 过滤任何异常时间戳值，杜绝出现 29950111:23 之类的时间戳泄漏。
 */
function resolveTaskActiveElapsedSeconds(
  task: DownloadTask,
  nowMs: number,
  getTaskElapsed?: (task: DownloadTask) => number | undefined
): number {
  const nowSec = nowMs / 1000;

  if (task.status === "running") {
    const hasData = (task.downloadedBytes ?? 0) > 0
      || (sanitizeElapsedSec(task.downloadElapsedSeconds) ?? 0) > 0
      || (sanitizeElapsedSec(task.videoDownloadElapsedSeconds) ?? 0) > 0;
    if (!hasData) {
      return 0;
    }

    const base =
      sanitizeElapsedSec(task.downloadElapsedSeconds)
      ?? sanitizeElapsedSec(task.elapsedSeconds)
      ?? 0;

    const updatedAtSec = normalizeEpochSeconds(task.elapsedSecondsUpdatedAt);
    if (updatedAtSec !== null) {
      const delta = Math.max(0, Math.min(MAX_PLAUSIBLE_ELAPSED_SECONDS, nowSec - updatedAtSec));
      return base + delta;
    }

    const startedAtSec = normalizeEpochSeconds(task.startedAt);
    if (startedAtSec !== null) {
      const delta = Math.max(0, Math.min(MAX_PLAUSIBLE_ELAPSED_SECONDS, nowSec - startedAtSec));
      return Math.max(base, base + delta);
    }

    const custom = sanitizeElapsedSec(getTaskElapsed?.(task));
    if (custom !== null) {
      return Math.max(base, custom);
    }
    return base;
  }

  const custom = sanitizeElapsedSec(getTaskElapsed?.(task));
  if (custom !== null) {
    return custom;
  }
  const base = sanitizeElapsedSec(task.downloadElapsedSeconds) ?? sanitizeElapsedSec(task.elapsedSeconds);
  return base ?? 0;
}

/**
 * 通过合并所有子任务的活跃时间区间 [startSec, endSec]，计算合集实际经过的墙钟总耗时（秒）。
 * 主要用于历史记录及应用重启后首次初始化合集耗时。
 */
export function computeCollectionWallElapsedSeconds(
  tasks: DownloadTask[],
  nowMs = Date.now(),
  getTaskElapsed?: (task: DownloadTask) => number | undefined
): number | undefined {
  const intervals: Array<[number, number]> = [];
  let maxSingleElapsed = 0;

  for (const task of tasks) {
    const durSec = resolveTaskActiveElapsedSeconds(task, nowMs, getTaskElapsed);
    if (durSec > maxSingleElapsed) {
      maxSingleElapsed = durSec;
    }
    if (durSec <= 0) {
      continue;
    }

    let endSec: number | null = null;
    if (task.status === "running") {
      endSec = nowMs / 1000;
    } else {
      const finishedMs = parseFinishedAtMs(task.finishedAt);
      if (finishedMs !== null) {
        endSec = finishedMs / 1000;
      } else {
        const updatedAtSec = normalizeEpochSeconds(task.elapsedSecondsUpdatedAt);
        if (updatedAtSec !== null) {
          endSec = updatedAtSec;
        } else {
          const startedAtSec = normalizeEpochSeconds(task.startedAt);
          if (startedAtSec !== null) {
            endSec = startedAtSec + durSec;
          }
        }
      }
    }

    if (endSec !== null && Number.isFinite(endSec)) {
      const startSec = endSec - durSec;
      intervals.push([startSec, endSec]);
    }
  }

  if (intervals.length === 0) {
    return maxSingleElapsed > 0 ? Math.floor(maxSingleElapsed) : undefined;
  }

  intervals.sort((a, b) => a[0] - b[0]);
  let mergedTotal = 0;
  let [curStart, curEnd] = intervals[0];

  for (let i = 1; i < intervals.length; i += 1) {
    const [nextStart, nextEnd] = intervals[i];
    if (nextStart <= curEnd) {
      if (nextEnd > curEnd) {
        curEnd = nextEnd;
      }
    } else {
      mergedTotal += Math.max(0, curEnd - curStart);
      curStart = nextStart;
      curEnd = nextEnd;
    }
  }
  mergedTotal += Math.max(0, curEnd - curStart);

  const finalSeconds = Math.max(mergedTotal, maxSingleElapsed);
  return finalSeconds > 0 ? Math.floor(finalSeconds) : undefined;
}

interface CollectionStopwatchState {
  accumulatedMs: number;
  activeSinceMs: number | null;
  waitingForResumeData: boolean;
  pausedBytesByTaskId: Map<string, number>;
  pausedFinishedCount: number;
}

/**
 * 面向实时合集下载的墙钟秒表管理器：
 * - 首次启动需等待合集内有第一个视频收到下载数据（downloadedBytes > 0）才开始计时；
 * - 全部暂停 / 排队 / 完成后立刻冻结累计时长；
 * - 暂停后重新开始，同样等待有视频产生新下载字节后才继续计时（与单视频一致）；
 * - 通过 syncAll 在全量任务状态变更瞬间立即冻结，确保「正在下载」与「已完成下载」耗时 0 误差。
 */
export class CollectionElapsedStopwatch {
  private readonly states = new Map<string, CollectionStopwatchState>();

  sync(
    groupId: string,
    allMembers: DownloadTask[],
    nowMs = Date.now(),
    getTaskElapsed?: (task: DownloadTask) => number | undefined
  ): number | undefined {
    const hasRunning = allMembers.some((item) => item.status === "running");
    const finishedCount = allMembers.filter((item) => item.status === "finished").length;
    const hasDownloadData = allMembers.some((item) => (
      (item.downloadedBytes ?? 0) > 0
      || (sanitizeElapsedSec(item.downloadElapsedSeconds) ?? 0) > 0
      || (sanitizeElapsedSec(item.videoDownloadElapsedSeconds) ?? 0) > 0
      || item.status === "finished"
    ));
    let state = this.states.get(groupId);

    if (!state) {
      if (!hasDownloadData) {
        return undefined;
      }
      const seedSeconds = computeCollectionWallElapsedSeconds(allMembers, nowMs, getTaskElapsed) ?? 0;
      const hasUnfinished = allMembers.some((item) => item.status !== "finished");
      const pausedBytesByTaskId = new Map<string, number>();
      if (!hasRunning && hasUnfinished) {
        for (const item of allMembers) {
          pausedBytesByTaskId.set(item.id, item.downloadedBytes ?? 0);
        }
      }
      state = {
        accumulatedMs: seedSeconds * 1000,
        activeSinceMs: hasRunning ? nowMs : null,
        waitingForResumeData: !hasRunning && hasUnfinished,
        pausedBytesByTaskId,
        pausedFinishedCount: finishedCount
      };
      this.states.set(groupId, state);
      return seedSeconds > 0 ? seedSeconds : (hasRunning ? 0 : undefined);
    }

    if (hasRunning) {
      if (state.waitingForResumeData) {
        const hasNewDataAfterResume = finishedCount > state.pausedFinishedCount
          || allMembers.some((item) => {
            if (item.status !== "running") return false;
            const prevBytes = state!.pausedBytesByTaskId.get(item.id) ?? 0;
            const curBytes = item.downloadedBytes ?? 0;
            const hasLiveSpeed = parseSpeedToBytesPerSec(item.speed) > 0;
            const hasByteGrowth = curBytes > prevBytes && item.lastMessage !== "正在断点续传";
            return hasLiveSpeed || hasByteGrowth;
          });
        if (!hasNewDataAfterResume) {
          // 仍在等待重连/解析出新下载字节，顺便同步当前字节水位，避免旧快照误触发
          for (const item of allMembers) {
            const curBytes = item.downloadedBytes ?? 0;
            const prevBytes = state.pausedBytesByTaskId.get(item.id) ?? 0;
            if (curBytes > prevBytes && item.lastMessage === "正在断点续传") {
              state.pausedBytesByTaskId.set(item.id, curBytes);
            }
          }
          const frozenSec = Math.floor(state.accumulatedMs / 1000);
          return frozenSec > 0 ? frozenSec : undefined;
        }
        state.waitingForResumeData = false;
        state.pausedBytesByTaskId.clear();
        state.activeSinceMs = nowMs;
      } else if (state.activeSinceMs === null) {
        state.activeSinceMs = nowMs;
      }

      const totalMs = state.accumulatedMs + Math.max(0, nowMs - state.activeSinceMs);
      return Math.floor(totalMs / 1000);
    }

    if (state.activeSinceMs !== null) {
      state.accumulatedMs += Math.max(0, nowMs - state.activeSinceMs);
      state.activeSinceMs = null;
    }

    const hasUnfinished = allMembers.some((item) => item.status !== "finished");
    if (hasUnfinished) {
      // 暂停期间持续刷新字节高水位，防止暂停后的尾包或 refreshHistory 同步的字节数在点击继续瞬间误触发计时
      state.waitingForResumeData = true;
      state.pausedFinishedCount = finishedCount;
      for (const item of allMembers) {
        const curBytes = item.downloadedBytes ?? 0;
        const prevBytes = state.pausedBytesByTaskId.get(item.id) ?? 0;
        state.pausedBytesByTaskId.set(item.id, Math.max(prevBytes, curBytes));
      }
    }

    const totalSec = Math.floor(state.accumulatedMs / 1000);
    return totalSec > 0 ? totalSec : undefined;
  }

  /**
   * 同步跨分组全量任务中的所有合集秒表状态，确保最后一个视频完成或暂停瞬间立刻冻结，
   * 不会因为合集离开「正在下载」列表而在切到「已完成下载」前多跑几秒。
   */
  syncAll(
    allTasks: DownloadTask[],
    nowMs = Date.now(),
    getTaskElapsed?: (task: DownloadTask) => number | undefined
  ) {
    const buckets = new Map<string, DownloadTask[]>();
    for (const task of allTasks) {
      const key = resolveGroupKey(task);
      if (!key) continue;
      const list = buckets.get(key);
      if (list) {
        list.push(task);
      } else {
        buckets.set(key, [task]);
      }
    }
    for (const [groupId, members] of buckets.entries()) {
      if (members.length >= 2 || members.some((item) => (item.collectionTotalCount ?? 0) >= 2)) {
        this.sync(groupId, members, nowMs, getTaskElapsed);
      }
    }
  }

  prune(activeGroupIds: Set<string>) {
    for (const key of [...this.states.keys()]) {
      if (!activeGroupIds.has(key)) {
        this.states.delete(key);
      }
    }
  }

  clear() {
    this.states.clear();
  }
}

export const sharedCollectionStopwatch = new CollectionElapsedStopwatch();

function resolveGroupKey(task: DownloadTask): string | null {
  const groupId = task.collectionGroupId?.trim();
  if (!groupId) return null;
  if ((task.collectionTotalCount ?? 0) >= 2) {
    return groupId;
  }
  return groupId;
}

function sortCollectionMembers(tasks: DownloadTask[]): DownloadTask[] {
  return [...tasks].sort((a, b) => {
    const orderA = a.collectionOrder ?? Number.MAX_SAFE_INTEGER;
    const orderB = b.collectionOrder ?? Number.MAX_SAFE_INTEGER;
    if (orderA !== orderB) return orderA - orderB;
    return (a.startedAt ?? 0) - (b.startedAt ?? 0);
  });
}

function resolveCollectionTitle(leadTask: DownloadTask, tasks: DownloadTask[]): string {
  for (const item of [leadTask, ...tasks]) {
    const title = item.collectionTitle?.trim();
    if (title) return title;
  }
  return leadTask.title?.trim() || "合集下载";
}

function resolveCommonOutputDir(leadTask: DownloadTask, tasks: DownloadTask[]): string {
  const dirs = tasks.map((item) => (item.outputDir || "").trim()).filter(Boolean);
  if (dirs.length === 0) return leadTask.outputDir || "";
  const first = dirs[0];
  if (dirs.every((d) => d === first)) return first;
  // 若每个子视频落在不同子目录，取共同父目录（若存在）
  const sep = first.includes("\\") ? "\\" : "/";
  const splitDirs = dirs.map((d) => d.split(/[\\/]/));
  const minLen = Math.min(...splitDirs.map((parts) => parts.length));
  const common: string[] = [];
  for (let i = 0; i < minLen; i += 1) {
    const seg = splitDirs[0][i];
    if (splitDirs.every((parts) => parts[i] === seg)) {
      common.push(seg);
    } else {
      break;
    }
  }
  return common.length > 0 ? common.join(sep) : first;
}

/**
 * 将任务列表按 `collectionGroupId` 折叠聚合为「单视频行 + 合集目录行」，保留原始顺序。
 * 同一合集内有 >= 2 个视频（或该批次标记 collectionTotalCount >= 2）时折叠显示。
 */
export function groupTasksByCollection(
  tasks: DownloadTask[],
  options?: {
    nowMs?: number;
    getTaskElapsed?: (task: DownloadTask) => number | undefined;
    /** 跨分组全量任务（正在下载 + 已完成 + 失败），用于保证合集总耗时、进度与首视频参数在部分视频完成后不回退 */
    allTasks?: DownloadTask[];
    /** 可选实时秒表实例，用于精准处理全部暂停/全部开始/任务切换的墙钟计时 */
    stopwatch?: CollectionElapsedStopwatch;
  }
): ProgressDisplayRow[] {
  const nowMs = options?.nowMs ?? Date.now();
  const groupBuckets = new Map<string, DownloadTask[]>();
  const peerBuckets = new Map<string, DownloadTask[]>();

  for (const task of tasks) {
    const key = resolveGroupKey(task);
    if (!key) continue;
    const list = groupBuckets.get(key);
    if (list) {
      list.push(task);
    } else {
      groupBuckets.set(key, [task]);
    }
  }

  if (options?.allTasks?.length) {
    const seenIdsByGroup = new Map<string, Set<string>>();
    for (const task of options.allTasks) {
      const key = resolveGroupKey(task);
      if (!key || !groupBuckets.has(key)) continue;
      let seen = seenIdsByGroup.get(key);
      if (!seen) {
        seen = new Set<string>();
        seenIdsByGroup.set(key, seen);
      }
      if (seen.has(task.id)) continue;
      seen.add(task.id);
      const list = peerBuckets.get(key);
      if (list) {
        list.push(task);
      } else {
        peerBuckets.set(key, [task]);
      }
    }
  }

  const emittedGroups = new Set<string>();
  const rows: ProgressDisplayRow[] = [];

  for (const task of tasks) {
    const key = resolveGroupKey(task);
    if (!key) {
      rows.push({ kind: "single", key: `single:${task.id}`, task });
      continue;
    }

    const bucket = groupBuckets.get(key) || [];
    const peerList = peerBuckets.get(key);
    const allMembers = peerList && peerList.length >= bucket.length ? peerList : bucket;
    const shouldFold = bucket.length >= 2 || allMembers.length >= 2 || (task.collectionTotalCount ?? 0) >= 2;
    if (!shouldFold) {
      rows.push({ kind: "single", key: `single:${task.id}`, task });
      continue;
    }

    if (emittedGroups.has(key)) {
      continue;
    }
    emittedGroups.add(key);

    const ordered = sortCollectionMembers(bucket);
    const orderedAll = sortCollectionMembers(allMembers);
    const leadTask = orderedAll[0] || ordered[0];
    let finishedCount = 0;
    let runningCount = 0;
    let pausedCount = 0;
    let failedCount = 0;
    let idleCount = 0;
    let totalBytes = 0;
    let downloadedBytes = 0;
    let progressSum = 0;
    let totalSpeedBytesPerSec = 0;

    for (const item of orderedAll) {
      if (item.status === "finished") finishedCount += 1;
      else if (item.status === "running") runningCount += 1;
      else if (item.status === "paused") pausedCount += 1;
      else if (item.status === "failed" || item.status === "cancelled") failedCount += 1;
      else idleCount += 1;

      const itemTotal = item.totalBytes || 0;
      const itemDownloaded = item.status === "finished"
        ? (itemTotal || item.downloadedBytes || 0)
        : (item.downloadedBytes || 0);
      totalBytes += itemTotal;
      downloadedBytes += itemDownloaded;
      progressSum += item.status === "finished" ? 100 : Math.max(0, Math.min(100, item.progress || 0));

      if (item.status === "running" && item.speed) {
        const bps = parseSpeedToBytesPerSec(item.speed);
        if (bps > 0) {
          totalSpeedBytesPerSec += bps;
        }
      }
    }

    const declaredTotal = Math.max(
      orderedAll.length,
      ...orderedAll.map((item) => item.collectionTotalCount ?? 0)
    );
    const aggregateProgress = declaredTotal > 0
      ? Math.round((progressSum / declaredTotal) * 10) / 10
      : 0;

    rows.push({
      kind: "collection",
      key: `collection:${key}`,
      groupId: key,
      title: resolveCollectionTitle(leadTask, orderedAll),
      tasks: ordered,
      leadTask,
      totalCount: declaredTotal,
      inSectionCount: ordered.length,
      finishedCount,
      runningCount,
      pausedCount,
      failedCount,
      idleCount,
      aggregateProgress,
      totalBytes,
      downloadedBytes,
      totalSpeedBytesPerSec,
      totalSpeedText: totalSpeedBytesPerSec > 0 ? formatSpeedBytes(totalSpeedBytesPerSec) : "",
      totalElapsedSeconds: options?.stopwatch
        ? options.stopwatch.sync(key, orderedAll, nowMs, options?.getTaskElapsed)
        : computeCollectionWallElapsedSeconds(orderedAll, nowMs, options?.getTaskElapsed),
      outputDir: resolveCommonOutputDir(leadTask, orderedAll)
    });
  }

  return rows;
}
