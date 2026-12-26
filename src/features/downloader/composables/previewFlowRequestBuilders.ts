import type {
  BiliCdnMode,
  BiliCollectionParseMode,
  BiliParseMode,
  BilibiliFavoriteParseScope,
  BilibiliSpaceParseScope,
  BiliSubtitlePreset,
  ConcurrentFragmentsOption,
  ConcurrentFragmentsSettingOption,
  DefaultAudioCodecPreset,
  DefaultAudioQualityPreset,
  DefaultContainerPreset,
  DefaultResolutionPreset,
  DefaultSubtitlePreset,
  DefaultThumbnailPreset,
  DefaultVideoCodecPreset,
  DownloadNamingTemplates,
  DownloadDialogItem,
  DownloadSpeedLimitOption,
  HardwareAccelMode,
  MediaMode,
  ProxyMode,
  SubtitleFormat,
  YoutubeChannelParseScope,
  YoutubeCollectionRequestPacingMode,
} from "../types";
import { DEFAULT_SUBTITLE_FORMAT } from "../constants";
import {
  isBilibiliFavoriteSourceUrl,
  isBilibiliSourceUrl,
  isBilibiliSpaceSourceUrl,
  isYoutubeSourceUrl
} from "../utils/sourceUrls";

export interface PreviewFlowSearchFormState {
  url: string;
  outputDir: string;
}

export interface PreviewFlowDownloadOptionsState {
  downloadCollection: boolean;
  container: string;
}

export interface PreviewFlowSettingsState {
  biliCookiesFromBrowser: string;
  biliCookiesFromBrowserProfile: string;
  youtubeCookieMode: "browser" | "file";
  youtubeCookiesFromBrowser: string;
  youtubeCookiesFromBrowserProfile: string;
  youtubeCookiesFile: string;
  youtubePoTokenProviderEnabled: boolean;
  youtubeCollectionRequestPacingMode?: YoutubeCollectionRequestPacingMode;
  proxyMode: ProxyMode;
  httpsProxyAddress: string;
  httpsProxyPort: string;
  httpsProxyUsername: string;
  httpsProxyPassword: string;
  socketProxyAddress: string;
  socketProxyPort: string;
  socketProxyUsername: string;
  socketProxyPassword: string;
  biliCdnMode: BiliCdnMode;
  biliCommercialCdnHost: string;
  biliCustomCdnHost: string;
  extraArgs: string;
  defaultMediaMode: MediaMode;
  defaultResolutionPreset: DefaultResolutionPreset;
  defaultContainerPreset: DefaultContainerPreset;
  defaultAudioQualityPreset: DefaultAudioQualityPreset;
  defaultVideoCodecPreset: DefaultVideoCodecPreset;
  defaultAudioCodecPreset: DefaultAudioCodecPreset;
  defaultParameterPresetEnabled: boolean;
  isolatedDefaultMediaMode: MediaMode;
  isolatedDefaultResolutionPreset: DefaultResolutionPreset;
  isolatedDefaultContainerPreset: DefaultContainerPreset;
  isolatedDefaultAudioQualityPreset: DefaultAudioQualityPreset;
  isolatedDefaultVideoCodecPreset: DefaultVideoCodecPreset;
  isolatedDefaultAudioCodecPreset: DefaultAudioCodecPreset;
  isolatedDefaultThumbnailPreset: DefaultThumbnailPreset;
  isolatedDefaultSubtitlePreset: DefaultSubtitlePreset;
  isolatedDefaultSubtitleFormat: SubtitleFormat;
  isolatedParameterPresetEnabled: boolean;
  defaultDownloadThumbnail: boolean;
  defaultDownloadSubtitle: boolean;
  defaultSubtitlePreset: BiliSubtitlePreset;
  defaultSubtitleFormat: SubtitleFormat;
  defaultDownloadDanmaku: boolean;
  biliNamingOuterFolder: boolean;
  biliNamingSubFolder: boolean;
  biliNamingFileName: boolean;
  youtubeNamingOuterFolder: boolean;
  youtubeNamingSubFolder: boolean;
  youtubeNamingFileName: boolean;
  biliParseMode: BiliParseMode;
  biliCollectionParseMode: BiliCollectionParseMode;
  hardwareAccel: HardwareAccelMode;
  biliDirectConcurrentFragments: ConcurrentFragmentsSettingOption;
  ytDlpConcurrentFragments: ConcurrentFragmentsSettingOption;
}

