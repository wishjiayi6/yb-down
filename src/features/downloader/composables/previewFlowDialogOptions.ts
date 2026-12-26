import type {
  BilibiliFavoriteParseScope,
  BilibiliSpaceParseScope,
  DefaultAudioCodecPreset,
  DefaultAudioQualityPreset,
  DefaultContainerPreset,
  DefaultResolutionPreset,
  DefaultSubtitlePreset,
  DefaultVideoCodecPreset,
  DownloadDialogItem,
  VideoPreview,
  YoutubeChannelParseScope
} from "../types";
import {
  DEFAULT_SUBTITLE_FORMAT,
  DEFAULT_SUBTITLE_VALUE,
  HIGHEST_RESOLUTION_OPTION_VALUE
} from "../constants";
import {
  isBilibiliBangumiSourceUrl,
  isBilibiliBangumiSpaceSourceUrl,
  isBilibiliFavoriteSourceUrl,
  isBilibiliPugvSpaceSourceUrl,
  isBilibiliSourceUrl,
  isBilibiliSpaceSourceUrl,
  isLikelyYoutubeCollectionUrl,
  isYoutubeChannelSourceUrl,
  isYoutubePlaylistSourceUrl,
  isYoutubeSourceUrl,
  resolveBilibiliSpaceDirectParseScope
} from "../utils/sourceUrls";
import {
  isYoutubeSubtitlePresetValue,
  resolveAudioCodecPresetValue,
  resolveAudioQualityPresetValue,
  resolveBiliSubtitlePresetValues,
  resolveContainerPresetValue,
  resolveResolutionPresetValue,
  resolveSubtitlePresetValues,
  resolveThumbnailPresetValue,
  resolveVideoCodecPresetValue
} from "./downloadDialogOptionResolvers";
import { syncDynamicOptions } from "./useDownloaderState";
import {
  normalizeAudioContainerValue,
  resolveContainerValueForMediaMode
} from "./previewFlowProfileHelpers";

export interface PreviewDialogOptionSyncSettings {
  defaultParameterPresetEnabled: boolean;
  isolatedParameterPresetEnabled: boolean;
  defaultResolutionPreset: DefaultResolutionPreset;
  isolatedDefaultResolutionPreset: DefaultResolutionPreset;
  defaultContainerPreset: DefaultContainerPreset;
  isolatedDefaultContainerPreset: DefaultContainerPreset;
  defaultAudioQualityPreset: DefaultAudioQualityPreset;
  isolatedDefaultAudioQualityPreset: DefaultAudioQualityPreset;
  defaultVideoCodecPreset: DefaultVideoCodecPreset;
  isolatedDefaultVideoCodecPreset: DefaultVideoCodecPreset;
  defaultAudioCodecPreset: DefaultAudioCodecPreset;
  isolatedDefaultAudioCodecPreset: DefaultAudioCodecPreset;
}

export function summarizePreviewOptionState(preview: VideoPreview | null | undefined) {
  return `resolutionOptions=${preview?.resolutionOptions.length ?? 0} containerOptions=${preview?.containerOptions.length ?? 0} audioQualityOptions=${preview?.audioQualityOptions.length ?? 0} codecOptions=${preview?.codecOptions.length ?? 0} audioCodecOptions=${preview?.audioCodecOptions.length ?? 0} subtitleOptions=${preview?.subtitleOptions.length ?? 0}`;
}

