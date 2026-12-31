import assert from "node:assert/strict";
import Module from "node:module";
import test from "node:test";
import { ref } from "vue";
import { createPreviewFlowDialogActions } from "../../src/features/downloader/composables/previewFlowDialogActions.js";
import { shouldResumeElapsedLocally } from "../../src/features/downloader/composables/taskStoreMetrics.js";
import {
  ensureSubtitleFlagsLoaded,
  getSubtitleFlagUrl,
  resolveSubtitleCountryCode
} from "../../src/features/download/utils/subtitleLanguageFlag.js";
import type { DownloadDialogItem, DownloadTask } from "../../src/features/downloader/types.js";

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

const { useDownloaderTaskStore } = require("../../src/features/downloader/composables/useDownloaderTaskStore") as typeof import("../../src/features/downloader/composables/useDownloaderTaskStore");

function makeDialogItem(overrides: Partial<DownloadDialogItem> = {}): DownloadDialogItem {
  return {
    id: "dlg-clip-sub",
    previewSessionId: "prev-1",
    collectionSessionId: null,
    sourceUrl: "https://www.youtube.com/watch?v=abc12345678",
    open: true,
    outputDir: "C:\\Downloads",
    cookiesFromBrowser: "",
    cookiesFile: "",
    extraArgs: "",
    hardwareAccel: "auto",
    customTitle: "Demo",
    videoPreview: {
      title: "Demo",
      duration: 120,
      isCollection: false,
      resolutionOptions: [],
      containerOptions: [],
      audioQualityOptions: [],
      codecOptions: [],
      audioCodecOptions: [],
      thumbnailOptions: [],
      subtitleOptions: [
        { value: "auto:zh-Hans", label: "zh-Hans 自动字幕" },
        { value: "auto:zh-Hant", label: "zh-Hant 自动字幕" },
        { value: "auto:en", label: "en 自动字幕" }
      ],
      audioTracks: [],
      entries: []
    },
    parseProgress: 100,
    parseMessage: "解析完成",
    parsingCollection: false,
    collectionParsedCount: 0,
    collectionTotalCount: 0,
    collectionParseError: "",
    collectionEntries: [],
    selectedCollectionUrls: [],
    collectionSelectAll: true,
    mediaMode: "av",
    downloadCollection: false,
    downloadModeLocked: true,
    resolution: "1080",
    container: "mp4",
    audioQuality: "",
    codec: "avc",
    audioCodec: "aac",
    selectedAudioTrackId: "",
    downloadDanmaku: false,
    thumbnailFormat: "",
    selectedSubtitles: [],
    subtitleFormat: "srt",
    embedSubtitlesMode: "off",
    clipEnabled: false,
    clipStart: null,
    clipEnd: null,
    clipMode: "fast",
    clipSubtitleDanmakuMode: "clip",
    submitting: false,
    ...overrides
  };
}

test("previewFlowDialogActions handles subtitle select-all, clear-all, and embedSubtitlesMode", () => {
  let item = makeDialogItem();
  const actions = createPreviewFlowDialogActions({
    settings: {
      defaultParameterPresetEnabled: false,
      defaultDownloadSubtitle: false,
      defaultSubtitlePreset: "ai_zh",
      isolatedParameterPresetEnabled: false,
      isolatedDefaultSubtitlePreset: "none"
    },
    updateDialogItem: (_id, updater) => {
      item = updater(item);
    },
    scheduleDialogPreviewEstimateRefresh: () => {},
    scheduleCollectionSelectionPreviewSync: () => {},
    closeDownloadDialog: () => {},
    focusDownloadDialog: () => {},
    startDownloadForDialog: async () => {},
    shouldOpenDetachedPreviewWindow: () => false,
    openDetachedDownloadDialog: async () => {},
    reparseDialogPreview: async () => {}
  });

  // 全选
  actions.handleDownloadDialogWindowAction({
    id: item.id,
    action: "subtitleChange",
    value: "__select_all__"
  });
  assert.deepEqual(item.selectedSubtitles, [
    "auto:zh-Hans",
    "auto:zh-Hant",
    "auto:en"
  ]);

  // 取消单个
  actions.handleDownloadDialogWindowAction({
    id: item.id,
    action: "subtitleChange",
    value: "auto:zh-Hant"
  });
  assert.deepEqual(item.selectedSubtitles, ["auto:zh-Hans", "auto:en"]);

  // 全不选
  actions.handleDownloadDialogWindowAction({
    id: item.id,
    action: "subtitleChange",
    value: ""
  });
  assert.deepEqual(item.selectedSubtitles, []);

  // 合并模式切换与非法值兜底
  actions.handleDownloadDialogWindowAction({
    id: item.id,
    action: "embedSubtitlesModeChange",
    value: "keep"
  });
  assert.equal(item.embedSubtitlesMode, "keep");

  actions.handleDownloadDialogWindowAction({
    id: item.id,
    action: "embedSubtitlesModeChange",
    value: "delete"
  });
  assert.equal(item.embedSubtitlesMode, "delete");

  actions.updateDialogEmbedSubtitlesMode(item.id, "invalid" as unknown as "off");
  assert.equal(item.embedSubtitlesMode, "off");
});

