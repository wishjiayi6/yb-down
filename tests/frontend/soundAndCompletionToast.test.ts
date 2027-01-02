import test from "node:test";
import assert from "node:assert/strict";
import { mockIPC, clearMocks } from "@tauri-apps/api/mocks";
import {
  COMPLETION_SOUND_COOLDOWN_MS,
  clearCustomSoundCache,
  playCompletionSound,
  stopCompletionSound
} from "../../src/utils/soundPlayer";
import {
  COMPLETION_TOAST_STORAGE_KEY,
  COMPLETION_TOAST_UPDATE_EVENT,
  COMPLETION_TOAST_WINDOW_LABEL,
  showCompletionToastWindow
} from "../../src/features/app/completionToastWindow";
import {
  getDownloadStats,
  resetDownloadStats,
  setDownloadStatsRecordingEnabled
} from "../../src/shared/tauri/stats";

interface FakeOscillator {
  type: string;
  startedAt: number | null;
  stoppedAt: number | null;
  frequency: {
    setValueAtTime: (val: number, time: number) => void;
    exponentialRampToValueAtTime: (val: number, time: number) => void;
  };
  connect: () => void;
  start: (time?: number) => void;
  stop: (time?: number) => void;
}

function createMockAudioEnvironment() {
  const oscillators: FakeOscillator[] = [];
  let resumeCalls = 0;
  let disconnectCalls = 0;

  const instances: FakeAudioContext[] = [];

  class FakeAudioContext {
    state: AudioContextState = "suspended";
    currentTime = 1.0;
    destination = {};

    constructor() {
      instances.push(this);
    }

    async resume() {
      resumeCalls += 1;
      this.state = "running";
    }

    createGain() {
      return {
        gain: {
          setValueAtTime: () => {},
          linearRampToValueAtTime: () => {},
          exponentialRampToValueAtTime: () => {},
          cancelScheduledValues: () => {},
          setTargetAtTime: () => {}
        },
        connect: () => {},
        disconnect: () => {
          disconnectCalls += 1;
        }
      };
    }

    createOscillator() {
      const osc: FakeOscillator = {
        type: "sine",
        startedAt: null,
        stoppedAt: null,
        frequency: {
          setValueAtTime: () => {},
          exponentialRampToValueAtTime: () => {}
        },
        connect: () => {},
        start(time?: number) {
          osc.startedAt = time ?? 0;
        },
        stop(time?: number) {
          osc.stoppedAt = time ?? 0;
        }
      };
      oscillators.push(osc);
      return osc;
    }
  }

  return {
    FakeAudioContext,
    oscillators,
    closeAll: () => {
      for (const inst of instances) {
        inst.state = "closed";
      }
    },
    getResumeCalls: () => resumeCalls,
    getDisconnectCalls: () => disconnectCalls
  };
}

function withMockBrowserEnv<T>(
  overrides: Record<string, unknown>,
  run: () => Promise<T>
): Promise<T> {
  const g = globalThis as Record<string, unknown>;
  const saved = new Map<string, { existed: boolean; value: unknown }>();
  const keys = ["window", ...Object.keys(overrides)];

  for (const key of new Set(keys)) {
    saved.set(key, {
      existed: Object.prototype.hasOwnProperty.call(g, key),
      value: g[key]
    });
  }

  g.window = g;
  for (const [k, v] of Object.entries(overrides)) {
    g[k] = v;
  }

    return run().finally(() => {
    stopCompletionSound();
    clearCustomSoundCache();
    clearMocks();
    for (const [key, entry] of saved.entries()) {
      if (entry.existed) {
        g[key] = entry.value;
      } else {
        delete g[key];
      }
    }
  });
}

test("soundPlayer: none preset and zero volume skip playback", async () => {
  const env = createMockAudioEnvironment();
  await withMockBrowserEnv({ AudioContext: env.FakeAudioContext }, async () => {
    const noneResult = await playCompletionSound({ preset: "none", volume: 80, force: true });
    assert.equal(noneResult, false);
    assert.equal(env.oscillators.length, 0);

    const mutedResult = await playCompletionSound({ preset: "chime", volume: 0, force: true });
    assert.equal(mutedResult, false);
    assert.equal(env.oscillators.length, 0);

    const negativeResult = await playCompletionSound({ preset: "marimba", volume: -10, force: true });
    assert.equal(negativeResult, false);
  });
});