export function buildInitialParseMessage(
  url: string,
  downloadCollection: boolean,
  youtubeChannelParseScope?: YoutubeChannelParseScope,
  bilibiliSpaceParseScope?: BilibiliSpaceParseScope,
  bilibiliFavoriteParseScope?: BilibiliFavoriteParseScope
) {
  if (isYoutubeSourceUrl(url)) {
    if (!downloadCollection) {
      return "开始解析Youtube单个视频";
    }
    if (isYoutubeChannelSourceUrl(url) || youtubeChannelParseScope) {
      return "开始解析Youtube频道视频";
    }
    if (isYoutubePlaylistSourceUrl(url) || isLikelyYoutubeCollectionUrl(url)) {
      return "开始解析Youtube播放列表";
    }
    return "开始解析Youtube播放列表";
  }

  if (isBilibiliSourceUrl(url)) {
    if (isBilibiliBangumiSourceUrl(url)) {
      const isCheeseSource = url.trim().toLowerCase().includes("/cheese/");
      if (isCheeseSource) {
        return downloadCollection ? "开始解析B站课题集合视频" : "开始解析B站课题单条视频";
      }
      return downloadCollection ? "开始解析B站番剧集合视频" : "开始解析B站番剧单条视频";
    }
    if (!downloadCollection) {
      return "开始解析B站单个视频";
    }
    if (bilibiliFavoriteParseScope === "created") {
      return "开始解析B站TA创建的收藏夹";
    }
    if (bilibiliFavoriteParseScope === "followed") {
      return "开始解析B站TA追的合集/收藏夹";
    }
    if (isBilibiliFavoriteSourceUrl(url)) {
      return "开始解析B站个人收藏夹视频";
    }
    if (isBilibiliPugvSpaceSourceUrl(url)) {
      return "开始解析B站个人课题视频";
    }
    if (isBilibiliBangumiSpaceSourceUrl(url)) {
      return "开始解析B站个人追番追剧视频";
    }
    if (isBilibiliSpaceSourceUrl(url) || bilibiliSpaceParseScope) {
      const effectiveScope = bilibiliSpaceParseScope ?? resolveBilibiliSpaceDirectParseScope(url);
      if (effectiveScope === "lists") {
        return "开始解析B站up空间全部合集和系列";
      }
      if (effectiveScope === "videos") {
        return "开始解析B站up空间全部投稿视频";
      }
      return "开始解析B站up空间视频";
    }
    return "开始解析B站集合视频";
  }

  return "开始解析链接";
}

/**
 * 根据预览结果同步下载对话框中的动态选项和默认值。
 */
