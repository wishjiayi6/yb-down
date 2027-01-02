export type DownloadStatus = "idle" | "running" | "finished" | "paused" | "failed" | "cancelled";
export type ViewTab = "search" | "progress" | "stats" | "settings" | "logs";
export type ProgressSection = "parsing" | "downloading" | "completed" | "failed";
export type LogType = "operation" | "download";
export type MediaMode = "av" | "video" | "audio";
export type DefaultResolutionPreset = "highest" | "8k" | "4k" | "1080p" | "720p" | "480p" | "360p";
export type DefaultAudioQualityPreset = "best" | "192k" | "132k" | "64k";
export type DefaultVideoCodecPreset = "h264" | "vp9" | "av1";
export type DefaultAudioCodecPreset = "aac";
export type DefaultContainerPreset = "mp4" | "mkv" | "webm" | "mp3" | "m4a" | "opus";
export type DefaultThumbnailPreset = "none" | "jpg";
export type DefaultSubtitlePreset =
  | "none"
  | "zh-json3"
  | "zh-auto-vtt"
  | "zh-Han-json3"
  | "zh-Hans-json3"
  | "zh-Han-auto-vtt"
  | "zh-Hans-auto-vtt"
  | "en-json3"
  | "en-auto-vtt"
  | "live_chat-json3";
export type BiliSubtitlePreset = "ai_zh";
export type SubtitleFormat = "srt" | "vtt" | "original";

export type EmbedSubtitlesMode = "off" | "keep" | "delete";
export type ClipMode = "precise" | "fast";
export type ClipSubtitleDanmakuMode = "skip" | "full" | "clip";

export interface ClipSettingsUpdate {
  clipEnabled?: boolean;
  clipStart?: number | null;
  clipEnd?: number | null;
  clipMode?: ClipMode;
  clipSubtitleDanmakuMode?: ClipSubtitleDanmakuMode;
}
export type NamingSegment = "outerFolder" | "subFolder" | "fileName";
export type BiliNamingMode = "single" | "collection";
export type HardwareAccelMode = "disabled" | "auto" | "cuda" | "qsv" | "d3d11va" | "dxva2" | "videotoolbox";
export type ConcurrentFragmentsOption = 0 | 1 | 2 | 4 | 8 | 16;
export type ConcurrentFragmentsSettingOption = "auto" | 0 | 1 | 2 | 4 | 8 | 16;
export type ThemeBackgroundMode = "current" | "light" | "dark" | "system" | "custom";
export type CustomThemePreset =
  | "aurora"
  | "sunset"
  | "forest"
  | "ocean"
  | "rose"
  | "amber"
  | "graphite"
  | "violet"
  | "crimson"
  | "pine"
  | "obsidian"
  | "neon"
  | "copper"
  | "midnight"
  | "emerald"
  | "indigo"
  | "espresso"
  | "plum"
  | "steel"
  | "volcano"
  | "sky"
  | "mint"
  | "pearl"
  | "dawn"
  | "cream"
  | "lavender"
  | "glacier"
  | "sand"
  | "sage"
  | "linen"
  | "slate"
  | "blush"
  | "coral"
  | "apricot"
  | "matcha"
  | "peach"
  | "lemon"
  | "lilac"
  | "aqua"
  | "oat";
export type ThemeBackgroundImageSource = "local" | "remote";
export type ThemeBackgroundImageFit = "cover" | "contain";
export type ThemeBackgroundImagePositionX = "left" | "center" | "right" | "custom";
export type ThemeBackgroundImagePositionY = "top" | "center" | "bottom" | "custom";
export type DownloadSpeedLimitOption =
  | "unlimited"
  | "limit_1000mbps"
  | "limit_500mbps"
  | "limit_200mbps"
  | "limit_100mbps"
  | "limit_50mbps"
  | "limit_20mbps"
  | "limit_10mbps"
  | "limit_5mbps"
  | "limit_1mbps";
