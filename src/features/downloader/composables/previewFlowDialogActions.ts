import { DEFAULT_SUBTITLE_FORMAT } from "../constants";
import type {
  ClipSettingsUpdate,
  DownloadDialogItem,
  DownloadDialogWindowPayload,
  EmbedSubtitlesMode,
  SubtitleFormat
} from "../types";
import { isYoutubeSourceUrl } from "../utils/sourceUrls";
import {
  resolveConfiguredSubtitleSelection,
  resolveThumbnailPresetValue,
  type SubtitleSelectionSettings
} from "./downloadDialogOptionResolvers";
import {
  collectionEntrySelectionKey,
  resolveContainerValueForMediaMode
} from "./previewFlowProfileHelpers";

export interface PreviewFlowDialogActionsContext {
  settings: SubtitleSelectionSettings;
  updateDialogItem: (id: string, updater: (item: DownloadDialogItem) => DownloadDialogItem) => void;
  scheduleDialogPreviewEstimateRefresh: (id: string, delayMs?: number) => void;
  scheduleCollectionSelectionPreviewSync: (id: string, delayMs?: number) => void;
  closeDownloadDialog: (id: string, reason?: string) => void;
  focusDownloadDialog: (id: string) => void;
  shouldOpenDetachedPreviewWindow: () => boolean;
  openDetachedDownloadDialog: (id: string) => Promise<void>;
  startDownloadForDialog: (id: string) => Promise<void>;
  reparseDialogPreview: (id: string) => Promise<void>;
}