export interface PreviewFlowRuntimePreferencesState {
  speedLimit: DownloadSpeedLimitOption;
}

export interface DialogPreset {
  mediaMode: MediaMode;
  resolution: string;
  container: string;
  audioQuality: string;
  codec: string;
  audioCodec: string;
  downloadDanmaku: boolean;
  thumbnailFormat: string;
  selectedSubtitles: string[];
  subtitleFormat: SubtitleFormat;
}

function normalizeContainerPresetForMediaMode(
  mediaMode: MediaMode,
  preset: DefaultContainerPreset
): DefaultContainerPreset {
  const audioPresets: DefaultContainerPreset[] = ["m4a", "mp3"];
  const videoPresets: DefaultContainerPreset[] = ["mp4", "mkv", "webm"];
  if (mediaMode === "audio") {
    return audioPresets.includes(preset) ? preset : "m4a";
  }
  return videoPresets.includes(preset) ? preset : "mp4";
}

/** 判断是否应对 B 站单视频链接自动应用默认参数预设直接开始下载（合集仍弹选集窗口）。 */
export function shouldAutoStartBilibiliPreset(
  settings: Pick<PreviewFlowSettingsState, "defaultParameterPresetEnabled">,
  item: Pick<DownloadDialogItem, "sourceUrl" | "downloadCollection">
) {
  return !item.downloadCollection && settings.defaultParameterPresetEnabled && isBilibiliSourceUrl(item.sourceUrl);
}

/** 判断是否应对 YouTube 单视频链接自动应用独立参数预设直接开始下载（合集仍弹选集窗口）。 */
export function shouldAutoStartYoutubePreset(
  settings: Pick<PreviewFlowSettingsState, "isolatedParameterPresetEnabled">,
  item: Pick<DownloadDialogItem, "sourceUrl" | "downloadCollection">
) {
  return !item.downloadCollection && settings.isolatedParameterPresetEnabled && isYoutubeSourceUrl(item.sourceUrl);
}

/** 判断当前链接是否启用了最高分辨率预设。 */
export function isHighestResolutionPresetEnabled(
  settings: Pick<
    PreviewFlowSettingsState,
    | "defaultParameterPresetEnabled"
    | "defaultResolutionPreset"
    | "isolatedDefaultResolutionPreset"
    | "isolatedParameterPresetEnabled"
  >,
  url: string
) {
  if (settings.isolatedParameterPresetEnabled && isYoutubeSourceUrl(url)) {
    return settings.isolatedDefaultResolutionPreset === "highest";
  }

  if (settings.defaultParameterPresetEnabled && isBilibiliSourceUrl(url)) {
    return settings.defaultResolutionPreset === "highest";
  }

  return false;
}

/** 判断当前链接是否需要显示解析任务进度。 */
export function shouldShowParseTask(
  settings: Pick<PreviewFlowSettingsState, "biliParseMode">,
  url: string
) {
  if (isBilibiliSpaceSourceUrl(url) && !isBilibiliFavoriteSourceUrl(url)) {
    return true;
  }

  return !(settings.biliParseMode === "official" && isBilibiliSourceUrl(url));
}

/** 规范化额外下载参数字符串。 */
export function buildDownloadArgs(
  extraArgs: string,
  youtubePoTokenProviderEnabled = false,
  url?: string
) {
  const args: string[] = [];
  const normalized = extraArgs.trim();
  if (normalized) {
    args.push(normalized);
  }

  // PO Token provider 插件会由 yt-dlp 自动发现并接入，这里不要再强制把 YouTube
  // 客户端锁成 mweb；否则在 provider 未真正接上的场景下，往往只会解析出 360p。
  if (!youtubePoTokenProviderEnabled || !url || !isYoutubeSourceUrl(url)) {
    return args.join(" ");
  }

  return args.join(" ");
}