export function syncDialogOptionsForPreview(params: {
  item: DownloadDialogItem;
  preview: VideoPreview;
  settings: PreviewDialogOptionSyncSettings;
  shouldRelaxOptionalFilters: boolean;
  prioritizeHighestResolution: boolean;
}): DownloadDialogItem {
  const { item, preview, settings, shouldRelaxOptionalFilters, prioritizeHighestResolution } = params;
  const next = { ...item, videoPreview: preview };
  const isYoutubeSource = isYoutubeSourceUrl(item.sourceUrl);
  const isBilibiliSource = isBilibiliSourceUrl(item.sourceUrl);
  const preferredThumbnailFormat = next.thumbnailFormat === "__default__"
    ? preview.thumbnailOptions[0]?.value || preview.thumbnailFormat?.toLowerCase() || ""
    : (isYoutubeSource && next.thumbnailFormat === "jpg")
      ? resolveThumbnailPresetValue("jpg", preview.thumbnailOptions)
      : next.thumbnailFormat;
  const preferredSubtitles = (
    next.selectedSubtitles.length === 1
    && isYoutubeSubtitlePresetValue(next.selectedSubtitles[0])
  )
    ? resolveSubtitlePresetValues(next.selectedSubtitles[0] as DefaultSubtitlePreset, preview.subtitleOptions)
    : (
      isBilibiliSource
      && next.selectedSubtitles.length === 1
      && next.selectedSubtitles[0] === "ai_zh"
    )
      ? resolveBiliSubtitlePresetValues("ai_zh", preview.subtitleOptions)
      : (
        next.selectedSubtitles.length === 1 && next.selectedSubtitles[0] === DEFAULT_SUBTITLE_VALUE
          ? [preview.subtitleOptions[0]?.value || ""]
          : next.selectedSubtitles
      );
  const useYoutubePreset = isYoutubeSource && settings.isolatedParameterPresetEnabled;
  const useBilibiliPreset = isBilibiliSource && settings.defaultParameterPresetEnabled;
  const useConfiguredPreset = useYoutubePreset || useBilibiliPreset;
  const preferredResolutionPreset = useYoutubePreset
    ? settings.isolatedDefaultResolutionPreset
    : settings.defaultResolutionPreset;
  const preferredResolution = next.resolution || (
    prioritizeHighestResolution
      ? HIGHEST_RESOLUTION_OPTION_VALUE
      : useConfiguredPreset
        ? (
          preferredResolutionPreset === "highest"
            ? HIGHEST_RESOLUTION_OPTION_VALUE
            : resolveResolutionPresetValue(
              preferredResolutionPreset,
              preview.resolutionOptions
            )
        )
        : ""
  );
  const preferredContainerPreset = useYoutubePreset
    ? settings.isolatedDefaultContainerPreset
    : settings.defaultContainerPreset;
  const preferredContainer = next.container || (
    ((next.mediaMode !== "audio" && prioritizeHighestResolution) || !useConfiguredPreset)
      ? ""
      : resolveContainerPresetValue(preferredContainerPreset, preview.containerOptions)
  );
  const preferredAudioQuality = next.audioQuality || (
    useConfiguredPreset
      ? resolveAudioQualityPresetValue(
        useYoutubePreset
          ? settings.isolatedDefaultAudioQualityPreset
          : settings.defaultAudioQualityPreset,
        preview.audioQualityOptions
      )
      : ""
  );
  const preferredCodec = next.codec || (
    useConfiguredPreset && !prioritizeHighestResolution
      ? resolveVideoCodecPresetValue(
        useYoutubePreset
          ? settings.isolatedDefaultVideoCodecPreset
          : settings.defaultVideoCodecPreset,
        preview.codecOptions
      )
      : ""
  );
  const preferredAudioCodec = next.audioCodec || (
    useConfiguredPreset
      ? resolveAudioCodecPresetValue(
        useYoutubePreset
          ? settings.isolatedDefaultAudioCodecPreset
          : settings.defaultAudioCodecPreset,
        preview.audioCodecOptions
      )
      : ""
  );
  const validSubtitleValueSet = new Set(preview.subtitleOptions.map((option) => option.value));
  const filteredPreferredSubtitles = preferredSubtitles
    .filter((value) => Boolean(value) && validSubtitleValueSet.has(value));
  const optionState = {
    resolution: preferredResolution,
    container: shouldRelaxOptionalFilters && next.mediaMode !== "audio" ? "" : preferredContainer,
    thumbnailFormat: preferredThumbnailFormat,
    selectedSubtitles: filteredPreferredSubtitles,
    downloadThumbnail: Boolean(preferredThumbnailFormat),
    downloadSubtitles: filteredPreferredSubtitles.length > 0,
    audioQuality: shouldRelaxOptionalFilters ? "" : preferredAudioQuality,
    codec: shouldRelaxOptionalFilters || prioritizeHighestResolution ? "" : preferredCodec,
    audioCodec: shouldRelaxOptionalFilters ? "" : preferredAudioCodec
  };
  const requestedAudioContainer = next.mediaMode === "audio"
    ? normalizeAudioContainerValue(optionState.container)
    : "";
  syncDynamicOptions(preview, optionState);
  if (next.mediaMode === "audio" && requestedAudioContainer) {
    optionState.container = requestedAudioContainer;
  }
  const isRestrictedWithoutFormats = Boolean(
    preview.accessStatusLabel?.trim()
    && preview.resolutionOptions.length === 0
    && preview.audioQualityOptions.length === 0
  );
  next.resolution = isRestrictedWithoutFormats ? "" : optionState.resolution;
  next.container = ((shouldRelaxOptionalFilters && next.mediaMode !== "audio") || isRestrictedWithoutFormats)
    ? ""
    : resolveContainerValueForMediaMode(next.mediaMode, optionState.container, preview.containerOptions);
  next.thumbnailFormat = optionState.thumbnailFormat;
  next.selectedSubtitles = optionState.selectedSubtitles;
  next.subtitleFormat = next.subtitleFormat || DEFAULT_SUBTITLE_FORMAT;
  next.audioQuality = (shouldRelaxOptionalFilters || isRestrictedWithoutFormats) ? "" : optionState.audioQuality;
  next.codec = (shouldRelaxOptionalFilters || isRestrictedWithoutFormats) ? "" : optionState.codec;
  next.audioCodec = (shouldRelaxOptionalFilters || isRestrictedWithoutFormats) ? "" : optionState.audioCodec;
  if (preview.audioTracks.length === 0) {
    next.selectedAudioTrackId = "";
  } else if (!preview.audioTracks.some((track) => track.id === next.selectedAudioTrackId)) {
    const fallbackTrack = preview.audioTracks.find((track) => (
      track.name.includes("原声")
      || track.name.toLowerCase().includes("original")
      || track.name.toLowerCase().includes("default")
      || track.language === "original"
    )) || preview.audioTracks[0];
    next.selectedAudioTrackId = fallbackTrack?.id || "";
  }
  return next;
}
