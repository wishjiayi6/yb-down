import test from "node:test";
import assert from "node:assert/strict";
import { ref } from "vue";
import { createPreviewFlowEventHandlers } from "../../src/features/downloader/composables/previewFlowEventHandlers";
import { createPreviewFlowDialogActions } from "../../src/features/downloader/composables/previewFlowDialogActions";
import { createPendingPreview } from "../../src/features/downloader/composables/useDownloaderState";
import type {
  DownloadDialogItem,
  ParseTaskItem,
  VideoPreview,
  VideoPreviewEntry
} from "../../src/features/downloader/types";

function makePreview(overrides: Partial<VideoPreview> = {}): VideoPreview {
  return {
    title: "示例视频",
    entryTitle: "示例视频",
    duration: 120,
    totalBytes: 1024 * 1024,
    resolutionOptions: [
      { value: "1080", label: "1080P" },
      { value: "720", label: "720P" }
    ],
    containerOptions: [
      { value: "mp4", label: "MP4" },
      { value: "mkv", label: "MKV" },
      { value: "m4a", label: "M4A" },
      { value: "mp3", label: "MP3" }
    ],
    thumbnailOptions: [{ value: "jpg", label: "JPG" }],
    subtitleOptions: [
      { value: "zh-Hans", label: "中文" },
      { value: "en", label: "English" }
    ],
    audioQualityOptions: [{ value: "192k", label: "192kbps" }],
    codecOptions: [{ value: "avc1", label: "H.264" }],
    audioCodecOptions: [{ value: "mp4a", label: "AAC" }],
    audioTracks: [],
    entries: [],
    isCollection: false,
    ...overrides
  };
}

function makeDialog(overrides: Partial<DownloadDialogItem> = {}): DownloadDialogItem {
  return {
    id: "dlg-1",
    previewSessionId: "sess-1",
    collectionSessionId: "col-1",
    sourceUrl: "https://www.bilibili.com/video/BV1xx411c7mD",
    open: false,
    outputDir: "/tmp/out",
    cookiesFromBrowser: "",
    cookiesFile: "",
    extraArgs: "",
    hardwareAccel: "disabled",
    videoPreview: null,
    parseProgress: 0,
    parseMessage: "",
    customTitle: "",
    parsingCollection: true,
    collectionParsedCount: 0,
    collectionTotalCount: 0,
    collectionParseError: "",
    collectionEntries: [],
    selectedCollectionUrls: [],
    collectionSelectAll: false,
    mediaMode: "av",
    downloadCollection: true,
    downloadModeLocked: false,
    resolution: "1080",
    container: "mp4",
    audioQuality: "192k",
    codec: "avc1",
    audioCodec: "mp4a",
    selectedAudioTrackId: "",
    downloadDanmaku: false,
    thumbnailFormat: "jpg",
    selectedSubtitles: [],
    subtitleFormat: "srt",
    embedSubtitlesMode: "off",
    clipEnabled: false,
    clipStart: null,
    clipEnd: null,
    clipMode: "precise",
    clipSubtitleDanmakuMode: "clip",
    submitting: false,
    ...overrides
  };
}