/**
 * 构建extraargs。
 */
export function buildExtraArgs(
  extraArgs: string,
  youtubePoTokenProviderEnabled = false,
  url?: string
) {
  return buildDownloadArgs(extraArgs, youtubePoTokenProviderEnabled, url);
}

const MEBIBYTE = 1024 * 1024;

/** 根据文件大小自动推导 yt-dlp 应使用的并发分片数（上限 8，降低高并发风控风险）。 */
export function resolveAutoConcurrentFragments(totalBytes?: number): ConcurrentFragmentsOption {
  if (!totalBytes || totalBytes <= 0) {
    return 0;
  }

  if (totalBytes <= 20 * MEBIBYTE) {
    return 0;
  }

  if (totalBytes <= 100 * MEBIBYTE) {
    return 4;
  }

  return 8;
}

/** 将保存的分片设置值规整到当前支持的选项集合。 */
export function normalizeConcurrentFragmentsSetting(
  value: ConcurrentFragmentsSettingOption
): ConcurrentFragmentsSettingOption {
  if (value === 1) {
    return 0;
  }

  return value;
}

/** 根据实际下载路径和文件大小选择应使用的并发分片数。 */
export function resolveConcurrentFragments(
  settings: Pick<PreviewFlowSettingsState, "biliParseMode" | "biliDirectConcurrentFragments" | "ytDlpConcurrentFragments">,
  url: string,
  biliParseMode = settings.biliParseMode,
  totalBytes?: number
) {
  const isBiliCheese = url.trim().toLowerCase().includes("bilibili.com/cheese/play/");
  const isBiliDirect = isBilibiliSourceUrl(url) && (biliParseMode !== "yt-dlp" || isBiliCheese);
  const configured = isBiliDirect
    ? normalizeConcurrentFragmentsSetting(settings.biliDirectConcurrentFragments)
    : normalizeConcurrentFragmentsSetting(settings.ytDlpConcurrentFragments);

  if (configured === "auto") {
    // B 站直连在「自动分片」下传 undefined，交给后端按每集/每流的真实体积自动决定连接数，
    // 避免合集/批量下载或预览体积缺失时误退化成 0（单连接）。
    if (isBiliDirect) {
      return undefined;
    }
    // yt-dlp 模式下若合集/番剧等场景未知单集体积，默认给 4 分片，避免静默退化为单线程。
    if (!totalBytes || totalBytes <= 0) {
      return 4;
    }
    return resolveAutoConcurrentFragments(totalBytes);
  }

  return configured;
}

/**
 * 构建effective下载命名模板。
 */
