import assert from "node:assert/strict";
import test from "node:test";
import type { DownloadTask } from "../../src/features/downloader/types";
import {
  CollectionElapsedStopwatch,
  computeCollectionWallElapsedSeconds,
  groupTasksByCollection
} from "../../src/features/progress/utils/collectionGrouping";

function makeTask(overrides: Partial<DownloadTask>): DownloadTask {
  return {
    id: overrides.id || "t1",
    url: overrides.url || "https://www.bilibili.com/video/BV1test",
    outputDir: overrides.outputDir || "/tmp/downloads",
    progress: overrides.progress ?? 0,
    status: overrides.status || "running",
    ...overrides
  };
}

test("groupTasksByCollection folds collection tasks and uses first selected video as leadTask", () => {
  const tasks = [
    makeTask({ id: "single-1", title: "独立视频" }),
    makeTask({
      id: "col-2",
      title: "第2集",
      collectionGroupId: "col-abc",
      collectionTitle: "TypeScript 教程合集",
      collectionOrder: 1,
      collectionTotalCount: 3,
      resolution: "720p",
      progress: 50,
      speed: "2 MiB/s",
      totalBytes: 200
    }),
    makeTask({
      id: "col-1",
      title: "第1集",
      collectionGroupId: "col-abc",
      collectionTitle: "TypeScript 教程合集",
      collectionOrder: 0,
      collectionTotalCount: 3,
      resolution: "1080p",
      container: "mp4",
      progress: 100,
      status: "finished",
      totalBytes: 300
    })
  ];

  const rows = groupTasksByCollection(tasks);
  assert.equal(rows.length, 2);
  assert.equal(rows[0].kind, "single");
  assert.equal(rows[1].kind, "collection");
  if (rows[1].kind === "collection") {
    assert.equal(rows[1].title, "TypeScript 教程合集");
    assert.equal(rows[1].leadTask.id, "col-1");
    assert.equal(rows[1].leadTask.resolution, "1080p");
    assert.equal(rows[1].inSectionCount, 2);
    assert.equal(rows[1].totalCount, 3);
    assert.equal(rows[1].finishedCount, 1);
    assert.equal(rows[1].runningCount, 1);
    assert.equal(rows[1].totalBytes, 500);
    assert.equal(rows[1].aggregateProgress, 50);
  }
});

test("computeCollectionWallElapsedSeconds deduplicates concurrent overlaps and freezes paused gaps", () => {
  // 3 并发同时运行 10 秒：重叠区间 [1000, 1010] => 墙钟耗时 10 秒
  const nowMs = 1_010_000;
  const concurrent = [
    makeTask({ id: "a", status: "running", downloadElapsedSeconds: 10, elapsedSecondsUpdatedAt: nowMs }),
    makeTask({ id: "b", status: "running", downloadElapsedSeconds: 10, elapsedSecondsUpdatedAt: nowMs }),
    makeTask({ id: "c", status: "running", downloadElapsedSeconds: 10, elapsedSecondsUpdatedAt: nowMs })
  ];
  assert.equal(computeCollectionWallElapsedSeconds(concurrent, nowMs), 10);

  // 两个任务之间存在 40 秒暂停空档：[1000, 1010] 与 [1050, 1060] => 活跃总耗时 20 秒
  const withPauseGap = [
    makeTask({ id: "a", status: "finished", downloadElapsedSeconds: 10, finishedAt: new Date(1_010_000).toISOString() }),
    makeTask({ id: "b", status: "finished", downloadElapsedSeconds: 10, finishedAt: new Date(1_060_000).toISOString() })
  ];
  assert.equal(computeCollectionWallElapsedSeconds(withPauseGap, 1_060_000), 20);
});