export function createPreviewFlowDialogActions(ctx: PreviewFlowDialogActionsContext) {
  const {
    settings,
    updateDialogItem,
    scheduleDialogPreviewEstimateRefresh,
    scheduleCollectionSelectionPreviewSync,
    closeDownloadDialog,
    focusDownloadDialog,
    shouldOpenDetachedPreviewWindow,
    openDetachedDownloadDialog,
    startDownloadForDialog,
    reparseDialogPreview
  } = ctx;

  /** 更新对话框中的媒体模式并刷新预估。 */
  function updateDialogMediaMode(id: string, value: string) {
    updateDialogItem(id, (current) => {
      const mediaMode = value as DownloadDialogItem["mediaMode"];
      const container = current.videoPreview
        ? resolveContainerValueForMediaMode(mediaMode, current.container, current.videoPreview.containerOptions)
        : current.container;
      return {
        ...current,
        mediaMode,
        container,
        codec: mediaMode === "audio" ? "" : current.codec,
        audioQuality: mediaMode === "video" ? "" : current.audioQuality,
        audioCodec: mediaMode === "video" ? "" : current.audioCodec
      };
    });
    scheduleDialogPreviewEstimateRefresh(id);
  }

  /** 更新对话框中的自定义标题。 */
  function updateDialogTitle(id: string, value: string) {
    updateDialogItem(id, (current) => {
      if (!current.videoPreview) return { ...current, customTitle: value };
      const trimmed = value.trim();
      return {
        ...current,
        customTitle: value,
        videoPreview: {
          ...current.videoPreview,
          title: value,
          ...(current.downloadCollection
            ? (trimmed ? { collectionTitle: trimmed } : {})
            : (trimmed ? { entryTitle: trimmed } : {}))
        }
      };
    });
  }

  /** 更新对话框中的分辨率选择并刷新预估。 */
  function updateDialogResolution(id: string, value: string) {
    updateDialogItem(id, (current) => ({ ...current, resolution: value, codec: "" }));
    scheduleDialogPreviewEstimateRefresh(id);
  }

  /** 更新对话框中的封装格式并刷新预估。 */
  function updateDialogContainer(id: string, value: string) {
    updateDialogItem(id, (current) => ({ ...current, container: value, codec: "", audioCodec: "" }));
    scheduleDialogPreviewEstimateRefresh(id);
  }

  /** 更新对话框中的音频质量并刷新预估。 */
  function updateDialogAudioQuality(id: string, value: string) {
    updateDialogItem(id, (current) => ({ ...current, audioQuality: value }));
    scheduleDialogPreviewEstimateRefresh(id);
  }

  /** 更新对话框中的视频编码并刷新预估。 */
  function updateDialogCodec(id: string, value: string) {
    updateDialogItem(id, (current) => ({ ...current, codec: value }));
    scheduleDialogPreviewEstimateRefresh(id);
  }

  /** 更新对话框中的音频编码并刷新预估。 */
  function updateDialogAudioCodec(id: string, value: string) {
    updateDialogItem(id, (current) => ({ ...current, audioCodec: value }));
    scheduleDialogPreviewEstimateRefresh(id);
  }

  /** 更新对话框中的音轨选择。 */
  function updateDialogAudioTrack(id: string, value: string) {
    updateDialogItem(id, (current) => ({ ...current, selectedAudioTrackId: value }));
  }

  /** 更新对话框中的缩略图格式。 */
  function updateDialogThumbnailFormat(id: string, value: string) {
    updateDialogItem(id, (current) => ({ ...current, thumbnailFormat: value }));
  }

  /** 切换对话框中的缩略图下载开关。 */
  function toggleDialogThumbnail(id: string, enabled: boolean) {
    updateDialogItem(id, (current) => {
      if (!enabled) {
        return { ...current, thumbnailFormat: "" };
      }

      const options = current.videoPreview?.thumbnailOptions || [];
      const fallback = isYoutubeSourceUrl(current.sourceUrl)
        ? (
            resolveThumbnailPresetValue("jpg", options)
            || options[0]?.value
            || current.videoPreview?.thumbnailFormat?.toLowerCase()
            || current.thumbnailFormat
          )
        : (
            options[0]?.value
            || current.videoPreview?.thumbnailFormat?.toLowerCase()
            || current.thumbnailFormat
          );
      return { ...current, thumbnailFormat: fallback || "" };
    });
  }

  /** 更新对话框中的弹幕下载开关。 */
  function updateDialogDownloadDanmaku(id: string, value: boolean) {
    updateDialogItem(id, (current) => ({ ...current, downloadDanmaku: value }));
  }

  /** 更新对话框中的字幕格式。 */
  function updateDialogSubtitleFormat(id: string, value: string) {
    updateDialogItem(id, (current) => ({
      ...current,
      subtitleFormat: (value || DEFAULT_SUBTITLE_FORMAT) as SubtitleFormat
    }));
  }

  /** 更新对话框中的视频与字幕自动合并策略，并记住上次选择。 */
  function updateDialogEmbedSubtitlesMode(id: string, value: EmbedSubtitlesMode) {
    const normalized: EmbedSubtitlesMode =
      value === "keep" || value === "delete" ? value : "off";
    try {
      window.localStorage?.setItem("yb-down.embed-subtitles-mode", normalized);
    } catch {
      // ignore storage errors in restricted environments
    }
    updateDialogItem(id, (current) => ({
      ...current,
      embedSubtitlesMode: normalized
    }));
  }

  /** 切换对话框中的字幕下载开关。 */
  function toggleDialogSubtitle(id: string, enabled: boolean) {
    updateDialogItem(id, (current) => {
      if (!enabled) {
        return { ...current, selectedSubtitles: [] };
      }

      const configured = resolveConfiguredSubtitleSelection(
        current.sourceUrl,
        current.videoPreview?.subtitleOptions ?? [],
        settings
      );
      const fallback = current.selectedSubtitles[0]
        || configured[0]
        || current.videoPreview?.subtitleOptions[0]?.value
        || "";
      return { ...current, selectedSubtitles: fallback ? [fallback] : [] };
    });
  }

  /** 切换对话框中单条字幕的选中状态（支持多选，以及 "__select_all__" 全选与 "" 全不选）。 */
  function updateDialogSubtitleValue(id: string, value: string) {
    updateDialogItem(id, (current) => {
      if (!value) {
        return { ...current, selectedSubtitles: [] };
      }
      if (value === "__select_all__") {
        const allValues = (current.videoPreview?.subtitleOptions ?? [])
          .map((opt) => opt.value)
          .filter(Boolean);
        return { ...current, selectedSubtitles: allValues };
      }
      const exists = current.selectedSubtitles.includes(value);
      const nextSelected = exists
        ? current.selectedSubtitles.filter((item) => item !== value)
        : [...current.selectedSubtitles, value];
      return {
        ...current,
        selectedSubtitles: nextSelected
      };
    });
  }

  /** 更新对话框中的时间片下载设置。 */
  function updateDialogClipSettings(id: string, patch: ClipSettingsUpdate) {
    updateDialogItem(id, (current) => ({
      ...current,
      ...(patch.clipEnabled !== undefined ? { clipEnabled: patch.clipEnabled } : {}),
      ...(patch.clipStart !== undefined ? { clipStart: patch.clipStart } : {}),
      ...(patch.clipEnd !== undefined ? { clipEnd: patch.clipEnd } : {}),
      ...(patch.clipMode !== undefined ? { clipMode: patch.clipMode } : {}),
      ...(patch.clipSubtitleDanmakuMode !== undefined
        ? { clipSubtitleDanmakuMode: patch.clipSubtitleDanmakuMode }
        : {})
    }));
  }

  /** 处理合集全选复选框的变化。 */
  function handleDialogCollectionSelectAllChange(id: string, event: Event) {
    const target = event.target as HTMLInputElement | null;
    const checked = Boolean(target?.checked);
    updateDialogItem(id, (current) => ({
      ...current,
      collectionSelectAll: checked,
      selectedCollectionUrls: checked
        ? [...new Set(current.collectionEntries.map((entry) => collectionEntrySelectionKey(entry)))]
        : []
    }));
    if (checked) {
      scheduleCollectionSelectionPreviewSync(id);
    }
  }

  /** 处理单个合集条目勾选状态的变化。 */
  function handleDialogCollectionEntryChange(id: string, event: Event, url: string) {
    const target = event.target as HTMLInputElement | null;
    const checked = Boolean(target?.checked);
    updateDialogCollectionEntrySelection(id, checked, url);
  }

  /** 批量更新多个合集条目的勾选状态（单次状态更新与 IPC 同步）。 */
  function handleDialogCollectionEntriesChange(id: string, checked: boolean, entryKeys: string[]) {
    updateDialogCollectionEntriesSelection(id, checked, entryKeys);
  }

  /** 更新合集全选状态并同步选中列表。 */
  function updateDialogCollectionSelectAll(id: string, checked: boolean) {
    updateDialogItem(id, (current) => ({
      ...current,
      collectionSelectAll: checked,
      selectedCollectionUrls: checked
        ? [...new Set(current.collectionEntries.map((entry) => collectionEntrySelectionKey(entry)))]
        : []
    }));
    if (checked) {
      scheduleCollectionSelectionPreviewSync(id);
    }
  }

  /** 批量更新多个合集条目的选中状态（O(N) Set 运算 + 单次同步）。 */
  function updateDialogCollectionEntriesSelection(id: string, checked: boolean, entryKeys: string[]) {
    if (!entryKeys.length) {
      return;
    }
    const targetKeys = new Set(entryKeys);
    updateDialogItem(id, (current) => {
      const selectedSet = new Set(current.selectedCollectionUrls);
      if (checked) {
        for (const key of targetKeys) {
          selectedSet.add(key);
        }
      } else {
        for (const key of targetKeys) {
          selectedSet.delete(key);
        }
      }
      const nextSelected = [...selectedSet];

      return {
        ...current,
        selectedCollectionUrls: nextSelected,
        collectionSelectAll: current.collectionEntries.length > 0
          && current.collectionEntries.every((entry) => selectedSet.has(collectionEntrySelectionKey(entry)))
      };
    });
    scheduleCollectionSelectionPreviewSync(id);
  }

  /** 更新单个合集条目的选中状态。 */
  function updateDialogCollectionEntrySelection(id: string, checked: boolean, entryKey: string) {
    updateDialogCollectionEntriesSelection(id, checked, [entryKey]);
  }

  /** 处理独立下载窗口发回的用户操作事件。 */
  function handleDownloadDialogWindowAction(payload: DownloadDialogWindowPayload) {
    switch (payload.action) {
      case "close":
        closeDownloadDialog(payload.id, `window-action.close:${payload.source || "unknown-source"}`);
        break;
      case "focus":
        focusDownloadDialog(payload.id);
        if (shouldOpenDetachedPreviewWindow()) {
          void openDetachedDownloadDialog(payload.id);
        }
        break;
      case "startDownload":
        void startDownloadForDialog(payload.id);
        break;
      case "refreshPreview":
        void reparseDialogPreview(payload.id);
        break;
      case "titleChange":
        updateDialogTitle(payload.id, payload.value);
        break;
      case "mediaModeChange":
        updateDialogMediaMode(payload.id, payload.value);
        break;
      case "resolutionChange":
        updateDialogResolution(payload.id, payload.value);
        break;
      case "containerChange":
        updateDialogContainer(payload.id, payload.value);
        break;
      case "audioQualityChange":
        updateDialogAudioQuality(payload.id, payload.value);
        break;
      case "codecChange":
        updateDialogCodec(payload.id, payload.value);
        break;
      case "audioCodecChange":
        updateDialogAudioCodec(payload.id, payload.value);
        break;
      case "audioTrackChange":
        updateDialogAudioTrack(payload.id, payload.value);
        break;
      case "downloadThumbnailChange":
        toggleDialogThumbnail(payload.id, payload.value);
        break;
      case "downloadDanmakuChange":
        updateDialogDownloadDanmaku(payload.id, payload.value);
        break;
      case "thumbnailFormatChange":
        updateDialogThumbnailFormat(payload.id, payload.value);
        break;
      case "subtitleEnabledChange":
        toggleDialogSubtitle(payload.id, payload.value);
        break;
      case "subtitleChange":
        updateDialogSubtitleValue(payload.id, payload.value);
        break;
      case "subtitleFormatChange":
        updateDialogSubtitleFormat(payload.id, payload.value);
        break;
      case "embedSubtitlesModeChange":
        updateDialogEmbedSubtitlesMode(payload.id, payload.value);
        break;
      case "clipSettingsChange":
        updateDialogClipSettings(payload.id, payload.value);
        break;
      case "collectionSelectAllChange":
        updateDialogCollectionSelectAll(payload.id, payload.value);
        break;
      case "collectionEntryChange":
        updateDialogCollectionEntrySelection(payload.id, payload.checked, payload.entryKey);
        break;
      case "collectionEntriesChange":
        updateDialogCollectionEntriesSelection(payload.id, payload.checked, payload.entryKeys);
        break;
    }
  }

  return {
    updateDialogMediaMode,
    updateDialogTitle,
    updateDialogResolution,
    updateDialogContainer,
    updateDialogAudioQuality,
    updateDialogCodec,
    updateDialogAudioCodec,
    updateDialogAudioTrack,
    updateDialogThumbnailFormat,
    toggleDialogThumbnail,
    updateDialogDownloadDanmaku,
    updateDialogSubtitleFormat,
    updateDialogEmbedSubtitlesMode,
    toggleDialogSubtitle,
    updateDialogSubtitleValue,
    updateDialogClipSettings,
    handleDialogCollectionSelectAllChange,
    handleDialogCollectionEntryChange,
    handleDialogCollectionEntriesChange,
    updateDialogCollectionSelectAll,
    updateDialogCollectionEntrySelection,
    updateDialogCollectionEntriesSelection,
    handleDownloadDialogWindowAction
  };
}