export type DownloadConcurrencyOption = 1 | 2 | 3 | 4 | 5 | 10;
export type ProxyMode = "none" | "system" | "http" | "https" | "socket";
export type BiliCdnMode = "default" | "commercial" | "custom";
export type YoutubeCollectionRequestPacingMode = "steady" | "balanced" | "burst";
export type YoutubeChannelParseScope = "all" | "videos" | "shorts" | "playlists";
export type BilibiliSpaceParseScope = "all" | "videos" | "collections" | "series" | "lists";
export type BilibiliFavoriteParseScope = "created" | "followed";
export type YtDlpUpdateChannel = "stable" | "nightly";
export type ToolUpdateMirror = "github" | "cloudflare" | "cloudflare_v4" | "cloudflare_v6";
export type BiliParseMode = "official" | "yt-dlp";
export type BiliCollectionParseMode = "fast" | "detailed";
export type ToolUpdateTarget = "yt-dlp" | "ffmpeg" | "deno";
export type PreviewWindowMode = "embedded" | "webview";
export type CompletedPromptSoundMode = "single" | "all";
export type CompletedPromptSoundPreset = "chime" | "marimba" | "bubble" | "crystal" | "custom" | "none";
export type CompletedPromptWindowMode = "single" | "all";

export interface YtDlpPluginRuntimeInfo {
  channel: string;
  commandPath?: string;
  pluginDir?: string;
  denoPath?: string;
  bgutilServerHome?: string;
  bgutilServerReady: boolean;
  bgutilProviderRunning: boolean;
  providerServerUrlHint?: string;
  providerError?: string | null;
}

export interface YtDlpPoTokenDiagnostic {
  testUrl: string;
  commandPath: string;
  pluginDir: string;
  providerServerUrlHint?: string;
  providerReachable: boolean;
  pluginDiscovered: boolean;
  providerRegistered: boolean;
  providerAttempted: boolean;
  success: boolean;
  summary: string;
  details: string[];
  logExcerpt: string;
}

export interface HardwareAccelOption {
  value: HardwareAccelMode;
  label: string;
}

export interface GpuInfo {
  name: string;
  driverVersion?: string;
  videoProcessor?: string;
  adapterRam?: number;
}

export interface AppMemoryStats {
  processMemoryBytes: number;
  totalSystemMemoryBytes: number;
  availableSystemMemoryBytes: number;
  appCpuPercent?: number | null;
}

export interface BiliAuthStatus {
  loggedIn: boolean;
  source: string;
  username?: string;
  avatar?: string;
  mid?: number;
  message?: string;
  verificationLevel?: string;
  accountIdentified?: boolean;
  lastLoginAt?: number;
}

export type YoutubeAuthStatus = BiliAuthStatus;

export interface BiliQrLoginStart {
  qrcodeKey: string;
  url: string;
}

export interface BiliQrLoginPollResult {
  status: string;
  message: string;
  auth?: BiliAuthStatus;
}

export interface BiliSmsPrepare {
  token: string;
  challenge: string;
  gt: string;
}

export interface NavItem {
  key: ViewTab;
  label: string;
  desc?: string;
  icon: string;
}

export interface LogEntry {
  message: string;
  rawMessage?: string;
  timestamp?: string;
  iconSrc?: string;
  iconAlt?: string;
  type: LogType;
}

export interface VideoOption {
  label: string;
  value: string;
  totalBytes?: number;
}

export interface SubtitleOption {
  label: string;
  value: string;
}

export interface AudioTrack {
  id: string;
  name: string;
  language: string;
  formatId: string;
}

export interface VideoPreviewEntry {
  title?: string;
  favoriteFolderTitle?: string;
  collectionTitle?: string;
  collectionId?: string;
  collectionKind?: string;
  entryTitle?: string;
  avId?: string;
  bvId?: string;
  cid?: string;
  uploader?: string;
  uploaderUid?: string;
  category?: string;
  publishedAt?: string;
  accessStatusLabel?: string;
  thumbnail?: string;
  duration?: number;
  resolution?: string;
  container?: string;
  audioQuality?: string;
  codec?: string;
  audioCodec?: string;
  totalBytes?: number;
  url: string;
}

export interface HeroMetric {
  label: string;
  value: string;
}

