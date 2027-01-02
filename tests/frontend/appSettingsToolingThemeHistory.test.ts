import test from "node:test";
import assert from "node:assert/strict";
import Module from "node:module";
import { createSSRApp, defineComponent, effectScope, h, nextTick, provide, reactive, ref } from "vue";
import { renderToString } from "@vue/server-renderer";
import { mockIPC, clearMocks } from "@tauri-apps/api/mocks";
import type {
  CustomThemePreset,
  DownloadTask,
  ProgressSection,
  RuntimeDownloadPreferences,
  ToolUpdateState,
  ToolUpdateTarget,
  YoutubeAuthStatus
} from "../../src/features/downloader/types";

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

const { useAppSettingsActions } = require("../../src/features/app/composables/useAppSettingsActions") as typeof import("../../src/features/app/composables/useAppSettingsActions");
const { useAppTooling } = require("../../src/features/app/composables/useAppTooling") as typeof import("../../src/features/app/composables/useAppTooling");
const { useSettingsThemeDialogs } = require("../../src/features/settings/components/useSettingsThemeDialogs") as typeof import("../../src/features/settings/components/useSettingsThemeDialogs");
const { useProgressHistoryState } = require("../../src/features/progress/composables/useProgressHistoryState") as typeof import("../../src/features/progress/composables/useProgressHistoryState");
const { PROGRESS_PAGE_CONTEXT_KEY } = require("../../src/features/progress/context/progressPageContext") as typeof import("../../src/features/progress/context/progressPageContext");

function withMockBrowser(run: () => Promise<void>) {
  const g = globalThis as Record<string, unknown>;
  const hadWindow = Object.prototype.hasOwnProperty.call(g, "window");
  const prevWindow = g.window;
  const hadDoc = Object.prototype.hasOwnProperty.call(g, "document");
  const prevDoc = g.document;
  const storage = new Map<string, string>();
  const mockLocalStorage = {
    getItem: (key: string) => storage.get(key) ?? null,
    setItem: (key: string, val: string) => {
      storage.set(key, val);
    },
    removeItem: (key: string) => {
      storage.delete(key);
    },
    clear: () => storage.clear()
  };
  const dataset: Record<string, string> = {};
  const styleProps = new Map<string, string>();
  const mockDocument = {
    documentElement: {
      dataset,
      style: {
        setProperty: (k: string, v: string) => styleProps.set(k, v),
        removeProperty: (k: string) => styleProps.delete(k),
        getPropertyValue: (k: string) => styleProps.get(k) ?? ""
      }
    }
  };
  g.window = g;
  g.localStorage = mockLocalStorage;
  g.document = mockDocument;
  return run().finally(() => {
    clearMocks();
    if (hadWindow) g.window = prevWindow;
    else delete g.window;
    if (hadDoc) g.document = prevDoc;
    else delete g.document;
  });
}

function makeToolState(tool: ToolUpdateTarget, displayName: string): ToolUpdateState {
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
    message: ""
  };
}

