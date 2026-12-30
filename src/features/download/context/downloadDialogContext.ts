import { computed, inject, provide, type ComputedRef, type InjectionKey } from "vue";
import type {
  ClipMode,
  ClipSettingsUpdate,
  ClipSubtitleDanmakuMode,
  DownloadDialogItem,
  EmbedSubtitlesMode,
  MediaMode
} from "../../downloader/types";
import {
  formatBytes,
  formatDuration,
  normalizeThumbnailUrl
} from "../../downloader/utils/formatters";

export interface DownloadDialogPreviewSummary {
  resolution: string;
  container: string;
  thumbnailFormat: string;
  bytes?: number;
}

export interface DownloadDialogHostActions {
  onClose: (dialogId: string, source?: string) => void;
  onFocus: (dialogId: string) => void;
  onStartDownload: (dialogId: string) => void;
  onRefreshPreview: (dialogId: string) => void;
  onTitleChange: (dialogId: string, value: string) => void;
  onMediaModeChange: (dialogId: string, value: MediaMode) => void;
  onResolutionChange: (dialogId: string, value: string) => void;
  onContainerChange: (dialogId: string, value: string) => void;
  onAudioQualityChange: (dialogId: string, value: string) => void;
  onCodecChange: (dialogId: string, value: string) => void;
  onAudioCodecChange: (dialogId: string, value: string) => void;
  onAudioTrackChange: (dialogId: string, value: string) => void;
  onDownloadThumbnailChange: (dialogId: string, value: boolean) => void;
  onDownloadDanmakuChange: (dialogId: string, value: boolean) => void;
  onThumbnailFormatChange: (dialogId: string, value: string) => void;
  onSubtitleEnabledChange: (dialogId: string, value: boolean) => void;
  onSubtitleChange: (dialogId: string, value: string) => void;
  onSubtitleFormatChange: (dialogId: string, value: string) => void;
  onEmbedSubtitlesModeChange: (dialogId: string, value: EmbedSubtitlesMode) => void;
  onClipSettingsChange: (dialogId: string, value: ClipSettingsUpdate) => void;
  onCollectionSelectAllChange: (dialogId: string, event: Event) => void;
  onCollectionEntryChange: (dialogId: string, event: Event, url: string) => void;
  onCollectionEntriesChange?: (dialogId: string, checked: boolean, entryKeys: string[]) => void;
}

const DOWNLOAD_DIALOG_HOST_ACTIONS_KEY: InjectionKey<DownloadDialogHostActions> = Symbol(
  "DownloadDialogHostActions"
);

export function provideDownloadDialogHostActions(actions: DownloadDialogHostActions) {
  provide(DOWNLOAD_DIALOG_HOST_ACTIONS_KEY, actions);
}

export function useDownloadDialogHostActions(): DownloadDialogHostActions {
  const actions = inject(DOWNLOAD_DIALOG_HOST_ACTIONS_KEY);
  if (!actions) {
    throw new Error("useDownloadDialogHostActions() must be used inside a DownloadDialogHostActions provider.");
  }
  return actions;
}

export interface DownloadDialogViewProps {
  open: boolean;
  sourceUrl: string;
  videoPreview: DownloadDialogItem["videoPreview"];
  parseProgress: number;
  parseMessage: string;
  parsingCollection: boolean;
  collectionParsedCount: number;
  collectionTotalCount: number;
  collectionParseError: string;
  collectionEntries: DownloadDialogItem["collectionEntries"];
  selectedCollectionUrls: string[];
  collectionSelectAll: boolean;
  downloadCollection: boolean;
  mediaMode: MediaMode;
  resolution: string;
  container: string;
  audioQuality: string;
  codec: string;
  audioCodec: string;
  selectedAudioTrackId: string;
  downloadDanmaku: boolean;
  thumbnailFormat: string;
  selectedSubtitles: string[];
  subtitleFormat: string;
  embedSubtitlesMode: EmbedSubtitlesMode;
  clipEnabled: boolean;
  clipStart: number | null;
  clipEnd: number | null;
  clipMode: ClipMode;
  clipSubtitleDanmakuMode: ClipSubtitleDanmakuMode;
  submitting: boolean;
  dialogPreviewResolution: string;
  dialogPreviewContainer: string;
  dialogPreviewThumbnailFormat: string;
  dialogPreviewBytes?: number;
  formatDuration: (value?: number) => string;
  formatBytes: (value?: number) => string;
  normalizeThumbnailUrl: (value?: string) => string;
  onClose: (source?: string) => void;
  onFocus: () => void;
  onStartDownload: () => void;
  onRefreshPreview: () => void;
  onTitleChange: (value: string) => void;
  onMediaModeChange: (value: MediaMode) => void;
  onResolutionChange: (value: string) => void;
  onContainerChange: (value: string) => void;
  onAudioQualityChange: (value: string) => void;
  onCodecChange: (value: string) => void;
  onAudioCodecChange: (value: string) => void;
  onAudioTrackChange: (value: string) => void;
  onDownloadThumbnailChange: (value: boolean) => void;
  onDownloadDanmakuChange: (value: boolean) => void;
  onThumbnailFormatChange: (value: string) => void;
  onSubtitleEnabledChange: (value: boolean) => void;
  onSubtitleChange: (value: string) => void;
  onSubtitleFormatChange: (value: string) => void;
  onEmbedSubtitlesModeChange: (value: EmbedSubtitlesMode) => void;
  onClipSettingsChange: (value: ClipSettingsUpdate) => void;
  onCollectionSelectAllChange: (event: Event) => void;
  onCollectionEntryChange: (event: Event, url: string) => void;
  onCollectionEntriesChange?: (checked: boolean, entryKeys: string[]) => void;
  windowMode?: boolean;
}

