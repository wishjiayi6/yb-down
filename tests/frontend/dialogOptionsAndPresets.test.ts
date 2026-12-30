import test from "node:test";
import assert from "node:assert/strict";
import {
  resolveAudioCodecPresetValue,
  resolveAudioQualityPresetValue,
  resolveBiliSubtitlePresetValues,
  resolveConfiguredSubtitleSelection,
  resolveContainerPresetValue,
  resolveDialogOptionValue,
  resolveHighestResolutionValue,
  resolveRequestedDialogOptionValue,
  resolveResolutionPresetValue,
  resolveSubtitlePresetValues,
  resolveThumbnailPresetValue,
  resolveVideoCodecPresetValue
} from "../../src/features/downloader/composables/downloadDialogOptionResolvers";
import {
  collectionEntryKey,
  formatViewCount,
  resolveAccessStatusBadgeClass,
  resolveAccessStatusHintText,
  resolveRestrictedAccessNoticeText
} from "../../src/features/download/components/downloadDialogHelpers";
import {
  buildInitialParseMessage,
  syncDialogOptionsForPreview
} from "../../src/features/downloader/composables/previewFlowDialogOptions";
import {
  buildEffectiveDownloadNamingTemplates,
  buildProxyRequest,
  isHighestResolutionPresetEnabled,
  sanitizeDialogPreset,
  shouldAutoStartBilibiliPreset,
  shouldAutoStartYoutubePreset
} from "../../src/features/downloader/composables/previewFlowRequestBuilders";
import type { DownloadDialogItem, VideoPreview } from "../../src/features/downloader/types";

test("downloadDialogOptionResolvers resolve resolutions, codecs, containers, thumbnails, and subtitles", () => {
  assert.equal(resolveDialogOptionValue("b", [{ value: "a" }, { value: "b" }]), "b");
  assert.equal(resolveDialogOptionValue("missing", [{ value: "a" }]), "a");
  assert.equal(resolveRequestedDialogOptionValue("", [{ value: "a" }], true), "");
  assert.equal(resolveRequestedDialogOptionValue("", [{ value: "a" }], false), "a");

  // Portrait video 1080x1920 should have height 1080 (min dimension)
  const portraitOptions = [
    { label: "1080x1920", value: "v1080" },
    { label: "720x1280", value: "v720" }
  ];
  assert.equal(resolveHighestResolutionValue(portraitOptions), "v1080");
  assert.equal(resolveResolutionPresetValue("1080p", portraitOptions), "v1080");
  // When target is lower than all available, picks lowest available
  assert.equal(resolveResolutionPresetValue("360p", portraitOptions), "v720");

  assert.equal(
    resolveAudioQualityPresetValue("192k", [
      { label: "Hi-Res", value: "30251" },
      { label: "192K", value: "30280" }
    ]),
    "30280"
  );
  assert.equal(resolveAudioQualityPresetValue("best", [{ label: "192K", value: "30280" }]), "");

  assert.equal(
    resolveVideoCodecPresetValue("vp9", [
      { label: "AVC", value: "avc1" },
      { label: "VP9", value: "vp09" }
    ]),
    "vp09"
  );
  assert.equal(
    resolveAudioCodecPresetValue("aac", [{ label: "AAC", value: "mp4a" }]),
    "mp4a"
  );
  assert.equal(resolveContainerPresetValue("mp3", [{ label: "MP4", value: "mp4" }]), "mp3");
  assert.equal(resolveContainerPresetValue("mkv", [{ label: "MKV", value: "mkv" }]), "mkv");
  assert.equal(resolveThumbnailPresetValue("none", [{ label: "JPG", value: "jpg" }]), "");
  assert.equal(resolveThumbnailPresetValue("jpg", [{ label: "JPEG", value: "jpeg" }]), "jpeg");

  const ytSubs = [
    { label: "中文 (json3)", value: "manual:zh-Hans" },
    { label: "English Auto (vtt)", value: "auto:en" }
  ];
  assert.deepEqual(resolveSubtitlePresetValues("en-auto-vtt", ytSubs), ["auto:en"]);
  assert.deepEqual(resolveSubtitlePresetValues("none", ytSubs), []);

  const biliSubs = [
    { label: "AI 中文", value: "auto:zh-CN" },
    { label: "English", value: "manual:en" }
  ];
  assert.deepEqual(resolveBiliSubtitlePresetValues("ai_zh", biliSubs), ["auto:zh-CN"]);

  assert.deepEqual(
    resolveConfiguredSubtitleSelection("https://www.bilibili.com/video/BV1xx", biliSubs, {
      isolatedParameterPresetEnabled: false,
      isolatedDefaultSubtitlePreset: "none",
      defaultParameterPresetEnabled: true,
      defaultDownloadSubtitle: true,
      defaultSubtitlePreset: "ai_zh"
    }),
    ["auto:zh-CN"]
  );
});