function createEventHarness(initialDialog: DownloadDialogItem) {
  const downloadDialogs = ref<DownloadDialogItem[]>([initialDialog]);
  const actionMessage = ref("");
  const dialogPreviewRefreshVersions = new Map<string, number>();
  const cancelledSessions = new Set<string>();
  const parseTasks: ParseTaskItem[] = [];
  const logs: string[] = [];
  const synced: string[] = [];
  const refreshed: Array<{ id: string; url: string; force?: boolean }> = [];
  const released: string[] = [];
  const ytPrompts: Array<{ url: string; message: string }> = [];
  const openedDialogs: string[] = [];

  const getDialogItem = (id: string) => downloadDialogs.value.find((item) => item.id === id);
  const updateDialogItem = (id: string, updater: (item: DownloadDialogItem) => DownloadDialogItem) => {
    downloadDialogs.value = downloadDialogs.value.map((item) => (item.id === id ? updater(item) : item));
  };

  const handlers = createPreviewFlowEventHandlers({
    downloadDialogs,
    actionMessage,
    dialogPreviewRefreshVersions,
    appendLog: (line) => logs.push(line),
    isPreviewSessionCancelled: (sid) => Boolean(sid && cancelledSessions.has(sid)),
    clearCancelledPreviewSession: (sid) => {
      if (sid) cancelledSessions.delete(sid);
    },
    getDialogItem,
    getDialogByCollectionSessionId: (sid) =>
      downloadDialogs.value.find((item) => item.collectionSessionId === sid),
    updateDialogItem,
    syncDownloadDialog: (id) => synced.push(id),
    syncDialogOptions: (item, preview) => ({ ...item, videoPreview: preview }),
    refreshDialogPreviewEstimateForUrl: async (id, url, force) => {
      refreshed.push({ id, url, force });
    },
    revealCollectionDialogEarly: () => {},
    shouldShowParseTask: () => true,
    updateCollectionParseTask: (sid, builder) => {
      const dlg = downloadDialogs.value.find((item) => item.collectionSessionId === sid);
      if (!dlg) return null;
      const task = builder(dlg);
      parseTasks.push(task);
      return dlg;
    },
    upsertParseTask: (task) => {
      const idx = parseTasks.findIndex((item) => item.sessionId === task.sessionId);
      if (idx >= 0) parseTasks[idx] = task;
      else parseTasks.push(task);
    },
    removeLocalParsePlaceholderByUrl: () => {},
    removeParseTask: (sid) => {
      const idx = parseTasks.findIndex((item) => item.sessionId === sid);
      if (idx >= 0) parseTasks.splice(idx, 1);
    },
    releaseActivePreviewUrl: (sid) => {
      if (sid) released.push(sid);
    },
    maybeOpenDialog: (id) => openedDialogs.push(id),
    shouldOpenDetachedPreviewWindow: () => false,
    openDetachedDownloadDialog: async () => {},
    raiseYoutubeVerificationPrompt: (url, message) => ytPrompts.push({ url, message })
  });

  return {
    handlers,
    downloadDialogs,
    actionMessage,
    dialogPreviewRefreshVersions,
    cancelledSessions,
    parseTasks,
    logs,
    synced,
    refreshed,
    released,
    ytPrompts,
    openedDialogs
  };
}

test("createPreviewFlowEventHandlers: collection entry dedup, done downgrade, and cancel cleanup", () => {
  const entryA: VideoPreviewEntry = {
    url: "https://www.bilibili.com/video/BV1xx411c7mD?p=1",
    title: "P1 Title",
    collectionTitle: "合集A"
  };
  const h = createEventHarness(makeDialog({
    videoPreview: createPendingPreview("合集A", true)
  }));

  h.handlers.onCollectionEntry({
    sessionId: "col-1",
    url: entryA.url,
    entry: entryA
  });
  assert.equal(h.downloadDialogs.value[0].collectionEntries.length, 1);
  assert.equal(h.refreshed.length, 1);

  // Duplicate entry should not increase count
  h.handlers.onCollectionEntry({
    sessionId: "col-1",
    url: entryA.url,
    entry: { ...entryA, title: "P1 Updated" }
  });
  assert.equal(h.downloadDialogs.value[0].collectionEntries.length, 1);
  assert.equal(h.downloadDialogs.value[0].collectionEntries[0].title, "P1 Updated");

  // Single-entry collection done downgrades downloadCollection to false
  h.handlers.onCollectionDone({
    sessionId: "col-1",
    total: 1
  });
  assert.equal(h.downloadDialogs.value[0].downloadCollection, false);

  // Cancelled session event is ignored
  h.cancelledSessions.add("col-1");
  h.handlers.onCollectionEntry({
    sessionId: "col-1",
    url: "https://www.bilibili.com/video/BV1other",
    entry: { url: "https://www.bilibili.com/video/BV1other", title: "Ignored" }
  });
  assert.equal(h.downloadDialogs.value[0].collectionEntries.length, 1);
});

