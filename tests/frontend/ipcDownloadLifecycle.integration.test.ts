import test from "node:test";
import assert from "node:assert/strict";
import { effectScope, nextTick, ref } from "vue";
import { mockIPC, clearMocks } from "@tauri-apps/api/mocks";
import { emit, listen } from "@tauri-apps/api/event";
import {
  pauseDownload,
  resumeDownload,
  startDownload
} from "../../src/shared/tauri/downloads";
import {
  exportDiagnosticBundle,
  openOutputDir
} from "../../src/shared/tauri/filesystem";
import { useDownloaderToolUpdates } from "../../src/features/downloader/composables/useDownloaderToolUpdates";
import { useYoutubeVerificationBanner } from "../../src/features/app/composables/useYoutubeVerificationBanner";
import {
  resolveFrozenMergeDownloadElapsed,
  resolveMonotonicPausedElapsedSeconds,
  resolveNonRunningDisplayedElapsedSeconds,
  resolveRunningElapsedAnchor
} from "../../src/features/downloader/utils/elapsedTiming";
import type {
  DownloadTask,
  ParseTaskItem,
  ToolUpdateState,
  ToolUpdateTarget
} from "../../src/features/downloader/types";

function withMockWindow(run: () => Promise<void>) {
  const g = globalThis as Record<string, unknown>;
  const hadWindow = Object.prototype.hasOwnProperty.call(g, "window");
  const prevWindow = g.window;
  const hadCrypto = Object.prototype.hasOwnProperty.call(g, "crypto");
  g.window = g;
  if (!hadCrypto) {
    // Node 20+ already provides globalThis.crypto; guard older runtimes cleanly.
    g.crypto = {
      getRandomValues<T extends ArrayBufferView>(arr: T): T {
        const view = new Uint8Array(arr.buffer, arr.byteOffset, arr.byteLength);
        for (let i = 0; i < view.length; i += 1) {
          view[i] = (i * 37 + 13) & 0xff;
        }
        return arr;
      }
    };
  }
  return run().finally(() => {
    clearMocks();
    if (hadWindow) {
      g.window = prevWindow;
    } else {
      delete g.window;
    }
  });
}

function makeTask(overrides: Partial<DownloadTask> = {}): DownloadTask {
  return {
    id: "task-ipc-1",
    url: "https://www.bilibili.com/video/BV1xx411c7mD",
    outputDir: "/tmp/yb-out",
    mediaMode: "av",
    title: "IPC Test Video",
    progress: 0,
    status: "running",
    elapsedSeconds: 0,
    downloadElapsedSeconds: 0,
    ...overrides
  };
}

function makeToolUpdateState(tool: ToolUpdateTarget, displayName: string): ToolUpdateState {
  return {
    tool,
    displayName,
    installedVersion: "1.0.0",
    latestVersion: "1.1.0",
    updateAvailable: true,
    checking: false,
    updating: false,
    progress: 0,
    progressMessage: "",
    message: "发现新版本"
  };
}