export interface VideoPreview {
  title?: string;
  collectionTitle?: string;
  collectionId?: string;
  entryTitle?: string;
  avId?: string;
  bvId?: string;
  cid?: string;
  uploader?: string;
  uploaderUid?: string;
  category?: string;
  publishedAt?: string;
  thumbnail?: string;
  thumbnailFormat?: string;
  resolution?: string;
  container?: string;
  audioQuality?: string;
  codec?: string;
  audioCodec?: string;
  duration?: number;
  totalBytes?: number;
  viewCount?: number;
  heroMetrics?: HeroMetric[];
  resolutionOptions: VideoOption[];
  containerOptions: VideoOption[];
  thumbnailOptions: VideoOption[];
  subtitleOptions: SubtitleOption[];
  audioQualityOptions: VideoOption[];
  codecOptions: VideoOption[];
  audioCodecOptions: VideoOption[];
  audioTracks: AudioTrack[];
  accessStatusLabel?: string;
  isCollection?: boolean;
  entryCount?: number;
  entries: VideoPreviewEntry[];
}

export interface DownloadTask {
  id: string;
  url: string;
  outputDir: string;
  fileName?: string;
  extraArgs?: string;
  cookiesFromBrowser?: string;
  cookiesFile?: string;
  proxyMode?: ProxyMode;
  proxyAddress?: string;
  proxyPort?: string;
  proxyUsername?: string;
  proxyPassword?: string;
  biliParseMode?: BiliParseMode;
  biliCdnHost?: string;
  biliCollectionParseMode?: BiliCollectionParseMode;
  hardwareAccel?: HardwareAccelMode;
  speedLimit?: DownloadSpeedLimitOption;
  concurrentFragments?: ConcurrentFragmentsOption;
  maxConcurrentDownloads?: DownloadConcurrencyOption;
  youtubeCollectionRequestPacingMode?: YoutubeCollectionRequestPacingMode;
  mediaMode?: MediaMode;
  selectedResolution?: string;
  selectedContainer?: string;
  selectedThumbnailFormat?: string;
  selectedSubtitles?: string[];
  subtitleFormat?: SubtitleFormat;
  embedSubtitlesMode?: EmbedSubtitlesMode;
  downloadDanmaku?: boolean;
  downloadThumbnail?: boolean;
  downloadSubtitles?: boolean;
  clipEnabled?: boolean;
  clipStart?: number | null;
  clipEnd?: number | null;
  clipMode?: ClipMode;
  clipSubtitleDanmakuMode?: ClipSubtitleDanmakuMode;
  title?: string;
  collectionTitle?: string;
  collectionId?: string;
  collectionGroupId?: string;
  collectionOrder?: number;
  collectionTotalCount?: number;
  thumbnail?: string;
  resolution?: string;
  container?: string;
  audioQuality?: string;
  codec?: string;
  audioCodec?: string;
  selectedAudioTrack?: AudioTrack;
  duration?: number;
  totalBytes?: number;
  downloadedBytes?: number;
  videoTotalBytes?: number;
  progress: number;
  status: DownloadStatus;
  speed?: string;
  maxSpeed?: string;
  averageSpeed?: string;
  eta?: string;
  etaUpdatedAt?: number;
  etaSamples?: number[];
  lastMessage?: string;
  lastErrorMessage?: string;
  startedAt?: number;
  elapsedSeconds?: number;
  elapsedSecondsUpdatedAt?: number;
  downloadElapsedSeconds?: number;
  videoDownloadElapsedSeconds?: number;
  finishedAt?: string;
}

export interface HistoryPageQuery {
  page?: number;
  pageSize?: number;
  keyword?: string;
  date?: string;
  status?: string;
  platform?: "all" | "bilibili" | "youtube" | "other";
  sortBy?: "newest" | "oldest" | "title";
}

export interface HistoryDaySummary {
  total: number;
  youtube: number;
  bilibili: number;
}

export interface HistoryCleanupCounts {
  all: number;
  completed: number;
  failed: number;
}

