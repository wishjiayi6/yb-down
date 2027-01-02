import {
  setBiliFailedRetryConfig,
  setYoutubeFailedRetryConfig
} from "../../../shared/tauri/downloads";
import { setYoutubePoTokenProviderEnabledCommand } from "../../../shared/tauri/environment";
import type { Ref } from "vue";
import type {
  BiliSubtitlePreset,
  CompletedPromptSoundMode,
  CompletedPromptSoundPreset,
  CompletedPromptWindowMode,
  ConcurrentFragmentsSettingOption,
  CustomThemePreset,
  DownloadConcurrencyOption,
  DownloadNamingTemplates,
  DownloadSpeedLimitOption,
  DefaultAudioCodecPreset,
  DefaultAudioQualityPreset,
  DefaultContainerPreset,
  DefaultResolutionPreset,
  DefaultSubtitlePreset,
  DefaultThumbnailPreset,
  DefaultVideoCodecPreset,
  MediaMode,
  PreviewWindowMode,
  RuntimeDownloadPreferences,
  YoutubeCollectionRequestPacingMode,
  ThemeBackgroundMode,
  ThemeBackgroundImageFit,
  ThemeBackgroundImagePositionX,
  ThemeBackgroundImagePositionY,
  ThemeBackgroundImageSource,
  BiliCdnMode,
  ProxyMode
} from "../../downloader/types";


export type SubtitleFormat = "srt" | "vtt" | "original";

export interface SearchFormState {
  outputDir: string;
}

export interface SettingsState {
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
  biliCookieMode: "browser" | "file";
  biliCookiesFromBrowser: string;
  biliCookiesFromBrowserProfile: string;
  biliCookiesFile: string;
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
  youtubeNamingOuterFolder: boolean;
  youtubeNamingSubFolder: boolean;
  youtubeNamingFileName: boolean;
  clipboardRecordMode: "all" | "bilibili" | "youtube" | "none";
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
  youtubeCollectionRequestPacingMode: YoutubeCollectionRequestPacingMode;
  biliFailedRetryEnabled: boolean;
  biliFailedRetryErrorTypes: string[];
  biliFailedRetryCount: "1" | "3" | "5";
  youtubeFailedRetryEnabled: boolean;
  youtubeFailedRetryErrorTypes: string[];
  youtubeFailedRetryCount: "1" | "3" | "5";
}

export interface UseAppShellPreferencesOptions {
  searchForm: SearchFormState;
  settings: SettingsState;
  logPrintingEnabled: Ref<boolean>;
  autoClipboardParsingEnabled: Ref<boolean>;
  setAutoClipboardParsingEnabled: (value: boolean) => void;
  runtimeDownloadPreferences: RuntimeDownloadPreferences;
  setRuntimeDownloadPreferences: (
    speedLimit: DownloadSpeedLimitOption,
    maxConcurrentDownloads: DownloadConcurrencyOption,
    writeHistoryEnabled: boolean
  ) => Promise<boolean | void>;
}

export interface PersistedAppSettings {
  outputDir: string;
  logPrintingEnabled: boolean;
  autoClipboardParsingEnabled: boolean;
  speedLimit: DownloadSpeedLimitOption;
  maxConcurrentDownloads: DownloadConcurrencyOption;
  writeHistoryEnabled: boolean;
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
  biliCookieMode: "browser" | "file";
  biliCookiesFromBrowser: string;
  biliCookiesFromBrowserProfile: string;
  biliCookiesFile: string;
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
  youtubeNamingOuterFolder: boolean;
  youtubeNamingSubFolder: boolean;
  youtubeNamingFileName: boolean;
  clipboardRecordMode: "all" | "bilibili" | "youtube" | "none";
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
  youtubeCollectionRequestPacingMode: YoutubeCollectionRequestPacingMode;
  biliFailedRetryEnabled: boolean;
  biliFailedRetryErrorTypes: string[];
  biliFailedRetryCount: "1" | "3" | "5";
  youtubeFailedRetryEnabled: boolean;
  youtubeFailedRetryErrorTypes: string[];
  youtubeFailedRetryCount: "1" | "3" | "5";
}

