import type { Ref } from "vue";
import { setYoutubePoTokenProviderEnabledCommand } from "../../../shared/tauri/environment";
import {
  setRuntimeConcurrentFragments,
  setRuntimeNetworkSettings,
  setRuntimeYoutubeCollectionPacingMode
} from "../../../shared/tauri/preview";
import {
  buildProxyRequest,
  resolveBiliCdnHost
} from "../../downloader/composables/previewFlowRequestBuilders";
import type {
  BiliCollectionParseMode,
  BiliSubtitlePreset,
  CompletedPromptSoundMode,
  CompletedPromptSoundPreset,
  CompletedPromptWindowMode,
  CustomThemePreset,
  ConcurrentFragmentsSettingOption,
  DefaultAudioCodecPreset,
  DefaultAudioQualityPreset,
  DefaultContainerPreset,
  DefaultResolutionPreset,
  DefaultSubtitlePreset,
  DefaultThumbnailPreset,
  DefaultVideoCodecPreset,
  DownloadNamingTemplates,
  DownloadConcurrencyOption,
  DownloadSpeedLimitOption,
  MediaMode,
  PreviewWindowMode,
  BiliCdnMode,
  ProxyMode,
  ProgressSection,
  RuntimeDownloadPreferences,
  YoutubeCollectionRequestPacingMode,
  ThemeBackgroundMode,
  ThemeBackgroundImageFit,
  ThemeBackgroundImagePositionX,
  ThemeBackgroundImagePositionY,
  ThemeBackgroundImageSource
} from "../../downloader/types";

type SubtitleFormat = "srt" | "vtt" | "original";

interface SearchFormState {
  url: string;
  outputDir: string;
}

interface SettingsState {
  biliCookieMode: "browser" | "file";
  biliCookiesFromBrowser: string;
  biliCookiesFromBrowserProfile: string;
  biliCookiesFile: string;
  themeBackground: ThemeBackgroundMode;
  customThemePreset: CustomThemePreset;
  customThemeBackgroundSource: ThemeBackgroundImageSource;
  customThemeBackgroundLocalPath: string;
  customThemeBackgroundRemoteUrl: string;
  customThemeBackgroundFit: ThemeBackgroundImageFit;
  customThemeBackgroundPositionX: ThemeBackgroundImagePositionX;
  customThemeBackgroundPositionY: ThemeBackgroundImagePositionY;
  customThemeBackgroundPositionXPercent: number;
  customThemeBackgroundPositionYPercent: number;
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
  isolatedDefaultThumbnailPreset: DefaultThumbnailPreset;
  isolatedDefaultSubtitlePreset: DefaultSubtitlePreset;
  isolatedLastEnabledSubtitlePreset: DefaultSubtitlePreset;
  isolatedDefaultSubtitleFormat: SubtitleFormat;
  isolatedDefaultAudioQualityPreset: DefaultAudioQualityPreset;
  isolatedDefaultVideoCodecPreset: DefaultVideoCodecPreset;
  isolatedDefaultAudioCodecPreset: DefaultAudioCodecPreset;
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
  youtubeCookieMode: "browser" | "file";
  youtubeCookiesFromBrowser: string;
  youtubeCookiesFromBrowserProfile: string;
  youtubeCookiesFile: string;
  youtubePoTokenProviderEnabled: boolean;
  previewWindowMode: PreviewWindowMode;
  completedPromptWindowEnabled: boolean;
  completedPromptWindowMode: CompletedPromptWindowMode;
  completedPromptSoundEnabled: boolean;
  completedPromptSoundMode: CompletedPromptSoundMode;
  completedPromptSoundPreset: CompletedPromptSoundPreset;
  completedPromptSoundVolume: number;
  completedPromptSoundCustomPath: string;
  completedAutoShutdownEnabled: boolean;
  youtubeNamingOuterFolder: boolean;
  youtubeNamingSubFolder: boolean;
  youtubeNamingFileName: boolean;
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
  biliDirectConcurrentFragments: ConcurrentFragmentsSettingOption;
  ytDlpConcurrentFragments: ConcurrentFragmentsSettingOption;
  biliCollectionParseMode: BiliCollectionParseMode;
  youtubeCollectionRequestPacingMode: YoutubeCollectionRequestPacingMode;
  biliFailedRetryEnabled: boolean;
  biliFailedRetryErrorTypes: string[];
  biliFailedRetryCount: "1" | "3" | "5";
  youtubeFailedRetryEnabled: boolean;
  youtubeFailedRetryErrorTypes: string[];
  youtubeFailedRetryCount: "1" | "3" | "5";
}