test("soundPlayer: synthesized presets schedule oscillators, respect cooldown, and support force", async () => {
  const env = createMockAudioEnvironment();
  const realDateNow = Date.now;
  let fakeNow = 100_000;
  Date.now = () => fakeNow;

  try {
    await withMockBrowserEnv({ AudioContext: env.FakeAudioContext }, async () => {
      // First non-forced chime plays and resumes suspended AudioContext
      const first = await playCompletionSound({ preset: "chime", volume: 75 });
      assert.equal(first, true);
      assert.equal(env.getResumeCalls(), 1);
      assert.equal(env.oscillators.length, 4);

      // Immediate second non-forced call is throttled by cooldown
      fakeNow += COMPLETION_SOUND_COOLDOWN_MS - 500;
      const throttled = await playCompletionSound({ preset: "bubble", volume: 75 });
      assert.equal(throttled, false);
      assert.equal(env.oscillators.length, 4);

      // Force bypasses cooldown and plays marimba / bubble / crystal
      const forcedMarimba = await playCompletionSound({ preset: "marimba", volume: 60, force: true });
      assert.equal(forcedMarimba, true);
      assert.equal(env.oscillators.length, 8);

      const forcedBubble = await playCompletionSound({ preset: "bubble", volume: 50, force: true });
      assert.equal(forcedBubble, true);
      assert.equal(env.oscillators.length, 10);

      const forcedCrystal = await playCompletionSound({ preset: "crystal", volume: 120, force: true });
      assert.equal(forcedCrystal, true);
      assert.equal(env.oscillators.length, 16);

      // After cooldown window passes, non-forced call plays again
      fakeNow += COMPLETION_SOUND_COOLDOWN_MS + 100;
      const afterCooldown = await playCompletionSound({ preset: "bubble", volume: Number.NaN });
      assert.equal(afterCooldown, true);
      assert.equal(env.oscillators.length, 18);

      stopCompletionSound();
    });
  } finally {
    env.closeAll();
    Date.now = realDateNow;
  }
});

test("soundPlayer: custom audio caches data URL and falls back to chime on failure", async () => {
  const env = createMockAudioEnvironment();
  let ipcReadCount = 0;
  let shouldFailAudioPlay = false;
  let playedSrcs: string[] = [];

  class FakeAudio {
    src: string;
    volume = 1;
    currentTime = 0;
    private listeners = new Map<string, () => void>();

    constructor(src: string) {
      this.src = src;
    }

    addEventListener(event: string, cb: () => void) {
      this.listeners.set(event, cb);
    }

    pause() {}

    async play() {
      if (shouldFailAudioPlay) {
        throw new Error("decode failed");
      }
      playedSrcs.push(this.src);
    }
  }

  await withMockBrowserEnv(
    { AudioContext: env.FakeAudioContext, Audio: FakeAudio },
    async () => {
      mockIPC((cmd) => {
        if (cmd === "read_audio_file_data_url") {
          ipcReadCount += 1;
          return "data:audio/mp3;base64,SUQz";
        }
        return null;
      });

      const ok1 = await playCompletionSound({
        preset: "custom",
        volume: 80,
        customPath: "/tmp/ding.mp3",
        force: true
      });
      assert.equal(ok1, true);
      assert.equal(ipcReadCount, 1);
      assert.deepEqual(playedSrcs, ["data:audio/mp3;base64,SUQz"]);

      // Second play with same path hits cache
      const ok2 = await playCompletionSound({
        preset: "custom",
        volume: 80,
        customPath: "/tmp/ding.mp3",
        force: true
      });
      assert.equal(ok2, true);
      assert.equal(ipcReadCount, 1);

      // Clearing cache forces fresh IPC read
      clearCustomSoundCache();
      await playCompletionSound({
        preset: "custom",
        volume: 80,
        customPath: "/tmp/ding.mp3",
        force: true
      });
      assert.equal(ipcReadCount, 2);

      // Audio playback failure falls back to synthesized chime
      shouldFailAudioPlay = true;
      const beforeOsc = env.oscillators.length;
      const fallback = await playCompletionSound({
        preset: "custom",
        volume: 80,
        customPath: "/tmp/broken.mp3",
        force: true
      });
      assert.equal(fallback, true);
      assert.equal(env.oscillators.length, beforeOsc + 4);
      env.closeAll();
    }
  );
});