export const SIDEBAR_WIDTH_STORAGE_KEY = "video_downloader.sidebar_width";
export const LEGACY_COOKIES_FROM_BROWSER_STORAGE_KEY = "video_downloader.cookies_from_browser";
export const LEGACY_COOKIES_FROM_BROWSER_PROFILE_STORAGE_KEY = "video_downloader.cookies_from_browser_profile";
export const THEME_BACKGROUND_STORAGE_KEY = "video_downloader.theme_background";
export const THEME_CUSTOM_PRESET_STORAGE_KEY = "video_downloader.theme_custom_preset";
export const THEME_BACKGROUND_IMAGE_SOURCE_STORAGE_KEY = "video_downloader.theme_background_image_source";
export const THEME_BACKGROUND_IMAGE_LOCAL_PATH_STORAGE_KEY = "video_downloader.theme_background_image_local_path";
export const THEME_BACKGROUND_IMAGE_REMOTE_URL_STORAGE_KEY = "video_downloader.theme_background_image_remote_url";
export const THEME_BACKGROUND_IMAGE_FIT_STORAGE_KEY = "video_downloader.theme_background_image_fit";
export const THEME_BACKGROUND_IMAGE_POSITION_X_STORAGE_KEY = "video_downloader.theme_background_image_position_x";
export const THEME_BACKGROUND_IMAGE_POSITION_Y_STORAGE_KEY = "video_downloader.theme_background_image_position_y";
export const THEME_BACKGROUND_IMAGE_POSITION_X_PERCENT_STORAGE_KEY = "video_downloader.theme_background_image_position_x_percent";
export const THEME_BACKGROUND_IMAGE_POSITION_Y_PERCENT_STORAGE_KEY = "video_downloader.theme_background_image_position_y_percent";
export const BILI_COOKIES_FROM_BROWSER_STORAGE_KEY = "video_downloader.bili_cookies_from_browser";
export const BILI_COOKIES_FROM_BROWSER_PROFILE_STORAGE_KEY = "video_downloader.bili_cookies_from_browser_profile";
export const BILI_COOKIE_MODE_STORAGE_KEY = "video_downloader.bili_cookie_mode";
export const BILI_COOKIES_FILE_STORAGE_KEY = "video_downloader.bili_cookies_file";
export const YOUTUBE_COOKIE_SOURCE_STORAGE_KEY = "video_downloader.youtube_cookie_mode";
export const YOUTUBE_COOKIES_FROM_BROWSER_STORAGE_KEY = "video_downloader.youtube_cookies_from_browser";
export const YOUTUBE_COOKIES_FROM_BROWSER_PROFILE_STORAGE_KEY = "video_downloader.youtube_cookies_from_browser_profile";
export const YOUTUBE_COOKIES_FILE_STORAGE_KEY = "video_downloader.youtube_cookies_file";
export const YOUTUBE_PO_TOKEN_PROVIDER_ENABLED_STORAGE_KEY = "video_downloader.youtube_po_token_provider_enabled";
export const PREVIEW_WINDOW_MODE_STORAGE_KEY = "video_downloader.preview_window_mode";
export const COMPLETED_PROMPT_WINDOW_ENABLED_STORAGE_KEY = "video_downloader.completed_prompt_window_enabled";
export const COMPLETED_PROMPT_WINDOW_MODE_STORAGE_KEY = "video_downloader.completed_prompt_window_mode";
export const COMPLETED_PROMPT_SOUND_ENABLED_STORAGE_KEY = "video_downloader.completed_prompt_sound_enabled";
export const COMPLETED_PROMPT_SOUND_MODE_STORAGE_KEY = "video_downloader.completed_prompt_sound_mode";
export const COMPLETED_AUTO_SHUTDOWN_ENABLED_STORAGE_KEY = "video_downloader.completed_auto_shutdown_enabled";
export const DEFAULT_PARAMETER_PRESET_ENABLED_STORAGE_KEY = "video_downloader.default_parameter_preset_enabled";
export const ISOLATED_PARAMETER_PRESET_ENABLED_STORAGE_KEY = "video_downloader.isolated_parameter_preset_enabled";
export const LEGACY_PRESET_SETTINGS_STORAGE_KEY = "video_downloader.preset_settings";
export const BILI_PRESET_SETTINGS_STORAGE_KEY = "video_downloader.bili_preset_settings";
export const YOUTUBE_PRESET_SETTINGS_STORAGE_KEY = "video_downloader.youtube_preset_settings";
export const YOUTUBE_COLLECTION_REQUEST_PACING_MODE_STORAGE_KEY = "video_downloader.youtube_collection_request_pacing_mode";
export const BILI_FAILED_RETRY_ENABLED_STORAGE_KEY = "video_downloader.bili_failed_retry_enabled";
export const BILI_FAILED_RETRY_ERROR_TYPES_STORAGE_KEY = "video_downloader.bili_failed_retry_error_types";
export const BILI_FAILED_RETRY_COUNT_STORAGE_KEY = "video_downloader.bili_failed_retry_count";
export const YOUTUBE_FAILED_RETRY_ENABLED_STORAGE_KEY = "video_downloader.youtube_failed_retry_enabled";
export const YOUTUBE_FAILED_RETRY_ERROR_TYPES_STORAGE_KEY = "video_downloader.youtube_failed_retry_error_types";
export const YOUTUBE_FAILED_RETRY_COUNT_STORAGE_KEY = "video_downloader.youtube_failed_retry_count";
export const LOG_PRINTING_ENABLED_STORAGE_KEY = "video_downloader.log_printing_enabled";
export const WRITE_HISTORY_ENABLED_STORAGE_KEY = "video_downloader.write_history_enabled";