test("clip resume restores elapsed timer and preserves GPU speed (e.g. 12.3x) without wiping downloadElapsedSeconds", () => {
  assert.equal(shouldResumeElapsedLocally("running", "正在继续剪辑..."), true);
  assert.equal(shouldResumeElapsedLocally("paused", "正在继续剪辑..."), false);

  const nowSecs = Math.floor(Date.now() / 1000);
  const initialTask: DownloadTask = {
    id: "clip-task-1",
    url: "https://www.bilibili.com/video/BV1xx411c7mD",
    outputDir: "C:\\Downloads",
    mediaMode: "av",
    title: "Clip Demo",
    status: "paused",
    progress: 45,
    elapsedSeconds: 18,
    downloadElapsedSeconds: 6,
    videoDownloadElapsedSeconds: 5,
    lastMessage: "任务已暂停"
  };

  const activeTasks = ref<DownloadTask[]>([initialTask]);
  const store = useDownloaderTaskStore({
    activeTasks,
    history: ref<DownloadTask[]>([]),
    completedHistory: ref<DownloadTask[]>([]),
    task: ref<DownloadTask | null>(initialTask),
    selectedTaskId: ref<string | null>(initialTask.id),
    searchForm: { outputDir: "C:\\Downloads" },
    appendLog: () => {}
  });

  // 1) 后端解冻 FFmpeg 发出「正在继续剪辑...」
  store.applyProgress({
    id: "clip-task-1",
    status: "running",
    progress: 45,
    elapsedSeconds: 18,
    downloadElapsedSeconds: 6,
    videoDownloadElapsedSeconds: 5,
    message: "正在继续剪辑..."
  });
  const afterResume = activeTasks.value[0];
  assert.equal(afterResume.status, "running");
  assert.ok(
    afterResume.startedAt !== undefined && afterResume.startedAt >= nowSecs - 2,
    "startedAt must be restored immediately on clip resume"
  );
  assert.equal(afterResume.downloadElapsedSeconds, 6);

  // 2) FFmpeg 推送精准剪辑进度与显卡倍速 12.3x
  store.applyProgress({
    id: "clip-task-1",
    status: "running",
    progress: 52.5,
    speed: "12.3x",
    elapsedSeconds: 20,
    downloadElapsedSeconds: 6,
    videoDownloadElapsedSeconds: 5,
    message: "精准剪辑 (NVENC) 52.5%"
  });
  const duringClip = activeTasks.value[0];
  assert.equal(duringClip.speed, "12.3x", "clip encoding speed (12.3x) must be preserved");
  assert.equal(duringClip.eta, undefined, "stale download ETA must be cleared during clip");
  assert.ok((duringClip.elapsedSeconds ?? 0) >= 20, "elapsedSeconds must continue advancing");
  assert.equal(duringClip.downloadElapsedSeconds, 6);
});

test("subtitleLanguageFlag resolves all regional and minor languages and loads SVG data URLs", async () => {
  assert.equal(resolveSubtitleCountryCode("manual:zh-Hans"), "CN");
  assert.equal(resolveSubtitleCountryCode("auto:zh-Hant"), "CN");
  assert.equal(resolveSubtitleCountryCode("ai-zh"), "CN");
  assert.equal(resolveSubtitleCountryCode("auto:en"), "US");
  assert.equal(resolveSubtitleCountryCode("manual:en-GB"), "GB");
  assert.equal(resolveSubtitleCountryCode("manual:es-MX"), "MX");
  assert.equal(resolveSubtitleCountryCode("auto:fr-CA"), "CA");
  assert.equal(resolveSubtitleCountryCode("manual:en-AU"), "AU");
  assert.equal(resolveSubtitleCountryCode("manual:pt-BR"), "BR");
  assert.equal(resolveSubtitleCountryCode("auto:kk"), "KZ");
  assert.equal(resolveSubtitleCountryCode("auto:mn"), "MN");
  assert.equal(resolveSubtitleCountryCode("auto:he"), "IL");
  assert.equal(resolveSubtitleCountryCode("auto:fa"), "IR");
  assert.equal(resolveSubtitleCountryCode("auto:sw"), "KE");
  assert.equal(resolveSubtitleCountryCode("auto:eo"), null);

  await ensureSubtitleFlagsLoaded();
  const cnUrl = getSubtitleFlagUrl("manual:zh-Hans");
  const mxUrl = getSubtitleFlagUrl("manual:es-MX");
  assert.ok(cnUrl && cnUrl.startsWith("data:image/svg+xml;utf8,"));
  assert.ok(mxUrl && mxUrl.startsWith("data:image/svg+xml;utf8,"));
  assert.equal(getSubtitleFlagUrl("auto:eo"), null);
});
