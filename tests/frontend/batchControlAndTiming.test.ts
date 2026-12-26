import test from "node:test";
import assert from "node:assert/strict";
import {
  buildDialogPreset,
  buildPreviewRequest,
  normalizeConcurrentFragmentsSetting,
  resolveConcurrentFragments,
  type PreviewFlowDownloadOptionsState,
  type PreviewFlowSettingsState
} from "../../src/features/downloader/composables/previewFlowRequestBuilders";
import {
  computeDisplayedRunningElapsedSeconds,
  resolveFrozenMergeDownloadElapsed,
  resolveMonotonicPausedElapsedSeconds,
  resolveNonRunningDisplayedElapsedSeconds,
  resolveRunningElapsedAnchor,
  type ElapsedTimingTaskLike
} from "../../src/features/downloader/utils/elapsedTiming";

function createSettings(
  overrides: Partial<PreviewFlowSettingsState> = {}
): PreviewFlowSettingsState {
  return {
    biliCookiesFromBrowser: "",
    biliCookiesFromBrowserProfile: "",
    youtubeCookieMode: "file",
    youtubeCookiesFromBrowser: "",
    youtubeCookiesFromBrowserProfile: "",
    youtubeCookiesFile: "",
    youtubePoTokenProviderEnabled: false,
    proxyMode: "none",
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
    extraArgs: "",
    defaultMediaMode: "av",
    defaultResolutionPreset: "1080p",
    defaultContainerPreset: "mp4",
    defaultAudioQualityPreset: "best",
    defaultVideoCodecPreset: "h264",
    defaultAudioCodecPreset: "aac",
    defaultParameterPresetEnabled: true,
    isolatedDefaultMediaMode: "av",
    isolatedDefaultResolutionPreset: "1080p",
    isolatedDefaultContainerPreset: "mp4",
    isolatedDefaultAudioQualityPreset: "best",
    isolatedDefaultVideoCodecPreset: "h264",
    isolatedDefaultAudioCodecPreset: "aac",
    isolatedDefaultThumbnailPreset: "jpg",
    isolatedDefaultSubtitlePreset: "zh-json3",
    isolatedDefaultSubtitleFormat: "srt",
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
    biliDirectConcurrentFragments: "auto",
    ytDlpConcurrentFragments: "auto",
    ...overrides
  };
}

test("batch video/audio requests carry cover, subtitle, danmaku, speed limit, and fragments", () => {
  const downloadOptions: PreviewFlowDownloadOptionsState = {
    downloadCollection: true,
    container: "mp4"
  };

  // Bilibili batch AV with cover + subtitle + danmaku + speed limit
  const biliAvReq = buildPreviewRequest({
    settings: createSettings({
      defaultMediaMode: "av",
      defaultDownloadThumbnail: true,
      defaultDownloadSubtitle: true,
      defaultDownloadDanmaku: true,
      biliDirectConcurrentFragments: 8
    }),
    searchForm: { url: "https://www.bilibili.com/video/BV1xx411c7mD", outputDir: "D:/Out" },
    runtimeDownloadPreferences: { speedLimit: "limit_20mbps" },
    downloadOptions
  });
  assert.equal(biliAvReq.mediaMode, "av");
  assert.equal(biliAvReq.downloadCollection, true);
  assert.equal(biliAvReq.downloadThumbnail, true);
  assert.equal(biliAvReq.downloadSubtitles, true);
  assert.equal(biliAvReq.downloadDanmaku, true);
  assert.equal(biliAvReq.speedLimit, "limit_20mbps");
  assert.equal(biliAvReq.concurrentFragments, 8);

  // YouTube batch audio-only with cover + subtitle (danmaku always false on YouTube)
  const ytAudioReq = buildPreviewRequest({
    settings: createSettings({
      isolatedDefaultMediaMode: "audio",
      isolatedDefaultContainerPreset: "mp3",
      isolatedDefaultThumbnailPreset: "jpg",
      isolatedDefaultSubtitlePreset: "en-auto-vtt",
      isolatedDefaultSubtitleFormat: "vtt",
      ytDlpConcurrentFragments: 4
    }),
    searchForm: { url: "https://www.youtube.com/playlist?list=PL123", outputDir: "D:/Out" },
    runtimeDownloadPreferences: { speedLimit: "unlimited" },
    downloadOptions
  });
  assert.equal(ytAudioReq.mediaMode, "audio");
  assert.equal(ytAudioReq.selectedContainer, "mp3");
  assert.equal(ytAudioReq.downloadThumbnail, true);
  assert.equal(ytAudioReq.downloadSubtitles, true);
  assert.equal(ytAudioReq.downloadDanmaku, false);
  assert.equal(ytAudioReq.speedLimit, undefined);
  assert.equal(ytAudioReq.concurrentFragments, 4);
});