interface UseAppSettingsActionsOptions {
  searchForm: SearchFormState;
  settings: SettingsState;
  progressSection: Ref<ProgressSection>;
  logPrintingEnabled: Ref<boolean>;
  runtimeDownloadPreferences: RuntimeDownloadPreferences;
  setRuntimeDownloadPreferences: (
      speedLimit: DownloadSpeedLimitOption,
      maxConcurrentDownloads: DownloadConcurrencyOption,
      writeHistoryEnabled: boolean
  ) => Promise<boolean>;
  onSpeedLimitSwitched?: (label: string) => void;
  onConcurrencySwitched?: (value: DownloadConcurrencyOption, decreased: boolean) => void;
}

function formatSpeedLimitToastLabel(value: DownloadSpeedLimitOption): string {
  if (value === "unlimited") return "不限速";
  const matched = value.match(/^limit_(\d+)mbps$/i);
  if (matched) return `${matched[1]} Mbps`;
  return value;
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

/** 创建设置页各项表单字段的更新动作。 */
export function useAppSettingsActions(options: UseAppSettingsActionsOptions) {
  const {
    searchForm,
    settings,
    progressSection,
    logPrintingEnabled,
    runtimeDownloadPreferences,
    setRuntimeDownloadPreferences,
    onSpeedLimitSwitched,
    onConcurrencySwitched
  } = options;

  /** 更新搜索链接输入值。 */
  function updateSearchUrl(value: string) {
    searchForm.url = value;
  }

  /** 更新下载输出目录输入值。 */
  function updateOutputDir(value: string) {
    searchForm.outputDir = value;
  }

  /** 更新主题背景模式设置。 */
  function updateThemeBackground(value: ThemeBackgroundMode) {
    settings.themeBackground = value;
  }

  function updateCustomThemePreset(value: CustomThemePreset) {
    settings.customThemePreset = value;
  }

  function updateCustomThemeBackgroundSource(value: ThemeBackgroundImageSource) {
    settings.customThemeBackgroundSource = value;
  }

  function updateCustomThemeBackgroundLocalPath(value: string) {
    settings.customThemeBackgroundLocalPath = value;
  }

  function updateCustomThemeBackgroundRemoteUrl(value: string) {
    settings.customThemeBackgroundRemoteUrl = value;
  }

  function updateCustomThemeBackgroundFit(value: ThemeBackgroundImageFit) {
    settings.customThemeBackgroundFit = value;
  }

  function updateCustomThemeBackgroundPositionX(value: ThemeBackgroundImagePositionX) {
    settings.customThemeBackgroundPositionX = value;
  }

  function updateCustomThemeBackgroundPositionY(value: ThemeBackgroundImagePositionY) {
    settings.customThemeBackgroundPositionY = value;
  }

  function updateCustomThemeBackgroundPositionXPercent(value: number) {
    settings.customThemeBackgroundPositionXPercent = value;
  }

  function updateCustomThemeBackgroundPositionYPercent(value: number) {
    settings.customThemeBackgroundPositionYPercent = value;
  }

  function clearCustomThemeBackground() {
    settings.customThemeBackgroundLocalPath = "";
    settings.customThemeBackgroundRemoteUrl = "";
  }

  /** 更新默认媒体下载模式。 */
  function updateDefaultMediaMode(value: MediaMode) {
    settings.defaultMediaMode = value;
    settings.defaultContainerPreset = normalizeContainerPresetForMediaMode(
      value,
      settings.defaultContainerPreset
    );
  }

  /** 更新默认分辨率预设。 */
  function updateDefaultResolutionPreset(value: DefaultResolutionPreset) {
    settings.defaultResolutionPreset = value;
  }

  /** 更新默认封装格式预设。 */
  function updateDefaultContainerPreset(value: DefaultContainerPreset) {
    settings.defaultContainerPreset = normalizeContainerPresetForMediaMode(
      settings.defaultMediaMode,
      value
    );
  }

  /** 更新默认音频质量预设。 */
  function updateDefaultAudioQualityPreset(value: DefaultAudioQualityPreset) {
    settings.defaultAudioQualityPreset = value;
  }

  /** 更新默认视频编码预设。 */
  function updateDefaultVideoCodecPreset(value: DefaultVideoCodecPreset) {
    settings.defaultVideoCodecPreset = value;
  }

  /** 更新默认音频编码预设。 */
  function updateDefaultAudioCodecPreset(value: DefaultAudioCodecPreset) {
    settings.defaultAudioCodecPreset = value;
  }

  /** 更新默认参数预设开关。 */
  function updateDefaultParameterPresetEnabled(value: boolean) {
    settings.defaultParameterPresetEnabled = value;
  }

  /** 更新 YouTube 独立默认媒体模式。 */
  function updateIsolatedDefaultMediaMode(value: MediaMode) {
    settings.isolatedDefaultMediaMode = value;
    settings.isolatedDefaultContainerPreset = normalizeContainerPresetForMediaMode(
      value,
      settings.isolatedDefaultContainerPreset
    );
  }

  /** 更新 YouTube 独立默认分辨率预设。 */
  function updateIsolatedDefaultResolutionPreset(value: DefaultResolutionPreset) {
    settings.isolatedDefaultResolutionPreset = value;
  }

  /** 更新 YouTube 独立默认封装格式预设。 */
  function updateIsolatedDefaultContainerPreset(value: DefaultContainerPreset) {
    settings.isolatedDefaultContainerPreset = normalizeContainerPresetForMediaMode(
      settings.isolatedDefaultMediaMode,
      value
    );
  }

  /** 更新 YouTube 独立默认缩略图预设。 */
  function updateIsolatedDefaultThumbnailPreset(value: DefaultThumbnailPreset) {
    settings.isolatedDefaultThumbnailPreset = value;
  }

  /** 更新 YouTube 独立默认字幕预设并记录最近启用项。 */
  function updateIsolatedDefaultSubtitlePreset(value: DefaultSubtitlePreset) {
    settings.isolatedDefaultSubtitlePreset = value;
    if (value !== "none") {
      settings.isolatedLastEnabledSubtitlePreset = value;
    }
  }

  /** 更新 YouTube 独立默认字幕格式。 */
  function updateIsolatedDefaultSubtitleFormat(value: SubtitleFormat) {
    settings.isolatedDefaultSubtitleFormat = value;
  }

  /** 更新 B 站默认字幕预设。 */
  function updateDefaultSubtitlePreset(value: BiliSubtitlePreset) {
    settings.defaultSubtitlePreset = value;
  }

  /** 更新 B 站默认字幕格式。 */
  function updateDefaultSubtitleFormat(value: SubtitleFormat) {
    settings.defaultSubtitleFormat = value;
  }

  /** 更新 YouTube 独立默认音频质量预设。 */
  function updateIsolatedDefaultAudioQualityPreset(value: DefaultAudioQualityPreset) {
    settings.isolatedDefaultAudioQualityPreset = value;
  }

  /** 更新 YouTube 独立默认视频编码预设。 */
  function updateIsolatedDefaultVideoCodecPreset(value: DefaultVideoCodecPreset) {
    settings.isolatedDefaultVideoCodecPreset = value;
  }

  /** 更新 YouTube 独立默认音频编码预设。 */
  function updateIsolatedDefaultAudioCodecPreset(value: DefaultAudioCodecPreset) {
    settings.isolatedDefaultAudioCodecPreset = value;
  }

  /** 更新 YouTube 独立参数预设开关。 */
  function updateIsolatedParameterPresetEnabled(value: boolean) {
    settings.isolatedParameterPresetEnabled = value;
  }

  /** 更新默认是否下载缩略图。 */
  function updateDefaultDownloadThumbnail(value: boolean) {
    settings.defaultDownloadThumbnail = value;
  }

  /** 更新默认是否下载字幕。 */
  function updateDefaultDownloadSubtitle(value: boolean) {
    settings.defaultDownloadSubtitle = value;
  }

  /** 更新默认是否下载弹幕。 */
  function updateDefaultDownloadDanmaku(value: boolean) {
    settings.defaultDownloadDanmaku = value;
  }

  /**
   * 更新Bilibili命名outerfolder。
   */
  function updateBiliNamingOuterFolder(value: boolean) {
    settings.biliNamingOuterFolder = value;
  }

  /**
   * 更新Bilibili命名subfolder。
   */
  function updateBiliNamingSubFolder(value: boolean) {
    settings.biliNamingSubFolder = value;
  }

  /**
   * 更新Bilibili命名文件name。
   */
  function updateBiliNamingFileName(value: boolean) {
    settings.biliNamingFileName = value;
  }

  /**
   * 更新下载命名模板。
   */
  function updateDownloadNamingTemplates(value: DownloadNamingTemplates) {
    settings.downloadNamingTemplates = value;
  }

  /**
   * 更新Bilibilicookiesfrom浏览器。
   */
  function updateBiliCookiesFromBrowser(value: string) {
    settings.biliCookiesFromBrowser = value;
  }

  /**
   * 更新Bilibilicookiesfrom浏览器profile。
   */
  function updateBiliCookiesFromBrowserProfile(value: string) {
    settings.biliCookiesFromBrowserProfile = value;
  }

  /**
   * 更新BilibiliCookie模式。
   */
  function updateBiliCookieMode(value: "browser" | "file") {
    settings.biliCookieMode = value;
  }

  /**
   * 更新Bilibilicookies文件。
   */
  function updateBiliCookiesFile(value: string) {
    settings.biliCookiesFile = value;
  }

  /** 更新 YouTube cookies 文件路径。 */
  function updateYoutubeCookieMode(value: "browser" | "file") {
    settings.youtubeCookieMode = value;
  }

  /**
   * 更新YouTubecookiesfrom浏览器。
   */
  function updateYoutubeCookiesFromBrowser(value: string) {
    settings.youtubeCookiesFromBrowser = value;
  }

  /**
   * 更新YouTubecookiesfrom浏览器profile。
   */
  function updateYoutubeCookiesFromBrowserProfile(value: string) {
    settings.youtubeCookiesFromBrowserProfile = value;
  }

  /**
   * 更新YouTubecookies文件。
   */
  function updateYoutubeCookiesFile(value: string) {
    settings.youtubeCookiesFile = value;
  }

  /** 更新 YouTube PO Token provider 开关，失败时回滚状态并返回错误信息。 */
  async function updateYoutubePoTokenProviderEnabled(value: boolean) {
    const previous = settings.youtubePoTokenProviderEnabled;
    settings.youtubePoTokenProviderEnabled = value;
    try {
      await setYoutubePoTokenProviderEnabledCommand(value);
      return { ok: true as const };
    } catch (error) {
      settings.youtubePoTokenProviderEnabled = previous;
      return {
        ok: false as const,
        error: error instanceof Error ? error.message : String(error)
      };
    }
  }

  /**
   * 更新预览窗口模式。
   */
  function updatePreviewWindowMode(value: PreviewWindowMode) {
    settings.previewWindowMode = value;
  }

  /**
   * 更新completedprompt窗口启用状态。
   */
  function updateCompletedPromptWindowEnabled(value: boolean) {
    settings.completedPromptWindowEnabled = value;
  }

  /**
   * 更新completedprompt窗口模式。
   */
  function updateCompletedPromptWindowMode(value: CompletedPromptWindowMode) {
    settings.completedPromptWindowMode = value;
  }

  /**
   * 更新completedprompt声音启用状态。
   */
  function updateCompletedPromptSoundEnabled(value: boolean) {
    settings.completedPromptSoundEnabled = value;
  }

  /**
   * 更新completedprompt声音模式。
   */
  function updateCompletedPromptSoundMode(value: CompletedPromptSoundMode) {
    settings.completedPromptSoundMode = value;
  }

  function updateCompletedPromptSoundPreset(value: CompletedPromptSoundPreset) {
    settings.completedPromptSoundPreset = value;
  }

  function updateCompletedPromptSoundVolume(value: number) {
    if (!Number.isFinite(value)) return;
    settings.completedPromptSoundVolume = Math.min(100, Math.max(0, Math.round(value)));
  }

  function updateCompletedPromptSoundCustomPath(value: string) {
    settings.completedPromptSoundCustomPath = value;
  }

  /**
   * 更新completedautoshutdown启用状态。
   */
  function updateCompletedAutoShutdownEnabled(value: boolean) {
    settings.completedAutoShutdownEnabled = value;
  }

  /**
   * 更新YouTube命名outerfolder。
   */
  function updateYoutubeNamingOuterFolder(value: boolean) {
    settings.youtubeNamingOuterFolder = value;
  }

  /**
   * 更新YouTube命名subfolder。
   */
  function updateYoutubeNamingSubFolder(value: boolean) {
    settings.youtubeNamingSubFolder = value;
  }

  /**
   * 更新YouTube命名文件name。
   */
  function updateYoutubeNamingFileName(value: boolean) {
    settings.youtubeNamingFileName = value;
  }

  let networkSyncQueued = false;

  function scheduleSyncNetworkSettingsToBackend() {
    if (networkSyncQueued) {
      return;
    }
    networkSyncQueued = true;
    queueMicrotask(() => {
      networkSyncQueued = false;
      void setRuntimeNetworkSettings({
        ...buildProxyRequest(settings),
        biliCdnHost: resolveBiliCdnHost(settings)
      }).catch(() => {});
    });
  }

  /** 更新代理模式设置。 */
  function updateProxyMode(value: string) {
    settings.proxyMode = value as ProxyMode;
    scheduleSyncNetworkSettingsToBackend();
  }

  /** 更新 B 站 CDN 模式设置。 */
  function updateBiliCdnMode(value: BiliCdnMode) {
    settings.biliCdnMode = value;
    scheduleSyncNetworkSettingsToBackend();
  }

  /** 更新 B 站优质商业 CDN 节点。 */
  function updateBiliCommercialCdnHost(value: string) {
    settings.biliCommercialCdnHost = value;
    scheduleSyncNetworkSettingsToBackend();
  }

  /** 更新 B 站自定义 CDN 节点。 */
  function updateBiliCustomCdnHost(value: string) {
    settings.biliCustomCdnHost = value;
    scheduleSyncNetworkSettingsToBackend();
  }

  /** 更新指定的代理字段值。 */
  function updateProxyField(
      mode: Extract<ProxyMode, "https" | "socket">,
      field: "address" | "port" | "username" | "password",
      value: string
  ) {
    const prefix = mode === "socket" ? "socketProxy" : "httpsProxy";
    const key = `${prefix}${field.charAt(0).toUpperCase()}${field.slice(1)}` as
      | "httpsProxyAddress"
      | "httpsProxyPort"
      | "httpsProxyUsername"
      | "httpsProxyPassword"
      | "socketProxyAddress"
      | "socketProxyPort"
      | "socketProxyUsername"
      | "socketProxyPassword";
    settings[key] = value;
    scheduleSyncNetworkSettingsToBackend();
  }

  /** 更新附加下载参数文本。 */
  function updateExtraArgs(value: string) {
    settings.extraArgs = value;
  }

  function syncConcurrentFragmentsToBackend() {
    const normalizeForBackend = (value: ConcurrentFragmentsSettingOption) => (
      value === "auto" ? null : (value === 1 ? 0 : value)
    );
    void setRuntimeConcurrentFragments({
      biliDirectConcurrentFragments: normalizeForBackend(settings.biliDirectConcurrentFragments),
      ytDlpConcurrentFragments: normalizeForBackend(settings.ytDlpConcurrentFragments)
    }).catch(() => {});
  }

  /** 更新 B 站直连分片下载数设置。 */
  function updateBiliDirectConcurrentFragments(value: ConcurrentFragmentsSettingOption) {
    settings.biliDirectConcurrentFragments = value;
    syncConcurrentFragmentsToBackend();
  }

  /** 更新 yt-dlp 分片下载数设置。 */
  function updateYtDlpConcurrentFragments(value: ConcurrentFragmentsSettingOption) {
    settings.ytDlpConcurrentFragments = value;
    syncConcurrentFragmentsToBackend();
  }

  function updateYoutubeCollectionRequestPacingMode(value: YoutubeCollectionRequestPacingMode) {
    settings.youtubeCollectionRequestPacingMode = value;
    void setRuntimeYoutubeCollectionPacingMode({ mode: value }).catch(() => {});
  }

  function updateBiliFailedRetryEnabled(value: boolean) {
    settings.biliFailedRetryEnabled = value;
  }

  function updateBiliFailedRetryErrorTypes(value: string[]) {
    settings.biliFailedRetryErrorTypes = [...value];
  }

  function updateBiliFailedRetryCount(value: "1" | "3" | "5") {
    settings.biliFailedRetryCount = value;
  }

  function updateYoutubeFailedRetryEnabled(value: boolean) {
    settings.youtubeFailedRetryEnabled = value;
  }

  function updateYoutubeFailedRetryErrorTypes(value: string[]) {
    settings.youtubeFailedRetryErrorTypes = [...value];
  }

  function updateYoutubeFailedRetryCount(value: "1" | "3" | "5") {
    settings.youtubeFailedRetryCount = value;
  }

  /** 切换任务页当前展示的分区。 */
  function setProgressSection(section: ProgressSection) {
    progressSection.value = section;
  }

  /** 更新运行时下载限速。 */
  async function updateDownloadSpeedLimit(value: DownloadSpeedLimitOption) {
    const succeeded = await setRuntimeDownloadPreferences(
      value,
      runtimeDownloadPreferences.maxConcurrentDownloads,
      runtimeDownloadPreferences.writeHistoryEnabled
    );
    if (succeeded) {
      onSpeedLimitSwitched?.(formatSpeedLimitToastLabel(value));
    }
  }

  /** 更新运行时最大并发下载数。 */
  async function updateDownloadMaxConcurrency(value: DownloadConcurrencyOption) {
    const previous = runtimeDownloadPreferences.maxConcurrentDownloads;
    const succeeded = await setRuntimeDownloadPreferences(
      runtimeDownloadPreferences.speedLimit,
      value,
      runtimeDownloadPreferences.writeHistoryEnabled
    );
    if (succeeded && value !== previous) {
      onConcurrencySwitched?.(value, value < previous);
    }
  }

  /** 更新是否允许写入下载记录。 */
  function updateWriteHistoryEnabled(value: boolean) {
    void setRuntimeDownloadPreferences(
      runtimeDownloadPreferences.speedLimit,
      runtimeDownloadPreferences.maxConcurrentDownloads,
      value
    );
  }

  /** 更新日志打印开关。 */
  function updateLogPrintingEnabled(value: boolean) {
    logPrintingEnabled.value = value;
  }

  return {
    updateSearchUrl,
    updateOutputDir,
    updateThemeBackground,
    updateCustomThemePreset,
    updateCustomThemeBackgroundSource,
    updateCustomThemeBackgroundLocalPath,
    updateCustomThemeBackgroundRemoteUrl,
    updateCustomThemeBackgroundFit,
    updateCustomThemeBackgroundPositionX,
    updateCustomThemeBackgroundPositionY,
    updateCustomThemeBackgroundPositionXPercent,
    updateCustomThemeBackgroundPositionYPercent,
    clearCustomThemeBackground,
    updateDefaultMediaMode,
    updateDefaultResolutionPreset,
    updateDefaultContainerPreset,
    updateDefaultAudioQualityPreset,
    updateDefaultVideoCodecPreset,
    updateDefaultAudioCodecPreset,
    updateDefaultParameterPresetEnabled,
    updateIsolatedDefaultMediaMode,
    updateIsolatedDefaultResolutionPreset,
    updateIsolatedDefaultContainerPreset,
    updateIsolatedDefaultThumbnailPreset,
    updateIsolatedDefaultSubtitlePreset,
    updateIsolatedDefaultSubtitleFormat,
    updateDefaultSubtitlePreset,
    updateDefaultSubtitleFormat,
    updateIsolatedDefaultAudioQualityPreset,
    updateIsolatedDefaultVideoCodecPreset,
    updateIsolatedDefaultAudioCodecPreset,
    updateIsolatedParameterPresetEnabled,
    updateDefaultDownloadThumbnail,
    updateDefaultDownloadSubtitle,
    updateDefaultDownloadDanmaku,
    updateBiliNamingOuterFolder,
    updateBiliNamingSubFolder,
    updateBiliNamingFileName,
    updateDownloadNamingTemplates,
    updateBiliCookieMode,
    updateBiliCookiesFromBrowser,
    updateBiliCookiesFromBrowserProfile,
    updateBiliCookiesFile,
    updateYoutubeCookieMode,
    updateYoutubeCookiesFromBrowser,
    updateYoutubeCookiesFromBrowserProfile,
    updateYoutubeCookiesFile,
    updateYoutubePoTokenProviderEnabled,
    updatePreviewWindowMode,
    updateCompletedPromptWindowEnabled,
    updateCompletedPromptWindowMode,
    updateCompletedPromptSoundEnabled,
    updateCompletedPromptSoundMode,
    updateCompletedPromptSoundPreset,
    updateCompletedPromptSoundVolume,
    updateCompletedPromptSoundCustomPath,
    updateCompletedAutoShutdownEnabled,
    updateYoutubeNamingOuterFolder,
    updateYoutubeNamingSubFolder,
    updateYoutubeNamingFileName,
    updateProxyMode,
    updateBiliCdnMode,
    updateBiliCommercialCdnHost,
    updateBiliCustomCdnHost,
    updateProxyField,
    updateExtraArgs,
    updateBiliDirectConcurrentFragments,
    updateYtDlpConcurrentFragments,
    updateYoutubeCollectionRequestPacingMode,
    updateBiliFailedRetryEnabled,
    updateBiliFailedRetryErrorTypes,
    updateBiliFailedRetryCount,
    updateYoutubeFailedRetryEnabled,
    updateYoutubeFailedRetryErrorTypes,
    updateYoutubeFailedRetryCount,
    setProgressSection,
    updateDownloadSpeedLimit,
    updateDownloadMaxConcurrency,
    updateWriteHistoryEnabled,
    updateLogPrintingEnabled
  };
}
