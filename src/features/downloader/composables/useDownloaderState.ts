import { computed, reactive, ref } from "vue";
import type {
  BiliAuthStatus,
  BiliSubtitlePreset,
  BiliCollectionParseMode,
  BiliCdnMode,
  BiliParseMode,
  BiliSmsPrepare,
  CompletedPromptSoundMode,
  CompletedPromptSoundPreset,
  CompletedPromptWindowMode,
  ConcurrentFragmentsOption,
  DefaultContainerPreset,
  DefaultAudioCodecPreset,
  DefaultAudioQualityPreset,
  DefaultSubtitlePreset,
  DefaultThumbnailPreset,
  ContextMenuState,
  DefaultResolutionPreset,
  DefaultVideoCodecPreset,
  DownloadNamingTemplates,
  DownloadConcurrencyOption,
  DownloadSpeedLimitOption,
  DownloadTask,
  GpuInfo,
  HardwareAccelOption,
  HardwareAccelMode,
  LogEntry,
  MediaMode,
  NavItem,
  ProxyMode,
  ProgressSection,
  PreviewWindowMode,
  RuntimeDownloadPreferences,
  ToolUpdateTarget,
  ToolUpdateState,
  ToolUpdateMirror,
  CustomThemePreset,
  ThemeBackgroundMode,
  ThemeBackgroundImageFit,
  ThemeBackgroundImagePositionX,
  ThemeBackgroundImagePositionY,
  ThemeBackgroundImageSource,
  SubtitleFormat,
  YoutubeCollectionRequestPacingMode,
  YoutubeAuthStatus,
  YtDlpUpdateChannel,
  VideoPreview,
  VideoPreviewEntry,
  ViewTab
} from "../types";
import {
  HIGHEST_RESOLUTION_OPTION_VALUE,
  MAX_VISIBLE_PROGRESS_TASKS
} from "../constants";
import { resolveHighestResolutionValue } from "./downloadDialogOptionResolvers";

/**
 * 读取对应的初始数据或状态。
 */
function readInitialThemeBackground(): ThemeBackgroundMode {
  return "light";
}

function readInitialCustomThemePreset(): CustomThemePreset {
  return "aurora";
}

function readInitialThemeBackgroundImageSource(): ThemeBackgroundImageSource {
  return "local";
}

function readInitialThemeBackgroundImageFit(): ThemeBackgroundImageFit {
  return "cover";
}

function readInitialThemeBackgroundImagePositionX(): ThemeBackgroundImagePositionX {
  return "center";
}

function readInitialThemeBackgroundImagePositionY(): ThemeBackgroundImagePositionY {
  return "center";
}

function readInitialThemeBackgroundImagePositionXPercent(): number {
  return 50;
}

function readInitialThemeBackgroundImagePositionYPercent(): number {
  return 50;
}

function readInitialThemeBackgroundLocalPath(): string {
  return "";
}

function readInitialThemeBackgroundRemoteUrl(): string {
  return "";
}

/**
 * 判断queuewaiting任务是否成立。
 */
function isQueueWaitingTask(task: DownloadTask) {
  return task.status === "running" && task.lastMessage?.includes("等待下载队列");
}

/**
 * 判断activelydownloading任务是否成立。
 */
function isActivelyDownloadingTask(task: DownloadTask) {
  if (task.status !== "running") {
    return false;
  }

  if (isQueueWaitingTask(task)) {
    return false;
  }

  return Boolean(task.speed?.trim())
      || Boolean(task.eta?.trim())
      || task.progress > 0
      || (task.downloadElapsedSeconds ?? 0) > 0
      || (task.elapsedSeconds ?? 0) > 0
      || Boolean(task.lastMessage?.trim());
}

/** 创建用于预览阶段占位展示的默认视频信息。 */
export function createPendingPreview(
    title: string,
    isCollection: boolean,
    fallback?: VideoPreview | null
): VideoPreview {
  return {
    title: fallback?.title || title,
    thumbnail: fallback?.thumbnail,
    thumbnailFormat: fallback?.thumbnailFormat,
    resolution: fallback?.resolution,
    container: fallback?.container,
    audioQuality: fallback?.audioQuality,
    codec: fallback?.codec,
    audioCodec: fallback?.audioCodec,
    duration: fallback?.duration,
    totalBytes: fallback?.totalBytes,
    heroMetrics: fallback?.heroMetrics,
    resolutionOptions: fallback?.resolutionOptions || [],
    containerOptions: fallback?.containerOptions || [],
    thumbnailOptions: fallback?.thumbnailOptions || [],
    subtitleOptions: fallback?.subtitleOptions || [],
    audioQualityOptions: fallback?.audioQualityOptions || [],
    codecOptions: fallback?.codecOptions || [],
    audioCodecOptions: fallback?.audioCodecOptions || [],
    audioTracks: fallback?.audioTracks || [],
    isCollection,
    entryCount: undefined,
    entries: []
  };
}

