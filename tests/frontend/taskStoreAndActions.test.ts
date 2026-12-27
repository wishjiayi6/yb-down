import test from "node:test";
import assert from "node:assert/strict";
import Module from "node:module";
import { computed, ref } from "vue";
import { mockIPC, clearMocks } from "@tauri-apps/api/mocks";
import type { DownloadTask, ProgressPayload, ProgressSection } from "../../src/features/downloader/types";

// Register lightweight CommonJS asset stubs before importing taskStoreHelpers / useDownloaderTaskStore.
const nodeModule = Module as unknown as {
  _load: (request: string, parent: unknown, isMain: boolean) => unknown;
};
const originalLoad = nodeModule._load;
nodeModule._load = function patchedLoad(request: string, parent: unknown, isMain: boolean) {
  if (/\.(png|svg|ico)$/i.test(request)) {
    return "mock-asset";
  }
  return originalLoad.call(this, request, parent, isMain);
};

const {
  downloadTaskPlatformIcon,
  buildDownloadResultLog,
  buildRetryProgressLog
} = require("../../src/features/downloader/composables/taskStoreHelpers") as typeof import("../../src/features/downloader/composables/taskStoreHelpers");

const { useDownloaderTaskStore } = require("../../src/features/downloader/composables/useDownloaderTaskStore") as typeof import("../../src/features/downloader/composables/useDownloaderTaskStore");
const { useDownloaderTaskActions } = require("../../src/features/downloader/composables/useDownloaderTaskActions") as typeof import("../../src/features/downloader/composables/useDownloaderTaskActions");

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

function makeTask(overrides: Partial<DownloadTask> = {}): DownloadTask {
  return {
    id: "task-1",
    url: "https://www.bilibili.com/video/BV1xx411c7mD",
    outputDir: "/tmp/out",
    mediaMode: "av",
    title: "测试视频",
    progress: 0,
    status: "running",
    elapsedSeconds: 0,
    ...overrides
  };
}

function createTaskStoreHarness() {
  const task = ref<DownloadTask | null>(null);
  const activeTasks = ref<DownloadTask[]>([]);
  const history = ref<DownloadTask[]>([]);
  const completedHistory = ref<DownloadTask[]>([]);
  const selectedTaskId = ref<string | null>(null);
  const searchForm = { outputDir: "/tmp/out" };
  const logs: Array<{ line: string; rawLine?: string; iconSrc?: string }> = [];
  const store = useDownloaderTaskStore({
    task,
    activeTasks,
    history,
    completedHistory,
    selectedTaskId,
    searchForm,
    appendLog: (line, opts) => logs.push({ line, rawLine: opts?.rawLine, iconSrc: opts?.iconSrc })
  });
  return { store, task, activeTasks, history, completedHistory, selectedTaskId, logs };
}

test("taskStoreHelpers: platform icon, result logs, and retry log formatting", () => {
  const ytIcon = downloadTaskPlatformIcon({ url: "https://www.youtube.com/watch?v=dQw4w9WgXcQ" });
  const biliIcon = downloadTaskPlatformIcon({ url: "https://www.bilibili.com/video/BV1xx411c7mD" });
  const unknownIcon = downloadTaskPlatformIcon({ url: "https://example.com/v/1" });
  assert.equal(ytIcon?.alt, "YouTube logo");
  assert.equal(biliIcon?.alt, "B站 logo");
  assert.equal(unknownIcon, null);

  const okLog = buildDownloadResultLog(makeTask(), "finished");
  assert.ok(okLog.display.includes("下载成功"));
  assert.equal(okLog.raw, "B站音视频-测试视频下载成功");
  assert.equal(okLog.iconAlt, "B站 logo");

  const failWithDetail = buildDownloadResultLog(
    makeTask({ lastErrorMessage: "HTTP 403 Forbidden" }),
    "failed"
  );
  assert.ok(failWithDetail.display.includes("下载失败 - HTTP 403 Forbidden"));
  assert.equal(failWithDetail.raw, "B站音视频-测试视频下载失败-HTTP 403 Forbidden");

  const failNoDetail = buildDownloadResultLog(
    makeTask({ lastErrorMessage: "", lastMessage: "" }),
    "failed"
  );
  assert.ok(failNoDetail.display.includes("下载失败"));
  assert.ok(!failNoDetail.display.includes(" - "));

  const retryLog = buildRetryProgressLog(makeTask(), "正在重试（1/3）");
  assert.equal(retryLog.raw, "B站音视频-测试视频正在重试（1/3）");
  assert.ok(retryLog.display.includes("正在重试（1/3）"));
});

