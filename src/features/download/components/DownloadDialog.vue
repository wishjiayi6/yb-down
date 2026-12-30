<script setup lang="ts">
import { computed, nextTick, ref, watch } from "vue";
import { useDownloadDialogWindowFrame } from "../composables/useDownloadDialogWindowFrame";
import { useDownloadDialogCollectionGrouping } from "../composables/useDownloadDialogCollectionGrouping";
import bilibiliLogo from "../../../assets/bilibili-logo.svg";
import youtubeLogo from "../../../assets/youtube-logo.svg";
import CenteredSelect from "./CenteredSelect.vue";
import DownloadDialogCollectionSection from "./DownloadDialogCollectionSection.vue";
import DownloadDialogClipModal from "./DownloadDialogClipModal.vue";
import DownloadDialogSubtitleModal from "./DownloadDialogSubtitleModal.vue";
import { formatClipTimeDisplay } from "./clipTimeHelpers";
import {
  isBilibiliBangumiSourceUrl,
  isBilibiliBangumiSpaceSourceUrl,
  isBilibiliFavoriteSourceUrl,
  isBilibiliFavoriteRootSourceUrl,
  isBilibiliPugvSpaceSourceUrl,
  isBilibiliSourceUrl,
  isBilibiliSpaceSourceUrl,
  isYoutubeChannelSourceUrl,
  isYoutubePlaylistSourceUrl,
  isYoutubeSourceUrl
} from "../../downloader/utils/sourceUrls";
import {
  HIGHEST_RESOLUTION_OPTION_LABEL,
  HIGHEST_RESOLUTION_OPTION_VALUE
} from "../../downloader/constants";
import type { DownloadDialogItem, MediaMode } from "../../downloader/types";
import {
  createDownloadDialogPropsAdapter,
  pickDownloadDialogBindings,
  useDownloadDialogHostActions,
  type DownloadDialogPreviewSummary
} from "../context/downloadDialogContext";
import {
  formatViewCount,
  resolveAccessStatusBadgeClass,
  resolveAccessStatusHintText,
  resolveRestrictedAccessNoticeText
} from "./downloadDialogHelpers";

const hostProps = defineProps<{
  dialog: DownloadDialogItem;
  previewSummary: DownloadDialogPreviewSummary;
  windowMode?: boolean;
}>();
const hostActions = useDownloadDialogHostActions();
const props = createDownloadDialogPropsAdapter(hostProps, hostActions);
const {
  open,
  sourceUrl,
  videoPreview,
  parseProgress,
  parseMessage,
  parsingCollection,
  collectionParsedCount,
  collectionTotalCount,
  collectionParseError,
  collectionEntries,
  selectedCollectionUrls,
  collectionSelectAll,
  downloadCollection,
  mediaMode,
  resolution,
  container,
  audioQuality,
  codec,
  audioCodec,
  selectedAudioTrackId,
  downloadDanmaku,
  thumbnailFormat,
  selectedSubtitles,
  subtitleFormat,
  embedSubtitlesMode,
  clipEnabled,
  clipStart,
  clipEnd,
  clipMode,
  clipSubtitleDanmakuMode,
  submitting,
  dialogPreviewResolution,
  dialogPreviewContainer,
  dialogPreviewThumbnailFormat,
  dialogPreviewBytes,
  formatDuration,
  formatBytes,
  normalizeThumbnailUrl,
  onClose,
  onFocus,
  onStartDownload,
  onRefreshPreview,
  onTitleChange,
  onMediaModeChange,
  onResolutionChange,
  onContainerChange,
  onAudioQualityChange,
  onCodecChange,
  onAudioCodecChange,
  onAudioTrackChange,
  onDownloadThumbnailChange,
  onDownloadDanmakuChange,
  onThumbnailFormatChange,
  onSubtitleEnabledChange,
  onSubtitleChange,
  onSubtitleFormatChange,
  onEmbedSubtitlesModeChange,
  onClipSettingsChange,
  onCollectionSelectAllChange,
  onCollectionEntryChange,
  onCollectionEntriesChange,
  windowMode
} = pickDownloadDialogBindings(props, [
  "open",
  "sourceUrl",
  "videoPreview",
  "parseProgress",
  "parseMessage",
  "parsingCollection",
  "collectionParsedCount",
  "collectionTotalCount",
  "collectionParseError",
  "collectionEntries",
  "selectedCollectionUrls",
  "collectionSelectAll",
  "downloadCollection",
  "mediaMode",
  "resolution",
  "container",
  "audioQuality",
  "codec",
  "audioCodec",
  "selectedAudioTrackId",
  "downloadDanmaku",
  "thumbnailFormat",
  "selectedSubtitles",
  "subtitleFormat",
  "embedSubtitlesMode",
  "clipEnabled",
  "clipStart",
  "clipEnd",
  "clipMode",
  "clipSubtitleDanmakuMode",
  "submitting",
  "dialogPreviewResolution",
  "dialogPreviewContainer",
  "dialogPreviewThumbnailFormat",
  "dialogPreviewBytes",
  "formatDuration",
  "formatBytes",
  "normalizeThumbnailUrl",
  "onClose",
  "onFocus",
  "onStartDownload",
  "onRefreshPreview",
  "onTitleChange",
  "onMediaModeChange",
  "onResolutionChange",
  "onContainerChange",
  "onAudioQualityChange",
  "onCodecChange",
  "onAudioCodecChange",
  "onAudioTrackChange",
  "onDownloadThumbnailChange",
  "onDownloadDanmakuChange",
  "onThumbnailFormatChange",
  "onSubtitleEnabledChange",
  "onSubtitleChange",
  "onSubtitleFormatChange",
  "onEmbedSubtitlesModeChange",
  "onClipSettingsChange",
  "onCollectionSelectAllChange",
  "onCollectionEntryChange",
  "onCollectionEntriesChange",
  "windowMode"
] as const);