test("stats IPC client: getDownloadStats, setDownloadStatsRecordingEnabled, resetDownloadStats", async () => {
  await withMockBrowserEnv({}, async () => {
    const calls: Array<{ cmd: string; args: unknown }> = [];
    mockIPC((cmd, args) => {
      calls.push({ cmd, args });
      if (cmd === "get_download_stats") {
        return {
          range: "7d",
          platformFilter: "bilibili",
          recordingEnabled: true,
          summary: {
            finishedCount: 5,
            failedCount: 1,
            cancelledCount: 0,
            totalTrafficBytes: 1024,
            totalDurationSeconds: 600,
            totalElapsedSeconds: 60,
            averageSpeedBytesPerSec: 17,
            maxSpeedBytesPerSec: 50,
            successRate: 83.3
          },
          previousSummary: null,
          platformSummaries: {
            bilibili: {
              finishedCount: 5,
              failedCount: 1,
              cancelledCount: 0,
              totalTrafficBytes: 1024,
              totalDurationSeconds: 600,
              totalElapsedSeconds: 60,
              averageSpeedBytesPerSec: 17,
              maxSpeedBytesPerSec: 50,
              successRate: 83.3
            },
            youtube: {
              finishedCount: 0,
              failedCount: 0,
              cancelledCount: 0,
              totalTrafficBytes: 0,
              totalDurationSeconds: 0,
              totalElapsedSeconds: 0,
              averageSpeedBytesPerSec: 0,
              maxSpeedBytesPerSec: 0,
              successRate: 0
            }
          },
          trend: [],
          platforms: [],
          contentTypes: [],
          resolutions: [],
          mediaModes: []
        };
      }
      if (cmd === "set_download_stats_recording_enabled") {
        return (args as { enabled: boolean }).enabled;
      }
      if (cmd === "reset_download_stats") {
        return 12;
      }
      return null;
    });

    const statsDefault = await getDownloadStats();
    assert.equal(statsDefault.recordingEnabled, true);
    assert.deepEqual(calls[0], {
      cmd: "get_download_stats",
      args: { request: { range: "today" } }
    });

    await getDownloadStats("7d", "bilibili");
    assert.deepEqual(calls[1], {
      cmd: "get_download_stats",
      args: { request: { range: "7d", platform: "bilibili" } }
    });

    const rec = await setDownloadStatsRecordingEnabled(false);
    assert.equal(rec, false);
    assert.deepEqual(calls[2], {
      cmd: "set_download_stats_recording_enabled",
      args: { enabled: false }
    });

    const deleted = await resetDownloadStats();
    assert.equal(deleted, 12);
    assert.equal(calls[3].cmd, "reset_download_stats");
  });
});

test("completionToastWindow: persists payload to localStorage and emits update when window already exists", async () => {
  const storage = new Map<string, string>();
  const mockLocalStorage = {
    getItem: (k: string) => storage.get(k) ?? null,
    setItem: (k: string, v: string) => storage.set(k, v),
    removeItem: (k: string) => storage.delete(k)
  };
  const mockDocument = {
    documentElement: {
      dataset: { themeBackground: "light" }
    }
  };
  const mockGetComputedStyle = () => ({
    colorScheme: "light",
    getPropertyValue: (name: string) => (name === "--panel-card-bg" ? "#ffffff" : "")
  });

  await withMockBrowserEnv(
    {
      localStorage: mockLocalStorage,
      document: mockDocument,
      getComputedStyle: mockGetComputedStyle,
      __TAURI_INTERNALS__: {
        metadata: {
          currentWindow: { label: "main" },
          currentWebview: { label: "main", windowLabel: "main" }
        }
      }
    },
    async () => {
      const ipcCalls: Array<{ cmd: string; args: unknown }> = [];
      mockIPC((cmd, args) => {
        ipcCalls.push({ cmd, args });
        if (cmd === "plugin:webview|get_all_webviews") {
          return [{ label: COMPLETION_TOAST_WINDOW_LABEL, windowLabel: COMPLETION_TOAST_WINDOW_LABEL }];
        }
        if (cmd === "plugin:window|get_all_windows") {
          return [COMPLETION_TOAST_WINDOW_LABEL];
        }
        return null;
      });

      await showCompletionToastWindow({
        kind: "single",
        heading: "下载完成",
        fileName: "demo.mp4",
        detailLine: "1080P · 50MB",
        outputDir: "/tmp/out"
      });

      const raw = storage.get(COMPLETION_TOAST_STORAGE_KEY);
      assert.ok(raw, "payload should be persisted in localStorage");
      const parsed = JSON.parse(raw);
      assert.equal(parsed.kind, "single");
      assert.equal(parsed.heading, "下载完成");
      assert.equal(parsed.fileName, "demo.mp4");
      assert.equal(parsed.themeMode, "light");
      assert.equal(parsed.themeTokens.cardBg, "#ffffff");

      const emitCall = ipcCalls.find((c) => c.cmd === "plugin:event|emit_to");
      assert.ok(emitCall, "should emit update event to existing toast window");
      const emitArgs = emitCall.args as { target: { label: string }; event: string };
      assert.equal(emitArgs.target.label, COMPLETION_TOAST_WINDOW_LABEL);
      assert.equal(emitArgs.event, COMPLETION_TOAST_UPDATE_EVENT);
    }
  );
});