test("groupTasksByCollection preserves total elapsed and leadTask via allTasks when earlier videos finish", () => {
  const nowMs = 1_025_000;
  // 第 1 集在 [1000s, 1020s] 已完成并移出 downloadingTasks；第 2 集在 [1020s, 1025s] 正在下载（耗时 5 秒）
  const finishedFirst = makeTask({
    id: "v1",
    title: "第1集",
    collectionGroupId: "col-yt",
    collectionTitle: "YouTube 教程",
    collectionOrder: 0,
    collectionTotalCount: 2,
    resolution: "1080p",
    status: "finished",
    progress: 100,
    downloadElapsedSeconds: 20,
    finishedAt: new Date(1_020_000).toISOString()
  });
  const runningSecond = makeTask({
    id: "v2",
    title: "第2集",
    collectionGroupId: "col-yt",
    collectionTitle: "YouTube 教程",
    collectionOrder: 1,
    collectionTotalCount: 2,
    resolution: "720p",
    status: "running",
    progress: 50,
    downloadElapsedSeconds: 5,
    elapsedSecondsUpdatedAt: nowMs
  });

  // 正在下载列表只有 runningSecond，但通过 allTasks 传入已完成的 finishedFirst
  const rows = groupTasksByCollection([runningSecond], {
    nowMs,
    allTasks: [runningSecond, finishedFirst]
  });

  assert.equal(rows.length, 1);
  assert.equal(rows[0].kind, "collection");
  if (rows[0].kind === "collection") {
    assert.equal(rows[0].leadTask.id, "v1");
    assert.equal(rows[0].leadTask.resolution, "1080p");
    assert.equal(rows[0].finishedCount, 1);
    assert.equal(rows[0].totalElapsedSeconds, 25);
    assert.equal(rows[0].aggregateProgress, 75);
    assert.equal(rows[0].tasks.length, 1);
  }
});

test("computeCollectionWallElapsedSeconds keeps ticking smoothly during YouTube extraction, throttling, and merge", () => {
  // 模拟 YouTube 任务：downloadElapsedSeconds 停在 12s（例如限速无新进度或进入 ffmpeg 合并），
  // 但 elapsedSecondsUpdatedAt 在 baseMs，当前时间推进 8s，getTaskElapsed 返回静态 12s
  const staticGetTaskElapsed = (task: DownloadTask) => task.downloadElapsedSeconds;
  const baseMs = 1_797_006_000_000;
  const ytMerging = makeTask({
    id: "yt-1",
    url: "https://www.youtube.com/watch?v=abc",
    status: "running",
    downloadElapsedSeconds: 12,
    elapsedSeconds: 12,
    elapsedSecondsUpdatedAt: baseMs
  });

  assert.equal(computeCollectionWallElapsedSeconds([ytMerging], baseMs, staticGetTaskElapsed), 12);
  assert.equal(computeCollectionWallElapsedSeconds([ytMerging], baseMs + 5_000, staticGetTaskElapsed), 17);
  assert.equal(computeCollectionWallElapsedSeconds([ytMerging], baseMs + 8_000, staticGetTaskElapsed), 20);

  // 模拟 YouTube 启动解析/请求节流阶段：downloadedBytes=0，尚未开始传输数据，合集计时应等待（返回 undefined），与单视频一致
  const ytStarting = makeTask({
    id: "yt-2",
    url: "https://www.youtube.com/watch?v=def",
    status: "running",
    downloadedBytes: 0,
    startedAt: 1_797_006_680 // Rust Unix 秒时间戳
  });
  assert.equal(computeCollectionWallElapsedSeconds([ytStarting], 1_797_006_686_000, () => undefined), undefined);
});