const parameterSectionRef = ref<HTMLElement | null>(null);
const titleEditorRef = ref<HTMLTextAreaElement | null>(null);

const {
  dialogRef,
  dragging,
  dialogStyle,
  isLightTheme,
  isCustomLightTheme,
  isCustomDarkTheme,
  keepDialogInView,
  centerDialog,
  handleDragStart
} = useDownloadDialogWindowFrame({
  isOpen: () => props.open,
  isWindowMode: () => Boolean(props.windowMode),
  onFocus: () => props.onFocus(),
  titleEditorRef
});

const mediaModeOptions = [
  { value: "av", label: "音频 + 视频" },
  { value: "video", label: "仅视频" },
  { value: "audio", label: "仅音频" }
] satisfies Array<{ value: MediaMode; label: string }>;

const AUDIO_DIALOG_CONTAINER_OPTIONS = [
  { value: "m4a", label: "M4A" },
  { value: "mp3", label: "MP3" }
];

const isBilibiliSource = computed(() => isBilibiliSourceUrl(props.sourceUrl));
const isBilibiliBangumiSpaceSource = computed(() => isBilibiliBangumiSpaceSourceUrl(props.sourceUrl));
const isBilibiliPugvSpaceSource = computed(() => isBilibiliPugvSpaceSourceUrl(props.sourceUrl));
const isBilibiliSpaceSource = computed(() => isBilibiliSpaceSourceUrl(props.sourceUrl));
const isBilibiliFavoriteSource = computed(() => isBilibiliFavoriteSourceUrl(props.sourceUrl));
const isBilibiliFavoriteRootSource = computed(() => isBilibiliFavoriteRootSourceUrl(props.sourceUrl));
const isYoutubeChannelSource = computed(() => isYoutubeChannelSourceUrl(props.sourceUrl));
const isYoutubeSource = computed(() => isYoutubeSourceUrl(props.sourceUrl));
const heroModeBadgeLabel = computed(() => {
  if (isBilibiliSource.value) {
    if (isBilibiliBangumiSourceUrl(props.sourceUrl)) {
      return props.sourceUrl.trim().toLowerCase().includes("/cheese/") ? "课堂视频" : "番剧视频";
    }

    if (isBilibiliPugvSpaceSource.value) {
      return "个人课题";
    }

    if (isBilibiliBangumiSpaceSource.value) {
      return "个人追番追剧";
    }

    if (isBilibiliSpaceSource.value) {
      return "up空间";
    }

    if (isBilibiliFavoriteSource.value) {
      return "收藏视频";
    }

    return props.downloadCollection ? "合集视频" : "单视频";
  }

  if (isYoutubeSource.value) {
    if (isYoutubeChannelSource.value) {
      return "频道视频";
    }

    if (props.downloadCollection || isYoutubePlaylistSourceUrl(props.sourceUrl)) {
      return "播放列表";
    }

    return "单视频";
  }

  return props.downloadCollection ? "合集模式" : "单视频";
});
const platformBrand = computed(() => {
  if (isBilibiliSource.value) {
    return {
      name: "B站",
      logo: bilibiliLogo,
      logoAlt: "B站 logo"
    };
  }

  if (isYoutubeSource.value) {
    return {
      name: "YouTube",
      logo: youtubeLogo,
      logoAlt: "YouTube logo"
    };
  }

  return null;
});

const previewAccessStatusLabel = computed(() => props.videoPreview?.accessStatusLabel?.trim() || "");
const isRestrictedAccessLabel = computed(() => (
  previewAccessStatusLabel.value === "充电专属"
  || previewAccessStatusLabel.value === "会员专享"
  || previewAccessStatusLabel.value === "付费"
));
const hasPreviewMediaFormats = computed(() => Boolean(
  props.videoPreview
  && (
    props.videoPreview.resolutionOptions.length > 0
    || props.videoPreview.audioQualityOptions.length > 0
  )
));
const isRestrictedWithoutFormats = computed(() => (
  !props.downloadCollection
  && isRestrictedAccessLabel.value
  && !hasPreviewMediaFormats.value
  && props.parseProgress >= 100
));

const isPreviewOptionsLoading = computed(() => {
  if (!props.videoPreview || props.downloadCollection || isRestrictedWithoutFormats.value) {
    return false;
  }

  if (props.mediaMode === "audio") {
    return props.videoPreview.containerOptions.length === 0
      && props.videoPreview.audioQualityOptions.length === 0
      && props.videoPreview.audioCodecOptions.length === 0;
  }

  if (props.mediaMode === "video") {
    return props.videoPreview.resolutionOptions.length === 0
      && props.videoPreview.containerOptions.length === 0
      && props.videoPreview.codecOptions.length === 0;
  }

  return props.videoPreview.resolutionOptions.length === 0
    && props.videoPreview.containerOptions.length === 0
    && props.videoPreview.audioQualityOptions.length === 0
    && props.videoPreview.codecOptions.length === 0
    && props.videoPreview.audioCodecOptions.length === 0;
});

