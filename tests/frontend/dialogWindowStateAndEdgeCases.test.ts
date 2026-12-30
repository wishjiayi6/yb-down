import test from "node:test";
import assert from "node:assert/strict";
import {
  buildDialogWindowState,
  dialogPreviewBytesFor,
  dialogPreviewContainer,
  dialogPreviewNeedsOptionRefresh,
  dialogPreviewResolution,
  dialogPreviewThumbnailFormat,
  isDialogPreviewEstimateAlignedWithSelection
} from "../../src/features/downloader/composables/previewFlowDialogState";
import { resolveActiveProxySettings } from "../../src/features/downloader/composables/previewFlowRequestBuilders";
import { createPendingPreview } from "../../src/features/downloader/composables/useDownloaderState";
import { isRetryableToolUpdateError } from "../../src/features/downloader/composables/useDownloaderToolUpdates";
import {
  formatBytes,
  formatDuration,
  formatElapsedDuration,
  normalizeThumbnailUrl
} from "../../src/features/downloader/utils/formatters";
import { HIGHEST_RESOLUTION_OPTION_VALUE } from "../../src/features/downloader/constants";
import type { DownloadDialogItem, VideoPreview } from "../../src/features/downloader/types";

function makePreview(overrides: Partial<VideoPreview> = {}): VideoPreview {
  return {
    title: "Sample Video",
    resolution: "1080p",
    container: "mp4",
    thumbnailFormat: "jpg",
    totalBytes: 120_000_000,
    resolutionOptions: [
      { label: "4K", value: "2160p", totalBytes: 450_000_000 },
      { label: "1080p", value: "1080p", totalBytes: 120_000_000 },
      { label: "720p", value: "720p", totalBytes: 60_000_000 }
    ],
    containerOptions: [
      { label: "MP4", value: "mp4" },
      { label: "MKV", value: "mkv" }
    ],
    thumbnailOptions: [
      { label: "JPG", value: "jpg" },
      { label: "WEBP", value: "webp" }
    ],
    subtitleOptions: [],
    audioQualityOptions: [
      { label: "192K", value: "30280", totalBytes: 8_000_000 },
      { label: "64K", value: "30216", totalBytes: 2_500_000 }
    ],
    codecOptions: [],
    audioCodecOptions: [],
    audioTracks: [],
    isCollection: false,
    entries: [],
    ...overrides
  };
}