test("downloadDialogHelpers format view counts, keys, and access badges", () => {
  assert.equal(formatViewCount(undefined), "-");
  assert.equal(formatViewCount(-1), "-");
  assert.equal(formatViewCount(950), "950");
  assert.equal(formatViewCount(12_500), "1.3万");
  assert.equal(formatViewCount(250_000_000), "2.5亿");

  assert.equal(
    collectionEntryKey({
      title: "Ep 1",
      url: "https://www.bilibili.com/video/BV1",
      favoriteFolderTitle: "收藏夹A",
      collectionKind: "season",
      collectionTitle: "合集1"
    }),
    "收藏夹A::season::合集1::https://www.bilibili.com/video/BV1"
  );

  assert.equal(resolveAccessStatusBadgeClass("试看", false), "task-access-badge-trial");
  assert.equal(
    resolveAccessStatusBadgeClass("会员专享", true),
    "task-access-badge-youtube-member"
  );
  assert.equal(resolveAccessStatusHintText("充电专属", false, true), "已解锁，可下载");
  assert.equal(resolveAccessStatusHintText("充电专属", false, false), "需要充电才能下载视频");
  assert.match(resolveRestrictedAccessNoticeText("会员专享", true), /频道会员/);
  assert.match(resolveRestrictedAccessNoticeText("会员专享", false), /大会员/);
});

test("buildInitialParseMessage covers YouTube and Bilibili single/collection scopes", () => {
  assert.equal(
    buildInitialParseMessage("https://www.youtube.com/watch?v=abc", false),
    "开始解析Youtube单个视频"
  );
  assert.equal(
    buildInitialParseMessage("https://www.youtube.com/@OpenAI", true),
    "开始解析Youtube频道视频"
  );
  assert.equal(
    buildInitialParseMessage("https://www.youtube.com/playlist?list=PL1", true),
    "开始解析Youtube播放列表"
  );
  assert.equal(
    buildInitialParseMessage("https://www.bilibili.com/cheese/play/ep1", true),
    "开始解析B站课题集合视频"
  );
  assert.equal(
    buildInitialParseMessage("https://www.bilibili.com/bangumi/play/ep1", false),
    "开始解析B站番剧单条视频"
  );
  assert.equal(
    buildInitialParseMessage("https://space.bilibili.com/123/lists", true),
    "开始解析B站up空间全部合集和系列"
  );
  assert.equal(
    buildInitialParseMessage("https://space.bilibili.com/123/upload/video", true),
    "开始解析B站up空间全部投稿视频"
  );
  assert.equal(
    buildInitialParseMessage("https://space.bilibili.com/123/favlist", true, undefined, undefined, "created"),
    "开始解析B站TA创建的收藏夹"
  );
});

test("syncDialogOptionsForPreview handles restricted preview and audio track fallback", () => {
  const preview: VideoPreview = {
    title: "Restricted Video",
    accessStatusLabel: "充电专属",
    resolutionOptions: [],
    containerOptions: [{ label: "MP4", value: "mp4" }],
    thumbnailOptions: [{ label: "JPG", value: "jpg" }],
    subtitleOptions: [],
    audioQualityOptions: [],
    codecOptions: [],
    audioCodecOptions: [],
    audioTracks: [
      { id: "en", formatId: "140-en", name: "English", language: "en" },
      { id: "orig", formatId: "140-zh", name: "原声", language: "zh" }
    ],
    entries: []
  };
  const item: DownloadDialogItem = {
    id: "d1",
    previewSessionId: "p1",
    collectionSessionId: null,
    sourceUrl: "https://www.bilibili.com/video/BV1xx",
    open: true,
    outputDir: "D:/Out",
    cookiesFromBrowser: "",
    cookiesFile: "",
    extraArgs: "",
    hardwareAccel: "disabled",
    videoPreview: null,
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
    resolution: "",
    container: "",
    audioQuality: "",
    codec: "",
    audioCodec: "",
    selectedAudioTrackId: "",
    downloadDanmaku: false,
    thumbnailFormat: "__default__",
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
    submitting: false
  };

  const synced = syncDialogOptionsForPreview({
    item,
    preview,
    settings: {
      defaultParameterPresetEnabled: true,
      isolatedParameterPresetEnabled: false,
      defaultResolutionPreset: "1080p",
      isolatedDefaultResolutionPreset: "highest",
      defaultContainerPreset: "mp4",
      isolatedDefaultContainerPreset: "mp4",
      defaultAudioQualityPreset: "best",
      isolatedDefaultAudioQualityPreset: "best",
      defaultVideoCodecPreset: "h264",
      isolatedDefaultVideoCodecPreset: "av1",
      defaultAudioCodecPreset: "aac",
      isolatedDefaultAudioCodecPreset: "aac"
    },
    shouldRelaxOptionalFilters: false,
    prioritizeHighestResolution: false
  });

  // Restricted without formats clears format fields, keeps thumbnail and picks original audio track
  assert.equal(synced.resolution, "");
  assert.equal(synced.container, "");
  assert.equal(synced.thumbnailFormat, "jpg");
  assert.equal(synced.selectedAudioTrackId, "orig");
});