/**
 * 为加载中的选项标签追加占位提示。
 */
function loadingLabel(label: string) {
  return [{ value: "", label }];
}

/**
 * 将音频容器选项固定为 M4A 与 MP3。
 */
function toImmediateAudioContainerOptions() {
  return AUDIO_DIALOG_CONTAINER_OPTIONS;
}

/**
 * 返回字段值的展示文本，缺失时回退到占位符。
 */
function displayValue(value?: string, fallback = "-") {
  if (isPreviewOptionsLoading.value) {
    return "加载中...";
  }
  return value || fallback;
}

const heroMetrics = computed(() => {
  if (isYoutubeChannelSource.value) {
    return [
      { label: "时长", value: props.formatDuration(props.videoPreview?.duration) },
      { label: "大小", value: props.formatBytes(props.dialogPreviewBytes) },
      { label: "分辨率", value: displayValue(props.dialogPreviewResolution) },
      { label: "格式", value: displayValue(props.dialogPreviewContainer) },
      { label: "播放量", value: formatViewCount(props.videoPreview?.viewCount) }
    ];
  }

  const customMetrics = props.videoPreview?.heroMetrics?.filter((item) => item.label?.trim());
  if (customMetrics?.length) {
    return customMetrics;
  }

  return [
    { label: "时长", value: props.formatDuration(props.videoPreview?.duration) },
    { label: "大小", value: props.formatBytes(props.dialogPreviewBytes) },
    { label: "分辨率", value: displayValue(props.dialogPreviewResolution) },
    { label: "格式", value: displayValue(props.dialogPreviewContainer) },
    { label: "播放量", value: formatViewCount(props.videoPreview?.viewCount) }
  ];
});

const useProfileHeroCover = computed(() => (
  isYoutubeChannelSource.value || Boolean(props.videoPreview?.heroMetrics?.length)
));
const useYoutubeChannelProfileMetricsLayout = computed(() => (
  false
));
const hideHeroParseStatus = computed(() => (
  isBilibiliSpaceSource.value
  || isBilibiliFavoriteSource.value
  || isYoutubeChannelSource.value
));
const hasEmptyMediaOptionsAfterParse = computed(() => (
  props.parseProgress >= 100
  && !props.parsingCollection
  && !props.videoPreview?.resolutionOptions.length
  && !props.videoPreview?.audioQualityOptions.length
));
const showParseStatus = computed(() => (
  !hideHeroParseStatus.value
  && (
    props.parsingCollection
    || (
      Boolean(props.parseMessage.trim())
      && (props.parseProgress < 100 || (hasEmptyMediaOptionsAfterParse.value && !isRestrictedWithoutFormats.value))
    )
  )
));
const parseStatusText = computed(() => (
  props.parsingCollection
    ? collectionProgressSummary.value
    : (props.parseMessage.trim() || "解析中...")
));

const emptyOptionPlaceholderLabel = computed(() => (
    props.parseProgress >= 100 && !props.parsingCollection ? "暂无可用" : "加载中..."
));

const resolutionOptions = computed(() => {
    const options = props.videoPreview?.resolutionOptions ?? [];
    if (!options.length) {
        return loadingLabel(emptyOptionPlaceholderLabel.value);
    }
    return [
        { value: HIGHEST_RESOLUTION_OPTION_VALUE, label: HIGHEST_RESOLUTION_OPTION_LABEL },
        ...options
    ];
});

const primaryQualityLabel = computed(() => (
  props.mediaMode === "audio" ? "音质" : "质量"
));

const primaryQualityValue = computed(() => (
  props.mediaMode === "audio" ? props.audioQuality : props.resolution
));

const primaryQualityOptions = computed(() => (
  props.mediaMode === "audio" ? audioQualityOptions.value : resolutionOptions.value
));

const containerOptions = computed(() => {
  const previewOptions = props.videoPreview?.containerOptions ?? [];
  if (props.mediaMode === "audio" && previewOptions.length > 0) {
    return toImmediateAudioContainerOptions();
  }
  return previewOptions.length ? previewOptions : loadingLabel(emptyOptionPlaceholderLabel.value);
});

const audioQualityOptions = computed(() => (
    props.videoPreview?.audioQualityOptions.length
        ? props.videoPreview.audioQualityOptions
        : loadingLabel(emptyOptionPlaceholderLabel.value)
));

const codecOptions = computed(() => (
    props.videoPreview?.codecOptions.length
        ? props.videoPreview.codecOptions
        : loadingLabel(emptyOptionPlaceholderLabel.value)
));

const audioCodecOptions = computed(() => (
    props.videoPreview?.audioCodecOptions.length
        ? props.videoPreview.audioCodecOptions
        : loadingLabel(emptyOptionPlaceholderLabel.value)
));
const audioTrackOptions = computed(() => (
    props.videoPreview?.audioTracks.length
        ? props.videoPreview.audioTracks.map((track) => ({
            value: track.id,
            label: track.language && track.language !== track.name
                ? `${track.name} (${track.language})`
                : track.name
          }))
        : []
));
const showAudioTrackOption = computed(() => (
    isYoutubeSource.value
    && props.mediaMode !== "video"
    && Boolean(props.videoPreview?.audioTracks.length)
));