export interface HistoryPageResult {
  items: DownloadTask[];
  total: number;
  page: number;
  pageSize: number;
  daySummaries?: Record<string, HistoryDaySummary>;
  cleanupCounts?: HistoryCleanupCounts;
}

export interface NamingRuleSet {
  single: string[];
  collection: string[];
  singleAutoTruncate?: boolean;
  collectionAutoTruncate?: boolean;
}

export interface BiliNamingTemplateSet {
  outerFolder: NamingRuleSet;
  subFolder: NamingRuleSet;
  fileName: NamingRuleSet;
}

export interface YoutubeNamingTemplateSet {
  outerFolder: NamingRuleSet;
  subFolder: NamingRuleSet;
  fileName: NamingRuleSet;
}

export interface DownloadNamingTemplates {
  bili: BiliNamingTemplateSet;
  youtube: YoutubeNamingTemplateSet;
  autoTruncate?: boolean;
}

export interface ProgressPayload {
  id: string;
  mediaMode?: MediaMode;
  url?: string;
  outputDir?: string;
  title?: string;
  collectionTitle?: string;
  collectionId?: string;
  collectionGroupId?: string;
  collectionOrder?: number;
  collectionTotalCount?: number;
  thumbnail?: string;
  resolution?: string;
  container?: string;
  audioQuality?: string;
  codec?: string;
  audioCodec?: string;
  duration?: number;
  totalBytes?: number;
  downloadedBytes?: number;
  videoTotalBytes?: number;
  progress?: number;
  speed?: string;
  maxSpeed?: string;
  averageSpeed?: string;
  eta?: string;
  message?: string;
  status?: DownloadStatus;
  elapsedSeconds?: number;
  downloadElapsedSeconds?: number;
  videoDownloadElapsedSeconds?: number;
  finishedAt?: string;
}

export interface ParseTaskItem {
  sessionId: string;
  url: string;
  progress: number;
  message: string;
  status: "idle" | "running" | "done" | "error" | "cancelled";
}

export interface ParsePreviewTask {
  url: string;
  progress: number;
  message: string;
  status: "idle" | "running" | "done" | "error" | "cancelled";
}

export interface CollectionEntryEvent {
  sessionId: string;
  url: string;
  entry: VideoPreviewEntry;
}

export interface CollectionProgressEvent {
  sessionId: string;
  current: number;
  total: number;
  progress: number;
  message: string;
}

export interface CollectionDoneEvent {
  sessionId: string;
  total: number;
}

export interface CollectionErrorEvent {
  sessionId: string;
  message: string;
}

export interface PreviewProgressEvent {
  sessionId: string;
  url: string;
  progress: number;
  message: string;
}

export interface PreviewDoneEvent {
  sessionId: string;
  url: string;
  preview: VideoPreview;
}

export interface PreviewErrorEvent {
  sessionId: string;
  url: string;
  message: string;
}

export interface ParsePreviewTaskLike {
  url: string;
  progress: number;
  message: string;
  status: "idle" | "running" | "done" | "error" | "cancelled";
}

export interface DownloadDialogItem {
  id: string;
  previewSessionId: string;
  collectionSessionId: string | null;
  sourceUrl: string;
  open: boolean;
  outputDir: string;
  cookiesFromBrowser: string;
  cookiesFile: string;
  extraArgs: string;
  hardwareAccel: HardwareAccelMode;
  videoPreview: VideoPreview | null;
  parseProgress: number;
  parseMessage: string;
  customTitle: string;
  parsingCollection: boolean;
  collectionParsedCount: number;
  collectionTotalCount: number;
  collectionParseError: string;
  collectionEntries: VideoPreviewEntry[];
  selectedCollectionUrls: string[];
  collectionSelectAll: boolean;
  mediaMode: MediaMode;
  downloadCollection: boolean;
  downloadModeLocked: boolean;
  resolution: string;
  container: string;
  audioQuality: string;
  codec: string;
  audioCodec: string;
  selectedAudioTrackId: string;
  downloadDanmaku: boolean;
  thumbnailFormat: string;
  selectedSubtitles: string[];
  subtitleFormat: SubtitleFormat;
  embedSubtitlesMode: EmbedSubtitlesMode;
  clipEnabled: boolean;
  clipStart: number | null;
  clipEnd: number | null;
  clipMode: ClipMode;
  clipSubtitleDanmakuMode: ClipSubtitleDanmakuMode;
  submitting: boolean;
}