export function buildEffectiveDownloadNamingTemplates(
  settings: Pick<
    PreviewFlowSettingsState,
    | "biliNamingOuterFolder"
    | "biliNamingSubFolder"
    | "biliNamingFileName"
    | "youtubeNamingOuterFolder"
    | "youtubeNamingSubFolder"
    | "youtubeNamingFileName"
  >,
  templates: DownloadNamingTemplates
): DownloadNamingTemplates {
  const fallbackAutoTruncate = templates.autoTruncate ?? true;
  return {
    bili: {
      outerFolder: {
        single: settings.biliNamingOuterFolder ? [...templates.bili.outerFolder.single] : [],
        collection: settings.biliNamingOuterFolder ? [...templates.bili.outerFolder.collection] : [],
        singleAutoTruncate: templates.bili.outerFolder.singleAutoTruncate ?? fallbackAutoTruncate,
        collectionAutoTruncate: templates.bili.outerFolder.collectionAutoTruncate ?? fallbackAutoTruncate
      },
      subFolder: {
        single: settings.biliNamingSubFolder ? [...templates.bili.subFolder.single] : [],
        collection: settings.biliNamingSubFolder ? [...templates.bili.subFolder.collection] : [],
        singleAutoTruncate: templates.bili.subFolder.singleAutoTruncate ?? fallbackAutoTruncate,
        collectionAutoTruncate: templates.bili.subFolder.collectionAutoTruncate ?? fallbackAutoTruncate
      },
      fileName: {
        single: settings.biliNamingFileName ? [...templates.bili.fileName.single] : [],
        collection: settings.biliNamingFileName ? [...templates.bili.fileName.collection] : [],
        singleAutoTruncate: templates.bili.fileName.singleAutoTruncate ?? fallbackAutoTruncate,
        collectionAutoTruncate: templates.bili.fileName.collectionAutoTruncate ?? fallbackAutoTruncate
      }
    },
    youtube: {
      outerFolder: {
        single: settings.youtubeNamingOuterFolder ? [...templates.youtube.outerFolder.single] : [],
        collection: settings.youtubeNamingOuterFolder ? [...templates.youtube.outerFolder.collection] : [],
        singleAutoTruncate: templates.youtube.outerFolder.singleAutoTruncate ?? fallbackAutoTruncate,
        collectionAutoTruncate: templates.youtube.outerFolder.collectionAutoTruncate ?? fallbackAutoTruncate
      },
      subFolder: {
        single: settings.youtubeNamingSubFolder ? [...templates.youtube.subFolder.single] : [],
        collection: settings.youtubeNamingSubFolder ? [...templates.youtube.subFolder.collection] : [],
        singleAutoTruncate: templates.youtube.subFolder.singleAutoTruncate ?? fallbackAutoTruncate,
        collectionAutoTruncate: templates.youtube.subFolder.collectionAutoTruncate ?? fallbackAutoTruncate
      },
      fileName: {
        single: settings.youtubeNamingFileName ? [...templates.youtube.fileName.single] : [],
        collection: settings.youtubeNamingFileName ? [...templates.youtube.fileName.collection] : [],
        singleAutoTruncate: templates.youtube.fileName.singleAutoTruncate ?? fallbackAutoTruncate,
        collectionAutoTruncate: templates.youtube.fileName.collectionAutoTruncate ?? fallbackAutoTruncate
      }
    },
    autoTruncate: fallbackAutoTruncate
  };
}

/** 根据当前设置和链接类型生成下载对话框预设。 */
export function buildDialogPreset(
  settings: PreviewFlowSettingsState,
  downloadOptions: PreviewFlowDownloadOptionsState,
  url: string
): DialogPreset {
  const isYoutubeSource = isYoutubeSourceUrl(url);
  const isBilibiliSource = isBilibiliSourceUrl(url);

  if (settings.isolatedParameterPresetEnabled && isYoutubeSource) {
    const prioritizeHighestResolution = settings.isolatedDefaultResolutionPreset === "highest";
    const normalizedContainerPreset = normalizeContainerPresetForMediaMode(
      settings.isolatedDefaultMediaMode,
      settings.isolatedDefaultContainerPreset
    );
    return {
      mediaMode: settings.isolatedDefaultMediaMode,
      resolution: "",
      container: (settings.isolatedDefaultMediaMode !== "audio" && prioritizeHighestResolution)
        ? ""
        : normalizedContainerPreset,
      audioQuality: "",
      codec: "",
      audioCodec: "",
      downloadDanmaku: false,
      thumbnailFormat: settings.isolatedDefaultThumbnailPreset === "none"
        ? ""
        : settings.isolatedDefaultThumbnailPreset,
      selectedSubtitles: settings.isolatedDefaultSubtitlePreset === "none"
        ? []
        : [settings.isolatedDefaultSubtitlePreset],
      subtitleFormat: (settings.isolatedDefaultSubtitleFormat || DEFAULT_SUBTITLE_FORMAT) as SubtitleFormat
    };
  }

  const applyBiliDefaultPreset = settings.defaultParameterPresetEnabled && isBilibiliSource;
  const effectiveMediaMode: MediaMode = applyBiliDefaultPreset
    ? settings.defaultMediaMode
    : "av";

  return {
    mediaMode: effectiveMediaMode,
    resolution: "",
    container: applyBiliDefaultPreset
      ? normalizeContainerPresetForMediaMode(
          effectiveMediaMode,
          settings.defaultContainerPreset
        )
      : "mp4",
    audioQuality: "",
    codec: "",
    audioCodec: "",
    downloadDanmaku: applyBiliDefaultPreset ? settings.defaultDownloadDanmaku : false,
    thumbnailFormat: applyBiliDefaultPreset && settings.defaultDownloadThumbnail
      ? "__default__"
      : "",
    selectedSubtitles: applyBiliDefaultPreset && settings.defaultDownloadSubtitle
      ? [settings.defaultSubtitlePreset]
      : [],
    subtitleFormat: (settings.defaultSubtitleFormat || DEFAULT_SUBTITLE_FORMAT) as SubtitleFormat
  };
}