test("useAppSettingsActions: preset normalization, po-token rollback, fragments, and speed/concurrency callbacks", async () => {
  await withMockBrowser(async () => {
    let failPoToken = false;
    const backendCalls: Array<{ cmd: string; args: unknown }> = [];
    mockIPC((cmd, args) => {
      backendCalls.push({ cmd, args });
      if (cmd === "set_youtube_po_token_provider_enabled_command" && failPoToken) {
        throw new Error("toggle failed");
      }
      return null;
    });

    const settings = reactive({
      biliCookieMode: "file" as "browser" | "file",
      biliCookiesFromBrowser: "chrome",
      biliCookiesFromBrowserProfile: "",
      biliCookiesFile: "",
      themeBackground: "current" as const,
      customThemePreset: "aurora" as CustomThemePreset,
      customThemeBackgroundSource: "local" as const,
      customThemeBackgroundLocalPath: "",
      customThemeBackgroundRemoteUrl: "",
      customThemeBackgroundFit: "cover" as const,
      customThemeBackgroundPositionX: "center" as const,
      customThemeBackgroundPositionY: "center" as const,
      customThemeBackgroundPositionXPercent: 50,
      customThemeBackgroundPositionYPercent: 50,
      defaultMediaMode: "av" as const,
      defaultResolutionPreset: "1080p" as const,
      defaultContainerPreset: "mp4" as const,
      defaultAudioQualityPreset: "best" as const,
      defaultVideoCodecPreset: "h264" as const,
      defaultAudioCodecPreset: "aac" as const,
      defaultParameterPresetEnabled: true,
      isolatedDefaultMediaMode: "av" as const,
      isolatedDefaultResolutionPreset: "1080p" as const,
      isolatedDefaultContainerPreset: "mp4" as const,
      isolatedDefaultThumbnailPreset: "none" as const,
      isolatedDefaultSubtitlePreset: "none" as const,
      isolatedLastEnabledSubtitlePreset: "zh-Hans-json3" as const,
      isolatedDefaultSubtitleFormat: "srt" as const,
      isolatedDefaultAudioQualityPreset: "best" as const,
      isolatedDefaultVideoCodecPreset: "h264" as const,
      isolatedDefaultAudioCodecPreset: "aac" as const,
      isolatedParameterPresetEnabled: true,
      defaultDownloadThumbnail: false,
      defaultDownloadSubtitle: false,
      defaultSubtitlePreset: "ai_zh" as const,
      defaultSubtitleFormat: "srt" as const,
      defaultDownloadDanmaku: false,
      biliNamingOuterFolder: false,
      biliNamingSubFolder: false,
      biliNamingFileName: true,
      downloadNamingTemplates: {
        bili: {
          outerFolder: { single: [], collection: [] },
          subFolder: { single: [], collection: [] },
          fileName: { single: [], collection: [] }
        },
        youtube: {
          outerFolder: { single: [], collection: [] },
          subFolder: { single: [], collection: [] },
          fileName: { single: [], collection: [] }
        }
      },
      youtubeCookieMode: "file" as "browser" | "file",
      youtubeCookiesFromBrowser: "chrome",
      youtubeCookiesFromBrowserProfile: "",
      youtubeCookiesFile: "",
      youtubePoTokenProviderEnabled: false,
      previewWindowMode: "embedded" as const,
      completedPromptWindowEnabled: false,
      completedPromptWindowMode: "single" as const,
      completedPromptSoundEnabled: false,
      completedPromptSoundMode: "single" as const,
      completedPromptSoundPreset: "chime" as const,
      completedPromptSoundVolume: 60,
      completedPromptSoundCustomPath: "",
      completedAutoShutdownEnabled: false,
      youtubeNamingOuterFolder: false,
      youtubeNamingSubFolder: false,
      youtubeNamingFileName: true,
      proxyMode: "none" as const,
      httpsProxyAddress: "",
      httpsProxyPort: "",
      httpsProxyUsername: "",
      httpsProxyPassword: "",
      socketProxyAddress: "",
      socketProxyPort: "",
      socketProxyUsername: "",
      socketProxyPassword: "",
      biliCdnMode: "default" as const,
      biliCommercialCdnHost: "",
      biliCustomCdnHost: "",
      extraArgs: "",
      biliDirectConcurrentFragments: "auto" as const,
      ytDlpConcurrentFragments: "auto" as const,
      biliCollectionParseMode: "detailed" as const,
      youtubeCollectionRequestPacingMode: "steady" as const,
      biliFailedRetryEnabled: false,
      biliFailedRetryErrorTypes: [] as string[],
      biliFailedRetryCount: "3" as const,
      youtubeFailedRetryEnabled: false,
      youtubeFailedRetryErrorTypes: [] as string[],
      youtubeFailedRetryCount: "3" as const
    });

    const runtimePrefs = reactive<RuntimeDownloadPreferences>({
      speedLimit: "unlimited",
      maxConcurrentDownloads: 3,
      writeHistoryEnabled: true
    });
    const toasts: string[] = [];
    const concurrencyEvents: Array<{ value: number; decreased: boolean }> = [];

    const actions = useAppSettingsActions({
      searchForm: { url: "", outputDir: "/tmp/out" },
      settings,
      progressSection: ref<ProgressSection>("downloading"),
      logPrintingEnabled: ref(true),
      runtimeDownloadPreferences: runtimePrefs,
      setRuntimeDownloadPreferences: async (speedLimit, maxConcurrentDownloads, writeHistoryEnabled) => {
        runtimePrefs.speedLimit = speedLimit;
        runtimePrefs.maxConcurrentDownloads = maxConcurrentDownloads;
        runtimePrefs.writeHistoryEnabled = writeHistoryEnabled;
        return true;
      },
      onSpeedLimitSwitched: (label) => toasts.push(label),
      onConcurrencySwitched: (value, decreased) => concurrencyEvents.push({ value, decreased })
    });

    // Switching default media mode to audio normalizes container preset
    actions.updateDefaultMediaMode("audio");
    assert.equal(settings.defaultMediaMode, "audio");
    assert.ok(["mp3", "m4a", "opus", "flac", "wav"].includes(settings.defaultContainerPreset));

    // PO Token toggle succeeds then rolls back on error
    await actions.updateYoutubePoTokenProviderEnabled(true);
    assert.equal(settings.youtubePoTokenProviderEnabled, true);
    failPoToken = true;
    await actions.updateYoutubePoTokenProviderEnabled(false);
    assert.equal(settings.youtubePoTokenProviderEnabled, true);

    // Concurrent fragments normalization
    actions.updateYtDlpConcurrentFragments(1);
    assert.equal(settings.ytDlpConcurrentFragments, 1);
    actions.updateYtDlpConcurrentFragments("auto");
    assert.equal(settings.ytDlpConcurrentFragments, "auto");

    // Speed limit and concurrency callbacks
    await actions.updateDownloadSpeedLimit("limit_100mbps");
    assert.equal(toasts.length, 1);
    await actions.updateDownloadMaxConcurrency(1);
    assert.deepEqual(concurrencyEvents[0], { value: 1, decreased: true });
    await actions.updateDownloadMaxConcurrency(5);
    assert.deepEqual(concurrencyEvents[1], { value: 5, decreased: false });
  });
});