test("createPreviewFlowEventHandlers: preview progress, done customTitle preservation, and YT error prompt", () => {
  const ytUrl = "https://www.youtube.com/watch?v=dQw4w9WgXcQ";
  const h = createEventHarness(
    makeDialog({
      id: "sess-yt",
      previewSessionId: "sess-yt",
      sourceUrl: ytUrl,
      downloadCollection: false,
      customTitle: "我的自定义标题"
    })
  );

  // yt-dlp raw prefix line is filtered/normalized cleanly without throwing
  h.handlers.onPreviewProgress({
    sessionId: "sess-yt",
    url: ytUrl,
    progress: 35,
    message: "[youtube] extracting metadata"
  });
  assert.equal(h.downloadDialogs.value[0].parseProgress, 35);

  h.handlers.onPreviewDone({
    sessionId: "sess-yt",
    url: ytUrl,
    preview: makePreview({ title: "Original YT Title" })
  });
  assert.equal(h.downloadDialogs.value[0].customTitle, "我的自定义标题");
  assert.ok(h.openedDialogs.includes("sess-yt"));

  // YouTube preview error raises verification prompt and cleans up dialog
  h.handlers.onPreviewError({
    sessionId: "sess-yt",
    url: ytUrl,
    message: "Sign in to confirm you're not a bot"
  });
  assert.equal(h.ytPrompts.length, 1);
  assert.equal(h.downloadDialogs.value.length, 0);
  assert.ok(h.released.includes("sess-yt"));
});