test("IPC integration: parse -> download -> progress -> pause -> resume -> merge freeze -> finish", async () => {
  await withMockWindow(async () => {
    const calledCommands: Array<{ cmd: string; args: unknown }> = [];
    const activeTask = makeTask();

    mockIPC((cmd, args) => {
      calledCommands.push({ cmd, args });
      switch (cmd) {
        case "start_download":
          return { ...activeTask };
        case "pause_download":
          return null;
        case "resume_download":
          return null;
        default:
          return null;
      }
    }, { shouldMockEvents: true });

    const seenEvents: Array<{ progress: number; status?: string }> = [];
    let alreadyInMergeStage = false;
    const unlisten = await listen<{
      id: string;
      progress: number;
      status?: string;
      elapsedSeconds?: number;
      downloadElapsedSeconds?: number;
      message?: string;
    }>("download://progress", (event) => {
      const payload = event.payload;
      seenEvents.push({ progress: payload.progress, status: payload.status });
      const isMerge = Boolean(payload.message && payload.message.includes("合并"));
      if (payload.status === "paused") {
        activeTask.elapsedSeconds = resolveMonotonicPausedElapsedSeconds(
          payload.elapsedSeconds,
          activeTask,
          1_000_000
        );
        activeTask.downloadElapsedSeconds = activeTask.elapsedSeconds;
        activeTask.status = "paused";
      } else {
        if (isMerge) {
          const frozen = resolveFrozenMergeDownloadElapsed({
            enteringPostDownloadStage: true,
            alreadyInMergeStage,
            existingDownloadElapsed: activeTask.downloadElapsedSeconds,
            incomingDownloadElapsed: payload.downloadElapsedSeconds,
            currentTask: activeTask,
            nowMs: 1_000_000
          });
          activeTask.downloadElapsedSeconds = frozen;
          alreadyInMergeStage = true;
        } else {
          const anchor = resolveRunningElapsedAnchor({
            incomingElapsed: payload.elapsedSeconds,
            currentElapsed: activeTask.elapsedSeconds,
            currentUpdatedAt: activeTask.elapsedSecondsUpdatedAt,
            currentStartedAt: activeTask.startedAt,
            nowMs: 1_000_000
          });
          activeTask.elapsedSeconds = anchor.elapsedSeconds;
          activeTask.elapsedSecondsUpdatedAt = anchor.elapsedSecondsUpdatedAt;
          activeTask.startedAt = activeTask.startedAt ?? 1_000_000;
          if (payload.downloadElapsedSeconds !== undefined) {
            activeTask.downloadElapsedSeconds = payload.downloadElapsedSeconds;
          }
        }
        activeTask.status = (payload.status as DownloadTask["status"]) || "running";
        activeTask.progress = payload.progress;
        activeTask.lastMessage = payload.message;
      }
    });

    try {
      const created = await startDownload({ url: activeTask.url, outputDir: activeTask.outputDir });
      assert.equal(created.id, "task-ipc-1");

      await emit("download://progress", {
        id: created.id,
        progress: 40,
        status: "running",
        message: "正在下载",
        elapsedSeconds: 12,
        downloadElapsedSeconds: 12
      });
      assert.equal(activeTask.progress, 40);
      assert.equal(activeTask.downloadElapsedSeconds, 12);

      await pauseDownload(created.id);
      await emit("download://progress", {
        id: created.id,
        progress: 40,
        status: "paused",
        message: "已暂停",
        elapsedSeconds: 11,
        downloadElapsedSeconds: 11
      });
      assert.equal(activeTask.status, "paused");
      assert.equal(activeTask.elapsedSeconds, 12);
      assert.equal(activeTask.downloadElapsedSeconds, 12);

      await resumeDownload(created.id);
      await emit("download://progress", {
        id: created.id,
        progress: 98,
        status: "running",
        message: "正在使用 ffmpeg 合并音视频",
        elapsedSeconds: 25,
        downloadElapsedSeconds: 22
      });
      assert.equal(activeTask.downloadElapsedSeconds, 22);

      await emit("download://progress", {
        id: created.id,
        progress: 99,
        status: "running",
        message: "正在使用 ffmpeg 合并音视频",
        elapsedSeconds: 30,
        downloadElapsedSeconds: 29
      });
      // Merge stage strictly preserves the frozen downloadElapsedSeconds
      assert.equal(activeTask.downloadElapsedSeconds, 22);

      await emit("download://progress", {
        id: created.id,
        progress: 100,
        status: "finished",
        message: "下载完成",
        elapsedSeconds: 31,
        downloadElapsedSeconds: 22
      });
      assert.equal(activeTask.status, "finished");
      assert.equal(activeTask.progress, 100);
      assert.equal(resolveNonRunningDisplayedElapsedSeconds(activeTask), 22);
      assert.equal(seenEvents.length, 5);
      assert.deepEqual(
        calledCommands.map((item) => item.cmd),
        ["start_download", "pause_download", "resume_download"]
      );
    } finally {
      unlisten();
    }
  });
});