export function createDownloadDialogPropsAdapter(
  hostProps: {
    readonly dialog: DownloadDialogItem;
    readonly previewSummary: DownloadDialogPreviewSummary;
    readonly windowMode?: boolean;
  },
  hostActions: DownloadDialogHostActions
): DownloadDialogViewProps {
  const boundActions = {
    formatDuration,
    formatBytes,
    normalizeThumbnailUrl,
    onClose: (source?: string) => hostActions.onClose(hostProps.dialog.id, source),
    onFocus: () => hostActions.onFocus(hostProps.dialog.id),
    onStartDownload: () => hostActions.onStartDownload(hostProps.dialog.id),
    onRefreshPreview: () => hostActions.onRefreshPreview(hostProps.dialog.id),
    onTitleChange: (value: string) => hostActions.onTitleChange(hostProps.dialog.id, value),
    onMediaModeChange: (value: MediaMode) => hostActions.onMediaModeChange(hostProps.dialog.id, value),
    onResolutionChange: (value: string) => hostActions.onResolutionChange(hostProps.dialog.id, value),
    onContainerChange: (value: string) => hostActions.onContainerChange(hostProps.dialog.id, value),
    onAudioQualityChange: (value: string) => hostActions.onAudioQualityChange(hostProps.dialog.id, value),
    onCodecChange: (value: string) => hostActions.onCodecChange(hostProps.dialog.id, value),
    onAudioCodecChange: (value: string) => hostActions.onAudioCodecChange(hostProps.dialog.id, value),
    onAudioTrackChange: (value: string) => hostActions.onAudioTrackChange(hostProps.dialog.id, value),
    onDownloadThumbnailChange: (value: boolean) => hostActions.onDownloadThumbnailChange(hostProps.dialog.id, value),
    onDownloadDanmakuChange: (value: boolean) => hostActions.onDownloadDanmakuChange(hostProps.dialog.id, value),
    onThumbnailFormatChange: (value: string) => hostActions.onThumbnailFormatChange(hostProps.dialog.id, value),
    onSubtitleEnabledChange: (value: boolean) => hostActions.onSubtitleEnabledChange(hostProps.dialog.id, value),
    onSubtitleChange: (value: string) => hostActions.onSubtitleChange(hostProps.dialog.id, value),
    onSubtitleFormatChange: (value: string) => hostActions.onSubtitleFormatChange(hostProps.dialog.id, value),
    onEmbedSubtitlesModeChange: (value: EmbedSubtitlesMode) => hostActions.onEmbedSubtitlesModeChange(hostProps.dialog.id, value),
    onClipSettingsChange: (value: ClipSettingsUpdate) => hostActions.onClipSettingsChange(hostProps.dialog.id, value),
    onCollectionSelectAllChange: (event: Event) => hostActions.onCollectionSelectAllChange(hostProps.dialog.id, event),
    onCollectionEntryChange: (event: Event, url: string) => hostActions.onCollectionEntryChange(hostProps.dialog.id, event, url),
    onCollectionEntriesChange: hostActions.onCollectionEntriesChange
      ? (checked: boolean, entryKeys: string[]) => hostActions.onCollectionEntriesChange?.(hostProps.dialog.id, checked, entryKeys)
      : undefined
  };

  return new Proxy({} as DownloadDialogViewProps, {
    get(_target, prop) {
      if (prop === "windowMode") return hostProps.windowMode;
      if (prop === "dialogPreviewResolution") return hostProps.previewSummary.resolution;
      if (prop === "dialogPreviewContainer") return hostProps.previewSummary.container;
      if (prop === "dialogPreviewThumbnailFormat") return hostProps.previewSummary.thumbnailFormat;
      if (prop === "dialogPreviewBytes") return hostProps.previewSummary.bytes;
      if (typeof prop === "string" && prop in boundActions) {
        return boundActions[prop as keyof typeof boundActions];
      }
      return hostProps.dialog[prop as keyof DownloadDialogItem];
    }
  });
}

type BindingValue<T> = T extends (...args: never[]) => unknown ? T : ComputedRef<T>;

export function pickDownloadDialogBindings<K extends keyof DownloadDialogViewProps>(
  props: DownloadDialogViewProps,
  keys: readonly K[]
): { [P in K]: BindingValue<DownloadDialogViewProps[P]> } {
  const result = {} as { [P in K]: BindingValue<DownloadDialogViewProps[P]> };
  for (const key of keys) {
    const initial = props[key];
    if (typeof initial === "function") {
      result[key] = initial as BindingValue<DownloadDialogViewProps[typeof key]>;
    } else {
      result[key] = computed(() => props[key]) as BindingValue<DownloadDialogViewProps[typeof key]>;
    }
  }
  return result;
}
