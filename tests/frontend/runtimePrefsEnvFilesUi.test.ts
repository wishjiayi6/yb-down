import test from "node:test";
import assert from "node:assert/strict";
import { ref } from "vue";
import { mockIPC, clearMocks } from "@tauri-apps/api/mocks";
import { useDownloaderRuntimePreferences } from "../../src/features/downloader/composables/useDownloaderRuntimePreferences";
import { useDownloaderEnvironment } from "../../src/features/downloader/composables/useDownloaderEnvironment";
import { useDownloaderFileActions } from "../../src/features/downloader/composables/useDownloaderFileActions";
import { useDownloaderUiActions } from "../../src/features/downloader/composables/useDownloaderUiActions";
import { MAX_LOG_LINES } from "../../src/features/downloader/constants";
import type {
  ContextMenuState,
  DownloadTask,
  GpuInfo,
  HardwareAccelOption,
  LogEntry,
  ParseTaskItem,
  ProgressSection,
  RuntimeDownloadPreferences,
  ViewTab
} from "../../src/features/downloader/types";

function withMockWindow(run: () => Promise<void>) {
  const g = globalThis as Record<string, unknown>;
  const hadWindow = Object.prototype.hasOwnProperty.call(g, "window");
  const prevWindow = g.window;
  g.window = g;
  return run().finally(() => {
    clearMocks();
    if (hadWindow) {
      g.window = prevWindow;
    } else {
      delete g.window;
    }
  });
}

test("useDownloaderRuntimePreferences: normalizes legacy speed limits and rolls back on IPC failure", async () => {
  await withMockWindow(async () => {
    let failWrite = false;
    let backendSpeed = "100 Mbps";
    const writes: RuntimeDownloadPreferences[] = [];

    mockIPC((cmd, args) => {
      if (cmd === "get_runtime_download_preferences") {
        return {
          speedLimit: backendSpeed,
          maxConcurrentDownloads: 3,
          writeHistoryEnabled: true
        };
      }
      if (cmd === "set_runtime_download_preferences") {
        const req = (args as { request: RuntimeDownloadPreferences }).request;
        writes.push({ ...req });
        if (failWrite) throw new Error("disk error");
        return null;
      }
      return null;
    });

    const prefs: RuntimeDownloadPreferences = {
      speedLimit: "unlimited",
      maxConcurrentDownloads: 3,
      writeHistoryEnabled: true
    };
    const actionMessage = ref("");
    const logs: string[] = [];

    const rp = useDownloaderRuntimePreferences({
      runtimeDownloadPreferences: prefs,
      actionMessage,
      appendLog: (line) => logs.push(line)
    });

    await rp.syncRuntimeDownloadPreferences();
    assert.equal(prefs.speedLimit, "limit_100mbps");

    backendSpeed = "50M";
    await rp.syncRuntimeDownloadPreferences();
    assert.equal(prefs.speedLimit, "limit_50mbps");

    backendSpeed = "invalid_speed";
    await rp.syncRuntimeDownloadPreferences();
    assert.equal(prefs.speedLimit, "unlimited");

    // Successful update commits
    const ok = await rp.setRuntimeDownloadPreferences("limit_20mbps", 5, false);
    assert.equal(ok, true);
    assert.equal(prefs.speedLimit, "limit_20mbps");
    assert.equal(prefs.maxConcurrentDownloads, 5);
    assert.equal(prefs.writeHistoryEnabled, false);

    // Failed update rolls back to lastCommittedPreferences
    failWrite = true;
    const failed = await rp.setRuntimeDownloadPreferences("limit_1mbps", 1, true);
    assert.equal(failed, false);
    assert.equal(prefs.speedLimit, "limit_20mbps");
    assert.equal(prefs.maxConcurrentDownloads, 5);
    assert.equal(prefs.writeHistoryEnabled, false);
    assert.ok(logs.some((line) => line.includes("更新下载运行参数失败")));
  });
});