const thumbnailOptions = computed(() => ([
  ...(props.videoPreview?.thumbnailOptions ?? [])
]));
const subtitleOptions = computed(() => (props.videoPreview?.subtitleOptions ?? []));
const subtitleFormatOptions = [
  { value: "srt", label: "SRT" },
  { value: "vtt", label: "VTT" },
  { value: "original", label: "原始格式" }
];
const hasSubtitleOptions = computed(() => subtitleOptions.value.length > 0);
const shouldShowSubtitleOption = computed(() => (
    isPreviewOptionsLoading.value || hasSubtitleOptions.value
));
const showBilibiliSubtitleOption = computed(() => isBilibiliSource.value && Boolean(props.videoPreview));
const showYoutubeSubtitleOption = computed(() => !isBilibiliSource.value && Boolean(props.videoPreview));
const showSubtitleToggle = computed(() => Boolean(props.videoPreview));
const subtitleToggleDisabled = computed(() => (
    isPreviewOptionsLoading.value || !hasSubtitleOptions.value
));
const downloadThumbnailEnabled = computed(() => Boolean(props.thumbnailFormat));
const subtitleEnabled = computed(() => props.selectedSubtitles.length > 0);

function accessStatusBadgeClass(label: string) {
  return resolveAccessStatusBadgeClass(label, isYoutubeSource.value);
}

const previewAccessStatusUnlocked = computed(() => (
  !props.downloadCollection && hasPreviewMediaFormats.value
));
const previewAccessStatusClass = computed(() => accessStatusBadgeClass(previewAccessStatusLabel.value));
const previewAccessStatusHint = computed(() => (
  resolveAccessStatusHintText(
    previewAccessStatusLabel.value,
    isYoutubeSource.value,
    previewAccessStatusUnlocked.value
  )
));
const restrictedAccessNoticeText = computed(() => (
  resolveRestrictedAccessNoticeText(previewAccessStatusLabel.value, isYoutubeSource.value)
));

const useGroupedCollectionPreview = computed(() => (
  isBilibiliBangumiSourceUrl(props.sourceUrl)
  || isBilibiliSpaceSource.value
  || isBilibiliFavoriteSource.value
  || isBilibiliPugvSpaceSource.value
  || isYoutubeChannelSource.value
));

const {
  expandedCollectionGroups,
  hasCollectionEntries,
  resolveCollectionGroupIconKind,
  shouldFlattenFavoriteFolderNormalGroup,
  shouldFlattenFavoriteFolderCollectionGroups,
  groupedCollectionEntries,
  bilibiliSpaceGroupedCollections,
  bilibiliFavoriteGroupedCollections,
  youtubeChannelGroupedCollections,
  showGroupedCollectionEntries,
  showBilibiliSpaceGroupedCollections,
  showBilibiliFavoriteGroupedCollections,
  showYoutubeChannelGroupedCollections,
  showCollectionSection,
  selectedCollectionCount,
  collectionParsingIncomplete,
  collectionProgressSummary,
  collectionSectionTitle,
  selectedCollectionUrlSet,
  toggleCollectionGroup,
  isCollectionGroupSelected,
  isCollectionParentGroupSelected,
  selectedCollectionGroupCount,
  selectedCollectionParentGroupCount,
  handleCollectionGroupSelectAll,
  handleCollectionParentGroupSelectAll,
  isFavoriteFolderSelected,
  handleFavoriteFolderSelectAll
} = useDownloadDialogCollectionGrouping({
  collectionEntries: () => props.collectionEntries,
  selectedCollectionUrls: () => props.selectedCollectionUrls,
  downloadCollection: () => props.downloadCollection,
  parsingCollection: () => props.parsingCollection,
  collectionParseError: () => props.collectionParseError,
  collectionTotalCount: () => props.collectionTotalCount,
  collectionParsedCount: () => props.collectionParsedCount,
  videoPreview: () => props.videoPreview,
  useGroupedCollectionPreview,
  isYoutubeSource,
  isYoutubeChannelSource,
  isBilibiliSpaceSource,
  isBilibiliFavoriteSource,
  isBilibiliFavoriteRootSource,
  isBilibiliBangumiSpaceSource,
  isBilibiliPugvSpaceSource,
  onCollectionEntryChange: (event, url) => props.onCollectionEntryChange(event, url),
  onCollectionEntriesChange: props.onCollectionEntriesChange
    ? (checked, entryKeys) => props.onCollectionEntriesChange?.(checked, entryKeys)
    : undefined
});