test("CollectionElapsedStopwatch starts only when first video has download data and handles pause-all/resume-all", () => {
  const stopwatch = new CollectionElapsedStopwatch();
  const groupId = "col-pause-resume";
  const baseMs = 1_797_006_600_000;

  // t=0s..4s：3 并发刚启动，尚无下载数据（downloadedBytes=0）=> 不开始计时
  let t1 = makeTask({ id: "1", collectionGroupId: groupId, collectionTotalCount: 3, status: "running", downloadedBytes: 0, startedAt: 1_797_006_600 });
  let t2 = makeTask({ id: "2", collectionGroupId: groupId, collectionTotalCount: 3, status: "running", downloadedBytes: 0, startedAt: 1_797_006_600 });
  let t3 = makeTask({ id: "3", collectionGroupId: groupId, collectionTotalCount: 3, status: "running", downloadedBytes: 0, startedAt: 1_797_006_600 });
  assert.equal(stopwatch.sync(groupId, [t1, t2, t3], baseMs), undefined);
  assert.equal(stopwatch.sync(groupId, [t1, t2, t3], baseMs + 4_000), undefined);

  // t=5s：第 1 个视频开始收到下载数据 => 从 t=5s 正式开始计时（0s 起步）
  t1 = { ...t1, downloadedBytes: 1024, startedAt: 1_797_006_605 };
  assert.equal(stopwatch.sync(groupId, [t1, t2, t3], baseMs + 5_000), 0);

  // t=15s：持续下载 10 秒后，第 1 集完成
  t1 = { ...t1, status: "finished", progress: 100, downloadElapsedSeconds: 10 };
  assert.equal(stopwatch.sync(groupId, [t1, t2, t3], baseMs + 15_000), 10);

  // t=20s：全部暂停（并在暂停期间收到一次 refreshHistory 字节刷新，把 t2 字节水位更新到 5500）=> 仍冻结在 15 秒
  t2 = { ...t2, status: "paused", downloadedBytes: 5000, startedAt: undefined, elapsedSecondsUpdatedAt: undefined, elapsedSeconds: 15 };
  t3 = { ...t3, status: "paused", downloadedBytes: 3000, startedAt: undefined, elapsedSecondsUpdatedAt: undefined, elapsedSeconds: 15 };
  assert.equal(stopwatch.sync(groupId, [t1, t2, t3], baseMs + 20_000), 15);
  t2 = { ...t2, downloadedBytes: 5500 };
  assert.equal(stopwatch.sync(groupId, [t1, t2, t3], baseMs + 80_000), 15);

  // t=80s..84s：全部开始（后端发出 "正在断点续传"、speed 为空、尚无新下载数据）=> 保持冻结在 15 秒
  t2 = { ...t2, status: "running", speed: "", lastMessage: "正在断点续传", startedAt: 1_797_006_680 };
  t3 = { ...t3, status: "running", speed: "", lastMessage: "正在断点续传", startedAt: 1_797_006_680 };
  assert.equal(stopwatch.sync(groupId, [t1, t2, t3], baseMs + 80_000), 15);
  assert.equal(stopwatch.sync(groupId, [t1, t2, t3], baseMs + 84_000), 15);

  // t=85s：t2 收到真实新下载数据（speed 非空 & downloadedBytes > 5500）=> 从 t=85s 正式恢复计时，到 t=97s 运行 12 秒 => 15 + 12 = 27 秒
  t2 = { ...t2, downloadedBytes: 8192, speed: "2.4 MiB/s", lastMessage: "下载中" };
  assert.equal(stopwatch.sync(groupId, [t1, t2, t3], baseMs + 85_000), 15);
  assert.equal(stopwatch.sync(groupId, [t1, t2, t3], baseMs + 97_000), 27);

  // t=97s：最后一个视频完成，syncAll 立即冻结在 27 秒；即使 10 秒后用户才切到「已完成下载」仍为 27 秒（0 秒误差）
  t2 = { ...t2, status: "finished", progress: 100 };
  t3 = { ...t3, status: "finished", progress: 100 };
  stopwatch.syncAll([t1, t2, t3], baseMs + 97_000);
  assert.equal(stopwatch.sync(groupId, [t1, t2, t3], baseMs + 107_000), 27);
});
