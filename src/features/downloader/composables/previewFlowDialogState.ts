import {
  HIGHEST_RESOLUTION_OPTION_LABEL,
  HIGHEST_RESOLUTION_OPTION_VALUE
} from "../constants";
import type { DownloadDialogItem, DownloadDialogWindowState } from "../types";
import { resolveHighestResolutionValue } from "./downloadDialogOptionResolvers";

function resolveEffectiveResolutionOption(
  item: DownloadDialogItem,
  selectedResolution = item.resolution
) {
  const options = item.videoPreview?.resolutionOptions ?? [];
  if (!options.length) {
    return null;
  }
  if (selectedResolution === HIGHEST_RESOLUTION_OPTION_VALUE) {
    const highestValue = resolveHighestResolutionValue(options);
    return options.find((option) => option.value === highestValue) ?? options[0] ?? null;
  }
  return options.find((option) => option.value === selectedResolution) ?? null;
}

/** 获取下载对话框当前展示的分辨率文本。 */
export function dialogPreviewResolution(item: DownloadDialogItem) {
  if (item.mediaMode === "audio") {
    return "-";
  }
  const selected = resolveEffectiveResolutionOption(item);
  if (item.resolution === HIGHEST_RESOLUTION_OPTION_VALUE) {
    return selected?.label || item.videoPreview?.resolution || HIGHEST_RESOLUTION_OPTION_LABEL;
  }
  return selected?.label || item.videoPreview?.resolution || "-";
}

/** 获取下载对话框当前展示的封装格式文本。 */
export function dialogPreviewContainer(item: DownloadDialogItem) {
  if (item.mediaMode === "audio") {
    return item.container?.toUpperCase() || item.videoPreview?.container?.toUpperCase() || "-";
  }
  const selected = item.videoPreview?.containerOptions.find((option) => option.value === item.container);
  return selected?.label || item.videoPreview?.container?.toUpperCase() || "-";
}

/** 获取下载对话框当前展示的缩略图格式文本。 */
export function dialogPreviewThumbnailFormat(item: DownloadDialogItem) {
  const selected = item.videoPreview?.thumbnailOptions.find((option) => option.value === item.thumbnailFormat);
  return selected?.label || item.videoPreview?.thumbnailFormat?.toUpperCase() || "-";
}

/** 判断当前预估信息是否与已选分辨率保持一致。 */
export function isDialogPreviewEstimateAlignedWithSelection(
  item: DownloadDialogItem,
  selectedResolution = item.resolution
) {
  if (!selectedResolution || !item.videoPreview?.resolutionOptions.length) {
    return true;
  }

  const selectedOption = resolveEffectiveResolutionOption(item, selectedResolution);
  if (!selectedOption) {
    return true;
  }

  return selectedOption.label === item.videoPreview.resolution;
}

/** 计算下载对话框当前选择对应的预估文件大小。 */
export function dialogPreviewBytesFor(item: DownloadDialogItem) {
  if (item.mediaMode === "audio" && item.videoPreview?.audioQualityOptions.length) {
    const selectedAudioBytes = item.videoPreview.audioQualityOptions
      .find((option) => option.value === item.audioQuality)?.totalBytes;
    const fallbackAudioBytes = item.videoPreview.audioQualityOptions
      .find((option) => option.totalBytes !== undefined)?.totalBytes;
    return selectedAudioBytes ?? fallbackAudioBytes ?? item.videoPreview.totalBytes;
  }

  if (item.resolution && item.videoPreview?.resolutionOptions.length) {
    const selectedOptionBytes = resolveEffectiveResolutionOption(item)?.totalBytes;
    if (!isDialogPreviewEstimateAlignedWithSelection(item)) {
      return selectedOptionBytes ?? item.videoPreview?.totalBytes;
    }
    return item.videoPreview?.totalBytes ?? selectedOptionBytes;
  }
  return item.videoPreview?.totalBytes;
}

/** 判断当前预览是否仍需要重新拉取动态选项。 */
export function dialogPreviewNeedsOptionRefresh(item: DownloadDialogItem) {
  const preview = item.videoPreview;
  if (!preview) return false;
  return preview.resolutionOptions.length === 0
    && preview.containerOptions.length === 0
    && preview.audioQualityOptions.length === 0
    && preview.codecOptions.length === 0
    && preview.audioCodecOptions.length === 0
    && preview.subtitleOptions.length === 0;
}

/** 构建发送给下载设置子窗口的状态对象。 */
export function buildDialogWindowState(
  item: DownloadDialogItem,
  themeBackground: DownloadDialogWindowState["themeBackground"],
  customThemePreset: DownloadDialogWindowState["customThemePreset"]
): DownloadDialogWindowState {
  return {
    dialog: item,
    themeBackground,
    customThemePreset,
    dialogPreviewResolution: dialogPreviewResolution(item),
    dialogPreviewContainer: dialogPreviewContainer(item),
    dialogPreviewThumbnailFormat: dialogPreviewThumbnailFormat(item),
    dialogPreviewBytes: dialogPreviewBytesFor(item)
  };
}