test("completionToastWindow: concurrent calls deduplicate window creation and produce strictly monotonic IDs", async () => {
  const storage = new Map<string, string>();
  const mockLocalStorage = {
    getItem: (k: string) => storage.get(k) ?? null,
    setItem: (k: string, v: string) => storage.set(k, v),
    removeItem: (k: string) => storage.delete(k)
  };
  const mockDocument = {
    documentElement: {
      dataset: { themeBackground: "dark" }
    }
  };
  const mockGetComputedStyle = () => ({
    colorScheme: "dark",
    getPropertyValue: () => ""
  });

  await withMockBrowserEnv(
    {
      localStorage: mockLocalStorage,
      document: mockDocument,
      getComputedStyle: mockGetComputedStyle,
      __TAURI_INTERNALS__: {
        metadata: {
          currentWindow: { label: "main" },
          currentWebview: { label: "main", windowLabel: "main" }
        }
      }
    },
    async () => {
      const createdPayloads: number[] = [];
      let createWindowCount = 0;
      let emitToCount = 0;

      mockIPC((cmd, args) => {
        if (cmd === "plugin:webview|get_all_webviews") {
          return createWindowCount > 0
            ? [{ label: COMPLETION_TOAST_WINDOW_LABEL, windowLabel: COMPLETION_TOAST_WINDOW_LABEL }]
            : [];
        }
        if (cmd === "plugin:window|get_all_windows") {
          return createWindowCount > 0 ? [COMPLETION_TOAST_WINDOW_LABEL] : [];
        }
        if (cmd === "plugin:window|current_monitor" || cmd === "plugin:window|primary_monitor") {
          return {
            name: "Main",
            position: { x: 0, y: 0 },
            size: { width: 1920, height: 1080 },
            workArea: { position: { x: 0, y: 0 }, size: { width: 1920, height: 1040 } },
            scaleFactor: 1
          };
        }
        if (cmd === "plugin:webview|create_webview_window") {
          createWindowCount += 1;
          return null;
        }
        if (cmd === "plugin:event|emit_to") {
          emitToCount += 1;
          const payload = (args as { payload?: { id?: number } })?.payload;
          if (payload?.id) createdPayloads.push(payload.id);
          return null;
        }
        return null;
      });

      const realDateNow = Date.now;
      Date.now = () => 1_700_000_000_000;
      try {
        // Trigger first call (starts async monitor lookup + window creation), then immediately second call
        const p1 = showCompletionToastWindow({
          kind: "single",
          heading: "完成 1",
          fileName: "a.mp4",
          detailLine: "1080P",
          outputDir: "/tmp"
        });
        // Read first persisted ID
        const firstSaved = JSON.parse(storage.get(COMPLETION_TOAST_STORAGE_KEY)!);
        const p2 = showCompletionToastWindow({
          kind: "single",
          heading: "完成 2",
          fileName: "b.mp4",
          detailLine: "1080P",
          outputDir: "/tmp"
        });
        const secondSaved = JSON.parse(storage.get(COMPLETION_TOAST_STORAGE_KEY)!);
        await Promise.all([p1, p2]);

        assert.ok(secondSaved.id > firstSaved.id, "IDs must be strictly increasing within same ms");
        assert.equal(createWindowCount, 1, "only one toast window should be created concurrently");
        assert.ok(emitToCount >= 1, "second concurrent call should emit update to created window");
      } finally {
        Date.now = realDateNow;
      }
    }
  );
});
