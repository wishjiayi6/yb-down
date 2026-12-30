import test from "node:test";
import assert from "node:assert/strict";
import {
  buildDialogPreset,
  buildPreviewRequest,
  buildCookiesFromBrowserValue,
  shouldShowParseTask,
  shouldRelaxBilibiliYtDlpFilters,
  type PreviewFlowDownloadOptionsState,
  type PreviewFlowRuntimePreferencesState,
  type PreviewFlowSearchFormState,
  type PreviewFlowSettingsState
} from "../../src/features/downloader/composables/previewFlowRequestBuilders";
import {
  buildDialogWindowState,
  dialogPreviewBytesFor,
  dialogPreviewNeedsOptionRefresh
} from "../../src/features/downloader/composables/previewFlowDialogState";
import {
  isBilibiliSpaceSourceUrl,
  isLikelyYoutubeCollectionUrl
} from "../../src/features/downloader/utils/sourceUrls";
import type { DownloadDialogItem } from "../../src/features/downloader/types";

/** 构造预览流程测试使用的默认设置对象。 */
function createSettings(
  overrides: Partial<PreviewFlowSettingsState> = {}
): PreviewFlowSettingsState {
  return {
    biliCookiesFromBrowser: "chrome",
    biliCookiesFromBrowserProfile: "",
    youtubeCookieMode: "file",
    youtubeCookiesFromBrowser: "chrome",
    youtubeCookiesFromBrowserProfile: "",
    youtubeCookiesFile: "C:/cookies/youtube.txt",
    youtubePoTokenProviderEnabled: false,
    proxyMode: "system",
    httpsProxyAddress: "",
    httpsProxyPort: "",
    httpsProxyUsername: "",
    httpsProxyPassword: "",
    socketProxyAddress: "",
    socketProxyPort: "",
    socketProxyUsername: "",
    socketProxyPassword: "",
    biliCdnMode: "default",
    biliCommercialCdnHost: "",
    biliCustomCdnHost: "",
    extraArgs: " --embed-metadata ",
    defaultMediaMode: "av",
    defaultResolutionPreset: "1080p",
    defaultContainerPreset: "mp4",
    defaultAudioQualityPreset: "best",
    defaultVideoCodecPreset: "h264",
    defaultAudioCodecPreset: "aac",
    defaultParameterPresetEnabled: true,
    isolatedDefaultMediaMode: "audio",
    isolatedDefaultResolutionPreset: "highest",
    isolatedDefaultContainerPreset: "mp4",
    isolatedDefaultAudioQualityPreset: "best",
    isolatedDefaultVideoCodecPreset: "av1",
    isolatedDefaultAudioCodecPreset: "aac",
    isolatedDefaultThumbnailPreset: "none",
    isolatedDefaultSubtitlePreset: "en-auto-vtt",
    isolatedDefaultSubtitleFormat: "vtt",
    isolatedParameterPresetEnabled: true,
    defaultDownloadThumbnail: true,
    defaultDownloadSubtitle: true,
    defaultSubtitlePreset: "ai_zh",
    defaultSubtitleFormat: "srt",
    defaultDownloadDanmaku: true,
    biliNamingOuterFolder: true,
    biliNamingSubFolder: true,
    biliNamingFileName: true,
    youtubeNamingOuterFolder: true,
    youtubeNamingSubFolder: true,
    youtubeNamingFileName: true,
    biliParseMode: "official",
    biliCollectionParseMode: "detailed",
    hardwareAccel: "disabled",
    ytDlpConcurrentFragments: 4,
    biliDirectConcurrentFragments: 4,
    ...overrides
  };
}

/** 构造预览流程测试使用的下载对话框对象。 */
function createDialogItem(overrides: Partial<DownloadDialogItem> = {}): DownloadDialogItem {
  return {
    id: "dialog-1",
    previewSessionId: "preview-1",
    collectionSessionId: null,
    sourceUrl: "https://www.youtube.com/watch?v=demo",
    open: true,
    outputDir: "C:/Downloads",
    cookiesFromBrowser: "",
    cookiesFile: "",
    extraArgs: "",
    hardwareAccel: "disabled",
    videoPreview: {
      title: "Demo",
      resolution: "1920x1080",
      container: "mp4",
      thumbnailFormat: "jpg",
      totalBytes: 1000,
      resolutionOptions: [
        { label: "1920x1080", value: "1080p", totalBytes: 1000 },
        { label: "1280x720", value: "720p", totalBytes: 600 }
      ],
      containerOptions: [{ label: "MP4", value: "mp4" }],
      thumbnailOptions: [{ label: "JPG", value: "jpg" }],
      subtitleOptions: [],
      audioQualityOptions: [],
      codecOptions: [],
      audioCodecOptions: [],
      audioTracks: [],
      entries: []
    },
    customTitle: "",
    parsingCollection: false,
    collectionParseError: "",
    collectionEntries: [],
    collectionParsedCount: 0,
    collectionTotalCount: 0,
    selectedCollectionUrls: [],
    collectionSelectAll: true,
    mediaMode: "av",
    downloadCollection: false,
    downloadModeLocked: false,
    resolution: "1080p",
    container: "mp4",
    audioQuality: "",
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
    parseProgress: 100,
    parseMessage: "",
    submitting: false,
    ...overrides
  };
}