test("useDownloaderRuntimePreferences: syncRuntimeDownloadPreferences ignores stale response after newer write", async () => {
  await withMockWindow(async () => {
    let resolveSync!: (value: RuntimeDownloadPreferences) => void;
    mockIPC((cmd) => {
      if (cmd === "get_runtime_download_preferences") {
        return new Promise<RuntimeDownloadPreferences>((resolve) => {
          resolveSync = resolve;
        });
      }
      if (cmd === "set_runtime_download_preferences") {
        return null;
      }
      return null;
    });

    const prefs: RuntimeDownloadPreferences = {
      speedLimit: "unlimited",
      maxConcurrentDownloads: 3,
      writeHistoryEnabled: true
    };
    const rp = useDownloaderRuntimePreferences({
      runtimeDownloadPreferences: prefs,
      actionMessage: ref(""),
      appendLog: () => {}
    });

    const staleSync = rp.syncRuntimeDownloadPreferences();
    await rp.setRuntimeDownloadPreferences("limit_10mbps", 5, false);
    resolveSync({
      speedLimit: "limit_100mbps",
      maxConcurrentDownloads: 1,
      writeHistoryEnabled: true
    });
    await staleSync;

    assert.equal(prefs.speedLimit, "limit_10mbps");
    assert.equal(prefs.maxConcurrentDownloads, 5);
    assert.equal(prefs.writeHistoryEnabled, false);
  });
});

test("useDownloaderEnvironment: populates env, falls back on partial failure, and resets invalid hwaccel", async () => {
  await withMockWindow(async () => {
    mockIPC((cmd) => {
      switch (cmd) {
        case "get_active_yt_dlp_channel":
          return "nightly";
        case "get_tool_update_mirror":
          throw new Error("mirror read failed");
        case "get_bili_parse_mode":
          return "yt-dlp";
        case "get_bili_collection_parse_mode":
          return "fast";
        case "get_hardware_accels":
          return ["cuda", "nvenc"];
        case "get_gpu_infos":
          return [{ name: "RTX 4090" }];
        case "get_youtube_webview_cookie_file_path_command":
          return "/tmp/yt-webview.txt";
        case "check_yt_dlp":
          return "2026.12.01";
        default:
          return null;
      }
    });

    const settings = {
      ytDlpUpdateChannel: "stable" as "stable" | "nightly",
      updateMirror: "github" as "github" | "cloudflare",
      biliParseMode: "official" as "official" | "yt-dlp",
      biliCollectionParseMode: "detailed" as "detailed" | "fast",
      hardwareAccel: "nonexistent_decoder",
      youtubeCookiesFile: ""
    };
    const ytDlpVersion = ref("");
    const hardwareAccelOptions = ref<HardwareAccelOption[]>([]);
    const gpuInfos = ref<GpuInfo[]>([]);
    let authCalls = 0;

    const env = useDownloaderEnvironment({
      settings,
      ytDlpVersion,
      hardwareAccelOptions,
      gpuInfos,
      buildHardwareAccelOptions: (vals) => [
        { value: "disabled", label: "禁用" },
        ...vals.map((value) => ({ value: value as HardwareAccelOption["value"], label: value.toUpperCase() }))
      ],
      loadCachedBiliAuthStatus: async () => {
        authCalls += 1;
      },
      refreshBiliAuthStatus: async () => {},
      refreshYoutubeAuthStatus: async () => {
        authCalls += 1;
      }
    });

    await env.refreshEnvironment();
    assert.equal(settings.ytDlpUpdateChannel, "nightly");
    assert.equal(settings.updateMirror, "cloudflare");
    assert.equal(settings.biliParseMode, "yt-dlp");
    assert.equal(settings.biliCollectionParseMode, "fast");
    assert.equal(settings.hardwareAccel, "disabled");
    assert.equal(settings.youtubeCookiesFile, "/tmp/yt-webview.txt");
    assert.equal(gpuInfos.value.length, 1);
    assert.equal(authCalls, 2);

    await env.refreshYtDlpEnvironment();
    assert.equal(ytDlpVersion.value, "2026.12.01");
  });
});

