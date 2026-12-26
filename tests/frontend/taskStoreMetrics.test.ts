import test from "node:test";
import assert from "node:assert/strict";
import {
  INTERNAL_FFMPEG_PROGRESS_PREFIX,
  buildEtaSamples,
  computeLocalRunningElapsedSeconds,
  conservativeEtaFromSamples,
  downloadTaskPlatformLabel,
  formatAverageSpeedValue,
  formatEtaFromSeconds,
  isExplicitResumeStatusTransition,
  isRetryProgressMessage,
  maxSpeedValue,
  normalizeProgressMessageValue,
  parseEtaToSeconds,
  parseSpeedToBytesPerSecond,
  sanitizeElapsedSecondsValue,
  sanitizeRunningStartedAt,
  shouldResumeElapsedLocally,
  stabilizeEta
} from "../../src/features/downloader/composables/taskStoreMetrics";
import type { DownloadTask } from "../../src/features/downloader/types";

test("parseEtaToSeconds and formatEtaFromSeconds handle mm:ss, hh:mm:ss, and plain seconds", () => {
  assert.equal(parseEtaToSeconds("02:35"), 155);
  assert.equal(parseEtaToSeconds("01:02:03"), 3723);
  assert.equal(parseEtaToSeconds("45s"), 45);
  assert.equal(parseEtaToSeconds("12.6"), 13);
  assert.equal(parseEtaToSeconds("unknown"), undefined);
  assert.equal(parseEtaToSeconds(""), undefined);

  assert.equal(formatEtaFromSeconds(155), "02:35");
  assert.equal(formatEtaFromSeconds(3723), "01:02:03");
  assert.equal(formatEtaFromSeconds(90, "00:01:30"), "00:01:30");
});

test("stabilizeEta smooths upward spikes and preserves downward progress", () => {
  assert.deepEqual(buildEtaSamples([10, 20, 30, 40, 50], 60), [20, 30, 40, 50, 60]);
  assert.equal(conservativeEtaFromSamples([10, 20, 60], 15), 40);

  const now = Date.now();
  // Downward update is accepted immediately
  assert.equal(stabilizeEta("00:50", "01:00", now, 10, 11, 50_000_000), "00:50");
  // Upward spike on normal file is clamped by upwardSlack (min(3, delta + 1) = 2)
  assert.equal(stabilizeEta("05:00", "01:00", now, 10, 11, 50_000_000), "01:02");
  // Missing current ETA adopts incoming ETA
  assert.equal(stabilizeEta("01:30", undefined), "01:30");
});

test("speed parsing, maxSpeedValue, and formatAverageSpeedValue work across units", () => {
  assert.equal(parseSpeedToBytesPerSecond("2.5 MiB/s"), 2.5 * 1024 * 1024);
  assert.equal(parseSpeedToBytesPerSecond("500KB/s"), 500_000);
  assert.equal(parseSpeedToBytesPerSecond("invalid"), undefined);

  assert.equal(maxSpeedValue("1.5 MB/s", "2.0 MiB/s"), "2.0 MiB/s");
  assert.equal(maxSpeedValue("5.0 MB/s", "1.2 MB/s"), "5.0 MB/s");
  assert.equal(maxSpeedValue(undefined, "800 KB/s"), "800 KB/s");

  assert.equal(formatAverageSpeedValue(10 * 1024 * 1024, 2), "5.00MB/s");
  assert.equal(formatAverageSpeedValue(0, 10), undefined);
  assert.equal(formatAverageSpeedValue(1000, 0), undefined);
});

test("normalizeProgressMessageValue and platform/retry helpers classify yt-dlp and ffmpeg stages", () => {
  assert.equal(
    normalizeProgressMessageValue(`${INTERNAL_FFMPEG_PROGRESS_PREFIX}FFmpeg 合并中 50%`),
    "FFmpeg 合并中 50%"
  );
  assert.equal(
    normalizeProgressMessageValue("[youtube] abc: Downloading webpage"),
    "正在获取页面"
  );
  assert.equal(
    normalizeProgressMessageValue("[pot:bgutil:http] Error reaching GET http://127.0.0.1:4416/ping"),
    "正在检查 PO Token"
  );
  assert.equal(normalizeProgressMessageValue("Solving JS challenges using deno"), "正在处理脚本验证");
  assert.equal(normalizeProgressMessageValue("[Merger] Merging formats"), "正在合并");

  assert.equal(
    downloadTaskPlatformLabel({ url: "https://www.bilibili.com/video/BV1xx", mediaMode: "audio" }),
    "B站音频"
  );
  assert.equal(
    downloadTaskPlatformLabel({ url: "https://www.youtube.com/watch?v=abc", mediaMode: "av" }),
    "Youtube音视频"
  );

  assert.equal(isRetryProgressMessage("下载失败，正在重试 (1/3)"), true);
  assert.equal(isExplicitResumeStatusTransition("running", "正在断点续传"), true);
  assert.equal(shouldResumeElapsedLocally("running", "正在应用新的限速设置"), true);
});

test("timestamp and elapsed sanitization rejects corrupt values and computes local running elapsed", () => {
  const nowSec = Math.floor(Date.now() / 1000);
  assert.equal(sanitizeRunningStartedAt(nowSec - 15), nowSec - 15);
  assert.equal(sanitizeRunningStartedAt(0), undefined);
  assert.equal(sanitizeRunningStartedAt(nowSec + 1000), undefined);

  assert.equal(sanitizeElapsedSecondsValue(42), 42);
  // Unix timestamp mistakenly stored in elapsedSeconds must be rejected
  assert.equal(sanitizeElapsedSecondsValue(nowSec), undefined);

  const runningTask: DownloadTask = {
    id: "t1",
    url: "https://www.bilibili.com/video/BV1xx",
    outputDir: "D:/Downloads",
    status: "running",
    progress: 20,
    elapsedSeconds: 10,
    startedAt: nowSec - 5
  };
  const localElapsed = computeLocalRunningElapsedSeconds(runningTask);
  assert.ok(localElapsed !== undefined && localElapsed >= 15 && localElapsed <= 16);
  assert.equal(computeLocalRunningElapsedSeconds({ ...runningTask, status: "paused" }), undefined);
});
