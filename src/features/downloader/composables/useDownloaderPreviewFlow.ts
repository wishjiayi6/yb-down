import { computed, onBeforeUnmount, ref, watch, type Ref } from "vue";
import type {
  BiliCdnMode,
  BiliCollectionParseMode,
  BiliParseMode,
  BilibiliFavoriteParseScope,
  BilibiliSpaceParseScope,
  BiliSubtitlePreset,
  CollectionChoiceState,
  CollectionDoneEvent,
  CollectionEntryEvent,
  CollectionErrorEvent,
  CollectionProgressEvent,
  ConcurrentFragmentsOption,
  ConcurrentFragmentsSettingOption,
  CustomThemePreset,
  DefaultAudioCodecPreset,
  DefaultAudioQualityPreset,
  DefaultContainerPreset,
  DefaultResolutionPreset,
  DefaultSubtitlePreset,
  DefaultThumbnailPreset,
  DefaultVideoCodecPreset,
  DownloadNamingTemplates,
  DownloadDialogItem,
  DownloadDialogWindowPayload,
  DownloadTask,
  HardwareAccelMode,
  MediaMode,
  ParseTaskItem,
  PreviewDoneEvent,
  PreviewErrorEvent,
  PreviewProgressEvent,
  ProgressSection,
  PreviewWindowMode,
  ProxyMode,
  RuntimeDownloadPreferences,
  SubtitleFormat,
  ThemeBackgroundMode,
  VideoPreview,
  YoutubeCollectionRequestPacingMode,
  YoutubeChannelParseScope,
  VideoPreviewEntry,
  ViewTab
} from "../types";
import {
  closeDownloadDialogWindow,
  openDownloadDialogWindow,
  syncDownloadDialogWindow
} from "../../download/dialogWindow";
import {
  DEFAULT_SUBTITLE_FORMAT,
  DEFAULT_SUBTITLE_VALUE,
  HIGHEST_RESOLUTION_OPTION_VALUE,
  MAX_HISTORY_TASKS
} from "../constants";
import {
  getClipboardText,
  getVideoPreview,
  probeCollectionLink,
  startCollectionPreview,
  startVideoPreview,
  cancelPreviewSession as cancelPreviewSessionCommand
} from "../../../shared/tauri/preview";
import {
  startDownload as startDownloadCommand,
  startDownloadCollection as startDownloadCollectionCommand
} from "../../../shared/tauri/downloads";
import {
  isBilibiliBangumiSourceUrl,
  isBilibiliBangumiSpaceSourceUrl,
  isBilibiliFavoriteRootSourceUrl,
  extractSupportedClipboardUrl,
  isBilibiliFavoriteSourceUrl,
  isBilibiliPugvSpaceSourceUrl,
  isBilibiliSourceUrl,
  isBilibiliSpaceSourceUrl,
  resolveBilibiliSpaceDirectParseScope,
  isLikelyYoutubeCollectionUrl,
  isMatchedBilibiliCollectionEntry,
  isYoutubePlaylistSourceUrl,
  resolveYoutubeChannelDirectParseScope,
  isYoutubeChannelSourceUrl,
  isYoutubeSourceUrl
} from "../utils/sourceUrls";
import {
  isYoutubeSubtitlePresetValue,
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
  resolveVideoCodecPresetValue,
  type SubtitleSelectionSettings
} from "./downloadDialogOptionResolvers";
import {
  buildInitialParseMessage,
  summarizePreviewOptionState,
  syncDialogOptionsForPreview
} from "./previewFlowDialogOptions";
import {
  buildDownloadArgs as buildDownloadArgsValue,
  buildEffectiveDownloadNamingTemplates,
  buildExtraArgs as buildExtraArgsValue,
  buildPreviewRequest as buildPreviewRequestValue,
  buildCookiesFileValue,
  buildCookiesFromBrowserValue,
  buildDialogPreset,
  buildProxyRequest,
  resolveBiliCdnHost,
  resolveConcurrentFragments,
  isHighestResolutionPresetEnabled as isHighestResolutionPresetEnabledForSettings,
  sanitizeDialogPreset,
  shouldAutoStartBilibiliPreset as shouldAutoStartBilibiliPresetForSettings,
  shouldAutoStartYoutubePreset as shouldAutoStartYoutubePresetForSettings,
  shouldRelaxBilibiliYtDlpFilters as shouldRelaxBilibiliYtDlpFiltersForSettings,
  shouldShowParseTask as shouldShowParseTaskForSettings
} from "./previewFlowRequestBuilders";
import {
  buildDialogWindowState as buildDialogWindowStateValue,
  dialogPreviewBytesFor,
  dialogPreviewContainer,
  dialogPreviewNeedsOptionRefresh,
  dialogPreviewResolution,
  dialogPreviewThumbnailFormat,
  isDialogPreviewEstimateAlignedWithSelection,
} from "./previewFlowDialogState";
import { createPendingPreview, syncDynamicOptions } from "./useDownloaderState";
import { useDownloadDialogWindowLifecycle } from "./useDownloadDialogWindowLifecycle";
import {
  collectionEntrySelectionKey,
  hasYoutubeBotGuardText,
  mergeChannelPreviewProfile,
  mergeHeroMetrics,
  normalizeAudioContainerValue,
  normalizePreviewUrl,
  resolveContainerValueForMediaMode,
  shouldPreserveYoutubeChannelIdentity
} from "./previewFlowProfileHelpers";
import { createPreviewFlowDialogActions } from "./previewFlowDialogActions";
import { createPreviewFlowEventHandlers } from "./previewFlowEventHandlers";

interface SearchFormState {
  url: string;
  outputDir: string;
}

interface DownloadOptionsState {
  downloadCollection: boolean;
  container: string;
}

interface SettingsState extends SubtitleSelectionSettings {
  themeBackground: ThemeBackgroundMode;
  customThemePreset: CustomThemePreset;
  biliCookiesFromBrowser: string;
  biliCookiesFromBrowserProfile: string;
  youtubeCookieMode: "browser" | "file";
  youtubeCookiesFromBrowser: string;
  youtubeCookiesFromBrowserProfile: string;
  youtubeCookiesFile: string;
  youtubePoTokenProviderEnabled: boolean;
  previewWindowMode: PreviewWindowMode;
  proxyMode: ProxyMode;
  httpsProxyAddress: string;
  httpsProxyPort: string;
  httpsProxyUsername: string;
  httpsProxyPassword: string;
  socketProxyAddress: string;
  socketProxyPort: string;
  socketProxyUsername: string;
  socketProxyPassword: string;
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
  downloadNamingTemplates: DownloadNamingTemplates;
  youtubeNamingOuterFolder: boolean;
  youtubeNamingSubFolder: boolean;
  youtubeNamingFileName: boolean;
  youtubeCollectionRequestPacingMode: YoutubeCollectionRequestPacingMode;
  biliParseMode: BiliParseMode;
  biliCdnMode: BiliCdnMode;
  biliCommercialCdnHost: string;
  biliCustomCdnHost: string;
  biliCollectionParseMode: BiliCollectionParseMode;
  hardwareAccel: HardwareAccelMode;
  biliDirectConcurrentFragments: ConcurrentFragmentsSettingOption;
  ytDlpConcurrentFragments: ConcurrentFragmentsSettingOption;
}

interface UseDownloaderPreviewFlowOptions {
  currentTab: Ref<ViewTab>;
  task: Ref<DownloadTask | null>;
  activeTasks: Ref<DownloadTask[]>;
  history: Ref<DownloadTask[]>;
  selectedTaskId: Ref<string | null>;
  progressSection: Ref<ProgressSection>;
  searchForm: SearchFormState;
  settings: SettingsState;
  runtimeDownloadPreferences: RuntimeDownloadPreferences;
  downloadOptions: DownloadOptionsState;
  actionMessage: Ref<string>;
  appendLog: (line: string) => void;
  hideContextMenu: () => void;
  recommendHardwareAccel: () => { mode: HardwareAccelMode; hint: string };
}

interface YoutubeVerificationPrompt {
  url: string;
  message: string;
}

const DIALOG_CLOSE_GUARD_MS = 400;