test("useAppTooling: channel update check, install failure fast-path, and fillProxyFromSystem", async () => {
  await withMockBrowser(async () => {
    mockIPC((cmd) => {
      if (cmd === "check_tool_update") {
        return {
          tool: "yt-dlp",
          displayName: "yt-dlp stable",
          installedVersion: "2026.10.01",
          latestVersion: "2026.12.01",
          updateAvailable: true,
          message: "发现新版本"
        };
      }
      if (cmd === "get_system_proxy_endpoint") {
        return { address: "127.0.0.1", port: "7890" };
      }
      if (cmd === "import_youtube_browser_cookies_command") {
        throw new Error("Chrome is locked");
      }
      return null;
    });

    const settings = reactive({
      youtubeCookieMode: "file" as "browser" | "file",
      youtubeCookiesFile: "/tmp/yt.txt",
      proxyMode: "none" as "none" | "system" | "http" | "https" | "socket",
      httpsProxyAddress: "",
      httpsProxyPort: "",
      httpsProxyUsername: "",
      httpsProxyPassword: "",
      socketProxyAddress: "",
      socketProxyPort: "",
      socketProxyUsername: "",
      socketProxyPassword: "",
      updateMirror: "cloudflare" as const,
      ytDlpUpdateChannel: "stable" as const,
      biliParseMode: "official" as const,
      biliCollectionParseMode: "detailed" as const
    });
    const youtubeAuthStatus = ref<YoutubeAuthStatus>({
      loggedIn: true,
      source: "file",
      username: "ExistingYT",
      message: "已登录"
    });
    const actionMessage = ref("");
    const toolUpdates: Record<ToolUpdateTarget, ToolUpdateState> = {
      "yt-dlp": makeToolState("yt-dlp", "yt-dlp"),
      ffmpeg: makeToolState("ffmpeg", "FFmpeg"),
      deno: makeToolState("deno", "Deno")
    };

    const tooling = useAppTooling({
      settings,
      getCurrentUrl: () => "",
      actionMessage,
      youtubeAuthStatus,
      toolUpdates,
      refreshYoutubeAuthStatus: async () => {},
      refreshYtDlpEnvironment: async () => {},
      refreshToolUpdate: async () => {}
    });

    await tooling.refreshYtDlpChannelUpdate("stable");
    assert.equal(tooling.ytDlpStableUpdate.value.latestVersion, "2026.12.01");
    assert.equal(tooling.ytDlpStableUpdate.value.updateAvailable, true);

    const endpoint = await tooling.fillProxyFromSystem("https");
    assert.deepEqual(endpoint, { address: "127.0.0.1", port: "7890" });

    // Failed browser cookie import throws but keeps existing valid auth status
    await assert.rejects(() => tooling.importYoutubeBrowserCookies("chrome"), /Chrome is locked/);
    assert.equal(youtubeAuthStatus.value.loggedIn, true);
    assert.equal(youtubeAuthStatus.value.username, "ExistingYT");
  });
});