/** 根据最新预览结果修正本地动态选项选择。 */
export function syncDynamicOptions(
    preview: VideoPreview | null,
    downloadOptions: {
      resolution: string;
      container: string;
      thumbnailFormat: string;
      selectedSubtitles: string[];
      downloadThumbnail: boolean;
      downloadSubtitles: boolean;
      audioQuality: string;
      codec: string;
      audioCodec: string;
    }
) {
  if (!preview) return;

  if (preview.resolutionOptions.length === 0) {
    downloadOptions.resolution = "";
  } else if (
    downloadOptions.resolution !== HIGHEST_RESOLUTION_OPTION_VALUE
    && !preview.resolutionOptions.some((item) => item.value === downloadOptions.resolution)
  ) {
    downloadOptions.resolution = preview.resolutionOptions[0]?.value ?? "";
  }
  if (!preview.containerOptions.some((item) => item.value === downloadOptions.container)) {
    downloadOptions.container = preview.containerOptions[0]?.value ?? "";
  }
  if (
      downloadOptions.thumbnailFormat
      && !preview.thumbnailOptions.some((item) => item.value === downloadOptions.thumbnailFormat)
  ) {
    downloadOptions.thumbnailFormat = "";
  }
  downloadOptions.downloadThumbnail = Boolean(downloadOptions.thumbnailFormat);
  downloadOptions.selectedSubtitles = downloadOptions.selectedSubtitles
      .filter((value) => (
          value === "__default__"
          || preview.subtitleOptions.some((item) => item.value === value)
      ));
  downloadOptions.downloadSubtitles = downloadOptions.selectedSubtitles.length > 0;
  if (!preview.audioQualityOptions.some((item) => item.value === downloadOptions.audioQuality)) {
    downloadOptions.audioQuality = preview.audioQualityOptions[0]?.value ?? "";
  }
  if (!preview.codecOptions.some((item) => item.value === downloadOptions.codec)) {
    downloadOptions.codec = preview.codecOptions[0]?.value ?? "";
  }
  if (!preview.audioCodecOptions.some((item) => item.value === downloadOptions.audioCodec)) {
    downloadOptions.audioCodec = preview.audioCodecOptions[0]?.value ?? "";
  }
}