/** 管理视频预览、解析任务和下载对话框的完整流程。 */
export function useDownloaderPreviewFlow(options: UseDownloaderPreviewFlowOptions) {
  const {
    currentTab,
    task,
    activeTasks,
    history,
    selectedTaskId,
    progressSection,
    searchForm,
    settings,
    runtimeDownloadPreferences,
    downloadOptions,
    actionMessage,
    appendLog,
    hideContextMenu,
    recommendHardwareAccel
  } = options;

  const parseTasks = ref<ParseTaskItem[]>([]);
  const downloadDialogs = ref<DownloadDialogItem[]>([]);
  const pendingCollectionChoices = ref<CollectionChoiceState[]>([]);
  const youtubeVerificationPrompt = ref<YoutubeVerificationPrompt | null>(null);
  const collectionChoice = computed<CollectionChoiceState>(() => (
      pendingCollectionChoices.value[0] ?? {
        id: "",
        open: false,
        url: "",
        mode: "collection",
        parseTaskId: undefined,
        title: undefined,
        entryCount: undefined,
        probing: false
      }
  ));
  const cancelledPreviewSessions = new Set<string>();
  const dialogPreviewRefreshVersions = new Map<string, number>();
  const dialogPreviewInflightUrls = new Map<string, string>();
  const dialogPreviewResolvedUrls = new Map<string, string>();
  const dialogOpenedAtTimestamps = new Map<string, number>();
  const openedYoutubeVerificationSignatures = new Set<string>();
  const activePreviewUrls = new Map<string, string>();

  /**
   * 触发对应提示或异常状态。
   */
  function raiseYoutubeVerificationPrompt(url: string, message: string) {
    const normalizedUrl = url.trim();
    if (!isYoutubeSourceUrl(normalizedUrl) || !hasYoutubeBotGuardText(message)) return;
    youtubeVerificationPrompt.value = {
      url: normalizedUrl,
      message
    };
  }

  /**
   * 关闭对应提示或临时状态。
   */
  function dismissYoutubeVerificationPrompt() {
    youtubeVerificationPrompt.value = null;
  }

  /**
   * 判断是否存在活动中的预览链接。
   */
  function hasActivePreviewUrl(url: string) {
    const normalizedUrl = normalizePreviewUrl(url);
    if (!normalizedUrl) return false;
    return [...activePreviewUrls.values()].some((value) => value === normalizedUrl);
  }

  /**
   * 登记活动中的预览链接。
   */
  function registerActivePreviewUrl(sessionId: string, url: string) {
    const normalizedUrl = normalizePreviewUrl(url);
    if (!normalizedUrl) return;
    activePreviewUrls.set(sessionId, normalizedUrl);
  }

  /**
   * 替换活动中的预览sessionid。
   */
  function replaceActivePreviewSessionId(previousSessionId: string, nextSessionId: string) {
    const normalizedUrl = activePreviewUrls.get(previousSessionId);
    if (!normalizedUrl) return;
    activePreviewUrls.delete(previousSessionId);
    activePreviewUrls.set(nextSessionId, normalizedUrl);
  }

  /**
   * 释放活动中的预览链接。
   */
  function releaseActivePreviewUrl(sessionId: string | null | undefined) {
    if (!sessionId) return;
    activePreviewUrls.delete(sessionId);
  }

  /** 判断当前对话框是否应自动应用 B 站预设并启动下载。 */
  function shouldAutoStartBilibiliPreset(item: DownloadDialogItem) {
    return shouldAutoStartBilibiliPresetForSettings(settings, item);
  }

  /** 判断当前对话框是否应自动应用 YouTube 预设并启动下载。 */
  function shouldAutoStartYoutubePreset(item: DownloadDialogItem) {
    return shouldAutoStartYoutubePresetForSettings(settings, item);
  }

  /** 判断当前链接是否启用了最高分辨率优先策略。 */
  function isHighestResolutionPresetEnabled(url: string) {
    return isHighestResolutionPresetEnabledForSettings(settings, url);
  }

  /** 判断当前链接是否需要显示解析任务进度。 */
  function shouldShowParseTask(url: string) {
    return shouldShowParseTaskForSettings(settings, url);
  }

  /** 读取系统剪贴板文本内容。 */
  async function readClipboardText() {
    return getClipboardText();
  }

  /** 构建当前设置下的下载附加参数。 */
  function buildDownloadArgs() {
    return buildDownloadArgsValue(settings.extraArgs, settings.youtubePoTokenProviderEnabled, searchForm.url);
  }

  /** 构建预览阶段使用的附加参数。 */
  function buildExtraArgs() {
    return buildExtraArgsValue(settings.extraArgs, settings.youtubePoTokenProviderEnabled, searchForm.url);
  }

  /** 判断当前链接是否需要放宽 B 站 yt-dlp 的过滤选项。 */
  function shouldRelaxBilibiliYtDlpFilters(url: string) {
    return shouldRelaxBilibiliYtDlpFiltersForSettings(settings, url);
  }

  function shouldOpenBilibiliFavoriteDialogEarly(url: string) {
    return isBilibiliFavoriteSourceUrl(url) && settings.biliParseMode !== "yt-dlp";
  }

  function shouldDelayBilibiliFavoriteDialogUntilOptionsReady(item: DownloadDialogItem) {
    return item.downloadCollection
      && isBilibiliFavoriteSourceUrl(item.sourceUrl)
      && settings.biliParseMode === "yt-dlp";
  }

  function shouldOpenBilibiliBangumiDialogEarly(url: string) {
    if (!isBilibiliBangumiSourceUrl(url) && !isBilibiliBangumiSpaceSourceUrl(url)) {
      return false;
    }

    if (settings.biliParseMode === "yt-dlp") {
      return false;
    }

    return true;
  }

  /** 按当前链接特性清理不适用的对话框预设值。 */
  function sanitizeDialogPreset(
      preset: ReturnType<typeof buildDialogPreset>,
      url: string,
      preserveSelectedOptionalFilters = false
  ) {
    if (!shouldRelaxBilibiliYtDlpFilters(url)) {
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

  /** 构建当前预览请求对象。 */
  function buildPreviewRequest(
      downloadCollection = downloadOptions.downloadCollection,
      url = searchForm.url,
      youtubeChannelParseScope?: YoutubeChannelParseScope,
      bilibiliSpaceParseScope?: BilibiliSpaceParseScope,
      bilibiliFavoriteParseScope?: BilibiliFavoriteParseScope
  ) {
    return buildPreviewRequestValue({
      settings,
      searchForm,
      runtimeDownloadPreferences,
      downloadOptions,
      downloadCollection,
      url,
      youtubeChannelParseScope,
      bilibiliSpaceParseScope,
      bilibiliFavoriteParseScope
    });
  }

  /** 根据当前设置创建一个新的下载对话框数据对象。 */
  function createDialogItem(
      previewSessionId: string,
      sourceUrl = searchForm.url,
      downloadCollection = downloadOptions.downloadCollection
  ): DownloadDialogItem {
    const recommended = recommendHardwareAccel();
    const initialHardwareAccel = settings.hardwareAccel !== "disabled"
        ? settings.hardwareAccel
        : recommended.mode;
    const initialDialogOptions = sanitizeDialogPreset(
        buildDialogPreset(settings, downloadOptions, sourceUrl),
        sourceUrl
    );
    return {
      id: previewSessionId,
      previewSessionId,
      collectionSessionId: null,
      sourceUrl,
      open: false,
      outputDir: searchForm.outputDir,
      cookiesFromBrowser: buildCookiesFromBrowserValue(settings, sourceUrl),
      cookiesFile: buildCookiesFileValue(settings, sourceUrl),
      extraArgs: buildExtraArgsValue(settings.extraArgs, settings.youtubePoTokenProviderEnabled, sourceUrl),
      hardwareAccel: initialHardwareAccel,
      videoPreview: null,
      parseProgress: 0,
      parseMessage: "",
      customTitle: "",
      parsingCollection: false,
      collectionParsedCount: 0,
      collectionTotalCount: 0,
      collectionParseError: "",
      collectionEntries: [],
      selectedCollectionUrls: [],
      collectionSelectAll: true,
      mediaMode: initialDialogOptions.mediaMode,
      downloadCollection,
      downloadModeLocked: true,
      resolution: initialDialogOptions.resolution,
      container: initialDialogOptions.container,
      audioQuality: initialDialogOptions.audioQuality,
      codec: initialDialogOptions.codec,
      audioCodec: initialDialogOptions.audioCodec,
      selectedAudioTrackId: "",
      downloadDanmaku: initialDialogOptions.downloadDanmaku,
      thumbnailFormat: initialDialogOptions.thumbnailFormat,
      selectedSubtitles: initialDialogOptions.selectedSubtitles,
      subtitleFormat: initialDialogOptions.subtitleFormat,
      embedSubtitlesMode: (() => {
        try {
          const saved = window.localStorage?.getItem("yb-down.embed-subtitles-mode");
          if (saved === "keep" || saved === "delete") return saved;
        } catch {
          // ignore
        }
        return "off";
      })(),
      clipEnabled: false,
      clipStart: null,
      clipEnd: null,
      clipMode: "fast",
      clipSubtitleDanmakuMode: "clip",
      submitting: false
    };
  }

  const detachedDialogSyncTimers = new Map<string, number>();

  function clearDetachedDialogSyncTimer(id: string) {
    const timer = detachedDialogSyncTimers.get(id);
    if (timer !== undefined) {
      window.clearTimeout(timer);
      detachedDialogSyncTimers.delete(id);
    }
  }

  function scheduleDetachedDialogSync(id: string, delayMs = 150) {
    if (detachedDialogSyncTimers.has(id)) {
      return;
    }
    const timer = window.setTimeout(() => {
      detachedDialogSyncTimers.delete(id);
      void syncDownloadDialog(id);
    }, delayMs);
    detachedDialogSyncTimers.set(id, timer);
  }

  /** 更新指定下载对话框并同步到独立窗口。 */
  function updateDialogItem(id: string, updater: (item: DownloadDialogItem) => DownloadDialogItem) {
    downloadDialogs.value = downloadDialogs.value.map((item) => {
      if (item.id !== id) {
        return item;
      }

      const next = updater(item);
      if (!item.open && next.open) {
        dialogOpenedAtTimestamps.set(id, Date.now());
      }
      return next;
    });
    const updated = getDialogItem(id);
    if (!updated) return;
    if (updated.parsingCollection) {
      scheduleDetachedDialogSync(id, 150);
      return;
    }
    clearDetachedDialogSyncTimer(id);
    void syncDownloadDialog(id);
  }

  /** 按对话框 ID 查找当前对话框数据。 */
  function getDialogItem(id: string) {
    return downloadDialogs.value.find((item) => item.id === id) ?? null;
  }

  /** 按合集会话 ID 查找关联的下载对话框。 */
  function getDialogByCollectionSessionId(sessionId: string) {
    return downloadDialogs.value.find((item) => item.collectionSessionId === sessionId) ?? null;
  }

  /** 解析当前应传给独立窗口的主题背景模式。 */
  function resolvedThemeBackground() {
    if (
        settings.themeBackground === "light"
        || settings.themeBackground === "dark"
        || settings.themeBackground === "current"
        || settings.themeBackground === "custom"
    ) {
      return settings.themeBackground;
    }

    return window.matchMedia?.("(prefers-color-scheme: dark)")?.matches ? "dark" : "light";
  }

  /** 构建独立下载窗口需要的状态数据。 */
  function buildDialogWindowState(item: DownloadDialogItem) {
    return buildDialogWindowStateValue(item, resolvedThemeBackground(), settings.customThemePreset);
  }

  /**
   * 判断是否应执行opendetached预览窗口。
   */
  function shouldOpenDetachedPreviewWindow() {
    return settings.previewWindowMode === "webview";
  }

  /** 将指定下载对话框状态同步到独立窗口。 */
  function syncDownloadDialog(id: string) {
    const item = getDialogItem(id);
    if (!item || !item.open || !shouldOpenDetachedPreviewWindow()) return;
    void syncDownloadDialogWindow(item, buildDialogWindowState(item));
  }

  /** 打开指定下载对话框的独立窗口并同步状态。 */
  async function openDetachedDownloadDialog(id: string) {
    const item = getDialogItem(id);
    if (!item || !item.open || !shouldOpenDetachedPreviewWindow()) return;
    await openDownloadDialogWindow(item);
    await syncDownloadDialogWindow(item, buildDialogWindowState(item));
  }

  /** 新增或更新一个解析任务条目。 */
  function upsertParseTask(nextTask: ParseTaskItem) {
    const exists = parseTasks.value.some((item) => item.sessionId === nextTask.sessionId);
    parseTasks.value = exists
        ? parseTasks.value.map((item) => (item.sessionId === nextTask.sessionId ? nextTask : item))
        : [nextTask, ...parseTasks.value];
  }

  /**
   * 替换parse任务sessionid。
   */
  function replaceParseTaskSessionId(previousSessionId: string, nextTask: ParseTaskItem) {
    const exists = parseTasks.value.some((item) => item.sessionId === previousSessionId);
    if (!exists) {
      upsertParseTask(nextTask);
      return;
    }

    parseTasks.value = parseTasks.value.map((item) => (
        item.sessionId === previousSessionId ? nextTask : item
    ));
  }

  /**
   * 移除对应的数据、状态或占用记录。
   */
  function removeLocalParsePlaceholderByUrl(url: string, keepSessionId: string) {
    parseTasks.value = parseTasks.value.filter((item) => (
        item.sessionId === keepSessionId
        || !item.sessionId.startsWith("preview-")
        || item.url !== url
    ));
  }

  /**
   * 解析并返回对话框cookiesfrom浏览器。
   */
  function resolveDialogCookiesFromBrowser(item: DownloadDialogItem) {
    if (!isYoutubeSourceUrl(item.sourceUrl)) {
      return item.cookiesFromBrowser || undefined;
    }
    return buildCookiesFromBrowserValue(settings, item.sourceUrl) || undefined;
  }

  /**
   * 解析并返回对话框cookies文件。
   */
  function resolveDialogCookiesFile(item: DownloadDialogItem) {
    if (!isYoutubeSourceUrl(item.sourceUrl)) {
      return item.cookiesFile || undefined;
    }
    return item.cookiesFile || buildCookiesFileValue(settings, item.sourceUrl) || undefined;
  }

  /** 移除指定会话的解析任务条目。 */
  function removeParseTask(sessionId: string) {
    parseTasks.value = parseTasks.value.filter((item) => item.sessionId !== sessionId);
  }

  /** 更新合集解析任务对应的任务列表项。 */
  function updateCollectionParseTask(
      collectionSessionId: string,
      updater: (dialog: DownloadDialogItem) => ParseTaskItem
  ) {
    const dialog = getDialogByCollectionSessionId(collectionSessionId);
    if (!dialog) return null;
    upsertParseTask(updater(dialog));
    return dialog;
  }

  /** 清理已取消的预览会话及其相关状态。 */
  function cleanupCancelledPreviewSession(sessionId: string) {
    cancelledPreviewSessions.add(sessionId);
    clearDialogPreviewRefreshTimer(sessionId);
    clearDetachedDialogSyncTimer(sessionId);
    clearPendingCollectionEntryBuffer?.(sessionId);
    dialogPreviewRefreshVersions.delete(sessionId);
    dialogPreviewInflightUrls.delete(sessionId);
    dialogPreviewResolvedUrls.delete(sessionId);
    dialogOpenedAtTimestamps.delete(sessionId);
    releaseActivePreviewUrl(sessionId);
    removeParseTask(sessionId);
    downloadDialogs.value = downloadDialogs.value.filter((item) => item.id !== sessionId && item.collectionSessionId !== sessionId);
    pendingCollectionChoices.value = pendingCollectionChoices.value.filter((item) => item.parseTaskId !== sessionId && item.id !== sessionId);
    void closeDownloadDialogWindow(sessionId);
  }

  /** 判断指定预览会话是否已被标记为取消。 */
  function isPreviewSessionCancelled(sessionId: string | null | undefined) {
    return Boolean(sessionId && cancelledPreviewSessions.has(sessionId));
  }

  /** 清除指定预览会话的取消标记。 */
  function clearCancelledPreviewSession(sessionId: string | null | undefined) {
    if (!sessionId) return;
    cancelledPreviewSessions.delete(sessionId);
  }

  /** 判断当前下载对话框对应的预览/合集解析是否仍在后台运行。 */
  function isDialogParsingActive(dialog: DownloadDialogItem) {
    const relatedSessionIds = new Set(
        [dialog.previewSessionId, dialog.collectionSessionId]
            .filter((value): value is string => Boolean(value))
    );
    return dialog.parsingCollection
        || !dialog.videoPreview
        || parseTasks.value.some((task) => (
            relatedSessionIds.has(task.sessionId) && task.status === "running"
        ));
  }

  /** 生成本地使用的临时任务 ID。 */
  function createLocalTaskId(prefix: string) {
    return `${prefix}-${Date.now()}-${Math.random().toString(36).slice(2, 8)}`;
  }

  function buildPreviewDebugTrace(source: string, targetUrl: string) {
    return {
      debugRequestId: createLocalTaskId("preview-trace"),
      debugRequestSource: `${source}:${targetUrl}`
    };
  }

  const cancelledSessionTimers = new Map<string, number>();

  onBeforeUnmount(() => {
    for (const timer of cancelledSessionTimers.values()) {
      window.clearTimeout(timer);
    }
    cancelledSessionTimers.clear();
    for (const timer of dialogPreviewRefreshTimers.values()) {
      window.clearTimeout(timer);
    }
    dialogPreviewRefreshTimers.clear();
    for (const timer of dialogCollectionSelectionSyncTimers.values()) {
      window.clearTimeout(timer);
    }
    dialogCollectionSelectionSyncTimers.clear();
    for (const timer of detachedDialogSyncTimers.values()) {
      window.clearTimeout(timer);
    }
    detachedDialogSyncTimers.clear();
    clearAllPendingCollectionEntryBuffers?.();
  });

  /** 取消指定预览会话及其关联的合集解析会话。 */
  async function cancelPreviewJob(sessionId: string, reason = "unknown") {
    const dialog = getDialogItem(sessionId);
    const relatedSessionIds = [sessionId, dialog?.collectionSessionId].filter((value): value is string => Boolean(value));

    for (const id of relatedSessionIds) {
      cleanupCancelledPreviewSession(id);
    }

    await Promise.allSettled(
        relatedSessionIds.map(async (id) => {
          try {
            await cancelPreviewSessionCommand(id);
          } catch (error) {
            const message = String(error);
            if (message !== "未找到正在解析的任务") {
              actionMessage.value = message;
            }
          } finally {
            const existingTimer = cancelledSessionTimers.get(id);
            if (existingTimer !== undefined) {
              window.clearTimeout(existingTimer);
            }
            const timer = window.setTimeout(() => {
              cancelledSessionTimers.delete(id);
              clearCancelledPreviewSession(id);
            }, 60_000);
            cancelledSessionTimers.set(id, timer);
          }
        })
    );
  }

  /** 批量取消所有当前解析中的任务。 */
  async function cancelAllParseTasks() {
    previewFlowSeq += 1;
    pendingCollectionChoices.value = [];

    const activeDialogSessionIds = downloadDialogs.value
      .filter((item) => isDialogParsingActive(item))
      .map((item) => item.previewSessionId);
    const sessionIds = [
      ...new Set([
        ...parseTasks.value.map((item) => item.sessionId),
        ...activeDialogSessionIds
      ])
    ];
    if (!sessionIds.length) {
      actionMessage.value = "当前没有可取消的解析任务";
      hideContextMenu();
      return;
    }

    await Promise.allSettled(sessionIds.map((sessionId) => cancelPreviewJob(sessionId, "cancelAllParseTasks")));
    hideContextMenu();
    actionMessage.value = "已发送全部解析取消请求";
  }

  /** 根据预览结果同步下载对话框中的动态选项和默认值。 */
  function syncDialogOptions(item: DownloadDialogItem, preview: VideoPreview) {
    return syncDialogOptionsForPreview({
      item,
      preview,
      settings,
      shouldRelaxOptionalFilters: shouldRelaxBilibiliYtDlpFilters(item.sourceUrl),
      prioritizeHighestResolution: isHighestResolutionPresetEnabled(item.sourceUrl)
    });
  }

  const dialogPreviewRefreshTimers = new Map<string, number>();
  const dialogCollectionSelectionSyncTimers = new Map<string, number>();

  function clearDialogPreviewRefreshTimer(id: string) {
    const timer = dialogPreviewRefreshTimers.get(id);
    if (timer !== undefined) {
      window.clearTimeout(timer);
      dialogPreviewRefreshTimers.delete(id);
    }
    const selectionTimer = dialogCollectionSelectionSyncTimers.get(id);
    if (selectionTimer !== undefined) {
      window.clearTimeout(selectionTimer);
      dialogCollectionSelectionSyncTimers.delete(id);
    }
  }

  function isRestrictedAccessLabel(label?: string | null) {
    const normalized = label?.trim() || "";
    return normalized === "充电专属" || normalized === "会员专享" || normalized === "付费";
  }

  function scheduleCollectionSelectionPreviewSync(id: string, delayMs = 60) {
    const existingTimer = dialogCollectionSelectionSyncTimers.get(id);
    if (existingTimer !== undefined) {
      window.clearTimeout(existingTimer);
    }
    const timer = window.setTimeout(() => {
      dialogCollectionSelectionSyncTimers.delete(id);
      const item = getDialogItem(id);
      if (!item || !item.downloadCollection || item.collectionEntries.length === 0) {
        return;
      }
      const firstSelectedEntry = item.collectionEntries.find((entry) =>
        item.selectedCollectionUrls.includes(collectionEntrySelectionKey(entry))
      );
      if (!firstSelectedEntry) {
        return;
      }
      const targetUrl = firstSelectedEntry.url.trim();
      if (!targetUrl) {
        return;
      }
      const currentResolvedUrl = dialogPreviewResolvedUrls.get(id);
      const currentInflightUrl = dialogPreviewInflightUrls.get(id);
      if (currentResolvedUrl !== targetUrl && currentInflightUrl !== targetUrl) {
        void refreshDialogPreviewEstimateForUrl(id, targetUrl, true);
      }
    }, delayMs);
    dialogCollectionSelectionSyncTimers.set(id, timer);
  }

  function scheduleDialogPreviewEstimateRefresh(id: string, delayMs = 250) {
    clearDialogPreviewRefreshTimer(id);
    const timer = window.setTimeout(() => {
      dialogPreviewRefreshTimers.delete(id);
      void refreshDialogPreviewEstimate(id);
    }, delayMs);
    dialogPreviewRefreshTimers.set(id, timer);
  }

  /** 按当前对话框参数重新请求预估信息。 */
  async function refreshDialogPreviewEstimate(id: string) {
    const item = getDialogItem(id);
    if (!item) return;

    const targetUrl = item.downloadCollection
        ? (
            dialogPreviewResolvedUrls.get(id)
            || item.collectionEntries.find((entry) => (
              item.selectedCollectionUrls.includes(collectionEntrySelectionKey(entry))
            ))?.url
            || item.collectionEntries[0]?.url
            || item.sourceUrl
        )
        : item.sourceUrl;

    const version = (dialogPreviewRefreshVersions.get(id) ?? 0) + 1;
    dialogPreviewRefreshVersions.set(id, version);

    try {
      const preview = await getVideoPreview({
        ...buildPreviewDebugTrace("dialog-refresh", targetUrl),
        url: targetUrl,
        outputDir: item.outputDir,
        extraArgs: item.extraArgs,
        cookiesFromBrowser: resolveDialogCookiesFromBrowser(item),
        cookiesFile: resolveDialogCookiesFile(item),
        ...buildProxyRequest(settings),
        biliParseMode: settings.biliParseMode,
        biliCdnHost: resolveBiliCdnHost(settings),
        biliCollectionParseMode: settings.biliCollectionParseMode,
        hardwareAccel: item.hardwareAccel === "disabled" ? "auto" : item.hardwareAccel,
        concurrentFragments: resolveConcurrentFragments(
          settings,
          targetUrl,
          settings.biliParseMode,
          item.videoPreview?.totalBytes
        ),
        mediaMode: item.mediaMode,
        selectedResolution: item.mediaMode === "audio" || item.resolution === HIGHEST_RESOLUTION_OPTION_VALUE
          ? undefined
          : (item.resolution || undefined),
        selectedContainer: item.container || undefined,
        selectedThumbnailFormat: item.thumbnailFormat || undefined,
        selectedSubtitles: item.selectedSubtitles,
        subtitleFormat: item.subtitleFormat,
        embedSubtitlesMode: item.mediaMode === "audio" ? "off" : item.embedSubtitlesMode,
        audioQuality: item.mediaMode === "video" ? undefined : (item.audioQuality || undefined),
        codec: item.mediaMode === "audio" ? undefined : (item.codec || undefined),
        audioCodec: item.mediaMode === "video" ? undefined : (item.audioCodec || undefined),
        downloadCollection: false,
        downloadDanmaku: item.downloadDanmaku,
        downloadThumbnail: Boolean(item.thumbnailFormat),
        downloadSubtitles: item.selectedSubtitles.length > 0,
        clipEnabled: !item.downloadCollection && item.clipEnabled,
        clipStart: !item.downloadCollection && item.clipEnabled ? (item.clipStart ?? undefined) : undefined,
        clipEnd: !item.downloadCollection && item.clipEnabled ? (item.clipEnd ?? undefined) : undefined,
        clipMode: !item.downloadCollection && item.clipEnabled ? item.clipMode : undefined,
        clipSubtitleDanmakuMode: !item.downloadCollection && item.clipEnabled
          ? item.clipSubtitleDanmakuMode
          : undefined
      });
      if (dialogPreviewRefreshVersions.get(id) !== version) return;
      updateDialogItem(id, (current) => {
        const mergedChannelProfile = isYoutubeChannelSourceUrl(current.sourceUrl)
            ? mergeChannelPreviewProfile(current.videoPreview, preview)
            : null;
        const preserveYoutubeChannelIdentity = shouldPreserveYoutubeChannelIdentity(
            current.sourceUrl,
            current.downloadCollection,
            current.videoPreview
        );
        const preserveProfileTitle = Boolean(
            preserveYoutubeChannelIdentity
            || (
            (current.downloadCollection && mergedChannelProfile?.preserveExisting)
            || (
                current.downloadCollection
                && current.videoPreview?.heroMetrics?.length
                && !preview.heroMetrics?.length
            )
            )
        );
        const preserveProfileThumbnail = Boolean(
            preserveYoutubeChannelIdentity
            || (
            mergedChannelProfile?.preserveExisting
            || (
                current.videoPreview?.heroMetrics?.length
                && !preview.heroMetrics?.length
            )
            )
        );
        const userEditedTitle = current.customTitle.trim();
        return syncDialogOptions(current, {
          ...preview,
          title: userEditedTitle
              ? userEditedTitle
              : preserveProfileTitle
                  ? (current.videoPreview?.title ?? mergedChannelProfile?.mergedTitle ?? preview.title)
                  : (mergedChannelProfile?.mergedTitle ?? preview.title ?? current.videoPreview?.title),
          collectionTitle: (current.downloadCollection && userEditedTitle)
              ? userEditedTitle
              : (preview.collectionTitle ?? current.videoPreview?.collectionTitle),
          collectionId: preview.collectionId ?? current.videoPreview?.collectionId,
          entryTitle: (!current.downloadCollection && userEditedTitle)
              ? userEditedTitle
              : (preview.entryTitle ?? current.videoPreview?.entryTitle),
          avId: preview.avId ?? current.videoPreview?.avId,
          bvId: preview.bvId ?? current.videoPreview?.bvId,
          cid: preview.cid ?? current.videoPreview?.cid,
          uploader: preview.uploader ?? current.videoPreview?.uploader,
          uploaderUid: preview.uploaderUid ?? current.videoPreview?.uploaderUid,
          thumbnail: preserveProfileThumbnail
              ? (current.videoPreview?.thumbnail ?? mergedChannelProfile?.mergedThumbnail ?? preview.thumbnail)
              : (mergedChannelProfile?.mergedThumbnail ?? preview.thumbnail ?? current.videoPreview?.thumbnail),
          duration: preview.duration ?? current.videoPreview?.duration,
          publishedAt: mergedChannelProfile?.mergedPublishedAt ?? (preview.publishedAt ?? current.videoPreview?.publishedAt),
          heroMetrics: mergedChannelProfile?.mergedHeroMetrics ?? (preview.heroMetrics ?? current.videoPreview?.heroMetrics),
          isCollection: preview.isCollection ?? current.videoPreview?.isCollection,
          entryCount: preview.entryCount ?? current.videoPreview?.entryCount
        });
      });
    } catch (error) {
      if (dialogPreviewRefreshVersions.get(id) === version) {
        dialogPreviewRefreshVersions.delete(id);
      }
    }
  }

  /** 在下载弹窗内主动重新解析当前视频（例如登录或开通会员/充电后刷新流信息）。 */
  async function reparseDialogPreview(id: string) {
    const item = getDialogItem(id);
    if (!item || item.submitting) return;

    const targetUrl = item.downloadCollection
        ? (
            dialogPreviewResolvedUrls.get(id)
            || item.collectionEntries.find((entry) => (
              item.selectedCollectionUrls.includes(collectionEntrySelectionKey(entry))
            ))?.url
            || item.collectionEntries[0]?.url
            || item.sourceUrl
        )
        : item.sourceUrl;

    const latestCookiesFile = isYoutubeSourceUrl(targetUrl)
        ? (buildCookiesFileValue(settings, targetUrl) || item.cookiesFile || "")
        : (item.cookiesFile || "");

    const version = (dialogPreviewRefreshVersions.get(id) ?? 0) + 1;
    dialogPreviewRefreshVersions.set(id, version);

    updateDialogItem(id, (current) => ({
      ...current,
      cookiesFile: latestCookiesFile,
      parseProgress: 25,
      parseMessage: "正在重新解析视频信息..."
    }));

    try {
      const preview = await getVideoPreview({
        ...buildPreviewDebugTrace("dialog-reparse", targetUrl),
        url: targetUrl,
        outputDir: item.outputDir,
        extraArgs: item.extraArgs,
        cookiesFromBrowser: resolveDialogCookiesFromBrowser(item),
        cookiesFile: latestCookiesFile || undefined,
        ...buildProxyRequest(settings),
        biliParseMode: settings.biliParseMode,
        biliCdnHost: resolveBiliCdnHost(settings),
        biliCollectionParseMode: settings.biliCollectionParseMode,
        hardwareAccel: item.hardwareAccel === "disabled" ? "auto" : item.hardwareAccel,
        concurrentFragments: resolveConcurrentFragments(
          settings,
          targetUrl,
          settings.biliParseMode,
          item.videoPreview?.totalBytes
        ),
        mediaMode: item.mediaMode,
        selectedThumbnailFormat: item.thumbnailFormat || undefined,
        selectedSubtitles: item.selectedSubtitles,
        subtitleFormat: item.subtitleFormat,
        embedSubtitlesMode: item.mediaMode === "audio" ? "off" : item.embedSubtitlesMode,
        downloadCollection: false,
        downloadDanmaku: item.downloadDanmaku,
        downloadThumbnail: Boolean(item.thumbnailFormat),
        downloadSubtitles: item.selectedSubtitles.length > 0,
        clipEnabled: !item.downloadCollection && item.clipEnabled,
        clipStart: !item.downloadCollection && item.clipEnabled ? (item.clipStart ?? undefined) : undefined,
        clipEnd: !item.downloadCollection && item.clipEnabled ? (item.clipEnd ?? undefined) : undefined,
        clipMode: !item.downloadCollection && item.clipEnabled ? item.clipMode : undefined,
        clipSubtitleDanmakuMode: !item.downloadCollection && item.clipEnabled
          ? item.clipSubtitleDanmakuMode
          : undefined
      });
      if (dialogPreviewRefreshVersions.get(id) !== version) return;

      const hasFormats = preview.resolutionOptions.length > 0 || preview.audioQualityOptions.length > 0;
      const nextMessage = hasFormats
          ? "解析完成"
          : isRestrictedAccessLabel(preview.accessStatusLabel)
              ? "当前账号暂无该视频的播放权限"
              : "未解析到可用音视频流";

      updateDialogItem(id, (current) => {
        const userEditedTitle = current.customTitle.trim();
        const synced = syncDialogOptions(current, {
          ...preview,
          title: userEditedTitle || preview.title || current.videoPreview?.title,
          collectionTitle: (current.downloadCollection && userEditedTitle)
              ? userEditedTitle
              : (preview.collectionTitle ?? current.videoPreview?.collectionTitle),
          collectionId: preview.collectionId ?? current.videoPreview?.collectionId,
          entryTitle: (!current.downloadCollection && userEditedTitle)
              ? userEditedTitle
              : (preview.entryTitle ?? current.videoPreview?.entryTitle),
          avId: preview.avId ?? current.videoPreview?.avId,
          bvId: preview.bvId ?? current.videoPreview?.bvId,
          cid: preview.cid ?? current.videoPreview?.cid,
          uploader: preview.uploader ?? current.videoPreview?.uploader,
          uploaderUid: preview.uploaderUid ?? current.videoPreview?.uploaderUid,
          thumbnail: preview.thumbnail ?? current.videoPreview?.thumbnail,
          duration: preview.duration ?? current.videoPreview?.duration,
          publishedAt: preview.publishedAt ?? current.videoPreview?.publishedAt,
          heroMetrics: preview.heroMetrics ?? current.videoPreview?.heroMetrics,
          isCollection: preview.isCollection ?? current.videoPreview?.isCollection,
          entryCount: preview.entryCount ?? current.videoPreview?.entryCount
        });
        return {
          ...synced,
          parseProgress: 100,
          parseMessage: nextMessage
        };
      });
    } catch (error) {
      if (dialogPreviewRefreshVersions.get(id) !== version) return;
      dialogPreviewRefreshVersions.delete(id);
      const message = error instanceof Error ? error.message : String(error);
      appendLog(`弹窗重新解析失败 (${targetUrl}): ${message}`);
      updateDialogItem(id, (current) => ({
        ...current,
        parseProgress: 100,
        parseMessage: message || "重新解析失败"
      }));
    }
  }

  /** 使用指定链接刷新合集条目的预估参数。 */
  async function refreshDialogPreviewEstimateForUrl(id: string, previewUrl: string, force = false) {
    const item = getDialogItem(id);
    const targetUrl = previewUrl.trim();
    if (!item || !targetUrl) return;
    if (dialogPreviewInflightUrls.get(id) === targetUrl) {
      return;
    }
    if (!force && dialogPreviewResolvedUrls.get(id) === targetUrl) {
      return;
    }
    dialogPreviewInflightUrls.set(id, targetUrl);

    const version = (dialogPreviewRefreshVersions.get(id) ?? 0) + 1;
    dialogPreviewRefreshVersions.set(id, version);

    try {
      const requestPreview = async (biliParseMode: BiliParseMode, relaxSelections = false) => getVideoPreview({
        ...buildPreviewDebugTrace(
            relaxSelections ? "collection-option-refresh-relaxed" : "collection-option-refresh",
            targetUrl
        ),
        url: targetUrl,
        outputDir: item.outputDir,
        extraArgs: item.extraArgs,
        cookiesFromBrowser: resolveDialogCookiesFromBrowser(item),
        cookiesFile: resolveDialogCookiesFile(item),
        ...buildProxyRequest(settings),
        biliParseMode,
        biliCdnHost: resolveBiliCdnHost(settings),
        biliCollectionParseMode: settings.biliCollectionParseMode,
        hardwareAccel: item.hardwareAccel === "disabled" ? "auto" : item.hardwareAccel,
        concurrentFragments: resolveConcurrentFragments(
          settings,
          targetUrl,
          biliParseMode,
          item.videoPreview?.totalBytes
        ),
        mediaMode: item.mediaMode,
        selectedResolution: relaxSelections || item.resolution === HIGHEST_RESOLUTION_OPTION_VALUE
          ? undefined
          : (item.resolution || undefined),
        selectedContainer: relaxSelections ? undefined : (item.container || undefined),
        selectedThumbnailFormat: item.thumbnailFormat || undefined,
        selectedSubtitles: item.selectedSubtitles,
        subtitleFormat: item.subtitleFormat,
        embedSubtitlesMode: item.mediaMode === "audio" ? "off" : item.embedSubtitlesMode,
        audioQuality: relaxSelections ? undefined : (item.audioQuality || undefined),
        codec: relaxSelections ? undefined : (item.codec || undefined),
        audioCodec: relaxSelections ? undefined : (item.audioCodec || undefined),
        downloadCollection: false,
        downloadDanmaku: item.downloadDanmaku,
        downloadThumbnail: Boolean(item.thumbnailFormat),
        downloadSubtitles: item.selectedSubtitles.length > 0,
        clipEnabled: !item.downloadCollection && item.clipEnabled,
        clipStart: !item.downloadCollection && item.clipEnabled ? (item.clipStart ?? undefined) : undefined,
        clipEnd: !item.downloadCollection && item.clipEnabled ? (item.clipEnd ?? undefined) : undefined,
        clipMode: !item.downloadCollection && item.clipEnabled ? item.clipMode : undefined,
        clipSubtitleDanmakuMode: !item.downloadCollection && item.clipEnabled
          ? item.clipSubtitleDanmakuMode
          : undefined
      });
      const hasSufficientPreviewOptions = (preview: VideoPreview) => {
        if (item.mediaMode === "audio") {
          return preview.audioQualityOptions.length > 0
              || preview.audioCodecOptions.length > 0
              || preview.containerOptions.length > 0;
        }
        if (item.mediaMode === "video") {
          return preview.resolutionOptions.length > 0
              || preview.codecOptions.length > 0
              || preview.containerOptions.length > 0;
        }
        return preview.resolutionOptions.length > 0
            && (
              preview.audioQualityOptions.length > 0
              || preview.audioCodecOptions.length > 0
              || preview.containerOptions.length > 0
            );
      };
      const hasPreviewOptions = (preview: VideoPreview) => {
        if (isYoutubeSourceUrl(targetUrl)) {
          return hasSufficientPreviewOptions(preview);
        }
        return preview.resolutionOptions.length > 0
            || preview.containerOptions.length > 0
            || preview.audioQualityOptions.length > 0
            || preview.codecOptions.length > 0
            || preview.audioCodecOptions.length > 0
            || preview.subtitleOptions.length > 0;
      };
      const requestPreviewForUrl = async (candidateUrl: string) => {
        const requestWithUrl = async (relaxSelections = false) => getVideoPreview({
          ...buildPreviewDebugTrace(
              relaxSelections ? "collection-option-fallback-relaxed" : "collection-option-fallback",
              candidateUrl
          ),
          url: candidateUrl,
          outputDir: item.outputDir,
          extraArgs: item.extraArgs,
          cookiesFromBrowser: resolveDialogCookiesFromBrowser(item),
          cookiesFile: resolveDialogCookiesFile(item),
          ...buildProxyRequest(settings),
          biliParseMode: settings.biliParseMode,
          biliCdnHost: resolveBiliCdnHost(settings),
          biliCollectionParseMode: settings.biliCollectionParseMode,
          hardwareAccel: item.hardwareAccel === "disabled" ? "auto" : item.hardwareAccel,
          concurrentFragments: resolveConcurrentFragments(
            settings,
            candidateUrl,
            settings.biliParseMode,
            item.videoPreview?.totalBytes
          ),
          mediaMode: item.mediaMode,
          selectedResolution: relaxSelections || item.resolution === HIGHEST_RESOLUTION_OPTION_VALUE
            ? undefined
            : (item.resolution || undefined),
          selectedContainer: relaxSelections ? undefined : (item.container || undefined),
          selectedThumbnailFormat: item.thumbnailFormat || undefined,
          selectedSubtitles: item.selectedSubtitles,
          subtitleFormat: item.subtitleFormat,
        embedSubtitlesMode: item.mediaMode === "audio" ? "off" : item.embedSubtitlesMode,
          audioQuality: relaxSelections ? undefined : (item.audioQuality || undefined),
          codec: relaxSelections ? undefined : (item.codec || undefined),
          audioCodec: relaxSelections ? undefined : (item.audioCodec || undefined),
          downloadCollection: false,
          downloadDanmaku: item.downloadDanmaku,
          downloadThumbnail: Boolean(item.thumbnailFormat),
          downloadSubtitles: item.selectedSubtitles.length > 0
        });

        let candidatePreview = await requestWithUrl(false);
        if (!hasPreviewOptions(candidatePreview) && isYoutubeSourceUrl(candidateUrl)) {
          candidatePreview = await requestWithUrl(true);
        }
        return candidatePreview;
      };

      let preview = await requestPreview(settings.biliParseMode);
      const previewIsRestricted = isRestrictedAccessLabel(preview.accessStatusLabel);
      if (
          !hasPreviewOptions(preview)
          && !previewIsRestricted
          && /https?:\/\/(?:www\.)?(?:bilibili\.com|b23\.tv)\//i.test(targetUrl)
          && settings.biliParseMode !== "yt-dlp"
      ) {
        appendLog(`合集参数补全回退到 yt-dlp: ${targetUrl}`);
        preview = await requestPreview("yt-dlp");
      }
      if (
          !hasPreviewOptions(preview)
          && isYoutubeSourceUrl(targetUrl)
      ) {
        appendLog(`YouTube 预览选项为空，回退到放宽过滤重试: ${targetUrl}`);
        preview = await requestPreview(settings.biliParseMode, true);
      }
      if (
          !hasSufficientPreviewOptions(preview)
          && isYoutubeChannelSourceUrl(item.sourceUrl)
          && item.downloadCollection
      ) {
        const fallbackUrls = Array.from(
            new Set(
                item.collectionEntries
                    .map((entry) => entry.url.trim())
                    .filter((url) => Boolean(url) && url !== targetUrl)
            )
        ).slice(0, 8);
        for (const fallbackUrl of fallbackUrls) {
          const fallbackPreview = await requestPreviewForUrl(fallbackUrl);
          if (hasSufficientPreviewOptions(fallbackPreview)) {
            preview = fallbackPreview;
            break;
          }
        }
      }

      if (dialogPreviewRefreshVersions.get(id) !== version) {
        return;
      }
      updateDialogItem(id, (current) => {
        const mergedChannelProfile = isYoutubeChannelSourceUrl(current.sourceUrl)
            ? mergeChannelPreviewProfile(current.videoPreview, preview)
            : null;
        const preserveYoutubeChannelIdentity = shouldPreserveYoutubeChannelIdentity(
            current.sourceUrl,
            current.downloadCollection,
            current.videoPreview
        );
        const preserveProfileTitle = Boolean(
            preserveYoutubeChannelIdentity
            || (
            (current.downloadCollection && mergedChannelProfile?.preserveExisting)
            || (
                current.downloadCollection
                && current.videoPreview?.heroMetrics?.length
                && !preview.heroMetrics?.length
            )
            )
        );
        const preserveProfileThumbnail = Boolean(
            preserveYoutubeChannelIdentity
            || (
            mergedChannelProfile?.preserveExisting
            || (
                current.videoPreview?.heroMetrics?.length
                && !preview.heroMetrics?.length
            )
            )
        );
        const synced = syncDialogOptions(current, {
          ...preview,
          title: preserveProfileTitle
              ? (current.videoPreview?.title ?? mergedChannelProfile?.mergedTitle ?? preview.title)
              : (mergedChannelProfile?.mergedTitle ?? preview.title ?? current.videoPreview?.title),
          collectionTitle: preview.collectionTitle ?? current.videoPreview?.collectionTitle,
          collectionId: preview.collectionId ?? current.videoPreview?.collectionId,
          entryTitle: preview.entryTitle ?? current.videoPreview?.entryTitle,
          avId: preview.avId ?? current.videoPreview?.avId,
          bvId: preview.bvId ?? current.videoPreview?.bvId,
          cid: preview.cid ?? current.videoPreview?.cid,
          uploader: preview.uploader ?? current.videoPreview?.uploader,
          uploaderUid: preview.uploaderUid ?? current.videoPreview?.uploaderUid,
          thumbnail: preserveProfileThumbnail
              ? (current.videoPreview?.thumbnail ?? mergedChannelProfile?.mergedThumbnail ?? preview.thumbnail)
              : (mergedChannelProfile?.mergedThumbnail ?? preview.thumbnail ?? current.videoPreview?.thumbnail),
          duration: preview.duration ?? current.videoPreview?.duration,
          publishedAt: mergedChannelProfile?.mergedPublishedAt ?? (preview.publishedAt ?? current.videoPreview?.publishedAt),
          heroMetrics: mergedChannelProfile?.mergedHeroMetrics ?? (preview.heroMetrics ?? current.videoPreview?.heroMetrics),
          isCollection: preview.isCollection ?? current.videoPreview?.isCollection,
          entryCount: preview.entryCount ?? current.videoPreview?.entryCount
        });
        return {
          ...synced,
          downloadCollection: current.downloadCollection
        };
      });
      const updated = getDialogItem(id);
      if (updated && (!dialogPreviewNeedsOptionRefresh(updated) || previewIsRestricted)) {
        dialogPreviewResolvedUrls.set(id, targetUrl);
      }
      if (
          updated
          && updated.downloadCollection
          && !updated.open
          && (!dialogPreviewNeedsOptionRefresh(updated) || previewIsRestricted)
      ) {
        if (isYoutubeChannelSourceUrl(updated.sourceUrl)) {
          if (!updated.videoPreview?.heroMetrics?.length) {
            return;
          }
        } else {
        }
        maybeOpenDialog(id);
      }
    } catch (error) {
      appendLog(`合集参数补全失败: ${targetUrl} | ${String(error)}`);
      const updated = getDialogItem(id);
      if (
          updated
          && updated.downloadCollection
          && !updated.open
          && !isYoutubeChannelSourceUrl(updated.sourceUrl)
      ) {
        maybeOpenDialog(id);
      }
      if (dialogPreviewRefreshVersions.get(id) === version) {
        dialogPreviewRefreshVersions.delete(id);
      }
    } finally {
      if (dialogPreviewInflightUrls.get(id) === targetUrl) {
        dialogPreviewInflightUrls.delete(id);
      }
    }
  }

  /** 关闭指定下载对话框及其独立窗口。 */
  function closeDownloadDialog(id: string, reason = "unknown") {
    const dialog = getDialogItem(id);
    const openedAt = dialogOpenedAtTimestamps.get(id);
    const openAgeMs = typeof openedAt === "number" ? Date.now() - openedAt : null;
    if (
        dialog
        && reason.startsWith("main-dialog.close")
        && typeof openAgeMs === "number"
        && openAgeMs >= 0
        && openAgeMs < DIALOG_CLOSE_GUARD_MS
    ) {
      return;
    }
    const parsingActive = dialog ? isDialogParsingActive(dialog) : false;
    if (dialog && parsingActive) {
      void cancelPreviewJob(dialog.previewSessionId, `close:${reason}`);
    } else if (dialog) {
      removeParseTask(dialog.previewSessionId);
      if (dialog.collectionSessionId) {
        removeParseTask(dialog.collectionSessionId);
      }
      releaseActivePreviewUrl(dialog.previewSessionId);
    }
    downloadDialogs.value = downloadDialogs.value.filter((item) => item.id !== id);
    clearDialogPreviewRefreshTimer(id);
    clearDetachedDialogSyncTimer(id);
    clearPendingCollectionEntryBuffer?.(dialog?.collectionSessionId ?? id);
    dialogPreviewRefreshVersions.delete(id);
    dialogPreviewInflightUrls.delete(id);
    dialogPreviewResolvedUrls.delete(id);
    dialogOpenedAtTimestamps.delete(id);
    void closeDownloadDialogWindow(id);
  }

  /** 将指定下载对话框移动到最前显示。 */
  function focusDownloadDialog(id: string) {
    const index = downloadDialogs.value.findIndex((item) => item.id === id);
    if (index < 0 || index === downloadDialogs.value.length - 1) return;

    const target = downloadDialogs.value[index];
    downloadDialogs.value = [
      ...downloadDialogs.value.slice(0, index),
      ...downloadDialogs.value.slice(index + 1),
      target
    ];
  }

  /** 判断当前合集流程是否应在首批条目到达时提前展示下载对话框。 */
  function shouldRevealCollectionDialogEarly(item: DownloadDialogItem) {
    return item.downloadCollection && (
      (isBilibiliSpaceSourceUrl(item.sourceUrl) && !isBilibiliFavoriteSourceUrl(item.sourceUrl))
      || isBilibiliPugvSpaceSourceUrl(item.sourceUrl)
      || isBilibiliBangumiSpaceSourceUrl(item.sourceUrl)
      || isBilibiliFavoriteSourceUrl(item.sourceUrl)
      || isYoutubeChannelSourceUrl(item.sourceUrl)
    );
  }

  /** 当首批合集条目到达时，提前展示下载对话框。 */
  function revealCollectionDialogEarly(id: string) {
    const item = getDialogItem(id);
    if (
        !item
        || item.open
        || !shouldRevealCollectionDialogEarly(item)
        || item.collectionEntries.length === 0
    ) {
      return;
    }
    updateDialogItem(id, (current) => ({
      ...current,
      open: true,
      videoPreview: current.videoPreview ?? createPendingPreview(
          current.customTitle.trim()
          || current.collectionEntries[0]?.collectionTitle
          || current.sourceUrl,
          true
      )
    }));

    if (shouldOpenDetachedPreviewWindow()) {
      void openDetachedDownloadDialog(id);
    }
  }

  /** 在解析完成后决定是否自动下载或打开设置对话框。 */
  function maybeOpenDialog(
      id: string,
      options: {
        keepParseTask?: boolean;
        skipAutoStart?: boolean;
      } = {}
  ) {
    const item = getDialogItem(id);
    if (!item || !item.videoPreview) return;

    if (shouldDelayBilibiliFavoriteDialogUntilOptionsReady(item)) {
      const previewUrl = item.collectionEntries[0]?.url?.trim() || "";
      const resolvedPreviewUrl = dialogPreviewResolvedUrls.get(id);
      const inflightPreviewUrl = dialogPreviewInflightUrls.get(id);
      appendLog(
          `[bili-favorite][yt-dlp][maybe-open-guard] id=${id} sourceUrl=${item.sourceUrl} open=${item.open} previewUrl=${previewUrl || "-"} resolvedPreviewUrl=${resolvedPreviewUrl || "-"} inflightPreviewUrl=${inflightPreviewUrl || "-"} entries=${item.collectionEntries.length} ${summarizePreviewOptionState(item.videoPreview)}`
      );
      if (previewUrl && resolvedPreviewUrl !== previewUrl) {
        if (inflightPreviewUrl !== previewUrl) {
          appendLog(
              `[bili-favorite][yt-dlp][maybe-open-refresh] id=${id} sourceUrl=${item.sourceUrl} previewUrl=${previewUrl}`
          );
          void refreshDialogPreviewEstimateForUrl(id, previewUrl);
        }
        return;
      }
    }

    const keepParseTask = options.keepParseTask ?? false;
    const skipAutoStart = options.skipAutoStart ?? false;

    if (!keepParseTask) {
      removeParseTask(id);
    }

    const isRestrictedWithoutFormats = Boolean(
      item.videoPreview.accessStatusLabel?.trim()
      && item.videoPreview.resolutionOptions.length === 0
      && item.videoPreview.audioQualityOptions.length === 0
    );

    if (!skipAutoStart && !isRestrictedWithoutFormats && shouldAutoStartBilibiliPreset(item)) {
      void startDownloadForDialog(id);
      return;
    }

    if (!skipAutoStart && !isRestrictedWithoutFormats && shouldAutoStartYoutubePreset(item)) {
      void startDownloadForDialog(id);
      return;
    }

    updateDialogItem(id, (current) => ({ ...current, open: true }));
    if (shouldOpenDetachedPreviewWindow()) {
      void openDetachedDownloadDialog(id);
    }

    if (!item.downloadCollection && !isRestrictedWithoutFormats && item.videoPreview.resolutionOptions.length === 0) {
      void refreshDialogPreviewEstimate(id);
    }
  }

  /** 根据下载对话框当前设置创建下载任务。 */
  async function startDownloadForDialog(id: string) {
    const item = getDialogItem(id);
    if (!item || !item.videoPreview || item.submitting) {
      return;
    }
    const preview = item.videoPreview;

    const isRestrictedWithoutFormats = !item.downloadCollection && Boolean(
      isRestrictedAccessLabel(preview.accessStatusLabel)
      && preview.resolutionOptions.length === 0
      && preview.audioQualityOptions.length === 0
    );
    if (isRestrictedWithoutFormats) {
      actionMessage.value = "当前账号暂未解锁该视频的播放权限，无法下载";
      return;
    }

    actionMessage.value = "";
    updateDialogItem(id, (current) => ({ ...current, submitting: true }));

    try {
      const useYoutubePresetForDownload = (
          isYoutubeSourceUrl(item.sourceUrl)
          && settings.isolatedParameterPresetEnabled
      );
      const useBilibiliPresetForDownload = (
          isBilibiliSourceUrl(item.sourceUrl)
          && settings.defaultParameterPresetEnabled
      );
      const usePresetForDownload = useYoutubePresetForDownload || useBilibiliPresetForDownload;
      const prioritizeHighestResolution = usePresetForDownload
          ? (
              useYoutubePresetForDownload
                  ? settings.isolatedDefaultResolutionPreset === "highest"
                  : settings.defaultResolutionPreset === "highest"
          )
          : isHighestResolutionPresetEnabled(item.sourceUrl);
      const isHighestResolutionSelected = item.resolution === HIGHEST_RESOLUTION_OPTION_VALUE;
      const preserveEmptyOptionalFilters =
          prioritizeHighestResolution
          || isHighestResolutionSelected
          || shouldRelaxBilibiliYtDlpFilters(item.sourceUrl);
      const selectedResolutionValue = isHighestResolutionSelected
          ? ""
          : resolveDialogOptionValue(item.resolution, preview.resolutionOptions);
      const previewEstimateResolutionValue = isHighestResolutionSelected
          ? resolveHighestResolutionValue(preview.resolutionOptions)
          : selectedResolutionValue;
      const selectedContainerValue = resolveContainerValueForMediaMode(
          item.mediaMode,
          item.container,
          preview.containerOptions,
          preserveEmptyOptionalFilters
      );
      const selectedAudioQualityValue = resolveRequestedDialogOptionValue(
          item.audioQuality,
          preview.audioQualityOptions,
          preserveEmptyOptionalFilters
      );
      const selectedCodecValue = resolveRequestedDialogOptionValue(
          item.codec,
          preview.codecOptions,
          preserveEmptyOptionalFilters
      );
      const selectedAudioCodecValue = resolveRequestedDialogOptionValue(
          item.audioCodec,
          preview.audioCodecOptions,
          preserveEmptyOptionalFilters
      );
      const previewResolutionLabel = dialogPreviewResolution(item);
      const previewContainerLabel = dialogPreviewContainer(item);
      const previewAudioQualityLabel = preview.audioQualityOptions
          .find((option) => option.value === selectedAudioQualityValue)?.label || preview.audioQuality || "-";
      const previewCodecLabel = preview.codecOptions
          .find((option) => option.value === selectedCodecValue)?.label || preview.codec || "-";
      const previewAudioCodecLabel = preview.audioCodecOptions
          .find((option) => option.value === selectedAudioCodecValue)?.label || preview.audioCodec || "-";
      const previewThumbnail = preview.thumbnail;
      const selectedAudioTrack = item.mediaMode === "video"
          ? undefined
          : (
              preview.audioTracks.length > 1
                  ? preview.audioTracks.find((track) => track.id === item.selectedAudioTrackId)
                  : undefined
          );
      const previewTotalBytes = item.mediaMode === "audio"
          ? (
              preview.audioQualityOptions.find((option) => option.value === selectedAudioQualityValue)?.totalBytes
              ?? preview.audioQualityOptions.find((option) => option.totalBytes !== undefined)?.totalBytes
              ?? preview.totalBytes
          )
          : (
              previewEstimateResolutionValue
              && preview.resolutionOptions.length
              && !isDialogPreviewEstimateAlignedWithSelection(item, previewEstimateResolutionValue)
          )
              ? preview.resolutionOptions.find((option) => option.value === previewEstimateResolutionValue)?.totalBytes
              ?? preview.totalBytes
              : preview.totalBytes ?? (
              previewEstimateResolutionValue && preview.resolutionOptions.length
                  ? preview.resolutionOptions.find((option) => option.value === previewEstimateResolutionValue)?.totalBytes
                  : undefined
          );
        const userEditedTitle = item.customTitle.trim();
        const effectiveCollectionTitle = item.downloadCollection
            ? (userEditedTitle || preview.collectionTitle)
            : preview.collectionTitle;
        const effectiveEntryTitle = !item.downloadCollection
            ? (userEditedTitle || preview.entryTitle)
            : preview.entryTitle;
        const request = {
        url: item.sourceUrl,
        outputDir: item.outputDir,
        extraArgs: item.extraArgs,
        cookiesFromBrowser: resolveDialogCookiesFromBrowser(item),
        cookiesFile: resolveDialogCookiesFile(item),
        ...buildProxyRequest(settings),
        biliParseMode: settings.biliParseMode,
        biliCdnHost: resolveBiliCdnHost(settings),
        hardwareAccel: item.hardwareAccel === "disabled" ? "auto" : item.hardwareAccel,
        speedLimit: runtimeDownloadPreferences.speedLimit === "unlimited" ? undefined : runtimeDownloadPreferences.speedLimit,
        concurrentFragments: resolveConcurrentFragments(
          settings,
          item.sourceUrl,
          settings.biliParseMode,
          previewTotalBytes
        ),
        mediaMode: item.mediaMode,
        selectedResolution: item.mediaMode === "audio" ? undefined : (selectedResolutionValue || undefined),
        selectedContainer: selectedContainerValue || undefined,
        selectedThumbnailFormat: item.thumbnailFormat || undefined,
        selectedSubtitles: item.selectedSubtitles,
        subtitleFormat: item.subtitleFormat,
        embedSubtitlesMode: item.mediaMode === "audio" ? "off" : item.embedSubtitlesMode,
        audioQuality: item.mediaMode === "video" ? undefined : (selectedAudioQualityValue || undefined),
        codec: item.mediaMode === "audio" ? undefined : (selectedCodecValue || undefined),
        audioCodec: item.mediaMode === "video" ? undefined : (selectedAudioCodecValue || undefined),
        selectedAudioTrack,
        downloadCollection: item.downloadCollection,
        youtubeCollectionRequestPacingMode: settings.youtubeCollectionRequestPacingMode,
        namingTemplates: buildEffectiveDownloadNamingTemplates(settings, settings.downloadNamingTemplates),
        selectedEntries: item.downloadCollection
            ? (() => {
                const selectedKeySet = new Set(item.selectedCollectionUrls);
                return Array.from(
                  new Map(
                    item.collectionEntries
                      .filter((entry) => selectedKeySet.has(collectionEntrySelectionKey(entry)))
                      .map((entry) => [entry.url, entry] as const)
                  ).values()
                ).map((entry) => ({
                  ...entry,
                  collectionTitle: (item.downloadCollection && userEditedTitle)
                    ? userEditedTitle
                    : (entry.collectionTitle || effectiveCollectionTitle),
                  collectionId: entry.collectionId || preview.collectionId,
                  uploader: entry.uploader || preview.uploader,
                  uploaderUid: entry.uploaderUid || preview.uploaderUid,
                  thumbnail: entry.thumbnail || previewThumbnail,
                  resolution: item.mediaMode === "audio"
                    ? undefined
                    : (entry.resolution || (!isHighestResolutionSelected && previewResolutionLabel !== "-" ? previewResolutionLabel : undefined)),
                  container: entry.container || (previewContainerLabel !== "-" ? previewContainerLabel : undefined),
                  audioQuality: entry.audioQuality || (previewAudioQualityLabel !== "-" ? previewAudioQualityLabel : undefined),
                  codec: item.mediaMode === "audio"
                    ? undefined
                    : (entry.codec || (previewCodecLabel !== "-" ? previewCodecLabel : undefined)),
                  audioCodec: entry.audioCodec || (previewAudioCodecLabel !== "-" ? previewAudioCodecLabel : undefined),
                  totalBytes: entry.totalBytes
                }));
              })()
            : undefined,
        preview: {
          title: userEditedTitle || preview.title,
          collectionTitle: effectiveCollectionTitle,
          collectionId: preview.collectionId,
          entryTitle: effectiveEntryTitle,
          avId: preview.avId,
          bvId: preview.bvId,
          cid: preview.cid,
          uploader: preview.uploader,
          uploaderUid: preview.uploaderUid,
          category: preview.category,
          publishedAt: preview.publishedAt,
          thumbnail: preview.thumbnail,
          thumbnailFormat: item.thumbnailFormat || preview.thumbnailFormat,
          resolution: item.mediaMode === "audio"
            ? undefined
            : (previewResolutionLabel !== "-" ? previewResolutionLabel : preview.resolution),
          container: previewContainerLabel !== "-" ? previewContainerLabel : preview.container,
          audioQuality: previewAudioQualityLabel !== "-" ? previewAudioQualityLabel : preview.audioQuality,
          codec: item.mediaMode === "audio"
            ? undefined
            : (previewCodecLabel !== "-" ? previewCodecLabel : preview.codec),
          audioCodec: previewAudioCodecLabel !== "-" ? previewAudioCodecLabel : preview.audioCodec,
          duration: preview.duration,
          totalBytes: previewTotalBytes
        },
        downloadDanmaku: item.downloadDanmaku,
        downloadThumbnail: Boolean(item.thumbnailFormat),
        downloadSubtitles: item.selectedSubtitles.length > 0,
        clipEnabled: !item.downloadCollection && item.clipEnabled,
        clipStart: !item.downloadCollection && item.clipEnabled ? (item.clipStart ?? undefined) : undefined,
        clipEnd: !item.downloadCollection && item.clipEnabled ? (item.clipEnd ?? undefined) : undefined,
        clipMode: !item.downloadCollection && item.clipEnabled ? item.clipMode : undefined,
        clipSubtitleDanmakuMode: !item.downloadCollection && item.clipEnabled
          ? item.clipSubtitleDanmakuMode
          : undefined
      };
      if (item.downloadCollection) {
        actionMessage.value = `正在创建合集下载任务 (${item.selectedCollectionUrls.length} 个视频)`;
        appendLog(`正在创建合集下载任务: ${item.selectedCollectionUrls.length} 个视频`);
        const createdTasks = await startDownloadCollectionCommand(request);
        if (createdTasks.length > 0) {
          task.value = createdTasks[0];
          selectedTaskId.value = createdTasks[0].id;
          activeTasks.value = [
            ...createdTasks,
            ...activeTasks.value.filter((historyItem) => !createdTasks.some((created) => created.id === historyItem.id))
          ];
        }
        closeDownloadDialog(id, "startDownload.collection");
        searchForm.url = "";
      } else {
        const createdTask = await startDownloadCommand(request);
        task.value = createdTask;
        selectedTaskId.value = createdTask.id;
        activeTasks.value = [createdTask, ...activeTasks.value.filter((historyItem) => historyItem.id !== createdTask.id)];
        closeDownloadDialog(id, "startDownload.single");
        searchForm.url = "";
      }

      currentTab.value = "progress";
      progressSection.value = "downloading";
    } catch (error) {
      actionMessage.value = String(error);
      appendLog(`启动失败: ${String(error)}`);
      updateDialogItem(id, (current) => ({ ...current, submitting: false, open: true }));
      if (shouldOpenDetachedPreviewWindow()) {
        void openDetachedDownloadDialog(id);
      }
      return;
    }
  }

  /** 关闭当前合集选择弹窗并清理关联解析任务。 */
  function closeCollectionChoice() {
    const currentChoice = pendingCollectionChoices.value[0];
    if (currentChoice?.parseTaskId) {
      removeParseTask(currentChoice.parseTaskId);
    }
    pendingCollectionChoices.value = pendingCollectionChoices.value.slice(1);
  }

  /** 启动一次视频或合集的预览解析任务。 */
  async function startPreviewJob(
      downloadCollection = downloadOptions.downloadCollection,
      url = searchForm.url,
      youtubeChannelParseScope?: YoutubeChannelParseScope,
      bilibiliSpaceParseScope?: BilibiliSpaceParseScope,
      bilibiliFavoriteParseScope?: BilibiliFavoriteParseScope
  ) {
    if (!url) return;

    actionMessage.value = "";
    const request = buildPreviewRequest(
        downloadCollection,
        url,
        youtubeChannelParseScope,
        bilibiliSpaceParseScope,
        bilibiliFavoriteParseScope
    );
    const initialParseMessage = buildInitialParseMessage(
        request.url,
        downloadCollection,
        youtubeChannelParseScope,
        bilibiliSpaceParseScope,
        bilibiliFavoriteParseScope
    );
    Object.assign(
        request,
        buildPreviewDebugTrace(
            downloadCollection ? "start-preview-collection" : "start-preview-single",
            request.url
        )
    );
    if (hasActivePreviewUrl(request.url)) {
      actionMessage.value = "该链接正在解析中，请勿重复解析";
      return;
    }

    const showParseTask = shouldShowParseTask(url);
    if (showParseTask) {
      currentTab.value = "progress";
      progressSection.value = "parsing";
    }

    const localParseSessionId = createLocalTaskId("preview");
    registerActivePreviewUrl(localParseSessionId, request.url);
    try {
      // 预留启动预览日志，当前不写入日志列表。
      if (showParseTask) {
        upsertParseTask({
          sessionId: localParseSessionId,
          url: request.url,
          progress: 1,
          message: initialParseMessage,
          status: "running"
        });
      }

      const previewSessionId = await startVideoPreview(request);
      if (isPreviewSessionCancelled(localParseSessionId)) {
        cancelledPreviewSessions.add(previewSessionId);
        releaseActivePreviewUrl(localParseSessionId);
        removeParseTask(localParseSessionId);
        void cancelPreviewSessionCommand(previewSessionId).catch(() => {});
        return;
      }
      replaceActivePreviewSessionId(localParseSessionId, previewSessionId);
      const dialog = createDialogItem(previewSessionId, url, downloadCollection);
      const parseTask: ParseTaskItem = {
        sessionId: previewSessionId,
        url: request.url,
        progress: 3,
        message: initialParseMessage,
        status: "running"
      };

      downloadDialogs.value = [dialog, ...downloadDialogs.value.filter((item) => item.id !== previewSessionId)];
      if (showParseTask) {
        replaceParseTaskSessionId(localParseSessionId, parseTask);
      }

      if (downloadCollection && shouldOpenBilibiliFavoriteDialogEarly(url)) {
        updateDialogItem(previewSessionId, (current) => ({
          ...current,
          open: true,
          videoPreview: current.videoPreview ?? createPendingPreview(current.sourceUrl, true)
        }));
        if (shouldOpenDetachedPreviewWindow()) {
          void openDetachedDownloadDialog(previewSessionId);
        }
      }

      if (downloadCollection && shouldOpenBilibiliBangumiDialogEarly(url)) {
        updateDialogItem(previewSessionId, (current) => ({
          ...current,
          open: true,
          videoPreview: current.videoPreview ?? createPendingPreview(current.sourceUrl, true)
        }));
        if (shouldOpenDetachedPreviewWindow()) {
          void openDetachedDownloadDialog(previewSessionId);
        }
      }

      if (!downloadCollection
          && !settings.defaultParameterPresetEnabled
          && shouldOpenBilibiliBangumiDialogEarly(url)) {
        updateDialogItem(previewSessionId, (current) => ({
          ...current,
          open: true,
          videoPreview: current.videoPreview ?? createPendingPreview(current.sourceUrl, false)
        }));
        if (shouldOpenDetachedPreviewWindow()) {
          void openDetachedDownloadDialog(previewSessionId);
        }
      }

      if (downloadCollection) {
        const collectionSessionId = createLocalTaskId("collection");
        updateDialogItem(previewSessionId, (current) => ({
          ...current,
          collectionSessionId,
          parsingCollection: true,
          collectionParsedCount: 0,
          collectionTotalCount: 0
        }));

        try {
          await startCollectionPreview({ ...request, downloadCollection: true }, collectionSessionId);
        } catch (error) {
          updateDialogItem(previewSessionId, (current) => ({
            ...current,
            collectionSessionId: null,
            parsingCollection: false,
            collectionParseError: String(error)
          }));
          const updatedDialog = getDialogItem(previewSessionId);
          if (updatedDialog?.videoPreview) {
            releaseActivePreviewUrl(previewSessionId);
            maybeOpenDialog(previewSessionId);
          }
        }
      }
    } catch (error) {
      releaseActivePreviewUrl(localParseSessionId);
      removeParseTask(localParseSessionId);
      actionMessage.value = String(error);
      appendLog(`启动解析失败: ${String(error)}`);
    }
  }

  let previewFlowSeq = 0;

  /** 根据当前输入链接启动预览流程，并先探测是否为合集。 */
  async function startPreviewFlow() {
    if (!searchForm.url) return;
    const flowSeq = ++previewFlowSeq;
    pendingCollectionChoices.value = [];
    const targetUrl = searchForm.url.trim();
    const isBilibiliFavoriteSource = isBilibiliFavoriteSourceUrl(targetUrl);
    const isBilibiliPugvSpaceSource = isBilibiliPugvSpaceSourceUrl(targetUrl);
    const isBilibiliBangumiSpaceSource = isBilibiliBangumiSpaceSourceUrl(targetUrl);
    const isBilibiliSpaceSource = isBilibiliSpaceSourceUrl(targetUrl);
    const isYoutubeSource = isYoutubeSourceUrl(targetUrl);
    const isYoutubeChannelSource = isYoutubeChannelSourceUrl(targetUrl);
    const isYoutubePlaylistSource = isYoutubePlaylistSourceUrl(targetUrl);
    const youtubeDirectChannelScope = resolveYoutubeChannelDirectParseScope(targetUrl);
    const isYoutubeCollectionSource = isYoutubeChannelSource
        || isYoutubePlaylistSource
        || (isYoutubeSource && isLikelyYoutubeCollectionUrl(targetUrl));
    const isYoutubePlaylistCollectionSource = isYoutubeCollectionSource
        && !isYoutubeChannelSource
        && isYoutubePlaylistSource;
    const isYoutubeSingleSource = isYoutubeSource && !isYoutubeCollectionSource;

    if (isBilibiliPugvSpaceSource) {
      await startPreviewJob(true, targetUrl);
      return;
    }

    if (isBilibiliBangumiSpaceSource) {
      await startPreviewJob(true, targetUrl);
      return;
    }

    if (isBilibiliSpaceSource && !isBilibiliFavoriteSource) {
      const directSpaceScope = resolveBilibiliSpaceDirectParseScope(targetUrl);
      if (directSpaceScope) {
        await startPreviewJob(true, targetUrl, undefined, directSpaceScope);
        return;
      }
      pendingCollectionChoices.value = [{
        id: createLocalTaskId("bilibili-space-choice"),
        open: true,
        url: targetUrl,
        mode: "bilibiliSpace",
        title: undefined,
        entryCount: undefined,
        probing: false
      }];
      return;
    }

    if (isBilibiliFavoriteSource) {
      if (isBilibiliFavoriteRootSourceUrl(targetUrl)) {
        pendingCollectionChoices.value = [{
          id: createLocalTaskId("bilibili-favorite-choice"),
          open: true,
          url: targetUrl,
          mode: "bilibiliFavorite",
          title: undefined,
          entryCount: undefined,
          probing: false
        }];
        return;
      }
      await startPreviewJob(true, targetUrl);
      return;
    }

    if (youtubeDirectChannelScope) {
      await startPreviewJob(true, targetUrl, youtubeDirectChannelScope);
      return;
    }

    if (isYoutubeChannelSource) {
      pendingCollectionChoices.value = [{
        id: createLocalTaskId("youtube-channel-choice"),
        open: true,
        url: targetUrl,
        mode: "youtubeChannel",
        title: undefined,
        entryCount: undefined,
        probing: false
      }];
      return;
    }

    if (isYoutubePlaylistCollectionSource) {
      const probeRequest = buildPreviewRequest(false, targetUrl);
      try {
        const probeResult = await probeCollectionLink(probeRequest);
        if (flowSeq !== previewFlowSeq) return;
        pendingCollectionChoices.value = [{
          id: createLocalTaskId("collection-choice"),
          open: true,
          url: targetUrl,
          mode: "collection",
          title: probeResult.title,
          entryCount: probeResult.entryCount,
          probing: false
        }];
      } catch (error) {
        if (flowSeq !== previewFlowSeq) return;
        appendLog(`YouTube 合集探测失败，仍展示选择弹窗: ${String(error)}`);
        pendingCollectionChoices.value = [{
          id: createLocalTaskId("collection-choice"),
          open: true,
          url: targetUrl,
          mode: "collection",
          title: undefined,
          entryCount: undefined,
          probing: false
        }];
      }
      return;
    }

    if (isYoutubeSingleSource) {
      await startPreviewJob(false, targetUrl);
      return;
    }

    const probeRequest = buildPreviewRequest(false, targetUrl);

    try {
      const probeResult = await probeCollectionLink(probeRequest);
      if (flowSeq !== previewFlowSeq) return;
      if (probeResult.isCollection) {
        pendingCollectionChoices.value = [{
          id: createLocalTaskId("collection-choice"),
          open: true,
          url: targetUrl,
          mode: "collection",
          title: probeResult.title,
          entryCount: probeResult.entryCount,
          probing: false
        }];
        return;
      }

      pendingCollectionChoices.value = [];
    } catch (error) {
      if (flowSeq !== previewFlowSeq) return;
      pendingCollectionChoices.value = [];
      appendLog(`合集探测失败，继续按单视频解析: ${String(error)}`);
    }

    if (flowSeq !== previewFlowSeq) return;
    await startPreviewJob(false, targetUrl);
  }

  /** 确认合集选择结果并继续启动对应预览任务。 */
  async function confirmCollectionChoice(downloadCollection: boolean) {
    const currentChoice = pendingCollectionChoices.value[0];
    const targetUrl = currentChoice?.url;
    if (!targetUrl) return;
    if (currentChoice.parseTaskId) {
      removeParseTask(currentChoice.parseTaskId);
    }
    pendingCollectionChoices.value = pendingCollectionChoices.value.slice(1);
    await startPreviewJob(downloadCollection, targetUrl);
  }

  /** 确认 YouTube 频道解析范围并继续启动对应预览任务。 */
  async function confirmYoutubeChannelChoice(scope: YoutubeChannelParseScope) {
    const currentChoice = pendingCollectionChoices.value[0];
    const targetUrl = currentChoice?.url;
    if (!targetUrl) return;
    if (currentChoice.parseTaskId) {
      removeParseTask(currentChoice.parseTaskId);
    }
    pendingCollectionChoices.value = pendingCollectionChoices.value.slice(1);
    await startPreviewJob(true, targetUrl, scope);
  }

  /** 确认 B站 UP 空间解析范围并继续启动对应预览任务。 */
  async function confirmBilibiliSpaceChoice(scope: BilibiliSpaceParseScope) {
    const currentChoice = pendingCollectionChoices.value[0];
    const targetUrl = currentChoice?.url;
    if (!targetUrl) return;
    if (currentChoice.parseTaskId) {
      removeParseTask(currentChoice.parseTaskId);
    }
    pendingCollectionChoices.value = pendingCollectionChoices.value.slice(1);
    await startPreviewJob(true, targetUrl, undefined, scope);
  }

  /** 确认 B站收藏夹根页解析范围并继续启动对应预览任务。 */
  async function confirmBilibiliFavoriteChoice(scope: BilibiliFavoriteParseScope) {
    const currentChoice = pendingCollectionChoices.value[0];
    const targetUrl = currentChoice?.url;
    if (!targetUrl) return;
    if (currentChoice.parseTaskId) {
      removeParseTask(currentChoice.parseTaskId);
    }
    pendingCollectionChoices.value = pendingCollectionChoices.value.slice(1);
    await startPreviewJob(true, targetUrl, undefined, undefined, scope);
  }

  /** 从剪贴板读取链接并直接启动预览流程。 */
  async function pasteAndStartPreviewJob() {
    try {
      const url = extractSupportedClipboardUrl(await readClipboardText());
      if (!url) {
        actionMessage.value = "剪贴板里没有可用链接。";
        return;
      }

      searchForm.url = url;
      await startPreviewFlow();
    } catch (error) {
      actionMessage.value = `读取剪贴板失败: ${String(error)}`;
    }
  }

  const {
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
    handleDownloadDialogWindowAction
  } = createPreviewFlowDialogActions({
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
  });

  useDownloadDialogWindowLifecycle({
    watchThemePreferences: () => [settings.themeBackground, settings.customThemePreset],
    downloadDialogs,
    syncDownloadDialog,
    handleDownloadDialogWindowAction
  });

  watch(
    () => settings.previewWindowMode,
    (mode) => {
      if (mode === "webview") {
        downloadDialogs.value.forEach((item) => {
          if (item.open) {
            void openDetachedDownloadDialog(item.id);
          }
        });
        return;
      }

      downloadDialogs.value.forEach((item) => {
        void closeDownloadDialogWindow(item.id);
      });
    }
  );

  const {
    onCollectionEntry,
    onCollectionProgress,
    onCollectionDone,
    onCollectionError,
    onPreviewProgress,
    onPreviewDone,
    onPreviewError,
    clearPendingCollectionEntryBuffer,
    clearAllPendingCollectionEntryBuffers
  } = createPreviewFlowEventHandlers({
    downloadDialogs,
    actionMessage,
    dialogPreviewRefreshVersions,
    appendLog,
    isPreviewSessionCancelled,
    clearCancelledPreviewSession,
    getDialogItem,
    getDialogByCollectionSessionId,
    updateDialogItem,
    syncDownloadDialog,
    syncDialogOptions,
    refreshDialogPreviewEstimateForUrl,
    revealCollectionDialogEarly,
    shouldShowParseTask,
    updateCollectionParseTask,
    upsertParseTask,
    removeLocalParsePlaceholderByUrl,
    removeParseTask,
    releaseActivePreviewUrl,
    maybeOpenDialog,
    shouldOpenDetachedPreviewWindow,
    openDetachedDownloadDialog,
    raiseYoutubeVerificationPrompt
  });

  return {
    parseTasks,
    downloadDialogs,
    collectionChoice,
    youtubeVerificationPrompt,
    readClipboardText,
    buildExtraArgs,
    buildDownloadArgs,
    startPreviewFlow,
    pasteAndStartPreviewJob,
    closeCollectionChoice,
    confirmCollectionChoice,
    confirmYoutubeChannelChoice,
    confirmBilibiliSpaceChoice,
    confirmBilibiliFavoriteChoice,
    cancelPreviewJob,
    cancelAllParseTasks,
    startDownloadForDialog,
    reparseDialogPreview,
    closeDownloadDialog,
    focusDownloadDialog,
    dialogPreviewResolution,
    dialogPreviewContainer,
    dialogPreviewThumbnailFormat,
    dialogPreviewBytesFor,
    updateDialogTitle,
    updateDialogMediaMode,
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
    onCollectionEntry,
    onCollectionProgress,
    onCollectionDone,
    onCollectionError,
    onPreviewProgress,
    onPreviewDone,
    onPreviewError,
    dismissYoutubeVerificationPrompt
  };
}
