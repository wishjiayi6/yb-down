import test from "node:test";
import assert from "node:assert/strict";
import {
  formatBytes,
  formatDuration,
  formatElapsedDuration,
  formatTime,
  isTaskParsing,
  normalizeThumbnailUrl,
  progressText,
  resolveFailedAccessBadge,
  statusLabel
} from "../../src/features/downloader/utils/formatters";
import {
  createInitialNetworkDiagnosticItems,
  historyGroupPlatformCount,
  historyGroupSummaryText,
  historyTaskMatchesKeyword,
  historyTaskPlatform,
  historyTaskPlatformLabel,
  historyTaskTimestamp,
  normalizeHistoryTimestampMs
} from "../../src/features/progress/components/progressPageHelpers";
import type { DownloadTask } from "../../src/features/downloader/types";

function createTask(overrides: Partial<DownloadTask> = {}): DownloadTask {
  return {
    id: "task-1",
    url: "https://www.bilibili.com/video/BV1xx411c7mD",
    outputDir: "D:/Downloads",
    status: "running",
    progress: 0,
    ...overrides
  };
}

test("statusLabel returns Chinese labels for all DownloadStatus values", () => {
  assert.equal(statusLabel("idle"), "等待中");
  assert.equal(statusLabel("running"), "进行中");
  assert.equal(statusLabel("finished"), "已完成");
  assert.equal(statusLabel("paused"), "已暂停");
  assert.equal(statusLabel("failed"), "失败");
  assert.equal(statusLabel("cancelled"), "已取消");
});

test("isTaskParsing and progressText handle parsing, ffmpeg, and terminal states", () => {
  assert.equal(isTaskParsing(createTask({ status: "running", progress: 0, lastMessage: "" })), true);
  assert.equal(
    isTaskParsing(createTask({ status: "running", progress: 0, lastMessage: "正在解析视频信息" })),
    true
  );
  assert.equal(
    isTaskParsing(createTask({ status: "running", progress: 12.5, lastMessage: "正在解析" })),
    false
  );
  assert.equal(
    isTaskParsing(createTask({ status: "running", progress: 0, speed: "2.1MB/s" })),
    false
  );

  assert.equal(progressText(createTask({ status: "idle" })), "等待下载");
  assert.equal(progressText(createTask({ status: "finished" })), "下载完成");
  assert.equal(progressText(createTask({ status: "paused" })), "任务已暂停");
  assert.equal(progressText(createTask({ status: "cancelled" })), "任务已取消");
  assert.equal(
    progressText(createTask({ status: "running", progress: 0, lastMessage: "正在解析" })),
    "解析中"
  );
  assert.equal(
    progressText(createTask({ status: "running", progress: 50, lastMessage: "FFmpeg 合并中 80%" })),
    "FFmpeg 合并中 80%"
  );
  assert.equal(
    progressText(createTask({ status: "running", progress: 45.26, lastMessage: "下载中" })),
    "45.3%"
  );
});

test("resolveFailedAccessBadge and progressText classify restricted access failures", () => {
  const chargingTask = createTask({
    status: "failed",
    lastMessage: "该视频为 B 站充电专属内容，请先充电"
  });
  assert.equal(resolveFailedAccessBadge(chargingTask)?.label, "充电专属");
  assert.equal(progressText(chargingTask), "充电专属视频，无法下载");

  const cheeseTask = createTask({
    status: "failed",
    url: "https://www.bilibili.com/cheese/play/ep1234",
    lastMessage: "访问权限不足 (-403)"
  });
  assert.equal(resolveFailedAccessBadge(cheeseTask)?.label, "付费");
  assert.equal(progressText(cheeseTask), "付费课程视频，无法下载");

  const bangumiTask = createTask({
    status: "failed",
    url: "https://www.bilibili.com/bangumi/play/ep5678",
    lastMessage: "该视频为 B 站大会员专享"
  });
  assert.equal(resolveFailedAccessBadge(bangumiTask)?.label, "会员专享");
  assert.equal(progressText(bangumiTask), "大会员或地区受限，无法下载");

  const ytMemberTask = createTask({
    status: "failed",
    url: "https://www.youtube.com/watch?v=abc",
    lastMessage: "Join this channel to get access to members-only content"
  });
  assert.equal(resolveFailedAccessBadge(ytMemberTask)?.label, "会员专享");
  assert.equal(progressText(ytMemberTask), "频道会员专享，无法下载");

  const ytPaidTask = createTask({
    status: "failed",
    url: "https://www.youtube.com/watch?v=def",
    lastMessage: "该视频属于 YouTube 付费专享内容"
  });
  assert.equal(resolveFailedAccessBadge(ytPaidTask)?.label, "付费");
  assert.equal(progressText(ytPaidTask), "付费专享视频，无法下载");

  assert.equal(resolveFailedAccessBadge(createTask({ status: "running" })), null);
});