/** 创建下载器页面所需的全部响应式状态。 */
export function createDownloaderState() {
  const currentTab = ref<ViewTab>("search");
  const ytDlpVersion = ref("检测中");
  const task = ref<DownloadTask | null>(null);
  const activeTasks = ref<DownloadTask[]>([]);
  const history = ref<DownloadTask[]>([]);
  const completedHistory = ref<DownloadTask[]>([]);
  const logs = ref<LogEntry[]>([]);
  const logPrintingEnabled = ref(true);
  const submitting = ref(false);
  const actionMessage = ref("");
  const selectedTaskId = ref<string | null>(null);
  const progressSection = ref<ProgressSection>("downloading");
  const downloadDialogOpen = ref(false);
  const loadingPreview = ref(false);
  const videoPreview = ref<VideoPreview | null>(null);
  const collectionEntries = ref<VideoPreviewEntry[]>([]);
  const selectedCollectionUrls = ref<string[]>([]);
  const collectionPreviewSessionId = ref<string | null>(null);
  const parsingCollection = ref(false);
  const collectionParseError = ref("");
  const collectionSelectAll = ref(true);
  const contextMenu = ref<ContextMenuState>({
    visible: false,
    x: 0,
    y: 0,
    taskId: null
  });

  const searchForm = reactive({
    url: "",
    outputDir: ""
  });

  const settings = reactive({
    themeBackground: readInitialThemeBackground(),
    customThemePreset: readInitialCustomThemePreset(),
    customThemeBackgroundSource: readInitialThemeBackgroundImageSource(),
    customThemeBackgroundLocalPath: readInitialThemeBackgroundLocalPath(),
    customThemeBackgroundRemoteUrl: readInitialThemeBackgroundRemoteUrl(),
    customThemeBackgroundFit: readInitialThemeBackgroundImageFit(),
    customThemeBackgroundPositionX: readInitialThemeBackgroundImagePositionX(),
    customThemeBackgroundPositionY: readInitialThemeBackgroundImagePositionY(),
    customThemeBackgroundPositionXPercent: readInitialThemeBackgroundImagePositionXPercent(),
    customThemeBackgroundPositionYPercent: readInitialThemeBackgroundImagePositionYPercent(),
    biliCookieMode: "browser" as "browser" | "file",
    biliCookiesFromBrowser: "",
    biliCookiesFromBrowserProfile: "",
    biliCookiesFile: "",
    youtubeCookieMode: "file" as "browser" | "file",
    youtubeCookiesFromBrowser: "",
    youtubeCookiesFromBrowserProfile: "",
    youtubeCookiesFile: "",
    previewWindowMode: "embedded" as PreviewWindowMode,
    completedPromptWindowEnabled: false,
    completedPromptWindowMode: "single" as CompletedPromptWindowMode,
    completedPromptSoundEnabled: false,
    completedPromptSoundMode: "single" as CompletedPromptSoundMode,
    completedPromptSoundPreset: "chime" as CompletedPromptSoundPreset,
    completedPromptSoundVolume: 60,
    completedPromptSoundCustomPath: "",
    completedAutoShutdownEnabled: false,
    proxyMode: "system" as ProxyMode,
    httpsProxyAddress: "",
    httpsProxyPort: "",
    httpsProxyUsername: "",
    httpsProxyPassword: "",
    socketProxyAddress: "",
    socketProxyPort: "",
    socketProxyUsername: "",
    socketProxyPassword: "",
    biliCdnMode: "default" as BiliCdnMode,
    biliCommercialCdnHost: "upos-sz-mirrorcos.bilivideo.com",
    biliCustomCdnHost: "",
    extraArgs: "",
    defaultMediaMode: "av" as MediaMode,
    defaultResolutionPreset: "1080p" as DefaultResolutionPreset,
    defaultContainerPreset: "mp4" as DefaultContainerPreset,
    defaultAudioQualityPreset: "best" as DefaultAudioQualityPreset,
    defaultVideoCodecPreset: "h264" as DefaultVideoCodecPreset,
    defaultAudioCodecPreset: "aac" as DefaultAudioCodecPreset,
    defaultParameterPresetEnabled: false,
    isolatedDefaultMediaMode: "av" as MediaMode,
    isolatedDefaultResolutionPreset: "1080p" as DefaultResolutionPreset,
    isolatedDefaultContainerPreset: "mp4" as DefaultContainerPreset,
    isolatedDefaultAudioQualityPreset: "best" as DefaultAudioQualityPreset,
    isolatedDefaultVideoCodecPreset: "h264" as DefaultVideoCodecPreset,
    isolatedDefaultAudioCodecPreset: "aac" as DefaultAudioCodecPreset,
    isolatedDefaultThumbnailPreset: "none" as DefaultThumbnailPreset,
    isolatedDefaultSubtitlePreset: "none" as DefaultSubtitlePreset,
    isolatedLastEnabledSubtitlePreset: "zh-Han-json3" as DefaultSubtitlePreset,
    isolatedDefaultSubtitleFormat: "srt" as SubtitleFormat,
    isolatedParameterPresetEnabled: false,
    defaultDownloadThumbnail: false,
    defaultDownloadSubtitle: false,
    defaultSubtitlePreset: "ai_zh" as BiliSubtitlePreset,
    defaultSubtitleFormat: "srt" as SubtitleFormat,
    defaultDownloadDanmaku: false,
    biliNamingOuterFolder: true,
    biliNamingSubFolder: true,
    biliNamingFileName: true,
    youtubeNamingOuterFolder: true,
    youtubeNamingSubFolder: true,
    youtubeNamingFileName: true,
    clipboardRecordMode: "all" as "all" | "bilibili" | "youtube" | "none",
    youtubeCollectionRequestPacingMode: "steady" as YoutubeCollectionRequestPacingMode,
    downloadNamingTemplates: {
      autoTruncate: true,
      bili: {
        outerFolder: {
          single: [],
          collection: []
        },
        subFolder: {
          single: [],
          collection: []
        },
        fileName: {
          single: [],
          collection: []
        }
      },
      youtube: {
        outerFolder: {
          single: [],
          collection: []
        },
        subFolder: {
          single: [],
          collection: []
        },
        fileName: {
          single: [],
          collection: []
        }
      }
    } as DownloadNamingTemplates,
    youtubePoTokenProviderEnabled: false,
    ytDlpUpdateChannel: "stable" as YtDlpUpdateChannel,
    updateMirror: "cloudflare" as ToolUpdateMirror,
    biliParseMode: "official" as BiliParseMode,
    biliCollectionParseMode: "detailed" as BiliCollectionParseMode,
    hardwareAccel: "disabled" as HardwareAccelMode,
    biliDirectConcurrentFragments: "auto" as const,
    ytDlpConcurrentFragments: "auto" as const,
    biliFailedRetryEnabled: false,
    biliFailedRetryErrorTypes: [
      "chunk-read-failed",
      "chunk-request-failed",
      "chunk-response-status",
      "direct-response-status",
      "merge-invalid-input",
      "task-db-locked"
    ] as string[],
    biliFailedRetryCount: "3" as "1" | "3" | "5",
    youtubeFailedRetryEnabled: false,
    youtubeFailedRetryErrorTypes: [
      "http-429",
      "http-403"
    ] as string[],
    youtubeFailedRetryCount: "1" as "1" | "3" | "5"
  });

  const runtimeDownloadPreferences = reactive<RuntimeDownloadPreferences>({
    speedLimit: "unlimited" as DownloadSpeedLimitOption,
    maxConcurrentDownloads: 3 as DownloadConcurrencyOption,
    writeHistoryEnabled: true
  });

  const hardwareAccelOptions = ref<HardwareAccelOption[]>([
    { value: "disabled", label: "关闭" }
  ]);
  const gpuInfos = ref<GpuInfo[]>([]);
  const toolUpdates = reactive<Record<ToolUpdateTarget, ToolUpdateState>>({
    "yt-dlp": {
      tool: "yt-dlp",
      displayName: "yt-dlp",
      installedVersion: "",
      latestVersion: "",
      updateAvailable: false,
      message: "未检查更新",
      checking: false,
      updating: false,
      progress: 0,
      progressMessage: ""
    },
    ffmpeg: {
      tool: "ffmpeg",
      displayName: "ffmpeg",
      installedVersion: "",
      latestVersion: "",
      updateAvailable: false,
      message: "未检查更新",
      checking: false,
      updating: false,
      progress: 0,
      progressMessage: ""
    },
    deno: {
      tool: "deno",
      displayName: "Deno",
      installedVersion: "",
      latestVersion: "",
      updateAvailable: false,
      message: "未检查更新",
      checking: false,
      updating: false,
      progress: 0,
      progressMessage: ""
    }
  });
  const biliAuthStatus = ref<BiliAuthStatus>({
    loggedIn: false,
    source: "none",
    message: "当前未登录 B站账号"
  });
  const youtubeAuthStatus = ref<YoutubeAuthStatus>({
    loggedIn: false,
    source: "none",
    message: "当前未检测 YouTube Cookie 状态"
  });
  const biliLoginMethod = ref<"qr" | "sms" | "browser">("qr");
  const biliQrLogin = reactive({
    loading: false,
    polling: false,
    qrcodeKey: "",
    url: "",
    status: "",
    message: ""
  });
  const biliSmsPrepare = ref<BiliSmsPrepare | null>(null);
  const biliSmsForm = reactive({
    countryCode: "86",
    phone: "",
    challenge: "",
    validate: "",
    seccode: "",
    token: "",
    code: "",
    captchaKey: "",
    sending: false,
    submitting: false,
    message: ""
  });

  const downloadOptions = reactive({
    mediaMode: "av" as MediaMode,
    downloadCollection: false,
    resolution: "",
    container: "",
    thumbnailFormat: "",
    selectedSubtitles: [] as string[],
    audioQuality: "",
    codec: "",
    audioCodec: "",
    downloadThumbnail: false,
    downloadSubtitles: false
  });

  const navItems: NavItem[] = [
    { key: "search", label: "解析", icon: "search" },
    { key: "progress", label: "任务", icon: "progress" },
    { key: "settings", label: "设置", icon: "settings" },
    { key: "stats", label: "统计", icon: "stats" },
    { key: "logs", label: "日志", icon: "logs" },
  ];

  const displayTasks = computed(() => [...activeTasks.value, ...history.value]);
  const downloadingTasks = computed(() => {
    const uniqueTasks = new Map<string, { item: DownloadTask; index: number }>();
    displayTasks.value.forEach((item, index) => {
      if (!uniqueTasks.has(item.id)) {
        uniqueTasks.set(item.id, { item, index });
      }
    });
    return [...uniqueTasks.values()]
      .filter(({ item }) => item.status === "running" || item.status === "idle" || item.status === "paused")
      .sort((left, right) => {
        const priority = (taskItem: DownloadTask) => {
          if (isActivelyDownloadingTask(taskItem)) return 0;
          if (taskItem.status === "running") return 1;
          if (taskItem.status === "idle") return 2;
          if (taskItem.status === "paused") return 3;
          return 4;
        };
        return priority(left.item) - priority(right.item) || left.index - right.index;
      })
      .map(({ item }) => item);
  });
  const completedTasks = computed(() => completedHistory.value);
  const failedTasks = computed(() => {
    const uniqueTasks = new Map<string, { item: DownloadTask; index: number }>();
    history.value.forEach((item, index) => {
      if (!uniqueTasks.has(item.id)) {
        uniqueTasks.set(item.id, { item, index });
      }
    });
    return [...uniqueTasks.values()]
      .filter(({ item }) => item.status === "failed" || item.status === "cancelled")
      .sort((left, right) => left.index - right.index)
      .map(({ item }) => item);
  });
  const selectedTask = computed(() => (
      [...completedHistory.value, ...displayTasks.value].find((item) => item.id === selectedTaskId.value) ?? null
  ));
  const visibleTasks = computed(() => (
      (
          progressSection.value === "downloading"
              ? downloadingTasks.value
              : progressSection.value === "completed"
                  ? completedTasks.value
                  : failedTasks.value
      )
          .slice(0, MAX_VISIBLE_PROGRESS_TASKS)
  ));
  const selectedResolutionOption = computed(() => {
    const options = videoPreview.value?.resolutionOptions ?? [];
    if (!options.length) {
      return null;
    }
    if (downloadOptions.resolution === HIGHEST_RESOLUTION_OPTION_VALUE) {
      const highestValue = resolveHighestResolutionValue(options);
      return options.find((item) => item.value === highestValue) ?? options[0] ?? null;
    }
    return options.find((item) => item.value === downloadOptions.resolution) ?? null;
  });
  const selectedContainerOption = computed(() => (
      videoPreview.value?.containerOptions.find((item) => item.value === downloadOptions.container) ?? null
  ));
  const selectedThumbnailOption = computed(() => (
      videoPreview.value?.thumbnailOptions.find((item) => item.value === downloadOptions.thumbnailFormat) ?? null
  ));
  const dialogPreviewResolution = computed(() => (
      selectedResolutionOption.value?.label || videoPreview.value?.resolution || "-"
  ));
  const dialogPreviewContainer = computed(() => {
    if (downloadOptions.mediaMode === "audio") {
      return downloadOptions.container?.toUpperCase() || videoPreview.value?.container?.toUpperCase() || "-";
    }
    return selectedContainerOption.value?.label || videoPreview.value?.container?.toUpperCase() || "-";
  });
  const dialogPreviewThumbnailFormat = computed(() => (
      selectedThumbnailOption.value?.label || videoPreview.value?.thumbnailFormat?.toUpperCase() || "-"
  ));
  const dialogPreviewBytes = computed(() => {
    if (downloadOptions.mediaMode === "audio" && videoPreview.value?.audioQualityOptions.length) {
      return videoPreview.value.audioQualityOptions
        .find((item) => item.value === downloadOptions.audioQuality)?.totalBytes
        ?? videoPreview.value.totalBytes;
    }
    if (downloadOptions.resolution && videoPreview.value?.resolutionOptions.length) {
      return selectedResolutionOption.value?.totalBytes;
    }
    return videoPreview.value?.totalBytes;
  });

  return {
    currentTab,
    ytDlpVersion,
    task,
    activeTasks,
    history,
    completedHistory,
    logs,
    logPrintingEnabled,
    submitting,
    actionMessage,
    selectedTaskId,
    progressSection,
    downloadDialogOpen,
    loadingPreview,
    videoPreview,
    collectionEntries,
    selectedCollectionUrls,
    collectionPreviewSessionId,
    parsingCollection,
    collectionParseError,
    collectionSelectAll,
    contextMenu,
    searchForm,
    settings,
    runtimeDownloadPreferences,
    hardwareAccelOptions,
    gpuInfos,
    toolUpdates,
    biliAuthStatus,
    youtubeAuthStatus,
    biliLoginMethod,
    biliQrLogin,
    biliSmsPrepare,
    biliSmsForm,
    downloadOptions,
    navItems,
    displayTasks,
    downloadingTasks,
    completedTasks,
    failedTasks,
    selectedTask,
    visibleTasks,
    selectedResolutionOption,
    selectedContainerOption,
    selectedThumbnailOption,
    dialogPreviewResolution,
    dialogPreviewContainer,
    dialogPreviewThumbnailFormat,
    dialogPreviewBytes
  };
}