test("useDownloaderTaskStore: applyProgress lifecycle, deleted guard, terminal state, and completed helpers", async () => {
  await withMockWindow(async () => {
    mockIPC((cmd) => {
      if (cmd === "get_active_downloads") return [];
      if (cmd === "get_history") return [];
      if (cmd === "get_completed_history") return [];
      return null;
    });

    const h = createTaskStoreHarness();

    // Create new task on first running progress event
    h.store.applyProgress({
      id: "t-life",
      url: "https://www.bilibili.com/video/BV1life",
      title: "Lifecycle Video",
      progress: 25,
      speed: "10.0MiB/s",
      status: "running",
      message: "正在下载",
      elapsedSeconds: 5,
      downloadElapsedSeconds: 5
    } as ProgressPayload);

    assert.equal(h.activeTasks.value.length, 1);
    assert.equal(h.selectedTaskId.value, "t-life");
    assert.equal(h.task.value?.progress, 25);
    assert.equal(h.task.value?.maxSpeed, "10.0MiB/s");

    // Advance progress with higher speed
    h.store.applyProgress({
      id: "t-life",
      progress: 60,
      speed: "20.0MiB/s",
      status: "running",
      message: "正在下载",
      elapsedSeconds: 10,
      downloadElapsedSeconds: 10
    });
    assert.equal(h.activeTasks.value[0].maxSpeed, "20.0MiB/s");
    assert.equal(h.activeTasks.value[0].progress, 60);

    // Finish moves task from activeTasks -> completedHistory and appends success log
    h.store.applyProgress({
      id: "t-life",
      progress: 100,
      status: "finished",
      message: "下载完成",
      elapsedSeconds: 15,
      downloadElapsedSeconds: 12,
      finishedAt: "2026-12-27 10:00:00"
    });
    assert.equal(h.activeTasks.value.length, 0);
    assert.equal(h.completedHistory.value.length, 1);
    assert.equal(h.completedHistory.value[0].id, "t-life");
    assert.ok(h.logs.some((entry) => entry.line.includes("下载成功")));

    // Late running event for finished task is ignored until clearTaskTerminalState
    h.store.applyProgress({
      id: "t-life",
      progress: 90,
      status: "running",
      message: "stale"
    });
    assert.equal(h.activeTasks.value.length, 0);
    assert.equal(h.completedHistory.value.length, 1);

    // Fail task moves to history
    h.store.applyProgress({
      id: "t-fail",
      url: "https://www.youtube.com/watch?v=abc",
      title: "Fail Video",
      progress: 40,
      status: "failed",
      message: "HTTP 429"
    });
    assert.equal(h.history.value.length, 1);
    assert.equal(h.history.value[0].id, "t-fail");
    assert.ok(h.logs.some((entry) => entry.line.includes("下载失败")));

    // Deleted task guard blocks subsequent progress events
    h.store.markDeletedTaskIds(["t-deleted"]);
    h.store.applyProgress({
      id: "t-deleted",
      url: "https://www.bilibili.com/video/BV1del",
      progress: 50,
      status: "running",
      message: "late"
    });
    assert.equal(h.activeTasks.value.some((item) => item.id === "t-deleted"), false);

    // Remove & clear completed tasks
    h.store.removeCompletedTask("t-life");
    assert.equal(h.completedHistory.value.length, 0);

    h.store.clearTaskTerminalState("t-life");
    h.store.applyProgress({
      id: "t-life",
      url: "https://www.bilibili.com/video/BV1life",
      progress: 100,
      status: "finished",
      message: "下载完成"
    });
    assert.equal(h.completedHistory.value.length, 1);
    h.store.clearCompletedTasks();
    assert.equal(h.completedHistory.value.length, 0);

    // Wait for the 300ms terminal-state refresh timers to drain before tearing down window mock
    await new Promise((resolve) => setTimeout(resolve, 750));
  });
});