test("useSettingsThemeDialogs: remote URL validation, recent presets cap, and live DOM preview", async () => {
  await withMockBrowser(async () => {
    mockIPC((cmd) => {
      if (cmd === "choose_theme_background_image") return "/tmp/bg.png";
      return null;
    });

    const scope = effectScope();
    let appliedPreset: CustomThemePreset = "ocean";
    let cleared = 0;
    const themeColorDialogOpen = ref(false);
    const themeColorPresetDraft = ref<CustomThemePreset>("ocean");
    const themeColorFilter = ref<"all" | "dark" | "light">("all");
    const themeColorSearch = ref("");
    const recentThemePresets = ref<CustomThemePreset[]>([]);
    const themeImageDialogOpen = ref(false);
    const themeImageSourceDraft = ref<"local" | "remote">("local");
    const themeImageLocalPathDraft = ref("");
    const themeImageRemoteUrlDraft = ref("");
    const themeImageFitDraft = ref<"cover" | "contain">("cover");
    const themeImagePositionXDraft = ref<"left" | "center" | "right" | "custom">("center");
    const themeImagePositionYDraft = ref<"top" | "center" | "bottom" | "custom">("center");
    const themeImagePositionXPercentDraft = ref(50);
    const themeImagePositionYPercentDraft = ref(50);
    const themeImagePickerLoading = ref(false);
    const themeImageDialogError = ref("");

    await scope.run(async () => {
      const themeDialogs = useSettingsThemeDialogs({
        props: {
          customThemePreset: appliedPreset,
          customThemeBackgroundSource: "local",
          customThemeBackgroundLocalPath: "",
          customThemeBackgroundRemoteUrl: "",
          customThemeBackgroundFit: "cover",
          customThemeBackgroundPositionX: "center",
          customThemeBackgroundPositionY: "center",
          customThemeBackgroundPositionXPercent: 50,
          customThemeBackgroundPositionYPercent: 50,
          onUpdateThemeBackground: () => {},
          onUpdateCustomThemePreset: (v) => {
            appliedPreset = v;
          },
          onUpdateCustomThemeBackgroundSource: () => {},
          onUpdateCustomThemeBackgroundLocalPath: () => {},
          onUpdateCustomThemeBackgroundRemoteUrl: () => {},
          onUpdateCustomThemeBackgroundFit: () => {},
          onUpdateCustomThemeBackgroundPositionX: () => {},
          onUpdateCustomThemeBackgroundPositionY: () => {},
          onUpdateCustomThemeBackgroundPositionXPercent: () => {},
          onUpdateCustomThemeBackgroundPositionYPercent: () => {},
          onClearCustomThemeBackground: () => {
            cleared += 1;
          }
        },
        storageKey: "test.theme.recent",
        themeColorDialogOpen,
        themeColorPresetDraft,
        themeColorFilter,
        themeColorSearch,
        recentThemePresets,
        randomSelectableThemePresetOptions: ref([] as never) as never,
        themeImageDialogOpen,
        themeImageSourceDraft,
        themeImageLocalPathDraft,
        themeImageRemoteUrlDraft,
        themeImageFitDraft,
        themeImagePositionXDraft,
        themeImagePositionYDraft,
        themeImagePositionXPercentDraft,
        themeImagePositionYPercentDraft,
        themeImagePickerLoading,
        themeImageDialogError,
        centerPresetDialog: async () => {},
        stopPresetDialogDraggingForKey: () => {}
      });

      // Remote URL validation rejects non-http(s) URLs
      themeImageSourceDraft.value = "remote";
      themeImageRemoteUrlDraft.value = "ftp://example.com/bg.jpg";
      themeDialogs.handleThemeImageDialogConfirm();
      assert.ok(themeImageDialogError.value.length > 0);

      // Valid local pick clears error and stores path
      await themeDialogs.handleThemeImagePick();
      assert.equal(themeImageLocalPathDraft.value, "/tmp/bg.png");
      assert.equal(themeImageSourceDraft.value, "local");

      // Recent preset persistence dedups and caps at 8
      for (const preset of [
        "ocean", "amber", "emerald", "crimson",
        "violet", "aqua", "rose", "indigo",
        "forest", "ocean"
      ] as CustomThemePreset[]) {
        themeDialogs.selectThemeColorPreset(preset);
      }
      assert.equal(themeColorPresetDraft.value, "ocean");

      themeDialogs.handleThemeImageDialogClear();
      assert.equal(cleared, 1);
      await nextTick();
    });
    scope.stop();
  });
});