test("switching concurrent fragments normalizes values across Bilibili direct and yt-dlp", () => {
  assert.equal(normalizeConcurrentFragmentsSetting(1), 0);
  assert.equal(normalizeConcurrentFragmentsSetting(0), 0);
  assert.equal(normalizeConcurrentFragmentsSetting(8), 8);
  assert.equal(normalizeConcurrentFragmentsSetting("auto"), "auto");

  const biliUrl = "https://www.bilibili.com/video/BV1xx411c7mD";
  const ytUrl = "https://www.youtube.com/watch?v=abc";

  // Auto mode: Bilibili direct passes undefined (backend decides per stream); yt-dlp defaults to 4 when bytes unknown
  const autoSettings = createSettings({
    biliDirectConcurrentFragments: "auto",
    ytDlpConcurrentFragments: "auto"
  });
  assert.equal(resolveConcurrentFragments(autoSettings, biliUrl, "official"), undefined);
  assert.equal(resolveConcurrentFragments(autoSettings, ytUrl, "official"), 4);

  // Switching Bilibili parse mode to yt-dlp uses ytDlpConcurrentFragments
  const manualSettings = createSettings({
    biliParseMode: "yt-dlp",
    biliDirectConcurrentFragments: 8,
    ytDlpConcurrentFragments: 4
  });
  assert.equal(resolveConcurrentFragments(manualSettings, biliUrl, "yt-dlp"), 4);
  assert.equal(resolveConcurrentFragments(manualSettings, biliUrl, "official"), 8);
  // Bilibili cheese always uses Bilibili direct fragments even in yt-dlp mode
  assert.equal(
    resolveConcurrentFragments(manualSettings, "https://www.bilibili.com/cheese/play/ep12345", "yt-dlp"),
    8
  );
});

test("elapsed timing survives multi pause/resume cycles and merge freeze without dipping or resetting", () => {
  const t0 = 1_700_000_000_000;
  let task: ElapsedTimingTaskLike = {
    status: "running",
    elapsedSeconds: 0,
    startedAt: Math.floor(t0 / 1000),
    elapsedSecondsUpdatedAt: t0,
    downloadElapsedSeconds: undefined,
    videoDownloadElapsedSeconds: undefined,
    downloadedBytes: 1_000_000
  };

  // Run for 12s -> displayed 12s
  const tPause1 = t0 + 12_200;
  assert.equal(computeDisplayedRunningElapsedSeconds(task, tPause1), 12);

  // Pause #1 with slightly stale backend payload (11s) -> stays monotonic at 12s
  const paused1 = resolveMonotonicPausedElapsedSeconds(11, task, tPause1);
  assert.equal(paused1, 12);
  task = {
    ...task,
    status: "paused",
    elapsedSeconds: paused1,
    startedAt: undefined,
    elapsedSecondsUpdatedAt: undefined
  };
  assert.equal(resolveNonRunningDisplayedElapsedSeconds(task), 12);

  // Resume #1 after 60s pause: elapsed must NOT jump by 60s and must NOT reset to 0
  const tResume1 = tPause1 + 60_000;
  const anchor1 = resolveRunningElapsedAnchor({
    incomingElapsed: 12,
    currentElapsed: task.elapsedSeconds,
    currentUpdatedAt: undefined,
    currentStartedAt: Math.floor(tResume1 / 1000),
    nowMs: tResume1
  });
  task = {
    ...task,
    status: "running",
    elapsedSeconds: anchor1.elapsedSeconds,
    elapsedSecondsUpdatedAt: anchor1.elapsedSecondsUpdatedAt,
    startedAt: Math.floor(tResume1 / 1000)
  };
  assert.equal(computeDisplayedRunningElapsedSeconds(task, tResume1), 12);

  // Run another 8s -> displayed 20s, then enter merge stage
  const tMerge = tResume1 + 8_100;
  assert.equal(computeDisplayedRunningElapsedSeconds(task, tMerge), 20);
  const frozen = resolveFrozenMergeDownloadElapsed({
    enteringPostDownloadStage: true,
    alreadyInMergeStage: false,
    existingDownloadElapsed: undefined,
    incomingDownloadElapsed: 20,
    currentTask: task,
    nowMs: tMerge
  });
  assert.equal(frozen, 20);

  // Finish after 5s of merge/post-assets (total elapsed 25s) -> finished card displays frozen 20s
  const finishedTask: ElapsedTimingTaskLike = {
    ...task,
    status: "finished",
    elapsedSeconds: 25,
    downloadElapsedSeconds: frozen
  };
  assert.equal(resolveNonRunningDisplayedElapsedSeconds(finishedTask), 20);
});