test("createPreviewFlowDialogActions: media mode, codecs, thumbnail, subtitle, and collection selection", () => {
  const entry1: VideoPreviewEntry = { url: "https://www.bilibili.com/video/BV1a", title: "A" };
  const entry2: VideoPreviewEntry = { url: "https://www.bilibili.com/video/BV1b", title: "B" };
  const dialogs = ref<DownloadDialogItem[]>([
    makeDialog({
      sourceUrl: "https://www.youtube.com/watch?v=dQw4w9WgXcQ",
      videoPreview: makePreview({ entries: [entry1, entry2], isCollection: true }),
      collectionEntries: [entry1, entry2],
      selectedCollectionUrls: []
    })
  ]);
  const scheduledEstimate: string[] = [];
  const scheduledSync: string[] = [];
  const closed: Array<{ id: string; reason?: string }> = [];
  const started: string[] = [];
  const reparsed: string[] = [];
  const focused: string[] = [];

  const actions = createPreviewFlowDialogActions({
    settings: {
      isolatedParameterPresetEnabled: true,
      isolatedDefaultSubtitlePreset: "zh-Hans-json3",
      defaultParameterPresetEnabled: true,
      defaultDownloadSubtitle: true,
      defaultSubtitlePreset: "ai_zh"
    },
    updateDialogItem: (id, updater) => {
      dialogs.value = dialogs.value.map((item) => (item.id === id ? updater(item) : item));
    },
    scheduleDialogPreviewEstimateRefresh: (id) => scheduledEstimate.push(id),
    scheduleCollectionSelectionPreviewSync: (id) => scheduledSync.push(id),
    closeDownloadDialog: (id, reason) => closed.push({ id, reason }),
    focusDownloadDialog: (id) => focused.push(id),
    shouldOpenDetachedPreviewWindow: () => false,
    openDetachedDownloadDialog: async () => {},
    startDownloadForDialog: async (id) => {
      started.push(id);
    },
    reparseDialogPreview: async (id) => {
      reparsed.push(id);
    }
  });

  // Switch to audio clears video codec and reconciles container
  actions.updateDialogMediaMode("dlg-1", "audio");
  assert.equal(dialogs.value[0].mediaMode, "audio");
  assert.equal(dialogs.value[0].codec, "");
  assert.ok(["m4a", "mp3"].includes(dialogs.value[0].container));

  // Switch to video clears audio quality & audio codec
  actions.updateDialogMediaMode("dlg-1", "video");
  assert.equal(dialogs.value[0].audioQuality, "");
  assert.equal(dialogs.value[0].audioCodec, "");

  // Resolution / container changes clear stale codecs
  actions.updateDialogResolution("dlg-1", "720");
  assert.equal(dialogs.value[0].resolution, "720");
  assert.equal(dialogs.value[0].codec, "");

  actions.updateDialogContainer("dlg-1", "mkv");
  assert.equal(dialogs.value[0].container, "mkv");
  assert.equal(dialogs.value[0].audioCodec, "");

  // Thumbnail toggle on YouTube prefers jpg
  actions.toggleDialogThumbnail("dlg-1", true);
  assert.equal(dialogs.value[0].thumbnailFormat, "jpg");
  actions.toggleDialogThumbnail("dlg-1", false);
  assert.equal(dialogs.value[0].thumbnailFormat, "");

  // Subtitle toggle enables default preset
  actions.toggleDialogSubtitle("dlg-1", true);
  assert.ok(dialogs.value[0].selectedSubtitles.length > 0);
  actions.toggleDialogSubtitle("dlg-1", false);
  assert.equal(dialogs.value[0].selectedSubtitles.length, 0);

  // Collection select all and individual toggle
  actions.updateDialogCollectionSelectAll("dlg-1", true);
  assert.equal(dialogs.value[0].collectionSelectAll, true);
  assert.equal(dialogs.value[0].selectedCollectionUrls.length, 2);

  const allKeys = [...dialogs.value[0].selectedCollectionUrls];
  const firstKey = allKeys[0];
  actions.updateDialogCollectionEntrySelection("dlg-1", false, firstKey);
  assert.equal(dialogs.value[0].collectionSelectAll, false);
  assert.equal(dialogs.value[0].selectedCollectionUrls.length, 1);

  // Batch collection entry selection updates all keys in a single sync call
  const syncCountBeforeBatch = scheduledSync.length;
  actions.updateDialogCollectionEntriesSelection("dlg-1", false, allKeys);
  assert.equal(dialogs.value[0].selectedCollectionUrls.length, 0);
  assert.equal(dialogs.value[0].collectionSelectAll, false);
  assert.equal(scheduledSync.length, syncCountBeforeBatch + 1);
  actions.updateDialogCollectionEntriesSelection("dlg-1", true, allKeys);
  assert.equal(dialogs.value[0].selectedCollectionUrls.length, 2);
  assert.equal(dialogs.value[0].collectionSelectAll, true);
  assert.equal(scheduledSync.length, syncCountBeforeBatch + 2);

  // Window action dispatch (including collectionEntriesChange batch action)
  actions.handleDownloadDialogWindowAction({
    id: "dlg-1",
    action: "collectionEntriesChange",
    checked: false,
    entryKeys: allKeys
  });
  assert.equal(dialogs.value[0].selectedCollectionUrls.length, 0);
  actions.handleDownloadDialogWindowAction({ id: "dlg-1", action: "startDownload" });
  actions.handleDownloadDialogWindowAction({ id: "dlg-1", action: "refreshPreview" });
  actions.handleDownloadDialogWindowAction({ id: "dlg-1", action: "close" });
  assert.deepEqual(started, ["dlg-1"]);
  assert.deepEqual(reparsed, ["dlg-1"]);
  assert.equal(closed.length, 1);
  assert.ok(scheduledEstimate.length >= 4);
  assert.ok(scheduledSync.length >= 3);
});

test("createPreviewFlowEventHandlers: onCollectionDone opens dialog even when early refresh already ran", () => {
  const entry1: VideoPreviewEntry = { url: "https://www.bilibili.com/video/BV1x", title: "Ep1" };
  const h = createEventHarness(
    makeDialog({
      id: "dlg-stranded",
      previewSessionId: "dlg-stranded",
      collectionSessionId: "col-stranded",
      sourceUrl: "https://www.bilibili.com/video/BV1x",
      downloadCollection: true,
      open: false,
      videoPreview: makePreview({
        isCollection: true,
        resolutionOptions: [],
        audioQualityOptions: []
      }),
      collectionEntries: [entry1]
    })
  );
  // Simulate an earlier option refresh version already recorded
  h.dialogPreviewRefreshVersions.set("dlg-stranded", 1);

  h.handlers.onCollectionDone({ sessionId: "col-stranded", total: 1 });
  assert.ok(h.openedDialogs.includes("dlg-stranded"));
  h.handlers.clearAllPendingCollectionEntryBuffers();
});