const startDownloadDisabled = computed(() => (
  props.submitting
  || isRestrictedWithoutFormats.value
  || (!props.downloadCollection && props.parseProgress < 100)
  || (props.downloadCollection && (
    collectionParsingIncomplete.value
    || selectedCollectionCount.value === 0
  ))
));
const selectedSubtitleSummary = computed(() => {
  if (!subtitleEnabled.value) {
    return "";
  }
  const formatLabel = subtitleFormatOptions.find((opt) => opt.value === props.subtitleFormat)?.label
    || props.subtitleFormat.toUpperCase();
  const embedSuffix = props.mediaMode !== "audio" && props.embedSubtitlesMode !== "off"
    ? " · 内嵌"
    : "";
  if (props.selectedSubtitles.length > 1) {
    return `(${props.selectedSubtitles.length} · ${formatLabel}${embedSuffix})`;
  }
  return `(${formatLabel}${embedSuffix})`;
});
const selectedSubtitleTooltip = computed(() => {
  if (!subtitleEnabled.value) {
    return subtitleToggleDisabled.value ? "当前视频未解析到可用字幕" : "点击开启并选择字幕";
  }
  const labels = props.selectedSubtitles.map((value) => (
    subtitleOptions.value.find((opt) => opt.value === value)?.label || value
  ));
  const formatLabel = subtitleFormatOptions.find((opt) => opt.value === props.subtitleFormat)?.label
    || props.subtitleFormat;
  return `已选字幕（${formatLabel}）：${labels.join("、")}`;
});
const subtitleModalOpen = ref(false);
const clipModalOpen = ref(false);
const showClipToggle = computed(() => !props.downloadCollection);
const clipToggleDisabled = computed(() => isPreviewOptionsLoading.value);
const clipSummaryText = computed(() => {
  if (!props.clipEnabled || props.clipStart === null || props.clipEnd === null) {
    return "";
  }
  const modeLabel = props.clipMode === "fast" ? "极速" : "精准";
  return `(${formatClipTimeDisplay(props.clipStart)}-${formatClipTimeDisplay(props.clipEnd)} · ${modeLabel})`;
});
const clipTooltipText = computed(() => {
  if (!props.clipEnabled || props.clipStart === null || props.clipEnd === null) {
    return "点击设置时间片裁剪范围与模式";
  }
  const modeLabel = props.clipMode === "fast" ? "极速模式" : "精准模式";
  const assetLabel = props.clipSubtitleDanmakuMode === "skip"
    ? "跳过字幕/弹幕"
    : props.clipSubtitleDanmakuMode === "full"
      ? "字幕/弹幕下载全片"
      : "字幕/弹幕同步裁剪";
  return `时间片：${formatClipTimeDisplay(props.clipStart)} ~ ${formatClipTimeDisplay(props.clipEnd)}（${modeLabel} · ${assetLabel}）`;
});

function openClipModal() {
  if (!showClipToggle.value || clipToggleDisabled.value) {
    return;
  }
  props.onFocus();
  clipModalOpen.value = true;
}

function closeClipModal() {
  clipModalOpen.value = false;
}

function handleClipToggleChange(event: Event) {
  const input = event.target as HTMLInputElement | null;
  if (clipToggleDisabled.value) {
    if (input) {
      input.checked = props.clipEnabled;
    }
    return;
  }
  const checked = input?.checked ?? false;
  if (checked) {
    // 保持复选框严格受控：在弹窗内点击“应用时间片”前不改变勾选视觉状态，避免取消弹窗后出现假勾选
    if (input) {
      input.checked = props.clipEnabled;
    }
    openClipModal();
  } else {
    props.onClipSettingsChange({ clipEnabled: false });
    closeClipModal();
  }
}

function handleClipItemClick() {
  if (clipToggleDisabled.value) {
    return;
  }
  openClipModal();
}
const subtitleModalOptions = computed(() => {
  if (isPreviewOptionsLoading.value) {
    return [];
  }
  return subtitleOptions.value;
});

/**
 * 处理字幕选择结果（支持多选切换）。
 */
function handleSubtitleSelection(value: string) {
  props.onSubtitleChange(value);
}

/**
 * 打开字幕modal。
 */
function openSubtitleModal() {
  if (!showSubtitleToggle.value || subtitleToggleDisabled.value) {
    return;
  }
  props.onFocus();
  subtitleModalOpen.value = true;
}

/**
 * 关闭字幕modal。
 */
function closeSubtitleModal() {
  subtitleModalOpen.value = false;
}

/**
 * 处理字幕开关change。
 */
function handleSubtitleToggleChange(event: Event) {
  if (subtitleToggleDisabled.value) {
    return;
  }
  const checked = (event.target as HTMLInputElement | null)?.checked ?? false;
  props.onSubtitleEnabledChange(checked);
  if (checked) {
    openSubtitleModal();
  } else {
    closeSubtitleModal();
  }
}

/**
 * 处理字幕itemclick：未开启时点击文字区域也会同步开启并弹出字幕设置。
 */
function handleSubtitleItemClick() {
  if (subtitleToggleDisabled.value) {
    return;
  }
  if (!subtitleEnabled.value) {
    props.onSubtitleEnabledChange(true);
  }
  openSubtitleModal();
}

/**
 * 处理标题输入框。
 */
function handleTitleInput(event: Event) {
  const target = event.target as HTMLTextAreaElement;
  resizeTitleEditor(target);
  props.onTitleChange(target.value);
}

/**
 * 根据内容高度调整标题输入框的尺寸。
 */
function resizeTitleEditor(target: HTMLTextAreaElement) {
  target.style.height = "auto";
  target.style.height = `${target.scrollHeight}px`;
}

/**
 * 重新计算当前标题输入框的显示高度。
 */
function resizeCurrentTitleEditor() {
  if (titleEditorRef.value) {
    resizeTitleEditor(titleEditorRef.value);
  }
}

function handleDialogClose(source: string, _event?: Event) {
  props.onClose(source);
}

watch(
    () => props.open,
    async (open) => {
      if (open) {
        await nextTick();
        void centerDialog();
        resizeCurrentTitleEditor();
        keepDialogInView();
      } else {
        subtitleModalOpen.value = false;
        clipModalOpen.value = false;
      }
    },
    { immediate: true }
);

watch(
    () => props.videoPreview?.title,
    async () => {
      await nextTick();
      resizeCurrentTitleEditor();
      keepDialogInView();
    }
);
</script>

