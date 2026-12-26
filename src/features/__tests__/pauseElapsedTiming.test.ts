import assert from "node:assert/strict";
import test from "node:test";
import {
  computeDisplayedRunningElapsedSeconds,
  resolveFrozenMergeDownloadElapsed,
  resolveMonotonicPausedElapsedSeconds,
  resolveNonRunningDisplayedElapsedSeconds,
  resolveRunningElapsedAnchor,
  type ElapsedTimingTaskLike
} from "../downloader/utils/elapsedTiming";

test("pausing at displayed 30s does not dip to 29s even when downloadElapsedSeconds is stale 29s", () => {
  const t0 = 1_700_000_000_000;
  const runningTask: ElapsedTimingTaskLike = {
    status: "running",
    elapsedSeconds: 29,
    startedAt: Math.floor(t0 / 1000),
    elapsedSecondsUpdatedAt: t0,
    downloadElapsedSeconds: 29,
    videoDownloadElapsedSeconds: 29,
    downloadedBytes: 50_000_000
  };

  // 1 秒后界面显示 30 秒，此时用户点击暂停
  const nowAtPause = t0 + 1100;
  const displayedAtPause = computeDisplayedRunningElapsedSeconds(runningTask, nowAtPause);
  assert.equal(displayedAtPause, 30);

  // 场景 A：后端暂停事件携带了较旧的 29 秒，或随后 refreshHistory 返回 29 秒
  const pausedAfterStalePayload = resolveMonotonicPausedElapsedSeconds(29, runningTask, nowAtPause);
  assert.equal(pausedAfterStalePayload, 30);

  // 场景 B：暂停后的任务对象仍留有旧的 downloadElapsedSeconds = 29，但显示必须使用 elapsedSeconds = 30
  const pausedTask: ElapsedTimingTaskLike = {
    ...runningTask,
    status: "paused",
    elapsedSeconds: pausedAfterStalePayload,
    startedAt: undefined,
    elapsedSecondsUpdatedAt: undefined
  };
  assert.equal(resolveNonRunningDisplayedElapsedSeconds(pausedTask), 30);

  // 场景 C：随后后端推送 31 秒，允许单调前进到 31，不允许回退到 29
  const pausedAfterFinalPayload = resolveMonotonicPausedElapsedSeconds(31, pausedTask, nowAtPause + 100);
  assert.equal(pausedAfterFinalPayload, 31);
  assert.equal(
    resolveNonRunningDisplayedElapsedSeconds({ ...pausedTask, elapsedSeconds: pausedAfterFinalPayload }),
    31
  );
});

test("finished task still prefers downloadElapsedSeconds over total elapsedSeconds", () => {
  const finishedTask: ElapsedTimingTaskLike = {
    status: "finished",
    elapsedSeconds: 45,
    downloadElapsedSeconds: 38,
    videoDownloadElapsedSeconds: 30,
    downloadedBytes: 100_000_000
  };
  assert.equal(resolveNonRunningDisplayedElapsedSeconds(finishedTask), 38);
});

test("high-frequency 200ms progress events keep running elapsed smooth without 2s jumps", () => {
  const startMs = 1_700_000_000_000;
  const startedAt = Math.floor(startMs / 1000);
  let anchor = resolveRunningElapsedAnchor({
    incomingElapsed: 0,
    currentElapsed: undefined,
    currentUpdatedAt: undefined,
    currentStartedAt: undefined,
    nowMs: startMs
  });

  const displayedPerSecond: number[] = [];
  // 模拟连续 6 秒、每 200ms 推送一次后端进度（后端每秒整数截断）
  for (let ms = 0; ms <= 6000; ms += 200) {
    const nowMs = startMs + ms;
    const backendFloorElapsed = Math.floor(ms / 1000);
    anchor = resolveRunningElapsedAnchor({
      incomingElapsed: backendFloorElapsed,
      currentElapsed: anchor.elapsedSeconds,
      currentUpdatedAt: anchor.elapsedSecondsUpdatedAt,
      currentStartedAt: startedAt,
      nowMs
    });
    if (ms % 1000 === 0) {
      const displayed = computeDisplayedRunningElapsedSeconds(
        {
          status: "running",
          elapsedSeconds: anchor.elapsedSeconds,
          elapsedSecondsUpdatedAt: anchor.elapsedSecondsUpdatedAt,
          startedAt
        },
        nowMs
      );
      displayedPerSecond.push(displayed ?? -1);
    }
  }

  // 每整秒严格稳定 +1，不会停滞也不会跳 2 秒
  assert.deepEqual(displayedPerSecond, [0, 1, 2, 3, 4, 5, 6]);
  // 锚点时间没有被重复的 200ms 进度事件不断重置
  assert.equal(anchor.elapsedSecondsUpdatedAt, startMs);
});

test("merge stage freezes downloadElapsedSeconds even while backend total elapsed keeps increasing", () => {
  const startMs = 1_700_000_000_000;
  let task: ElapsedTimingTaskLike = {
    status: "running",
    elapsedSeconds: 30,
    startedAt: Math.floor(startMs / 1000),
    elapsedSecondsUpdatedAt: startMs,
    downloadElapsedSeconds: undefined,
    downloadedBytes: 100_000_000
  };

  // 第 1 帧进入合并阶段（耗时 30 秒）
  const firstFrozen = resolveFrozenMergeDownloadElapsed({
    enteringPostDownloadStage: true,
    alreadyInMergeStage: false,
    existingDownloadElapsed: task.downloadElapsedSeconds,
    incomingDownloadElapsed: 30,
    currentTask: task,
    nowMs: startMs + 200
  });
  assert.equal(firstFrozen, 30);

  task = {
    ...task,
    elapsedSeconds: 30,
    elapsedSecondsUpdatedAt: undefined,
    downloadElapsedSeconds: firstFrozen
  };

  // 后续合并持续 5 秒，后端每 200ms 推送一次合并进度，总 elapsedSeconds 涨到 35
  for (let sec = 1; sec <= 5; sec += 1) {
    task = { ...task, elapsedSeconds: 30 + sec };
    const nextFrozen = resolveFrozenMergeDownloadElapsed({
      enteringPostDownloadStage: true,
      alreadyInMergeStage: true,
      existingDownloadElapsed: task.downloadElapsedSeconds,
      incomingDownloadElapsed: 30,
      currentTask: task,
      nowMs: startMs + sec * 1000
    });
    assert.equal(nextFrozen, 30);
    task = { ...task, downloadElapsedSeconds: nextFrozen };
  }

  // 合并期间始终定格在 30 秒，完成后进入已完成列表同样是 30 秒
  assert.equal(task.downloadElapsedSeconds, 30);
  assert.equal(
    resolveNonRunningDisplayedElapsedSeconds({ ...task, status: "finished" }),
    30
  );
});