function makeDialogItem(overrides: Partial<DownloadDialogItem> = {}): DownloadDialogItem {
  return {
    id: "dlg-1",
    previewSessionId: "sess-1",
    collectionSessionId: null,
    sourceUrl: "https://www.bilibili.com/video/BV1xx411c7mD",
    open: true,
    outputDir: "D:/Downloads",
    cookiesFromBrowser: "",
    cookiesFile: "",
    extraArgs: "",
    hardwareAccel: "disabled",
    videoPreview: makePreview(),
    parseProgress: 100,
    parseMessage: "",
    customTitle: "",
    parsingCollection: false,
    collectionParsedCount: 0,
    collectionTotalCount: 0,
    collectionParseError: "",
    collectionEntries: [],
    selectedCollectionUrls: [],
    collectionSelectAll: false,
    mediaMode: "av",
    downloadCollection: false,
    downloadModeLocked: false,
    resolution: "1080p",
    container: "mp4",
    audioQuality: "30280",
    codec: "",
    audioCodec: "",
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

test("buildDialogWindowState resolves AV, audio-only, and highest-resolution preset states", () => {
  const highestItem = makeDialogItem({ resolution: HIGHEST_RESOLUTION_OPTION_VALUE });
  assert.equal(dialogPreviewResolution(highestItem), "4K");
  assert.equal(isDialogPreviewEstimateAlignedWithSelection(highestItem), false);
  assert.equal(dialogPreviewBytesFor(highestItem), 450_000_000);

  const audioItem = makeDialogItem({
    mediaMode: "audio",
    container: "mp3",
    audioQuality: "30216"
  });
  assert.equal(dialogPreviewResolution(audioItem), "-");
  assert.equal(dialogPreviewContainer(audioItem), "MP3");
  assert.equal(dialogPreviewBytesFor(audioItem), 2_500_000);

  const state = buildDialogWindowState(highestItem, "dark", "aurora");
  assert.equal(state.themeBackground, "dark");
  assert.equal(state.customThemePreset, "aurora");
  assert.equal(state.dialogPreviewResolution, "4K");
  assert.equal(state.dialogPreviewContainer, "MP4");
  assert.equal(state.dialogPreviewThumbnailFormat, "JPG");
  assert.equal(state.dialogPreviewBytes, 450_000_000);
});

test("dialogPreviewNeedsOptionRefresh and createPendingPreview handle placeholder vs populated previews", () => {
  const pending = createPendingPreview("解析中...", false);
  assert.equal(pending.title, "解析中...");
  assert.equal(pending.isCollection, false);
  assert.equal(dialogPreviewNeedsOptionRefresh(makeDialogItem({ videoPreview: pending })), true);

  const populated = createPendingPreview("解析中...", true, makePreview({ title: "Cached Title" }));
  assert.equal(populated.title, "Cached Title");
  assert.equal(populated.isCollection, true);
  assert.equal(dialogPreviewNeedsOptionRefresh(makeDialogItem({ videoPreview: populated })), false);
  assert.equal(dialogPreviewNeedsOptionRefresh(makeDialogItem({ videoPreview: null })), false);
});

test("resolveActiveProxySettings selects correct protocol fields per proxyMode", () => {
  const base = {
    httpsProxyAddress: " 127.0.0.1 ",
    httpsProxyPort: " 7890 ",
    httpsProxyUsername: " alice ",
    httpsProxyPassword: " secret ",
    socketProxyAddress: " 127.0.0.1 ",
    socketProxyPort: " 1080 ",
    socketProxyUsername: " bob ",
    socketProxyPassword: " pw "
  };

  assert.deepEqual(resolveActiveProxySettings({ ...base, proxyMode: "none" }), {
    proxyMode: "none",
    proxyAddress: undefined,
    proxyPort: undefined,
    proxyUsername: undefined,
    proxyPassword: undefined
  });

  assert.deepEqual(resolveActiveProxySettings({ ...base, proxyMode: "system" }), {
    proxyMode: "system",
    proxyAddress: undefined,
    proxyPort: undefined,
    proxyUsername: undefined,
    proxyPassword: undefined
  });

  assert.deepEqual(resolveActiveProxySettings({ ...base, proxyMode: "https" }), {
    proxyMode: "https",
    proxyAddress: "127.0.0.1",
    proxyPort: "7890",
    proxyUsername: "alice",
    proxyPassword: " secret "
  });
  assert.deepEqual(resolveActiveProxySettings({ ...base, proxyMode: "socket" }), {
    proxyMode: "socket",
    proxyAddress: "127.0.0.1",
    proxyPort: "1080",
    proxyUsername: "bob",
    proxyPassword: " pw "
  });
});

test("isRetryableToolUpdateError classifies permanent vs transient errors accurately", () => {
  assert.equal(isRetryableToolUpdateError("代理配置不完整"), false);
  assert.equal(isRetryableToolUpdateError("代理地址无效"), false);
  assert.equal(isRetryableToolUpdateError("文件正在被占用，无法替换"), false);
  assert.equal(isRetryableToolUpdateError("HTTP 404 Not Found"), false);
  assert.equal(isRetryableToolUpdateError("HTTP 403 rate limit exceeded"), false);
  assert.equal(isRetryableToolUpdateError("已更新，但重启服务失败"), false);

  assert.equal(isRetryableToolUpdateError("connection reset by peer"), true);
  assert.equal(isRetryableToolUpdateError("operation timed out"), true);
  assert.equal(isRetryableToolUpdateError("HTTP 502 Bad Gateway"), true);
});

test("formatters handle zero, invalid, and boundary inputs safely", () => {
  assert.equal(formatBytes(undefined), "-");
  assert.equal(formatBytes(0), "-");
  assert.equal(formatBytes(-10), "-");
  assert.equal(formatDuration(undefined), "-");
  assert.equal(formatDuration(0), "00:00");
  assert.equal(formatDuration(3661), "01:01:01");
  assert.equal(formatElapsedDuration(0), "00:00");
  assert.equal(formatElapsedDuration(3661), "61:01");
  assert.equal(normalizeThumbnailUrl("//i0.hdslb.com/bfs/archive/abc.jpg"), "https://i0.hdslb.com/bfs/archive/abc.jpg");
  assert.equal(normalizeThumbnailUrl("http://i0.hdslb.com/bfs/archive/abc.jpg"), "https://i0.hdslb.com/bfs/archive/abc.jpg");
  assert.equal(normalizeThumbnailUrl(""), "");
});