test("IPC integration: useDownloaderToolUpdates retries transient error and fails fast on unsupported OS error", async () => {
  await withMockWindow(async () => {
    let denoAttempts = 0;
    let ffmpegAttempts = 0;
    const logs: string[] = [];
    const actionMessage = ref("");
    const toolUpdates: Record<ToolUpdateTarget, ToolUpdateState> = {
      "yt-dlp": makeToolUpdateState("yt-dlp", "yt-dlp"),
      ffmpeg: makeToolUpdateState("ffmpeg", "FFmpeg"),
      deno: makeToolUpdateState("deno", "Deno")
    };
    const settings = {
      proxyMode: "none" as const,
      httpsProxyAddress: "",
      httpsProxyPort: "",
      httpsProxyUsername: "",
      httpsProxyPassword: "",
      socketProxyAddress: "",
      socketProxyPort: "",
      socketProxyUsername: "",
      socketProxyPassword: "",
      ytDlpUpdateChannel: "stable" as const,
      updateMirror: "github" as const
    };

    mockIPC((cmd, args) => {
      if (cmd === "install_tool_update") {
        const req = (args as { request: { tool: ToolUpdateTarget } }).request;
        if (req.tool === "deno") {
          denoAttempts += 1;
          if (denoAttempts === 1) {
            throw new Error("Connection timed out");
          }
          return {
            ...makeToolUpdateState("deno", "Deno"),
            installedVersion: "2.2.0",
            latestVersion: "2.2.0",
            updateAvailable: false
          };
        }
        if (req.tool === "ffmpeg") {
          ffmpegAttempts += 1;
          throw new Error("当前系统暂不支持自动安装 ffmpeg");
        }
      }
      return null;
    });

    const updater = useDownloaderToolUpdates({
      toolUpdates,
      settings,
      actionMessage,
      appendLog: (line) => logs.push(line),
      refreshEnvironment: async () => {}
    });

    await updater.installToolUpdate("deno");
    assert.equal(denoAttempts, 2);
    assert.equal(toolUpdates.deno.installedVersion, "2.2.0");
    assert.equal(toolUpdates.deno.updateAvailable, false);
    assert.ok(logs.some((line) => line.includes("正在重试（1/3）")));

    await updater.installToolUpdate("ffmpeg");
    assert.equal(ffmpegAttempts, 1);
    assert.ok(toolUpdates.ffmpeg.message.includes("暂不支持自动安装"));
  });
});

test("IPC integration: exportDiagnosticBundle calls backend command and opens containing dir", async () => {
  await withMockWindow(async () => {
    const calls: Array<{ cmd: string; args: unknown }> = [];
    mockIPC((cmd, args) => {
      calls.push({ cmd, args });
      if (cmd === "export_diagnostic_bundle") {
        return {
          path: "/Users/demo/Downloads/yb-down-diagnostics-20261226-120000.zip",
          fileCount: 5,
          crashLogCount: 1,
          sizeBytes: 2048
        };
      }
      if (cmd === "open_output_dir") {
        return null;
      }
      return null;
    });

    const bundle = await exportDiagnosticBundle();
    assert.equal(bundle.fileCount, 5);
    assert.equal(bundle.crashLogCount, 1);
    await openOutputDir("/Users/demo/Downloads");
    assert.deepEqual(calls, [
      { cmd: "export_diagnostic_bundle", args: {} },
      { cmd: "open_output_dir", args: { path: "/Users/demo/Downloads" } }
    ]);
  });
});

test("Composable integration: useYoutubeVerificationBanner detects bot-guard, invokes login, and dismisses", async () => {
  const scope = effectScope();
  let loginCalls: string[] = [];
  let dismissedCount = 0;

  await scope.run(async () => {
    const parseTasks = ref<ParseTaskItem[]>([]);
    const visibleTasks = ref<DownloadTask[]>([]);
    const downloadingTasks = ref<DownloadTask[]>([]);
    const completedTasks = ref<DownloadTask[]>([]);
    const failedTasks = ref<DownloadTask[]>([
      makeTask({
        id: "yt-fail-1",
        url: "https://www.youtube.com/watch?v=dQw4w9WgXcQ",
        status: "failed",
        lastErrorMessage: "ERROR: Sign in to confirm you\u2019re not a bot"
      })
    ]);
    const selectedTaskId = ref<string | null>(null);
    const searchForm = { url: "" };
    const youtubeVerificationPrompt = ref<{ url: string; message: string } | null>(null);

    const banner = useYoutubeVerificationBanner({
      parseTasks,
      visibleTasks,
      downloadingTasks,
      completedTasks,
      failedTasks,
      selectedTaskId,
      searchForm,
      youtubeVerificationPrompt,
      dismissYoutubeVerificationPrompt: () => {
        dismissedCount += 1;
        youtubeVerificationPrompt.value = null;
      },
      openYoutubeLoginPage: async (provider) => {
        loginCalls.push(provider);
      }
    });

    await nextTick();
    assert.equal(banner.showYoutubeVerificationBanner.value, true);
    assert.equal(
      banner.currentYoutubeVerificationUrl.value,
      "https://www.youtube.com/watch?v=dQw4w9WgXcQ"
    );

    await banner.openYoutubeAccountLoginFromBanner();
    assert.deepEqual(loginCalls, ["google"]);

    banner.closeYoutubeVerificationBanner();
    assert.equal(dismissedCount, 1);
    assert.equal(banner.showYoutubeVerificationBanner.value, false);
  });

  scope.stop();
});