export type DownloadDialogWindowAction =
  | "close"
  | "focus"
  | "startDownload"
  | "refreshPreview"
  | "titleChange"
  | "mediaModeChange"
  | "resolutionChange"
  | "containerChange"
  | "audioQualityChange"
  | "codecChange"
  | "audioCodecChange"
  | "audioTrackChange"
  | "downloadThumbnailChange"
  | "downloadDanmakuChange"
  | "thumbnailFormatChange"
  | "subtitleEnabledChange"
  | "subtitleChange"
  | "subtitleFormatChange"
  | "embedSubtitlesModeChange"
  | "clipSettingsChange"
  | "collectionSelectAllChange"
  | "collectionEntryChange"
  | "collectionEntriesChange";

export type DownloadDialogWindowPayload =
  | { id: string; action: "close"; source?: string }
  | { id: string; action: "focus" | "startDownload" | "refreshPreview" }
  | { id: string; action: "titleChange"; value: string }
  | { id: string; action: "mediaModeChange"; value: MediaMode }
  | { id: string; action: "resolutionChange"; value: string }
  | { id: string; action: "containerChange"; value: string }
  | { id: string; action: "audioQualityChange"; value: string }
  | { id: string; action: "codecChange"; value: string }
  | { id: string; action: "audioCodecChange"; value: string }
  | { id: string; action: "audioTrackChange"; value: string }
  | { id: string; action: "downloadThumbnailChange"; value: boolean }
  | { id: string; action: "downloadDanmakuChange"; value: boolean }
  | { id: string; action: "thumbnailFormatChange"; value: string }
  | { id: string; action: "subtitleEnabledChange"; value: boolean }
  | { id: string; action: "subtitleChange"; value: string }
  | { id: string; action: "subtitleFormatChange"; value: SubtitleFormat }
  | { id: string; action: "embedSubtitlesModeChange"; value: EmbedSubtitlesMode }
  | { id: string; action: "clipSettingsChange"; value: ClipSettingsUpdate }
  | { id: string; action: "collectionSelectAllChange"; value: boolean }
  | { id: string; action: "collectionEntryChange"; entryKey: string; checked: boolean }
  | { id: string; action: "collectionEntriesChange"; entryKeys: string[]; checked: boolean };

export interface DownloadDialogWindowState {
  dialog: DownloadDialogItem;
  themeBackground: ThemeBackgroundMode;
  customThemePreset: CustomThemePreset;
  dialogPreviewResolution: string;
  dialogPreviewContainer: string;
  dialogPreviewThumbnailFormat: string;
  dialogPreviewBytes?: number;
}

export interface CollectionChoiceState {
  id: string;
  open: boolean;
  url: string;
  mode?: "collection" | "youtubeChannel" | "bilibiliSpace" | "bilibiliFavorite";
  parseTaskId?: string;
  title?: string;
  entryCount?: number;
  probing: boolean;
}

export interface CollectionProbeResult {
  isCollection: boolean;
  title?: string;
  entryCount?: number;
}

export interface ContextMenuState {
  visible: boolean;
  x: number;
  y: number;
  taskId: string | null;
}

export interface RuntimeDownloadPreferences {
  speedLimit: DownloadSpeedLimitOption;
  maxConcurrentDownloads: DownloadConcurrencyOption;
  writeHistoryEnabled: boolean;
}

export interface ToolUpdateInfo {
  tool: string;
  displayName: string;
  installedVersion?: string;
  latestVersion?: string;
  updateAvailable: boolean;
  message: string;
}

export interface ToolUpdateState extends ToolUpdateInfo {
  checking: boolean;
  updating: boolean;
  progress: number;
  progressMessage: string;
}

export interface ToolUpdateProgressEvent {
  tool: string;
  channel?: YtDlpUpdateChannel;
  progress: number;
  message: string;
}