export function normalizeContainerPresetForMediaMode(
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

export function normalizeBiliFailedRetryErrorTypes(value: unknown): string[] {
  const valid = new Set([
    "chunk-read-failed",
    "chunk-request-failed",
    "chunk-response-status",
    "direct-response-status",
    "merge-invalid-input",
    "task-db-locked"
  ]);
  if (!Array.isArray(value)) {
    return [
      "chunk-read-failed",
      "chunk-request-failed",
      "chunk-response-status",
      "direct-response-status",
      "merge-invalid-input",
      "task-db-locked"
    ];
  }
  const normalized = value
    .filter((item): item is string => typeof item === "string")
    .map((item) => item.trim())
    .filter((item) => valid.has(item));
  return normalized.length
    ? [...new Set(normalized)]
    : [
        "chunk-read-failed",
        "chunk-request-failed",
        "chunk-response-status",
        "direct-response-status",
        "merge-invalid-input",
        "task-db-locked"
      ];
}

export function normalizeBiliFailedRetryCount(value: unknown): "1" | "3" | "5" {
  return value === "1" || value === "3" || value === "5" ? value : "3";
}

export function normalizeYoutubeFailedRetryErrorTypes(value: unknown): string[] {
  const valid = new Set(["http-429", "http-403"]);
  if (!Array.isArray(value)) {
    return ["http-429", "http-403"];
  }
  const normalized = value
    .filter((item): item is string => typeof item === "string")
    .map((item) => item.trim())
    .filter((item) => valid.has(item));
  return normalized.length ? [...new Set(normalized)] : ["http-429", "http-403"];
}

export function normalizeYoutubeFailedRetryCount(value: unknown): "1" | "3" | "5" {
  return value === "1" || value === "3" || value === "5" ? value : "1";
}

export function normalizeYoutubeNamingRuleSet(value: unknown, fallbackAutoTruncate = true) {
  const normalizeTokens = (items: unknown) =>
    Array.isArray(items)
      ? (items as string[]).filter((item) => item !== "任务名称")
      : [];

  if (Array.isArray(value)) {
    return {
      single: normalizeTokens(value),
      collection: normalizeTokens(value),
      singleAutoTruncate: fallbackAutoTruncate,
      collectionAutoTruncate: fallbackAutoTruncate
    };
  }

  const record = (value && typeof value === "object") ? value as Record<string, unknown> : {};
  return {
    single: normalizeTokens(record.single),
    collection: normalizeTokens(record.collection),
    singleAutoTruncate: typeof record.singleAutoTruncate === "boolean"
      ? record.singleAutoTruncate
      : fallbackAutoTruncate,
    collectionAutoTruncate: typeof record.collectionAutoTruncate === "boolean"
      ? record.collectionAutoTruncate
      : fallbackAutoTruncate
  };
}

export function normalizeDownloadNamingTemplates(value: unknown): DownloadNamingTemplates | undefined {
  if (!value || typeof value !== "object") return undefined;
  const parsed = value as Record<string, unknown>;
  const bili = (parsed.bili && typeof parsed.bili === "object") ? parsed.bili as Record<string, unknown> : {};
  const youtube = (parsed.youtube && typeof parsed.youtube === "object") ? parsed.youtube as Record<string, unknown> : {};
  const fallbackAutoTruncate = typeof parsed.autoTruncate === "boolean" ? parsed.autoTruncate : true;
  const normalizeTokens = (items: unknown) =>
    Array.isArray(items)
      ? (items as string[]).filter((item) => item !== "任务名称")
      : [];
  const normalizeBiliRuleSet = (ruleValue: unknown, filterCollectionPublishTime = false) => {
    const record = (ruleValue && typeof ruleValue === "object") ? ruleValue as Record<string, unknown> : {};
    const collectionTokens = normalizeTokens(record.collection);
    return {
      single: normalizeTokens(record.single),
      collection: filterCollectionPublishTime
        ? collectionTokens.filter((item) => item !== "发布时间")
        : collectionTokens,
      singleAutoTruncate: typeof record.singleAutoTruncate === "boolean"
        ? record.singleAutoTruncate
        : fallbackAutoTruncate,
      collectionAutoTruncate: typeof record.collectionAutoTruncate === "boolean"
        ? record.collectionAutoTruncate
        : fallbackAutoTruncate
    };
  };

  return {
    bili: {
      outerFolder: normalizeBiliRuleSet(bili.outerFolder, true),
      subFolder: normalizeBiliRuleSet(bili.subFolder),
      fileName: normalizeBiliRuleSet(bili.fileName)
    },
    youtube: {
      outerFolder: normalizeYoutubeNamingRuleSet(youtube.outerFolder, fallbackAutoTruncate),
      subFolder: normalizeYoutubeNamingRuleSet(youtube.subFolder, fallbackAutoTruncate),
      fileName: normalizeYoutubeNamingRuleSet(youtube.fileName, fallbackAutoTruncate)
    },
    autoTruncate: fallbackAutoTruncate
  };
}

export function normalizeVideoCodecPreset(value: unknown): DefaultVideoCodecPreset | undefined {
  if (value === "h264" || value === "vp9" || value === "av1") {
    return value;
  }

  if (value === "h265") {
    return "vp9";
  }

  return undefined;
}

export function normalizeResolutionPreset(value: unknown): DefaultResolutionPreset | undefined {
  if (
    value === "highest"
    || value === "8k"
    || value === "4k"
    || value === "1080p"
    || value === "720p"
    || value === "480p"
    || value === "360p"
  ) {
    return value;
  }

  return undefined;
}

export function normalizeCustomThemePreset(value: unknown): CustomThemePreset {
  if (
    value === "aurora"
    || value === "sunset"
    || value === "forest"
    || value === "ocean"
    || value === "rose"
    || value === "amber"
    || value === "graphite"
    || value === "violet"
    || value === "crimson"
    || value === "pine"
    || value === "obsidian"
    || value === "neon"
    || value === "copper"
    || value === "midnight"
    || value === "emerald"
    || value === "indigo"
    || value === "espresso"
    || value === "plum"
    || value === "steel"
    || value === "volcano"
    || value === "sky"
    || value === "mint"
    || value === "pearl"
    || value === "dawn"
    || value === "cream"
    || value === "lavender"
    || value === "glacier"
    || value === "sand"
    || value === "sage"
    || value === "linen"
    || value === "slate"
    || value === "blush"
    || value === "coral"
    || value === "apricot"
    || value === "matcha"
    || value === "peach"
    || value === "lemon"
    || value === "lilac"
    || value === "aqua"
    || value === "oat"
  ) {
    return value;
  }

  return "aurora";
}

export function writeStorage(key: string, value: string) {
  try {
    window.localStorage.setItem(key, value);
  } catch (_) {
    // Ignore storage failures and keep runtime value.
  }
}

export function removeStorage(key: string) {
  try {
    window.localStorage.removeItem(key);
  } catch (_) {
    // Ignore storage failures and keep runtime value.
  }
}

export function readStorage(key: string) {
  try {
    return window.localStorage.getItem(key);
  } catch (_) {
    return null;
  }
}

export function loadJsonStorage(key: string) {
  const stored = readStorage(key);
  if (!stored) return undefined;
  try {
    return JSON.parse(stored) as unknown;
  } catch {
    return undefined;
  }
}

export function isObject(value: unknown): value is Record<string, unknown> {
  return Boolean(value) && typeof value === "object" && !Array.isArray(value);
}

export function readLegacyPersistedSettings(): Partial<PersistedAppSettings> {
  const legacy: Partial<PersistedAppSettings> = {};

  const storedThemeBackground = readStorage(THEME_BACKGROUND_STORAGE_KEY);
  if (
    storedThemeBackground === "current"
    || storedThemeBackground === "light"
    || storedThemeBackground === "dark"
    || storedThemeBackground === "system"
    || storedThemeBackground === "custom"
  ) {
    legacy.themeBackground = storedThemeBackground;
  }

  legacy.customThemePreset = normalizeCustomThemePreset(readStorage(THEME_CUSTOM_PRESET_STORAGE_KEY));

  const storedThemeBackgroundImageSource = readStorage(THEME_BACKGROUND_IMAGE_SOURCE_STORAGE_KEY);
  if (storedThemeBackgroundImageSource === "local" || storedThemeBackgroundImageSource === "remote") {
    legacy.customThemeBackgroundSource = storedThemeBackgroundImageSource;
  }

  const storedThemeBackgroundLocalPath = readStorage(THEME_BACKGROUND_IMAGE_LOCAL_PATH_STORAGE_KEY);
  if (storedThemeBackgroundLocalPath !== null) {
    legacy.customThemeBackgroundLocalPath = storedThemeBackgroundLocalPath;
  }

  const storedThemeBackgroundRemoteUrl = readStorage(THEME_BACKGROUND_IMAGE_REMOTE_URL_STORAGE_KEY);
  if (storedThemeBackgroundRemoteUrl !== null) {
    legacy.customThemeBackgroundRemoteUrl = storedThemeBackgroundRemoteUrl;
  }

  const storedThemeBackgroundImageFit = readStorage(THEME_BACKGROUND_IMAGE_FIT_STORAGE_KEY);
  if (storedThemeBackgroundImageFit === "cover" || storedThemeBackgroundImageFit === "contain") {
    legacy.customThemeBackgroundFit = storedThemeBackgroundImageFit;
  }

  const storedThemeBackgroundImagePositionX = readStorage(THEME_BACKGROUND_IMAGE_POSITION_X_STORAGE_KEY);
  if (storedThemeBackgroundImagePositionX === "left" || storedThemeBackgroundImagePositionX === "center" || storedThemeBackgroundImagePositionX === "right" || storedThemeBackgroundImagePositionX === "custom") {
    legacy.customThemeBackgroundPositionX = storedThemeBackgroundImagePositionX;
  }

  const storedThemeBackgroundImagePositionY = readStorage(THEME_BACKGROUND_IMAGE_POSITION_Y_STORAGE_KEY);
  if (storedThemeBackgroundImagePositionY === "top" || storedThemeBackgroundImagePositionY === "center" || storedThemeBackgroundImagePositionY === "bottom" || storedThemeBackgroundImagePositionY === "custom") {
    legacy.customThemeBackgroundPositionY = storedThemeBackgroundImagePositionY;
  }

  const storedThemeBackgroundImagePositionXPercent = Number(readStorage(THEME_BACKGROUND_IMAGE_POSITION_X_PERCENT_STORAGE_KEY));
  if (Number.isFinite(storedThemeBackgroundImagePositionXPercent)) {
    legacy.customThemeBackgroundPositionXPercent = Math.min(100, Math.max(0, storedThemeBackgroundImagePositionXPercent));
  }

  const storedThemeBackgroundImagePositionYPercent = Number(readStorage(THEME_BACKGROUND_IMAGE_POSITION_Y_PERCENT_STORAGE_KEY));
  if (Number.isFinite(storedThemeBackgroundImagePositionYPercent)) {
    legacy.customThemeBackgroundPositionYPercent = Math.min(100, Math.max(0, storedThemeBackgroundImagePositionYPercent));
  }

  const storedBiliCookieMode = readStorage(BILI_COOKIE_MODE_STORAGE_KEY);
  if (storedBiliCookieMode === "browser" || storedBiliCookieMode === "file") {
    legacy.biliCookieMode = storedBiliCookieMode;
  }
  const storedBiliCookiesFromBrowser = readStorage(BILI_COOKIES_FROM_BROWSER_STORAGE_KEY);
  if (storedBiliCookiesFromBrowser !== null) {
    legacy.biliCookiesFromBrowser = storedBiliCookiesFromBrowser;
  }
  const storedBiliCookiesFromBrowserProfile = readStorage(BILI_COOKIES_FROM_BROWSER_PROFILE_STORAGE_KEY);
  if (storedBiliCookiesFromBrowserProfile !== null) {
    legacy.biliCookiesFromBrowserProfile = storedBiliCookiesFromBrowserProfile;
  }
  const storedBiliCookiesFile = readStorage(BILI_COOKIES_FILE_STORAGE_KEY);
  if (storedBiliCookiesFile !== null) {
    legacy.biliCookiesFile = storedBiliCookiesFile;
  }

  const storedYoutubeCookieSource = readStorage(YOUTUBE_COOKIE_SOURCE_STORAGE_KEY);
  if (storedYoutubeCookieSource === "browser" || storedYoutubeCookieSource === "file") {
    legacy.youtubeCookieMode = storedYoutubeCookieSource;
  }
  const storedYoutubeCookiesFromBrowser = readStorage(YOUTUBE_COOKIES_FROM_BROWSER_STORAGE_KEY);
  if (storedYoutubeCookiesFromBrowser !== null) {
    legacy.youtubeCookiesFromBrowser = storedYoutubeCookiesFromBrowser;
  }
  const storedYoutubeCookiesFromBrowserProfile = readStorage(YOUTUBE_COOKIES_FROM_BROWSER_PROFILE_STORAGE_KEY);
  if (storedYoutubeCookiesFromBrowserProfile !== null) {
    legacy.youtubeCookiesFromBrowserProfile = storedYoutubeCookiesFromBrowserProfile;
  }
  const storedYoutubeCookiesFile = readStorage(YOUTUBE_COOKIES_FILE_STORAGE_KEY);
  if (storedYoutubeCookiesFile !== null) {
    legacy.youtubeCookiesFile = storedYoutubeCookiesFile;
  }

  const storedYoutubePoTokenProviderEnabled = readStorage(YOUTUBE_PO_TOKEN_PROVIDER_ENABLED_STORAGE_KEY);
  if (storedYoutubePoTokenProviderEnabled !== null) {
    legacy.youtubePoTokenProviderEnabled = storedYoutubePoTokenProviderEnabled === "true";
  }

  const storedYoutubeCollectionRequestPacingMode = readStorage(YOUTUBE_COLLECTION_REQUEST_PACING_MODE_STORAGE_KEY);
  if (
    storedYoutubeCollectionRequestPacingMode === "steady"
    || storedYoutubeCollectionRequestPacingMode === "balanced"
    || storedYoutubeCollectionRequestPacingMode === "burst"
  ) {
    legacy.youtubeCollectionRequestPacingMode = storedYoutubeCollectionRequestPacingMode;
  }

  const storedBiliFailedRetryEnabled = readStorage(BILI_FAILED_RETRY_ENABLED_STORAGE_KEY);
  if (storedBiliFailedRetryEnabled === "true" || storedBiliFailedRetryEnabled === "false") {
    legacy.biliFailedRetryEnabled = storedBiliFailedRetryEnabled === "true";
  }
  const storedBiliFailedRetryErrorTypes = loadJsonStorage(BILI_FAILED_RETRY_ERROR_TYPES_STORAGE_KEY);
  if (storedBiliFailedRetryErrorTypes !== undefined) {
    legacy.biliFailedRetryErrorTypes = normalizeBiliFailedRetryErrorTypes(storedBiliFailedRetryErrorTypes);
  }
  legacy.biliFailedRetryCount = normalizeBiliFailedRetryCount(readStorage(BILI_FAILED_RETRY_COUNT_STORAGE_KEY));

  const storedYoutubeFailedRetryEnabled = readStorage(YOUTUBE_FAILED_RETRY_ENABLED_STORAGE_KEY);
  if (storedYoutubeFailedRetryEnabled === "true" || storedYoutubeFailedRetryEnabled === "false") {
    legacy.youtubeFailedRetryEnabled = storedYoutubeFailedRetryEnabled === "true";
  }
  const storedYoutubeFailedRetryErrorTypes = loadJsonStorage(YOUTUBE_FAILED_RETRY_ERROR_TYPES_STORAGE_KEY);
  if (storedYoutubeFailedRetryErrorTypes !== undefined) {
    legacy.youtubeFailedRetryErrorTypes = normalizeYoutubeFailedRetryErrorTypes(storedYoutubeFailedRetryErrorTypes);
  }
  legacy.youtubeFailedRetryCount = normalizeYoutubeFailedRetryCount(readStorage(YOUTUBE_FAILED_RETRY_COUNT_STORAGE_KEY));

  const storedPreviewWindowMode = readStorage(PREVIEW_WINDOW_MODE_STORAGE_KEY);
  if (storedPreviewWindowMode === "embedded" || storedPreviewWindowMode === "webview") {
    legacy.previewWindowMode = storedPreviewWindowMode;
  }

  const storedCompletedPromptWindowEnabled = readStorage(COMPLETED_PROMPT_WINDOW_ENABLED_STORAGE_KEY);
  if (storedCompletedPromptWindowEnabled !== null) {
    legacy.completedPromptWindowEnabled = storedCompletedPromptWindowEnabled === "true";
  }

  const storedCompletedPromptWindowMode = readStorage(COMPLETED_PROMPT_WINDOW_MODE_STORAGE_KEY);
  if (storedCompletedPromptWindowMode === "single" || storedCompletedPromptWindowMode === "all") {
    legacy.completedPromptWindowMode = storedCompletedPromptWindowMode;
  }

  const storedCompletedPromptSoundEnabled = readStorage(COMPLETED_PROMPT_SOUND_ENABLED_STORAGE_KEY);
  if (storedCompletedPromptSoundEnabled !== null) {
    legacy.completedPromptSoundEnabled = storedCompletedPromptSoundEnabled === "true";
  }

  const storedCompletedPromptSoundMode = readStorage(COMPLETED_PROMPT_SOUND_MODE_STORAGE_KEY);
  if (storedCompletedPromptSoundMode === "single" || storedCompletedPromptSoundMode === "all") {
    legacy.completedPromptSoundMode = storedCompletedPromptSoundMode;
  }

  const storedCompletedAutoShutdownEnabled = readStorage(COMPLETED_AUTO_SHUTDOWN_ENABLED_STORAGE_KEY);
  if (storedCompletedAutoShutdownEnabled !== null) {
    legacy.completedAutoShutdownEnabled = storedCompletedAutoShutdownEnabled === "true";
  }

  const storedDefaultParameterPresetEnabled = readStorage(DEFAULT_PARAMETER_PRESET_ENABLED_STORAGE_KEY);
  if (storedDefaultParameterPresetEnabled !== null) {
    legacy.defaultParameterPresetEnabled = storedDefaultParameterPresetEnabled === "true";
  }

  const storedIsolatedParameterPresetEnabled = readStorage(ISOLATED_PARAMETER_PRESET_ENABLED_STORAGE_KEY);
  if (storedIsolatedParameterPresetEnabled !== null) {
    legacy.isolatedParameterPresetEnabled = storedIsolatedParameterPresetEnabled === "true";
  }

  const storedLogPrintingEnabled = readStorage(LOG_PRINTING_ENABLED_STORAGE_KEY);
  if (storedLogPrintingEnabled !== null) {
    legacy.logPrintingEnabled = storedLogPrintingEnabled === "true";
  }

  const storedAutoClipboardParsingEnabled = readStorage("video_downloader.auto_clipboard_parsing_enabled");
  if (storedAutoClipboardParsingEnabled !== null) {
    legacy.autoClipboardParsingEnabled = storedAutoClipboardParsingEnabled === "true";
  }

  const storedWriteHistoryEnabled = readStorage(WRITE_HISTORY_ENABLED_STORAGE_KEY);
  if (storedWriteHistoryEnabled !== null) {
    legacy.writeHistoryEnabled = storedWriteHistoryEnabled === "true";
  }

  const storedLegacyPresetSettings = loadJsonStorage(LEGACY_PRESET_SETTINGS_STORAGE_KEY);
  const storedBiliPresetSettings = loadJsonStorage(BILI_PRESET_SETTINGS_STORAGE_KEY) ?? storedLegacyPresetSettings;
  if (isObject(storedBiliPresetSettings)) {
    if (storedBiliPresetSettings.defaultMediaMode) legacy.defaultMediaMode = storedBiliPresetSettings.defaultMediaMode as MediaMode;
    const defaultResolutionPreset = normalizeResolutionPreset(storedBiliPresetSettings.defaultResolutionPreset);
    if (defaultResolutionPreset) legacy.defaultResolutionPreset = defaultResolutionPreset;
    if (storedBiliPresetSettings.defaultContainerPreset) legacy.defaultContainerPreset = storedBiliPresetSettings.defaultContainerPreset as DefaultContainerPreset;
    if (storedBiliPresetSettings.defaultAudioQualityPreset) legacy.defaultAudioQualityPreset = storedBiliPresetSettings.defaultAudioQualityPreset as DefaultAudioQualityPreset;
    const defaultVideoCodecPreset = normalizeVideoCodecPreset(storedBiliPresetSettings.defaultVideoCodecPreset);
    if (defaultVideoCodecPreset) legacy.defaultVideoCodecPreset = defaultVideoCodecPreset;
    if (storedBiliPresetSettings.defaultAudioCodecPreset) legacy.defaultAudioCodecPreset = storedBiliPresetSettings.defaultAudioCodecPreset as DefaultAudioCodecPreset;
    if (typeof storedBiliPresetSettings.defaultDownloadThumbnail === "boolean") legacy.defaultDownloadThumbnail = storedBiliPresetSettings.defaultDownloadThumbnail;
    if (typeof storedBiliPresetSettings.defaultDownloadSubtitle === "boolean") legacy.defaultDownloadSubtitle = storedBiliPresetSettings.defaultDownloadSubtitle;
    if (storedBiliPresetSettings.defaultSubtitlePreset) legacy.defaultSubtitlePreset = "ai_zh";
    if (storedBiliPresetSettings.defaultSubtitleFormat) legacy.defaultSubtitleFormat = storedBiliPresetSettings.defaultSubtitleFormat as SubtitleFormat;
    if (typeof storedBiliPresetSettings.defaultDownloadDanmaku === "boolean") legacy.defaultDownloadDanmaku = storedBiliPresetSettings.defaultDownloadDanmaku;
    if (typeof storedBiliPresetSettings.biliNamingOuterFolder === "boolean") legacy.biliNamingOuterFolder = storedBiliPresetSettings.biliNamingOuterFolder;
    if (typeof storedBiliPresetSettings.biliNamingSubFolder === "boolean") legacy.biliNamingSubFolder = storedBiliPresetSettings.biliNamingSubFolder;
    if (typeof storedBiliPresetSettings.biliNamingFileName === "boolean") legacy.biliNamingFileName = storedBiliPresetSettings.biliNamingFileName;
    const normalizedDownloadNamingTemplates = normalizeDownloadNamingTemplates(storedBiliPresetSettings.downloadNamingTemplates);
    if (normalizedDownloadNamingTemplates) legacy.downloadNamingTemplates = normalizedDownloadNamingTemplates;
  }

  const storedYoutubePresetSettings = loadJsonStorage(YOUTUBE_PRESET_SETTINGS_STORAGE_KEY) ?? storedLegacyPresetSettings;
  if (isObject(storedYoutubePresetSettings)) {
    if (storedYoutubePresetSettings.isolatedDefaultMediaMode) legacy.isolatedDefaultMediaMode = storedYoutubePresetSettings.isolatedDefaultMediaMode as MediaMode;
    const isolatedDefaultResolutionPreset = normalizeResolutionPreset(storedYoutubePresetSettings.isolatedDefaultResolutionPreset);
    if (isolatedDefaultResolutionPreset) legacy.isolatedDefaultResolutionPreset = isolatedDefaultResolutionPreset;
    if (storedYoutubePresetSettings.isolatedDefaultContainerPreset) legacy.isolatedDefaultContainerPreset = storedYoutubePresetSettings.isolatedDefaultContainerPreset as DefaultContainerPreset;
    if (storedYoutubePresetSettings.isolatedDefaultAudioQualityPreset) legacy.isolatedDefaultAudioQualityPreset = storedYoutubePresetSettings.isolatedDefaultAudioQualityPreset as DefaultAudioQualityPreset;
    const isolatedDefaultVideoCodecPreset = normalizeVideoCodecPreset(storedYoutubePresetSettings.isolatedDefaultVideoCodecPreset);
    if (isolatedDefaultVideoCodecPreset) legacy.isolatedDefaultVideoCodecPreset = isolatedDefaultVideoCodecPreset;
    if (storedYoutubePresetSettings.isolatedDefaultAudioCodecPreset) legacy.isolatedDefaultAudioCodecPreset = storedYoutubePresetSettings.isolatedDefaultAudioCodecPreset as DefaultAudioCodecPreset;
    if (storedYoutubePresetSettings.isolatedDefaultThumbnailPreset) legacy.isolatedDefaultThumbnailPreset = storedYoutubePresetSettings.isolatedDefaultThumbnailPreset as DefaultThumbnailPreset;
    if (storedYoutubePresetSettings.isolatedDefaultSubtitlePreset) legacy.isolatedDefaultSubtitlePreset = storedYoutubePresetSettings.isolatedDefaultSubtitlePreset as DefaultSubtitlePreset;
    if (storedYoutubePresetSettings.isolatedLastEnabledSubtitlePreset) {
      legacy.isolatedLastEnabledSubtitlePreset = storedYoutubePresetSettings.isolatedLastEnabledSubtitlePreset as DefaultSubtitlePreset;
    } else if (
      storedYoutubePresetSettings.isolatedDefaultSubtitlePreset
      && storedYoutubePresetSettings.isolatedDefaultSubtitlePreset !== "none"
    ) {
      legacy.isolatedLastEnabledSubtitlePreset = storedYoutubePresetSettings.isolatedDefaultSubtitlePreset as DefaultSubtitlePreset;
    }
    if (storedYoutubePresetSettings.isolatedDefaultSubtitleFormat) {
      legacy.isolatedDefaultSubtitleFormat = storedYoutubePresetSettings.isolatedDefaultSubtitleFormat as SubtitleFormat;
    }
    if (typeof storedYoutubePresetSettings.youtubeNamingOuterFolder === "boolean") legacy.youtubeNamingOuterFolder = storedYoutubePresetSettings.youtubeNamingOuterFolder;
    if (typeof storedYoutubePresetSettings.youtubeNamingSubFolder === "boolean") legacy.youtubeNamingSubFolder = storedYoutubePresetSettings.youtubeNamingSubFolder;
    if (typeof storedYoutubePresetSettings.youtubeNamingFileName === "boolean") legacy.youtubeNamingFileName = storedYoutubePresetSettings.youtubeNamingFileName;
    if (
      storedYoutubePresetSettings.youtubeCollectionRequestPacingMode === "steady"
      || storedYoutubePresetSettings.youtubeCollectionRequestPacingMode === "balanced"
      || storedYoutubePresetSettings.youtubeCollectionRequestPacingMode === "burst"
    ) {
      legacy.youtubeCollectionRequestPacingMode = storedYoutubePresetSettings.youtubeCollectionRequestPacingMode;
    }
    const normalizedDownloadNamingTemplates = normalizeDownloadNamingTemplates(storedYoutubePresetSettings.downloadNamingTemplates);
    if (normalizedDownloadNamingTemplates) legacy.downloadNamingTemplates = normalizedDownloadNamingTemplates;
  }

  return legacy;
}

export function buildPersistedSettingsSnapshot(
  searchForm: SearchFormState,
  settings: SettingsState,
  logPrintingEnabled: boolean,
  autoClipboardParsingEnabled: boolean,
  runtimeDownloadPreferences: RuntimeDownloadPreferences
): PersistedAppSettings {
  return {
    outputDir: searchForm.outputDir,
    logPrintingEnabled,
    autoClipboardParsingEnabled,
    speedLimit: runtimeDownloadPreferences.speedLimit,
    maxConcurrentDownloads: runtimeDownloadPreferences.maxConcurrentDownloads,
    writeHistoryEnabled: runtimeDownloadPreferences.writeHistoryEnabled,
    themeBackground: settings.themeBackground,
    customThemePreset: normalizeCustomThemePreset(settings.customThemePreset),
    customThemeBackgroundSource: settings.customThemeBackgroundSource,
    customThemeBackgroundLocalPath: settings.customThemeBackgroundLocalPath,
    customThemeBackgroundRemoteUrl: settings.customThemeBackgroundRemoteUrl,
    customThemeBackgroundFit: settings.customThemeBackgroundFit,
    customThemeBackgroundPositionX: settings.customThemeBackgroundPositionX,
    customThemeBackgroundPositionY: settings.customThemeBackgroundPositionY,
    customThemeBackgroundPositionXPercent: Math.min(100, Math.max(0, Math.round(settings.customThemeBackgroundPositionXPercent))),
    customThemeBackgroundPositionYPercent: Math.min(100, Math.max(0, Math.round(settings.customThemeBackgroundPositionYPercent))),
    biliCookieMode: settings.biliCookieMode,
    biliCookiesFromBrowser: settings.biliCookiesFromBrowser,
    biliCookiesFromBrowserProfile: settings.biliCookiesFromBrowserProfile,
    biliCookiesFile: settings.biliCookiesFile,
    youtubeCookieMode: settings.youtubeCookieMode,
    youtubeCookiesFromBrowser: settings.youtubeCookiesFromBrowser,
    youtubeCookiesFromBrowserProfile: settings.youtubeCookiesFromBrowserProfile,
    youtubeCookiesFile: settings.youtubeCookiesFile,
    youtubePoTokenProviderEnabled: settings.youtubePoTokenProviderEnabled,
    previewWindowMode: settings.previewWindowMode,
    completedPromptWindowEnabled: settings.completedPromptWindowEnabled,
    completedPromptWindowMode: settings.completedPromptWindowMode,
    completedPromptSoundEnabled: settings.completedPromptSoundEnabled,
    completedPromptSoundMode: settings.completedPromptSoundMode,
    completedPromptSoundPreset: settings.completedPromptSoundPreset,
    completedPromptSoundVolume: Math.min(100, Math.max(0, Math.round(settings.completedPromptSoundVolume))),
    completedPromptSoundCustomPath: settings.completedPromptSoundCustomPath,
    completedAutoShutdownEnabled: false,
    defaultMediaMode: settings.defaultMediaMode,
    defaultResolutionPreset: settings.defaultResolutionPreset,
    defaultContainerPreset: settings.defaultContainerPreset,
    defaultAudioQualityPreset: settings.defaultAudioQualityPreset,
    defaultVideoCodecPreset: settings.defaultVideoCodecPreset,
    defaultAudioCodecPreset: settings.defaultAudioCodecPreset,
    defaultParameterPresetEnabled: settings.defaultParameterPresetEnabled,
    isolatedDefaultMediaMode: settings.isolatedDefaultMediaMode,
    isolatedDefaultResolutionPreset: settings.isolatedDefaultResolutionPreset,
    isolatedDefaultContainerPreset: settings.isolatedDefaultContainerPreset,
    isolatedDefaultThumbnailPreset: settings.isolatedDefaultThumbnailPreset,
    isolatedDefaultSubtitlePreset: settings.isolatedDefaultSubtitlePreset,
    isolatedLastEnabledSubtitlePreset: settings.isolatedLastEnabledSubtitlePreset,
    isolatedDefaultSubtitleFormat: settings.isolatedDefaultSubtitleFormat,
    isolatedDefaultAudioQualityPreset: settings.isolatedDefaultAudioQualityPreset,
    isolatedDefaultVideoCodecPreset: settings.isolatedDefaultVideoCodecPreset,
    isolatedDefaultAudioCodecPreset: settings.isolatedDefaultAudioCodecPreset,
    isolatedParameterPresetEnabled: settings.isolatedParameterPresetEnabled,
    defaultDownloadThumbnail: settings.defaultDownloadThumbnail,
    defaultDownloadSubtitle: settings.defaultDownloadSubtitle,
    defaultSubtitlePreset: settings.defaultSubtitlePreset,
    defaultSubtitleFormat: settings.defaultSubtitleFormat,
    defaultDownloadDanmaku: settings.defaultDownloadDanmaku,
    biliNamingOuterFolder: settings.biliNamingOuterFolder,
    biliNamingSubFolder: settings.biliNamingSubFolder,
    biliNamingFileName: settings.biliNamingFileName,
    downloadNamingTemplates: settings.downloadNamingTemplates,
    youtubeNamingOuterFolder: settings.youtubeNamingOuterFolder,
    youtubeNamingSubFolder: settings.youtubeNamingSubFolder,
    youtubeNamingFileName: settings.youtubeNamingFileName,
    clipboardRecordMode: settings.clipboardRecordMode,
    proxyMode: settings.proxyMode,
    httpsProxyAddress: settings.httpsProxyAddress,
    httpsProxyPort: settings.httpsProxyPort,
    httpsProxyUsername: settings.httpsProxyUsername,
    httpsProxyPassword: settings.httpsProxyPassword,
    socketProxyAddress: settings.socketProxyAddress,
    socketProxyPort: settings.socketProxyPort,
    socketProxyUsername: settings.socketProxyUsername,
    socketProxyPassword: settings.socketProxyPassword,
    biliCdnMode: settings.biliCdnMode,
    biliCommercialCdnHost: settings.biliCommercialCdnHost,
    biliCustomCdnHost: settings.biliCustomCdnHost,
    extraArgs: settings.extraArgs,
    biliDirectConcurrentFragments: settings.biliDirectConcurrentFragments,
    ytDlpConcurrentFragments: settings.ytDlpConcurrentFragments,
    youtubeCollectionRequestPacingMode: settings.youtubeCollectionRequestPacingMode,
    biliFailedRetryEnabled: settings.biliFailedRetryEnabled,
    biliFailedRetryErrorTypes: [...settings.biliFailedRetryErrorTypes],
    biliFailedRetryCount: settings.biliFailedRetryCount,
    youtubeFailedRetryEnabled: settings.youtubeFailedRetryEnabled,
    youtubeFailedRetryErrorTypes: [...settings.youtubeFailedRetryErrorTypes],
    youtubeFailedRetryCount: settings.youtubeFailedRetryCount
  };
}

export function hasPersistedSettings(settings: Record<string, unknown>) {
  return Object.keys(settings).length > 0;
}

export function debugSettingsSnapshotSummary(settings: Record<string, unknown>) {
  const keys = Object.keys(settings).sort();
  return {
    keys,
    outputDir: settings.outputDir,
    writeHistoryEnabled: settings.writeHistoryEnabled,
    speedLimit: settings.speedLimit,
    maxConcurrentDownloads: settings.maxConcurrentDownloads,
    previewWindowMode: settings.previewWindowMode,
    themeBackground: settings.themeBackground,
    autoClipboardParsingEnabled: settings.autoClipboardParsingEnabled
  };
}