<template>
  <div
      v-if="open"
      class="dialog-layer"
      :class="{
        'theme-light': isLightTheme,
        'theme-custom-light': isCustomLightTheme,
        'theme-custom-dark': isCustomDarkTheme,
        'window-mode': windowMode
      }"
  >
    <div
        ref="dialogRef"
        class="dialog-panel"
        :class="{ dragging }"
        :style="dialogStyle"
        @click.stop
    >
      <div class="dialog-drag-region dialog-drag-region-top" @pointerdown="handleDragStart"></div>
      <button
          v-if="windowMode"
          type="button"
          class="dialog-window-close"
          aria-label="关闭下载弹窗"
          @pointerdown.stop
          @click="handleDialogClose('window-close-button', $event)"
      >
        ×
      </button>
      <div v-if="platformBrand" class="dialog-platform-badge">
        <img :src="platformBrand.logo" :alt="platformBrand.logoAlt" class="dialog-platform-badge-logo" />
        <span>下载选项</span>
      </div>
      <div class="dialog-content">
        <div
            v-if="videoPreview"
            :class="['hero-card', { 'hero-card-profile': useProfileHeroCover }]"
        >
          <div :class="['hero-cover-wrap', { 'hero-cover-wrap-avatar': useProfileHeroCover }]">
            <img
                v-if="videoPreview.thumbnail"
                :src="normalizeThumbnailUrl(videoPreview.thumbnail)"
                :alt="videoPreview.title || '视频封面'"
                :class="['hero-cover', { 'hero-cover-avatar': useProfileHeroCover }]"
                referrerpolicy="no-referrer"
            />
            <div v-else class="hero-cover placeholder-cover">封面</div>
          </div>

          <div class="hero-main">
            <div class="hero-title-row">
              <textarea
                  ref="titleEditorRef"
                  class="hero-title hero-title-editor"
                  :value="videoPreview.title || '等待解析标题'"
                  rows="1"
                  wrap="soft"
                  aria-label="下载文件标题"
                  @input="handleTitleInput"
                  @focus="(event) => resizeTitleEditor(event.target as HTMLTextAreaElement)"
                  @pointerdown.stop
              ></textarea>
              <span class="hero-mode-badge">{{ heroModeBadgeLabel }}</span>
            </div>

            <div v-if="previewAccessStatusLabel" class="hero-access-status">
              <span :class="['task-access-badge', previewAccessStatusClass]">
                {{ previewAccessStatusLabel }}
              </span>
              <span
                v-if="previewAccessStatusHint"
                :class="['task-access-hint', { 'task-access-hint-unlocked': previewAccessStatusUnlocked }]"
              >
                {{ previewAccessStatusHint }}
              </span>
            </div>

            <div v-if="showParseStatus" class="helper-text collection-loading hero-parse-status">
              <span class="loading-spinner" aria-hidden="true"></span>
              <span>{{ parseStatusText }}</span>
            </div>

            <div :class="['hero-metrics', { 'hero-metrics-channel-profile': useYoutubeChannelProfileMetricsLayout }]">
              <div
                  v-for="metric in heroMetrics"
                  :key="metric.label"
                  class="metric-chip"
              >
                <span class="metric-label">{{ metric.label }}</span>
                <strong>{{ metric.value || "-" }}</strong>
              </div>
            </div>
          </div>
        </div>

        <DownloadDialogCollectionSection
            v-if="showCollectionSection"
            :collection-section-title="collectionSectionTitle"
            :collection-select-all="collectionSelectAll"
            :collection-entries="collectionEntries"
            :has-collection-entries="hasCollectionEntries"
            :parsing-collection="parsingCollection"
            :collection-parse-error="collectionParseError"
            :collection-progress-summary="collectionProgressSummary"
            :is-youtube-source="isYoutubeSource"
            :is-bilibili-pugv-space-source="isBilibiliPugvSpaceSource"
            :show-bilibili-space-grouped-collections="showBilibiliSpaceGroupedCollections"
            :show-bilibili-favorite-grouped-collections="showBilibiliFavoriteGroupedCollections"
            :show-youtube-channel-grouped-collections="showYoutubeChannelGroupedCollections"
            :show-grouped-collection-entries="showGroupedCollectionEntries"
            :expanded-collection-groups="expandedCollectionGroups"
            :selected-collection-url-set="selectedCollectionUrlSet"
            :grouped-collection-entries="groupedCollectionEntries"
            :bilibili-space-grouped-collections="bilibiliSpaceGroupedCollections"
            :bilibili-favorite-grouped-collections="bilibiliFavoriteGroupedCollections"
            :youtube-channel-grouped-collections="youtubeChannelGroupedCollections"
            :format-duration="formatDuration"
            :resolve-collection-group-icon-kind="resolveCollectionGroupIconKind"
            :should-flatten-favorite-folder-normal-group="shouldFlattenFavoriteFolderNormalGroup"
            :should-flatten-favorite-folder-collection-groups="shouldFlattenFavoriteFolderCollectionGroups"
            :toggle-collection-group="toggleCollectionGroup"
            :is-collection-group-selected="isCollectionGroupSelected"
            :is-collection-parent-group-selected="isCollectionParentGroupSelected"
            :selected-collection-group-count="selectedCollectionGroupCount"
            :selected-collection-parent-group-count="selectedCollectionParentGroupCount"
            :handle-collection-group-select-all="handleCollectionGroupSelectAll"
            :handle-collection-parent-group-select-all="handleCollectionParentGroupSelectAll"
            :is-favorite-folder-selected="isFavoriteFolderSelected"
            :handle-favorite-folder-select-all="handleFavoriteFolderSelectAll"
            :on-collection-select-all-change="onCollectionSelectAllChange"
            :on-collection-entry-change="onCollectionEntryChange"
        />

        <section ref="parameterSectionRef" class="dialog-section parameter-section">
          <div class="section-head">
            <div class="section-head-copy section-head-copy-platform">
              <div v-if="platformBrand" class="section-platform-title">
                <img :src="platformBrand.logo" :alt="platformBrand.logoAlt" class="section-platform-title-logo" />
                <p class="section-kicker">下载选项</p>
              </div>
              <p v-else class="section-kicker">下载选项</p>
            </div>
          </div>

          <div v-if="isRestrictedWithoutFormats" class="restricted-access-banner" role="status">
            <div class="restricted-access-banner-copy">
              <strong class="restricted-access-banner-title">
                {{ previewAccessStatusLabel }} · 暂无法解析音视频流
              </strong>
              <p class="restricted-access-banner-desc">{{ restrictedAccessNoticeText }}</p>
            </div>
            <button
              type="button"
              class="ghost-btn restricted-access-retry-btn"
              :disabled="submitting"
              @click="onRefreshPreview"
            >
              重新解析
            </button>
          </div>

          <div class="parameter-ribbon">
          <div class="parameter-module">
            <div class="parameter-row parameter-row-primary">
              <div class="inline-option-group">
                <span class="inline-option-prefix">下载</span>
                <CenteredSelect
                    class="download-dialog-option-select"
                    variant="inline"
                    :model-value="mediaMode"
                    :options="mediaModeOptions"
                    @pointerdown="onFocus"
                    @update:model-value="onMediaModeChange($event as MediaMode)"
                />
              </div>
              <div class="inline-option-group">
                <span class="inline-option-prefix">{{ primaryQualityLabel }}</span>
                <CenteredSelect
                    class="download-dialog-option-select"
                    variant="inline"
                    :model-value="primaryQualityValue"
                    :options="primaryQualityOptions"
                    :disabled="isPreviewOptionsLoading"
                    @pointerdown="onFocus"
                    @update:model-value="mediaMode === 'audio' ? onAudioQualityChange($event as string) : onResolutionChange($event as string)"
                />
              </div>
              <div v-if="!isBilibiliSource && mediaMode !== 'audio'" class="inline-option-group">
                <span class="inline-option-prefix">格式</span>
                <CenteredSelect
                    class="download-dialog-option-select"
                    variant="inline"
                    :model-value="container"
                    :options="containerOptions"
                    :disabled="isPreviewOptionsLoading"
                    @pointerdown="onFocus"
                    @update:model-value="onContainerChange"
                />
              </div>
            </div>
          </div>

          <div class="parameter-module">
            <div class="parameter-row parameter-row-codecs">
              <div class="inline-option-group" v-if="mediaMode === 'av'">
                <span class="inline-option-prefix">音质</span>
                <CenteredSelect
                    class="download-dialog-option-select"
                    variant="inline"
                    :model-value="audioQuality"
                    :options="audioQualityOptions"
                    :disabled="isPreviewOptionsLoading"
                    @pointerdown="onFocus"
                    @update:model-value="onAudioQualityChange"
                />
              </div>
              <div class="inline-option-group" v-if="mediaMode !== 'audio'">
                <span class="inline-option-prefix">视频编码</span>
                <CenteredSelect
                    class="download-dialog-option-select"
                    variant="inline"
                    :model-value="codec"
                    :options="codecOptions"
                    :disabled="isPreviewOptionsLoading"
                    @pointerdown="onFocus"
                    @update:model-value="onCodecChange"
                />
              </div>
              <div class="inline-option-group" v-if="mediaMode !== 'video'">
                <span class="inline-option-prefix">音频编码</span>
                <CenteredSelect
                    class="download-dialog-option-select"
                    variant="inline"
                    :model-value="audioCodec"
                    :options="audioCodecOptions"
                    :disabled="isPreviewOptionsLoading"
                    @pointerdown="onFocus"
                    @update:model-value="onAudioCodecChange"
                />
              </div>
              <div class="inline-option-group" v-if="mediaMode === 'audio'">
                <span class="inline-option-prefix">格式</span>
                <CenteredSelect
                    class="download-dialog-option-select"
                    variant="inline"
                    :model-value="container"
                    :options="containerOptions"
                    :disabled="isPreviewOptionsLoading"
                    @pointerdown="onFocus"
                    @update:model-value="onContainerChange"
                />
              </div>
              <div class="inline-option-group" v-if="showAudioTrackOption">
                <span class="inline-option-prefix">音轨</span>
                <CenteredSelect
                    class="download-dialog-option-select"
                    variant="inline"
                    :model-value="selectedAudioTrackId"
                    :options="audioTrackOptions"
                    @pointerdown="onFocus"
                    @update:model-value="onAudioTrackChange"
                />
              </div>
            </div>
          </div>

          <div class="parameter-module">
            <div
                class="parameter-row parameter-row-secondary"
                :class="{
                  'parameter-row-secondary-youtube': !isBilibiliSource,
                  'parameter-row-secondary-bilibili': isBilibiliSource
                }"
            >
              <div
                  class="inline-option-group inline-option-toggle inline-option-media-extra"
                  :class="{
                    'inline-option-media-extra-youtube': !isBilibiliSource,
                    'inline-option-media-extra-youtube-thumbnail': !isBilibiliSource
                  }"
              >
                <div class="bilibili-option-item">
                  <span class="bilibili-option-label">封面</span>
                  <input
                    class="bilibili-option-checkbox"
                    type="checkbox"
                    :checked="downloadThumbnailEnabled"
                    :disabled="isPreviewOptionsLoading || thumbnailOptions.length === 0"
                    @change="onDownloadThumbnailChange(($event.target as HTMLInputElement).checked)"
                  />
                </div>
              </div>
              <div v-if="isBilibiliSource" class="bilibili-option-item">
                <span class="bilibili-option-label">弹幕</span>
                <input
                  class="bilibili-option-checkbox"
                  type="checkbox"
                  :checked="downloadDanmaku"
                  :disabled="isPreviewOptionsLoading"
                  @change="onDownloadDanmakuChange(($event.target as HTMLInputElement).checked)"
                />
              </div>
              <div
                  v-if="showSubtitleToggle"
                  class="bilibili-option-item bilibili-option-item-subtitle-toggle"
                  :class="{
                    'youtube-option-item-subtitle-toggle': !isBilibiliSource,
                    'bilibili-option-item-subtitle-toggle-active': subtitleEnabled,
                    'bilibili-option-item-subtitle-toggle-disabled': subtitleToggleDisabled
                  }"
                  :title="selectedSubtitleTooltip"
                  @click="handleSubtitleItemClick"
              >
                <span class="bilibili-option-label">
                  字幕<span v-if="selectedSubtitleSummary" class="subtitle-toggle-summary">{{ selectedSubtitleSummary }}</span>
                </span>
                <input
                    class="bilibili-option-checkbox"
                    type="checkbox"
                    :checked="subtitleEnabled"
                    :disabled="subtitleToggleDisabled"
                    @click.stop
                    @change.stop="handleSubtitleToggleChange"
                />
              </div>
              <div
                  v-if="showClipToggle"
                  class="bilibili-option-item bilibili-option-item-subtitle-toggle bilibili-option-item-clip-toggle"
                  :class="{
                    'youtube-option-item-subtitle-toggle': !isBilibiliSource,
                    'bilibili-option-item-subtitle-toggle-active': clipEnabled,
                    'bilibili-option-item-subtitle-toggle-disabled': clipToggleDisabled
                  }"
                  :title="clipTooltipText"
                  @click="handleClipItemClick"
              >
                <span class="bilibili-option-label">
                  时间片<span v-if="clipSummaryText" class="subtitle-toggle-summary">{{ clipSummaryText }}</span>
                </span>
                <input
                    class="bilibili-option-checkbox"
                    type="checkbox"
                    :checked="clipEnabled"
                    :disabled="clipToggleDisabled"
                    @click.stop
                    @change.stop="handleClipToggleChange"
                />
              </div>
            </div>
          </div>
          </div>
        </section>
      </div>

      <div class="dialog-footer">
        <div class="inline-actions grid-actions">
          <button
            type="button"
            class="ghost-btn footer-btn"
            @click="handleDialogClose('footer-cancel-button', $event)"
          >
            取消
          </button>
          <button
              type="button"
              class="primary-btn footer-btn footer-primary-btn"
              :disabled="startDownloadDisabled"
              @click="onStartDownload"
          >
            {{ submitting ? "启动中..." : "确认下载" }}
          </button>
        </div>
      </div>

    </div>
  </div>
  <DownloadDialogSubtitleModal
      :open="open"
      :subtitle-modal-open="subtitleModalOpen"
      :is-light-theme="isLightTheme"
      :is-custom-light-theme="isCustomLightTheme"
      :is-custom-dark-theme="isCustomDarkTheme"
      :is-bilibili-source="isBilibiliSource"
      :is-preview-options-loading="isPreviewOptionsLoading"
      :show-embed-subtitles-option="mediaMode !== 'audio'"
      :subtitle-format="subtitleFormat"
      :subtitle-format-options="subtitleFormatOptions"
      :embed-subtitles-mode="embedSubtitlesMode"
      :subtitle-modal-options="subtitleModalOptions"
      :selected-subtitles="selectedSubtitles"
      :on-close="closeSubtitleModal"
      :on-subtitle-format-change="onSubtitleFormatChange"
      :on-embed-subtitles-mode-change="onEmbedSubtitlesModeChange"
      :on-subtitle-selection="handleSubtitleSelection"
  />
  <DownloadDialogClipModal
      :open="open"
      :clip-modal-open="clipModalOpen"
      :is-light-theme="isLightTheme"
      :is-custom-light-theme="isCustomLightTheme"
      :is-custom-dark-theme="isCustomDarkTheme"
      :is-bilibili-source="isBilibiliSource"
      :video-duration="videoPreview?.duration"
      :clip-enabled="clipEnabled"
      :clip-start="clipStart"
      :clip-end="clipEnd"
      :clip-mode="clipMode"
      :clip-subtitle-danmaku-mode="clipSubtitleDanmakuMode"
      :on-close="closeClipModal"
      :on-clip-settings-change="onClipSettingsChange"
  />
</template>

<style scoped src="./DownloadDialog.css"></style>