test("buildDialogPreset applies isolated YouTube presets", () => {
  const settings = createSettings();
  const downloadOptions: PreviewFlowDownloadOptionsState = {
    downloadCollection: false,
    container: "mkv"
  };

  const preset = buildDialogPreset(
    settings,
    downloadOptions,
    "https://www.youtube.com/watch?v=abc"
  );

  assert.equal(preset.mediaMode, "audio");
  assert.equal(preset.container, "m4a");
  assert.deepEqual(preset.selectedSubtitles, ["en-auto-vtt"]);
  assert.equal(preset.subtitleFormat, "vtt");
});

test("buildPreviewRequest keeps YouTube cookies file and trims extra args", () => {
  const settings = createSettings();
  const searchForm: PreviewFlowSearchFormState = {
    url: "https://www.youtube.com/watch?v=abc",
    outputDir: "D:/Videos"
  };
  const runtimeDownloadPreferences: PreviewFlowRuntimePreferencesState = {
    speedLimit: "limit_20mbps"
  };
  const downloadOptions: PreviewFlowDownloadOptionsState = {
    downloadCollection: true,
    container: "mp4"
  };

  const request = buildPreviewRequest({
    settings,
    searchForm,
    runtimeDownloadPreferences,
    downloadOptions
  });

  assert.equal(request.extraArgs, "--embed-metadata");
  assert.equal(request.cookiesFromBrowser, "");
  assert.equal(request.cookiesFile, "C:/cookies/youtube.txt");
  assert.equal(request.speedLimit, "limit_20mbps");
  assert.equal(request.downloadCollection, true);
});

test("buildCookiesFromBrowserValue returns empty string when browser cookie reading is disabled", () => {
  const settings = createSettings({
    biliCookiesFromBrowser: "edge",
    biliCookiesFromBrowserProfile: "Profile 2"
  });

  assert.equal(
    buildCookiesFromBrowserValue(settings, "https://www.bilibili.com/video/BV1xx411c7mD"),
    ""
  );
});

test("shouldRelaxBilibiliYtDlpFilters only enables on Bilibili yt-dlp mode", () => {
  assert.equal(
    shouldRelaxBilibiliYtDlpFilters(
      createSettings({ biliParseMode: "yt-dlp" }),
      "https://www.bilibili.com/video/BV1xx411c7mD"
    ),
    true
  );
  assert.equal(
    shouldRelaxBilibiliYtDlpFilters(
      createSettings({ biliParseMode: "official" }),
      "https://www.bilibili.com/video/BV1xx411c7mD"
    ),
    false
  );
});

test("shouldShowParseTask keeps Bilibili space URLs visible in official mode", () => {
  const settings = createSettings({ biliParseMode: "official" });

  assert.equal(
    shouldShowParseTask(settings, "https://space.bilibili.com/388272156"),
    true
  );
  assert.equal(
    shouldShowParseTask(settings, "https://www.bilibili.com/video/BV1xx411c7mD"),
    false
  );
});

test("isBilibiliSpaceSourceUrl detects Bilibili space links", () => {
  assert.equal(isBilibiliSpaceSourceUrl("https://space.bilibili.com/388272156"), true);
  assert.equal(
    isBilibiliSpaceSourceUrl("https://www.bilibili.com/video/BV1xx411c7mD"),
    false
  );
});

test("isLikelyYoutubeCollectionUrl detects YouTube channel-style links", () => {
  assert.equal(isLikelyYoutubeCollectionUrl("https://www.youtube.com/@OpenAI"), true);
  assert.equal(isLikelyYoutubeCollectionUrl("https://www.youtube.com/channel/UC123456/videos"), true);
  assert.equal(isLikelyYoutubeCollectionUrl("https://www.youtube.com/user/Google"), true);
  assert.equal(isLikelyYoutubeCollectionUrl("https://www.youtube.com/watch?v=abc123"), false);
});

test("dialog preview helpers prefer selected option bytes when preview resolution is stale", () => {
  const item = createDialogItem({
    videoPreview: {
      title: "Demo",
      resolution: "1280x720",
      container: "mp4",
      thumbnailFormat: "jpg",
      totalBytes: 600,
      resolutionOptions: [
        { label: "1920x1080", value: "1080p", totalBytes: 1000 },
        { label: "1280x720", value: "720p", totalBytes: 600 }
      ],
      containerOptions: [{ label: "MP4", value: "mp4" }],
      thumbnailOptions: [{ label: "JPG", value: "jpg" }],
      subtitleOptions: [],
      audioQualityOptions: [],
      codecOptions: [],
      audioCodecOptions: [],
      audioTracks: [],
      entries: []
    }
  });

  const windowState = buildDialogWindowState(item, "light", "glacier");
  assert.equal(windowState.dialogPreviewResolution, "1920x1080");
  assert.equal(dialogPreviewBytesFor(item), 1000);
});

test("dialog preview refresh detection flags placeholder previews", () => {
  const item = createDialogItem({
    videoPreview: {
      title: "Placeholder",
      resolutionOptions: [],
      containerOptions: [],
      thumbnailOptions: [],
      subtitleOptions: [],
      audioQualityOptions: [],
      codecOptions: [],
      audioCodecOptions: [],
      audioTracks: [],
      entries: []
    }
  });

  assert.equal(dialogPreviewNeedsOptionRefresh(item), true);
});