test("useDownloaderFileActions: default dir, picker cancel/select, open dir fallback, finished-only video open", async () => {
  await withMockWindow(async () => {
    const openedDirs: string[] = [];
    const openedVideos: string[] = [];
    let pickerResult: string | null = "/custom/downloads";

    mockIPC((cmd, args) => {
      if (cmd === "get_default_output_dir") return "/default/downloads";
      if (cmd === "choose_output_dir") return pickerResult;
      if (cmd === "open_output_dir") {
        openedDirs.push((args as { path: string }).path);
        return null;
      }
      if (cmd === "open_completed_video_file") {
        openedVideos.push((args as { task: DownloadTask }).task.id);
        return null;
      }
      return null;
    });

    const searchForm = { outputDir: "" };
    const task = ref<DownloadTask | null>({
      id: "t-done",
      url: "https://www.bilibili.com/video/BV1x",
      outputDir: "/task/out",
      mediaMode: "av",
      progress: 100,
      status: "finished",
      elapsedSeconds: 5
    });
    const actionMessage = ref("");

    const files = useDownloaderFileActions({ searchForm, task, actionMessage });

    // Falls back to task.outputDir when searchForm.outputDir is empty
    await files.openOutputDir();
    assert.deepEqual(openedDirs, ["/task/out"]);

    await files.useDefaultOutputDir();
    assert.equal(searchForm.outputDir, "/default/downloads");

    await files.pickOutputDir();
    assert.equal(searchForm.outputDir, "/custom/downloads");

    pickerResult = null;
    await files.pickOutputDir();
    assert.equal(searchForm.outputDir, "/custom/downloads");

    await files.openCompletedVideoFile({
      id: "t-running",
      url: "https://www.bilibili.com/video/BV1r",
      outputDir: "/task/out",
      mediaMode: "av",
      progress: 40,
      status: "running",
      elapsedSeconds: 2
    });
    assert.equal(openedVideos.length, 0);

    await files.openCompletedVideoFile(task.value!);
    assert.deepEqual(openedVideos, ["t-done"]);
  });
});

test("useDownloaderUiActions: log filtering, dedup, cap, type inference, clear, and tab switch", async () => {
  await withMockWindow(async () => {
    const persistedLogs: string[] = [];
    mockIPC((cmd, args) => {
      if (cmd === "append_daily_log") {
        persistedLogs.push((args as { line: string }).line);
      }
      return null;
    });

    const currentTab = ref<ViewTab>("search");
    const logs = ref<LogEntry[]>([]);
    const logPrintingEnabled = ref(true);
    const progressSection = ref<ProgressSection>("downloading");
    const contextMenu = ref<ContextMenuState>({ visible: true, x: 10, y: 20, taskId: "t1" });
    const parseTasks = ref<ParseTaskItem[]>([
      { sessionId: "p1", url: "https://www.bilibili.com/video/BV1x", progress: 10, message: "解析中", status: "running" }
    ]);

    const ui = useDownloaderUiActions({
      currentTab,
      logs,
      logPrintingEnabled,
      progressSection,
      contextMenu,
      parseTasks
    });

    ui.appendLog("   ");
    ui.appendLog("????");
    assert.equal(logs.value.length, 0);

    ui.appendLog("Cookie 导入成功");
    ui.appendLog("Cookie 导入成功"); // consecutive duplicate dropped
    ui.appendLog("开始下载任务 1");
    ui.appendLog("已删除 31 个本地文件并清空记录");
    ui.appendLog("B站音视频 这款浏览器把工作区分明白了 ✅ 下载成功");
    assert.equal(logs.value.length, 4);
    assert.equal(logs.value[0].type, "download");
    assert.equal(logs.value[1].type, "operation");
    assert.equal(logs.value[2].type, "download");
    assert.equal(logs.value[3].type, "operation");

    logPrintingEnabled.value = false;
    ui.appendLog("should be ignored");
    assert.equal(logs.value.length, 4);

    logPrintingEnabled.value = true;
    for (let i = 0; i < MAX_LOG_LINES + 5; i += 1) {
      ui.appendLog(`下载进度条目 ${i}`);
    }
    assert.equal(logs.value.length, MAX_LOG_LINES);

    ui.clearLogs();
    assert.equal(logs.value.length, 0);

    ui.hideContextMenu();
    assert.equal(contextMenu.value.visible, false);

    ui.switchTab("progress");
    assert.equal(currentTab.value, "progress");
    assert.equal(progressSection.value, "parsing");

    parseTasks.value = [];
    ui.switchTab("progress");
    assert.equal(progressSection.value, "downloading");
  });
});