test("useDownloaderTaskStore: refreshHistory sequence guard ignores stale response", async () => {
  await withMockWindow(async () => {
    let callCount = 0;
    let resolveFirst!: (tasks: DownloadTask[]) => void;

    mockIPC((cmd) => {
      if (cmd === "get_active_downloads") return [];
      if (cmd === "get_completed_history") return [];
      if (cmd === "get_history") {
        callCount += 1;
        if (callCount === 1) {
          return new Promise<DownloadTask[]>((resolve) => {
            resolveFirst = resolve;
          });
        }
        return [makeTask({ id: "newest-task", status: "paused", title: "Newest" })];
      }
      return null;
    });

    const h = createTaskStoreHarness();
    const first = h.store.refreshHistory();
    const second = h.store.refreshHistory();
    await second;
    resolveFirst([makeTask({ id: "stale-task", status: "paused", title: "Stale" })]);
    await first;

    assert.equal(h.history.value.length, 1);
    assert.equal(h.history.value[0].id, "newest-task");
  });
});

test("useDownloaderTaskActions: pause rollback, resume, redownload guard, and batch controls", async () => {
  await withMockWindow(async () => {
    const called: Array<{ cmd: string; args: unknown }> = [];
    let shouldFailPause = true;

    mockIPC((cmd, args) => {
      called.push({ cmd, args });
      if (cmd === "pause_download") {
        if (shouldFailPause) throw new Error("IPC busy");
        return null;
      }
      if (cmd === "resume_download") {
        const id = (args as { id: string }).id;
        return makeTask({ id, status: "running", progress: 40 });
      }
      if (cmd === "start_download") {
        return makeTask({ id: "redownloaded-1", status: "running", progress: 0 });
      }
      if (cmd === "delete_history_task") return null;
      if (cmd === "delete_completed_history") return null;
      if (cmd === "clear_history") return null;
      if (cmd === "cancel_download") return null;
      if (cmd === "cancel_download_and_delete") return 1;
      if (cmd === "get_active_downloads") return [];
      if (cmd === "get_history") return [];
      if (cmd === "get_completed_history") return [];
      return null;
    });

    const activeTasks = ref<DownloadTask[]>([
      makeTask({ id: "run-1", status: "running", progress: 50, elapsedSeconds: 10 }),
      makeTask({ id: "idle-1", status: "idle", progress: 0 })
    ]);
    const history = ref<DownloadTask[]>([
      makeTask({ id: "fail-1", status: "failed", progress: 20, lastErrorMessage: "403" })
    ]);
    const completedHistory = ref<DownloadTask[]>([
      makeTask({ id: "done-1", status: "finished", progress: 100 })
    ]);
    const displayTasks = computed(() => [...activeTasks.value, ...history.value]);
    const completedTasks = computed(() => completedHistory.value);
    const failedTasks = computed(() => history.value.filter((item) => item.status === "failed"));
    const progressSection = ref<ProgressSection>("downloading");
    const task = ref<DownloadTask | null>(activeTasks.value[0]);
    const selectedTaskId = ref<string | null>("run-1");
    const contextMenu = ref<{ visible: boolean; x: number; y: number; taskId: string | null }>({
      visible: false,
      x: 0,
      y: 0,
      taskId: null
    });
    const actionMessage = ref("");
    const logs: string[] = [];
    const deletedIds: string[] = [];
    const clearedTerminal: string[] = [];

    let refreshHistoryCalls = 0;
    const actions = useDownloaderTaskActions({
      displayTasks,
      completedTasks,
      failedTasks,
      activeTasks,
      history,
      completedHistory,
      progressSection,
      task,
      selectedTaskId,
      contextMenu,
      actionMessage,
      appendLog: (line) => logs.push(line),
      refreshHistory: async () => {
        refreshHistoryCalls += 1;
      },
      markDeletedTaskIds: (ids) => deletedIds.push(...ids),
      clearTaskTerminalState: (id) => clearedTerminal.push(id),
      removeCompletedTask: (id) => {
        completedHistory.value = completedHistory.value.filter((item) => item.id !== id);
      },
      clearCompletedTasks: () => {
        completedHistory.value = [];
      },
      hideContextMenu: () => {
        contextMenu.value.visible = false;
      },
      openOutputDir: async () => {}
    });

    // Pause fails -> synchronously rolls back optimistic paused status, reports error, and triggers refreshHistory
    await actions.pauseTask("run-1");
    assert.equal(activeTasks.value.find((item) => item.id === "run-1")?.status, "running");
    assert.ok(actionMessage.value.includes("暂停失败"));
    assert.ok(refreshHistoryCalls >= 1);

    // Pause succeeds -> pauses task
    shouldFailPause = false;
    await actions.pauseTask("run-1");
    assert.equal(activeTasks.value.find((item) => item.id === "run-1")?.status, "paused");

    // pauseAllTasks pauses idle tasks before running tasks
    called.length = 0;
    activeTasks.value = [
      makeTask({ id: "run-2", status: "running", progress: 30 }),
      makeTask({ id: "idle-2", status: "idle", progress: 0 })
    ];
    await actions.pauseAllTasks();
    const pauseOrder = called
      .filter((item) => item.cmd === "pause_download")
      .map((item) => (item.args as { id: string }).id);
    assert.deepEqual(pauseOrder, ["idle-2", "run-2"]);

    // resumeTask clears terminal state and calls resume_download for paused tasks
    activeTasks.value = activeTasks.value.map((item) => (
      item.id === "run-2" ? { ...item, status: "paused" } : item
    ));
    await actions.resumeTask("run-2");
    assert.ok(clearedTerminal.includes("run-2"));
    assert.equal(activeTasks.value.find((item) => item.id === "run-2")?.status, "running");

    // redownloadTask starts download and removes failed source record
    await actions.redownloadTask("fail-1");
    assert.ok(deletedIds.includes("fail-1"));
    assert.equal(history.value.some((item) => item.id === "fail-1"), false);
    assert.equal(activeTasks.value.some((item) => item.id === "redownloaded-1"), true);

    // deleteCompletedRecords invokes backend command and marks completed IDs deleted
    await actions.deleteCompletedRecords();
    assert.ok(called.some((item) => item.cmd === "delete_completed_history"));
    assert.ok(deletedIds.includes("done-1"));

    // deleteAllDownloadingTasks calls cancel_download_and_delete for each downloading task and marks IDs deleted
    called.length = 0;
    const expectedIds = activeTasks.value.map((item) => item.id);
    await actions.deleteAllDownloadingTasks();
    assert.ok(called.some((item) => item.cmd === "cancel_download_and_delete"));
    assert.ok(expectedIds.every((id) => deletedIds.includes(id)));
  });
});