test("formatBytes, formatDuration, formatElapsedDuration, formatTime, normalizeThumbnailUrl", () => {
  assert.equal(formatBytes(undefined), "-");
  assert.equal(formatBytes(0), "-");
  assert.equal(formatBytes(-5), "-");
  assert.equal(formatBytes(512), "512 B");
  assert.equal(formatBytes(1536), "1.50 KB");
  assert.equal(formatBytes(15 * 1024 * 1024), "15.0 MB");
  assert.equal(formatBytes(250 * 1024 * 1024), "250 MB");

  assert.equal(formatDuration(undefined), "-");
  assert.equal(formatDuration(Number.NaN), "-");
  assert.equal(formatDuration(-10), "00:00");
  assert.equal(formatDuration(65), "01:05");
  assert.equal(formatDuration(3661), "01:01:01");

  assert.equal(formatElapsedDuration(undefined), "-");
  assert.equal(formatElapsedDuration(65), "01:05");
  assert.equal(formatElapsedDuration(3661), "61:01");

  assert.equal(formatTime(undefined), "-");
  assert.equal(formatTime("not-a-number"), "not-a-number");
  assert.match(formatTime("1700000000"), /^\d{4}\/\d{2}\/\d{2}/);

  assert.equal(normalizeThumbnailUrl(""), "");
  assert.equal(normalizeThumbnailUrl("//i0.hdslb.com/a.jpg"), "https://i0.hdslb.com/a.jpg");
  assert.equal(normalizeThumbnailUrl("http://i0.hdslb.com/a.jpg"), "https://i0.hdslb.com/a.jpg");
  assert.equal(normalizeThumbnailUrl("https://i0.hdslb.com/a.jpg"), "https://i0.hdslb.com/a.jpg");
});

test("progressPageHelpers handle network diagnostics, platform stats, keyword search, and timestamps", () => {
  const diag = createInitialNetworkDiagnosticItems();
  assert.equal(diag.length, 5);
  assert.equal(diag.some((item) => item.key === "youtubeBotCheck"), true);
  assert.equal(diag.every((item) => item.status === "pending" && !item.ok), true);

  const ytTask = createTask({
    id: "1",
    url: "https://www.youtube.com/watch?v=abc",
    title: "Rust Tutorial",
    finishedAt: "1700000100"
  });
  const biliTask = createTask({
    id: "2",
    url: "https://www.bilibili.com/video/BV1xx",
    title: "B站测试",
    startedAt: 1700000200
  });
  const otherTask = createTask({
    id: "3",
    url: "https://example.com/v",
    title: "Other"
  });

  assert.equal(historyTaskPlatform(ytTask), "youtube");
  assert.equal(historyTaskPlatformLabel(ytTask), "YouTube");
  assert.equal(historyTaskPlatform(biliTask), "bilibili");
  assert.equal(historyTaskPlatformLabel(biliTask), "B站");
  assert.equal(historyTaskPlatform(otherTask), "other");
  assert.equal(historyTaskPlatformLabel(otherTask), "其他");

  assert.equal(historyTaskMatchesKeyword(ytTask, "tutorial"), true);
  assert.equal(historyTaskMatchesKeyword(ytTask, "nonexistent"), false);
  assert.equal(historyTaskMatchesKeyword(ytTask, "   "), true);

  const tasks = [ytTask, biliTask, otherTask];
  assert.equal(historyGroupPlatformCount(tasks, "youtube"), 1);
  assert.equal(historyGroupPlatformCount(tasks, "bilibili"), 1);
  assert.equal(historyGroupSummaryText(tasks), "共 3 条，YouTube 1 条，B站 1 条");

  assert.equal(normalizeHistoryTimestampMs(1700000100), 1700000100000);
  assert.equal(normalizeHistoryTimestampMs(1700000100000), 1700000100000);
  assert.equal(normalizeHistoryTimestampMs("1700000100"), 1700000100000);
  assert.equal(normalizeHistoryTimestampMs("2026-01-01T00:00:00Z"), Date.parse("2026-01-01T00:00:00Z"));
  assert.equal(normalizeHistoryTimestampMs(0), undefined);
  assert.equal(normalizeHistoryTimestampMs(""), undefined);

  assert.equal(historyTaskTimestamp(ytTask), 1700000100000);
  assert.equal(historyTaskTimestamp(biliTask), 1700000200000);
});