/** 根据站点类型构造 cookies-from-browser 参数值。 */
export function buildCookiesFromBrowserValue(
  settings: Pick<
    PreviewFlowSettingsState,
    | "biliCookiesFromBrowser"
    | "biliCookiesFromBrowserProfile"
    | "youtubeCookieMode"
    | "youtubeCookiesFromBrowser"
    | "youtubeCookiesFromBrowserProfile"
  >,
  url: string
) {
  void settings;
  void url;
  return "";
}

/** 根据站点类型返回需要传给后端的 cookies 文件路径。 */
export function buildCookiesFileValue(
  settings: Pick<PreviewFlowSettingsState, "youtubeCookiesFile">,
  url: string
) {
  if (!isYoutubeSourceUrl(url)) {
    return "";
  }

  return settings.youtubeCookiesFile.trim();
}

/** 根据当前 B 站 CDN 设置解析出实际生效的优先 CDN 域名。 */
export function resolveBiliCdnHost(
  settings: Pick<
    PreviewFlowSettingsState,
    "biliCdnMode" | "biliCommercialCdnHost" | "biliCustomCdnHost"
  >
) {
  if (settings.biliCdnMode === "commercial") {
    const host = settings.biliCommercialCdnHost.trim();
    return host || undefined;
  }
  if (settings.biliCdnMode === "custom") {
    const host = settings.biliCustomCdnHost.trim();
    return host || undefined;
  }
  return undefined;
}

/** 组装预览或下载请求里的代理配置。 */
export function buildProxyRequest(
  settings: Pick<
    PreviewFlowSettingsState,
    | "proxyMode"
    | "httpsProxyAddress"
    | "httpsProxyPort"
    | "httpsProxyUsername"
    | "httpsProxyPassword"
    | "socketProxyAddress"
    | "socketProxyPort"
    | "socketProxyUsername"
    | "socketProxyPassword"
  >
) {
  const activeProxy = resolveActiveProxySettings(settings);
  return {
    proxyMode: activeProxy.proxyMode,
    proxyAddress: activeProxy.proxyAddress,
    proxyPort: activeProxy.proxyPort,
    proxyUsername: activeProxy.proxyUsername,
    proxyPassword: activeProxy.proxyPassword
  };
}

/**
 * 解析并返回活动中的代理设置。
 */
export function resolveActiveProxySettings(
  settings: Pick<
    PreviewFlowSettingsState,
    | "proxyMode"
    | "httpsProxyAddress"
    | "httpsProxyPort"
    | "httpsProxyUsername"
    | "httpsProxyPassword"
    | "socketProxyAddress"
    | "socketProxyPort"
    | "socketProxyUsername"
    | "socketProxyPassword"
  >
) {
  if (settings.proxyMode === "none" || settings.proxyMode === "system") {
    return {
      proxyMode: settings.proxyMode,
      proxyAddress: undefined,
      proxyPort: undefined,
      proxyUsername: undefined,
      proxyPassword: undefined
    };
  }

  const prefix = settings.proxyMode === "socket" ? "socketProxy" : "httpsProxy";
  const address = settings[`${prefix}Address`].trim() || undefined;
  const port = settings[`${prefix}Port`].trim() || undefined;
  const username = settings[`${prefix}Username`].trim() || undefined;
  const password = settings[`${prefix}Password`] || undefined;

  return {
    proxyMode: settings.proxyMode,
    proxyAddress: address,
    proxyPort: port,
    proxyUsername: username,
    proxyPassword: password
  };
}