test("useDownloaderTaskStore: refreshHistory preserves progress arriving during in-flight IPC", async () => {
  await withMockWindow(async () => {
    let resolveActive!: (tasks: DownloadTask[]) => void;
    mockIPC((cmd) => {
      if (cmd === "get_active_downloads") {
        return new Promise<DownloadTask[]>((resolve) => {
          resolveActive = resolve;
        });
      }
      if (cmd === "get_history") return [];
      if (cmd === "get_completed_history") return [];
      return null;
    });

    const h = createTaskStoreHarness();
    h.activeTasks.value = [makeTask({ id: "t-race", status: "running", progress: 10, elapsedSeconds: 5 })];
    const refreshPromise = h.store.refreshHistory();

    // Progress arrives while refreshHistory IPC is still in flight
    h.store.applyProgress({
      id: "t-race",
      progress: 80,
      speed: "12.0MiB/s",
      status: "running",
      message: "正在下载",
      elapsedSeconds: 20
    });

    // Backend returns older snapshot
    resolveActive([makeTask({ id: "t-race", status: "running", progress: 15, elapsedSeconds: 6 })]);
    await refreshPromise;

    assert.equal(h.activeTasks.value[0].elapsedSeconds, 20);
    assert.equal(h.activeTasks.value[0].speed, "12.0MiB/s");
    h.store.stopTerminalStateRefresh();
  });
});

test("useDownloaderTaskStore: markDeletedTaskIds prevents completed-task resurrection", async () => {
  await withMockWindow(async () => {
    mockIPC((cmd) => {
      if (cmd === "get_active_downloads") return [];
      if (cmd === "get_history") return [];
      if (cmd === "get_completed_history") {
        return [makeTask({ id: "done-resurrect", status: "finished", progress: 100 })];
      }
      return null;
    });

    const h = createTaskStoreHarness();
    h.store.applyProgress({
      id: "done-resurrect",
      progress: 100,
      status: "finished",
      message: "下载完成"
    });
    assert.equal(h.completedHistory.value.length, 1);

    h.store.markDeletedTaskIds(["done-resurrect"]);
    h.store.clearCompletedTasks();
    await h.store.refreshHistory();

    assert.equal(h.completedHistory.value.some((item) => item.id === "done-resurrect"), false);
    h.store.stopTerminalStateRefresh();
  });
});