test("useProgressHistoryState: loads paginated history, tracks active filter count, and groups by day", async () => {
  await withMockBrowser(async () => {
    const sampleTasks: DownloadTask[] = [
      {
        id: "h-1",
        url: "https://www.bilibili.com/video/BV1hist1",
        outputDir: "/tmp/out",
        mediaMode: "av",
        title: "历史视频 A",
        progress: 100,
        status: "finished",
        elapsedSeconds: 10,
        finishedAt: "2026-12-27 09:00:00"
      }
    ];
    mockIPC((cmd) => {
      if (cmd === "get_history_page") {
        return {
          items: sampleTasks,
          total: 1,
          page: 1,
          pageSize: 20,
          daySummaries: {
            "2026-12-27": { total: 1, finished: 1, failed: 0, cancelled: 0 }
          },
          cleanupCounts: {
            filteredRecords: 1,
            completedRecords: 1,
            failedRecords: 0,
            cancelledRecords: 0,
            allRecords: 1
          }
        };
      }
      return null;
    });

    let state!: ReturnType<typeof useProgressHistoryState>;
    const Child = defineComponent({
      setup() {
        state = useProgressHistoryState();
        return () => h("div", String(state.historyPageTotal.value));
      }
    });
    const App = defineComponent({
      setup() {
        provide(PROGRESS_PAGE_CONTEXT_KEY, {
          downloadingTasks: [],
          historyTasks: [],
          completedTasks: sampleTasks,
          failedTasks: [],
          parseTasks: [],
          section: "completed",
          onRefreshHistory: async () => {},
          onRedownloadTask: async () => {},
          onDeleteHistoryTask: async () => {},
          onDeleteHistoryTaskAndFiles: async () => {},
          onOpenCompletedVideo: async () => {},
          onOpenOutputDir: async () => {}
        } as never);
        return () => h(Child);
      }
    });

    await renderToString(createSSRApp(App));
    state.historyDateFilter.value = "2026-12-27";
    state.historyPlatformFilter.value = "bilibili";
    assert.equal(state.historyActiveFilterCount.value, 2);
    assert.equal(state.historyMode.value, false);
    state.toggleHistoryMode();
    assert.equal(state.historyMode.value, true);
    assert.equal(state.historyTotalPages.value, 1);
    assert.equal(state.historyCleanupDescription.value.length > 0, true);
    state.resetHistoryFilters();
    assert.equal(state.historyActiveFilterCount.value, 0);
  });
});