test("previewFlowRequestBuilders helpers: autoStart, proxy, naming templates, sanitizeDialogPreset", () => {
  assert.equal(
    shouldAutoStartBilibiliPreset(
      { defaultParameterPresetEnabled: true },
      { sourceUrl: "https://www.bilibili.com/video/BV1", downloadCollection: false }
    ),
    true
  );
  assert.equal(
    shouldAutoStartBilibiliPreset(
      { defaultParameterPresetEnabled: true },
      { sourceUrl: "https://www.bilibili.com/video/BV1", downloadCollection: true }
    ),
    false
  );
  assert.equal(
    shouldAutoStartYoutubePreset(
      { isolatedParameterPresetEnabled: true },
      { sourceUrl: "https://www.youtube.com/watch?v=1", downloadCollection: false }
    ),
    true
  );

  assert.equal(
    isHighestResolutionPresetEnabled(
      {
        defaultParameterPresetEnabled: true,
        defaultResolutionPreset: "1080p",
        isolatedParameterPresetEnabled: true,
        isolatedDefaultResolutionPreset: "highest"
      },
      "https://www.youtube.com/watch?v=1"
    ),
    true
  );

  const socketProxy = buildProxyRequest({
    proxyMode: "socket",
    httpsProxyAddress: "127.0.0.1",
    httpsProxyPort: "7890",
    httpsProxyUsername: "",
    httpsProxyPassword: "",
    socketProxyAddress: " 127.0.0.1 ",
    socketProxyPort: " 1080 ",
    socketProxyUsername: " user ",
    socketProxyPassword: "secret"
  });
  assert.deepEqual(socketProxy, {
    proxyMode: "socket",
    proxyAddress: "127.0.0.1",
    proxyPort: "1080",
    proxyUsername: "user",
    proxyPassword: "secret"
  });

  const effectiveNaming = buildEffectiveDownloadNamingTemplates(
    {
      biliNamingOuterFolder: false,
      biliNamingSubFolder: true,
      biliNamingFileName: true,
      youtubeNamingOuterFolder: true,
      youtubeNamingSubFolder: false,
      youtubeNamingFileName: true
    },
    {
      bili: {
        outerFolder: { single: ["UP主"], collection: ["合集"] },
        subFolder: { single: ["标题"], collection: ["标题"] },
        fileName: { single: ["标题"], collection: ["序号", "标题"] }
      },
      youtube: {
        outerFolder: { single: ["频道"], collection: ["频道"] },
        subFolder: { single: ["标题"], collection: ["标题"] },
        fileName: { single: ["标题"], collection: ["标题"] }
      },
      autoTruncate: true
    }
  );
  assert.deepEqual(effectiveNaming.bili.outerFolder.single, []);
  assert.deepEqual(effectiveNaming.bili.subFolder.single, ["标题"]);
  assert.deepEqual(effectiveNaming.youtube.subFolder.single, []);
  assert.deepEqual(effectiveNaming.youtube.outerFolder.single, ["频道"]);

  const relaxed = sanitizeDialogPreset(
    { biliParseMode: "yt-dlp" },
    {
      mediaMode: "av",
      resolution: "1080p",
      container: "mp4",
      audioQuality: "192k",
      codec: "avc1",
      audioCodec: "aac",
      downloadDanmaku: false,
      thumbnailFormat: "jpg",
      selectedSubtitles: [],
      subtitleFormat: "srt"
    },
    "https://www.bilibili.com/video/BV1"
  );
  assert.equal(relaxed.container, "");
  assert.equal(relaxed.audioQuality, "");
  assert.equal(relaxed.codec, "");
  assert.equal(relaxed.audioCodec, "");
});