/** 判断是否需要放宽 B 站 yt-dlp 模式下的筛选项。 */
export function shouldRelaxBilibiliYtDlpFilters(
  settings: Pick<PreviewFlowSettingsState, "biliParseMode">,
  url: string
) {
  if (settings.biliParseMode !== "yt-dlp") return false;
  const normalized = url.trim().toLowerCase();
  return normalized.includes("bilibili.com") || normalized.includes("b23.tv");
}

/** 根据当前链接和模式清理不适用的对话框预设选项。 */
export function sanitizeDialogPreset(
  settings: Pick<PreviewFlowSettingsState, "biliParseMode">,
  preset: DialogPreset,
  url: string,
  preserveSelectedOptionalFilters = false
) {
  if (!shouldRelaxBilibiliYtDlpFilters(settings, url)) {
    return preset;
  }

  return {
    ...preset,
    container: preserveSelectedOptionalFilters ? preset.container : "",
    audioQuality: preserveSelectedOptionalFilters ? preset.audioQuality : "",
    codec: preserveSelectedOptionalFilters ? preset.codec : "",
    audioCodec: preserveSelectedOptionalFilters ? preset.audioCodec : ""
  };
}

export interface BuildPreviewRequestOptions {
  settings: PreviewFlowSettingsState;
  searchForm: PreviewFlowSearchFormState;
  runtimeDownloadPreferences: PreviewFlowRuntimePreferencesState;
  downloadOptions: PreviewFlowDownloadOptionsState;
  downloadCollection?: boolean;
  url?: string;
  youtubeChannelParseScope?: YoutubeChannelParseScope;
  bilibiliSpaceParseScope?: BilibiliSpaceParseScope;
  bilibiliFavoriteParseScope?: BilibiliFavoriteParseScope;
}

/** 构建发送给后端的统一预览请求对象。 */
export function buildPreviewRequest(options: BuildPreviewRequestOptions) {
  const {
    settings,
    searchForm,
    runtimeDownloadPreferences,
    downloadOptions,
    downloadCollection = downloadOptions.downloadCollection,
    url = searchForm.url,
    youtubeChannelParseScope,
    bilibiliSpaceParseScope,
    bilibiliFavoriteParseScope
  } = options;
  const preset = sanitizeDialogPreset(
    settings,
    buildDialogPreset(settings, downloadOptions, url),
    url
  );

  return {
    url,
    outputDir: searchForm.outputDir,
    extraArgs: buildExtraArgs(settings.extraArgs, settings.youtubePoTokenProviderEnabled, url),
    cookiesFromBrowser: buildCookiesFromBrowserValue(settings, url),
    cookiesFile: buildCookiesFileValue(settings, url) || undefined,
    ...buildProxyRequest(settings),
    biliParseMode: settings.biliParseMode,
    biliCdnHost: resolveBiliCdnHost(settings),
    biliCollectionParseMode: settings.biliCollectionParseMode,
    hardwareAccel: settings.hardwareAccel,
    speedLimit: runtimeDownloadPreferences.speedLimit === "unlimited"
      ? undefined
      : runtimeDownloadPreferences.speedLimit,
    concurrentFragments: resolveConcurrentFragments(settings, url),
    youtubeCollectionRequestPacingMode: settings.youtubeCollectionRequestPacingMode,
    mediaMode: preset.mediaMode,
    selectedResolution: preset.resolution || undefined,
    selectedContainer: preset.container || undefined,
    selectedThumbnailFormat: preset.thumbnailFormat || undefined,
    selectedSubtitles: preset.selectedSubtitles,
    subtitleFormat: preset.subtitleFormat,
    audioQuality: preset.audioQuality || undefined,
    codec: preset.codec || undefined,
    audioCodec: preset.audioCodec || undefined,
    youtubeChannelParseScope,
    bilibiliSpaceParseScope,
    bilibiliFavoriteParseScope,
    downloadCollection,
    downloadDanmaku: preset.downloadDanmaku,
    downloadThumbnail: Boolean(preset.thumbnailFormat),
    downloadSubtitles: preset.selectedSubtitles.length > 0
  };
}
