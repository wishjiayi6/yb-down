import { convertFileSrc } from "../../../shared/tauri/window";
import { onBeforeUnmount, onMounted, ref, watch, type Ref } from "vue";
import {
  setBiliFailedRetryConfig,
  setYoutubeFailedRetryConfig
} from "../../../shared/tauri/downloads";
import { setYoutubePoTokenProviderEnabledCommand } from "../../../shared/tauri/environment";
import { getAppSettings, setAppSettings } from "../../../shared/tauri/settings";
import type {
  BiliSubtitlePreset,
  CompletedPromptSoundMode,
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

import {
  type UseAppShellPreferencesOptions,
  type PersistedAppSettings,
  SIDEBAR_WIDTH_STORAGE_KEY,
  LEGACY_COOKIES_FROM_BROWSER_STORAGE_KEY,
  LEGACY_COOKIES_FROM_BROWSER_PROFILE_STORAGE_KEY,
  normalizeContainerPresetForMediaMode,
  normalizeBiliFailedRetryErrorTypes,
  normalizeBiliFailedRetryCount,
  normalizeYoutubeFailedRetryErrorTypes,
  normalizeYoutubeFailedRetryCount,
  normalizeDownloadNamingTemplates,
  normalizeVideoCodecPreset,
  normalizeResolutionPreset,
  normalizeCustomThemePreset,
  writeStorage,
  removeStorage,
  readStorage,
  isObject,
  readLegacyPersistedSettings,
  buildPersistedSettingsSnapshot,
  hasPersistedSettings,
  debugSettingsSnapshotSummary
} from "./appShellPreferencesStorage";

export function useAppShellPreferences(options: UseAppShellPreferencesOptions) {
  const {
    searchForm,
    settings,
    logPrintingEnabled,
    autoClipboardParsingEnabled,
    setAutoClipboardParsingEnabled,
    runtimeDownloadPreferences,
    setRuntimeDownloadPreferences
  } = options;
  const sidebarWidth = ref(228);
  let colorSchemeMedia: MediaQueryList | null = null;
  let sidebarResizeActive = false;
  let settingsHydrated = false;
  let persistTimer: number | null = null;
  let pendingPersistSnapshot: PersistedAppSettings | null = null;
  let unmounted = false;

  function clampSidebarWidth(value: number) {
    return Math.min(360, Math.max(180, Math.round(value)));
  }

  function persistSidebarWidth(value: number) {
    writeStorage(SIDEBAR_WIDTH_STORAGE_KEY, String(clampSidebarWidth(value)));
  }

  function handleSidebarResize(event: PointerEvent) {
    if (!sidebarResizeActive) return;
    sidebarWidth.value = clampSidebarWidth(event.clientX);
  }

  function stopSidebarResize() {
    if (sidebarResizeActive) {
      persistSidebarWidth(sidebarWidth.value);
    }
    sidebarResizeActive = false;
    document.body.style.userSelect = "";
    document.body.style.cursor = "";
    window.removeEventListener("pointermove", handleSidebarResize);
    window.removeEventListener("pointerup", stopSidebarResize);
  }

  function startSidebarResize(event: PointerEvent) {
    sidebarResizeActive = true;
    sidebarWidth.value = clampSidebarWidth(event.clientX);
    document.body.style.userSelect = "none";
    document.body.style.cursor = "col-resize";
    window.addEventListener("pointermove", handleSidebarResize);
    window.addEventListener("pointerup", stopSidebarResize);
  }

  function resolveThemeBackground(mode: ThemeBackgroundMode) {
    if (mode === "current" || mode === "light" || mode === "dark" || mode === "custom") {
      return mode;
    }

    return colorSchemeMedia?.matches ? "dark" : "light";
  }

  function applyResolvedTheme(mode: ThemeBackgroundMode, preset: CustomThemePreset) {
    const resolvedMode = resolveThemeBackground(mode);
    const normalizedPreset = normalizeCustomThemePreset(preset);
    if (resolvedMode === "light") {
      // 默认「浅色」使用原「沙丘米」主题样式
      document.documentElement.dataset.themeBackground = "custom";
      document.documentElement.dataset.themeCustomPalette = "sand";
      return;
    }
    if (resolvedMode === "custom" && normalizedPreset === "sand") {
      // 自定义浅色中的「晴雾蓝」使用原默认「浅色」主题样式
      document.documentElement.dataset.themeBackground = "light";
      document.documentElement.dataset.themeCustomPalette = "";
      return;
    }
    document.documentElement.dataset.themeBackground = resolvedMode;
    document.documentElement.dataset.themeCustomPalette = normalizedPreset;
  }

  function applyThemeBackground(mode: ThemeBackgroundMode) {
    applyResolvedTheme(mode, settings.customThemePreset);
  }

  function applyCustomThemePreset(value: CustomThemePreset) {
    applyResolvedTheme(settings.themeBackground, value);
  }

  function escapeCssUrl(value: string) {
    return value.replace(/\\/g, "\\\\").replace(/"/g, '\\"');
  }

  function normalizeLocalAssetPath(value: string) {
    return value.replace(/\\/g, "/");
  }

  function applyThemeBackgroundImage() {
    let imageUrl = "";
    let localPath = "";
    if (settings.customThemeBackgroundSource === "local") {
      localPath = settings.customThemeBackgroundLocalPath.trim();
      if (localPath) {
        imageUrl = convertFileSrc(normalizeLocalAssetPath(localPath));
      }
    } else {
      const remoteUrl = settings.customThemeBackgroundRemoteUrl.trim();
      imageUrl = /^https?:\/\//i.test(remoteUrl) ? remoteUrl : "";
    }

    const root = document.documentElement;
    if (!imageUrl) {
      root.style.setProperty("--app-custom-image-layer", "none");
      root.style.setProperty("--app-custom-image-tint-layer", "none");
      root.style.setProperty("--app-custom-image-size", "cover");
      root.style.setProperty("--app-custom-image-position", "center center");
      root.dataset.themeBackgroundImage = "none";
      return;
    }

    const imageSize = settings.customThemeBackgroundFit === "contain" ? "contain" : "cover";
    const imagePositionX = settings.customThemeBackgroundPositionX === "custom"
      ? `${Math.min(100, Math.max(0, Math.round(settings.customThemeBackgroundPositionXPercent)))}%`
      : settings.customThemeBackgroundPositionX;
    const imagePositionY = settings.customThemeBackgroundPositionY === "custom"
      ? `${Math.min(100, Math.max(0, Math.round(settings.customThemeBackgroundPositionYPercent)))}%`
      : settings.customThemeBackgroundPositionY;
    const imagePosition = `${imagePositionX} ${imagePositionY}`;
    root.style.setProperty("--app-custom-image-layer", `url("${escapeCssUrl(imageUrl)}")`);
    root.style.setProperty("--app-custom-image-tint-layer", "var(--app-custom-image-tint)");
    root.style.setProperty("--app-custom-image-size", imageSize);
    root.style.setProperty("--app-custom-image-position", imagePosition);
    root.dataset.themeBackgroundImage = "custom";
  }

  function handleSystemThemeChange() {
    if (settings.themeBackground === "system") {
      applyThemeBackground("system");
    }
  }

  function schedulePersist() {
    if (!settingsHydrated) {
      return;
    }

    pendingPersistSnapshot = buildPersistedSettingsSnapshot(
      searchForm,
      settings,
      logPrintingEnabled.value,
      autoClipboardParsingEnabled.value,
      runtimeDownloadPreferences
    );

    if (persistTimer !== null) {
      window.clearTimeout(persistTimer);
    }
    persistTimer = window.setTimeout(() => {
      persistTimer = null;
      const snapshot = pendingPersistSnapshot;
      pendingPersistSnapshot = null;
      if (snapshot) {
        void setAppSettings(snapshot as unknown as Record<string, unknown>).catch(() => {});
      }
    }, 120);
  }

  onMounted(async () => {
    const storedWidth = readStorage(SIDEBAR_WIDTH_STORAGE_KEY);
    if (storedWidth) {
      sidebarWidth.value = clampSidebarWidth(Number(storedWidth));
    }

    removeStorage(LEGACY_COOKIES_FROM_BROWSER_STORAGE_KEY);
    removeStorage(LEGACY_COOKIES_FROM_BROWSER_PROFILE_STORAGE_KEY);

    const legacySettings = readLegacyPersistedSettings();
    let loadedSettings: Record<string, unknown> = {};
    let migratedFromLegacy = false;
    try {
      const result = await getAppSettings();
      loadedSettings = isObject(result) ? result : {};
      console.info("[settings-debug][frontend][loaded]", debugSettingsSnapshotSummary(loadedSettings));
    } catch (_) {
      loadedSettings = {};
      console.warn("[settings-debug][frontend][loaded-fallback] failed-to-read-settings-json");
    }
    if (!hasPersistedSettings(loadedSettings) && Object.keys(legacySettings).length > 0) {
      loadedSettings = legacySettings as Record<string, unknown>;
      migratedFromLegacy = true;
      console.info("[settings-debug][frontend][legacy-migration]", debugSettingsSnapshotSummary(loadedSettings));
    }

    if (typeof loadedSettings.outputDir === "string") {
      searchForm.outputDir = loadedSettings.outputDir;
    }

    if (
      loadedSettings.themeBackground === "current"
      || loadedSettings.themeBackground === "light"
      || loadedSettings.themeBackground === "dark"
      || loadedSettings.themeBackground === "system"
      || loadedSettings.themeBackground === "custom"
    ) {
      settings.themeBackground = loadedSettings.themeBackground;
    }
    settings.customThemePreset = normalizeCustomThemePreset(loadedSettings.customThemePreset);
    if (loadedSettings.customThemeBackgroundSource === "local" || loadedSettings.customThemeBackgroundSource === "remote") {
      settings.customThemeBackgroundSource = loadedSettings.customThemeBackgroundSource;
    }
    if (typeof loadedSettings.customThemeBackgroundLocalPath === "string") {
      settings.customThemeBackgroundLocalPath = loadedSettings.customThemeBackgroundLocalPath;
    }
    if (typeof loadedSettings.customThemeBackgroundRemoteUrl === "string") {
      settings.customThemeBackgroundRemoteUrl = loadedSettings.customThemeBackgroundRemoteUrl;
    }
    if (loadedSettings.customThemeBackgroundFit === "cover" || loadedSettings.customThemeBackgroundFit === "contain") {
      settings.customThemeBackgroundFit = loadedSettings.customThemeBackgroundFit;
    }
    if (loadedSettings.customThemeBackgroundPositionX === "left" || loadedSettings.customThemeBackgroundPositionX === "center" || loadedSettings.customThemeBackgroundPositionX === "right" || loadedSettings.customThemeBackgroundPositionX === "custom") {
      settings.customThemeBackgroundPositionX = loadedSettings.customThemeBackgroundPositionX;
    }
    if (loadedSettings.customThemeBackgroundPositionY === "top" || loadedSettings.customThemeBackgroundPositionY === "center" || loadedSettings.customThemeBackgroundPositionY === "bottom" || loadedSettings.customThemeBackgroundPositionY === "custom") {
      settings.customThemeBackgroundPositionY = loadedSettings.customThemeBackgroundPositionY;
    }
    if (typeof loadedSettings.customThemeBackgroundPositionXPercent === "number" && Number.isFinite(loadedSettings.customThemeBackgroundPositionXPercent)) {
      settings.customThemeBackgroundPositionXPercent = Math.min(100, Math.max(0, loadedSettings.customThemeBackgroundPositionXPercent));
    }
    if (typeof loadedSettings.customThemeBackgroundPositionYPercent === "number" && Number.isFinite(loadedSettings.customThemeBackgroundPositionYPercent)) {
      settings.customThemeBackgroundPositionYPercent = Math.min(100, Math.max(0, loadedSettings.customThemeBackgroundPositionYPercent));
    }

    if (loadedSettings.biliCookieMode === "browser" || loadedSettings.biliCookieMode === "file") {
      settings.biliCookieMode = loadedSettings.biliCookieMode;
    }
    if (typeof loadedSettings.biliCookiesFromBrowser === "string") {
      settings.biliCookiesFromBrowser = loadedSettings.biliCookiesFromBrowser;
    }
    if (typeof loadedSettings.biliCookiesFromBrowserProfile === "string") {
      settings.biliCookiesFromBrowserProfile = loadedSettings.biliCookiesFromBrowserProfile;
    }
    if (typeof loadedSettings.biliCookiesFile === "string") {
      settings.biliCookiesFile = loadedSettings.biliCookiesFile;
    }

    if (loadedSettings.youtubeCookieMode === "browser" || loadedSettings.youtubeCookieMode === "file") {
      settings.youtubeCookieMode = loadedSettings.youtubeCookieMode;
    }
    if (typeof loadedSettings.youtubeCookiesFromBrowser === "string") {
      settings.youtubeCookiesFromBrowser = loadedSettings.youtubeCookiesFromBrowser;
    }
    if (typeof loadedSettings.youtubeCookiesFromBrowserProfile === "string") {
      settings.youtubeCookiesFromBrowserProfile = loadedSettings.youtubeCookiesFromBrowserProfile;
    }
    if (typeof loadedSettings.youtubeCookiesFile === "string") {
      settings.youtubeCookiesFile = loadedSettings.youtubeCookiesFile;
    }
    if (typeof loadedSettings.youtubePoTokenProviderEnabled === "boolean") {
      settings.youtubePoTokenProviderEnabled = loadedSettings.youtubePoTokenProviderEnabled;
    }

    if (
      loadedSettings.youtubeCollectionRequestPacingMode === "steady"
      || loadedSettings.youtubeCollectionRequestPacingMode === "balanced"
      || loadedSettings.youtubeCollectionRequestPacingMode === "burst"
    ) {
      settings.youtubeCollectionRequestPacingMode = loadedSettings.youtubeCollectionRequestPacingMode;
    }

    if (typeof loadedSettings.biliFailedRetryEnabled === "boolean") {
      settings.biliFailedRetryEnabled = loadedSettings.biliFailedRetryEnabled;
    }
    settings.biliFailedRetryErrorTypes = normalizeBiliFailedRetryErrorTypes(loadedSettings.biliFailedRetryErrorTypes);
    settings.biliFailedRetryCount = normalizeBiliFailedRetryCount(loadedSettings.biliFailedRetryCount);

    if (typeof loadedSettings.youtubeFailedRetryEnabled === "boolean") {
      settings.youtubeFailedRetryEnabled = loadedSettings.youtubeFailedRetryEnabled;
    }
    settings.youtubeFailedRetryErrorTypes = normalizeYoutubeFailedRetryErrorTypes(loadedSettings.youtubeFailedRetryErrorTypes);
    settings.youtubeFailedRetryCount = normalizeYoutubeFailedRetryCount(loadedSettings.youtubeFailedRetryCount);

    if (loadedSettings.previewWindowMode === "embedded" || loadedSettings.previewWindowMode === "webview") {
      settings.previewWindowMode = loadedSettings.previewWindowMode;
    }

    if (typeof loadedSettings.completedPromptWindowEnabled === "boolean") {
      settings.completedPromptWindowEnabled = loadedSettings.completedPromptWindowEnabled;
    }
    if (loadedSettings.completedPromptWindowMode === "single" || loadedSettings.completedPromptWindowMode === "all") {
      settings.completedPromptWindowMode = loadedSettings.completedPromptWindowMode;
    }
    if (typeof loadedSettings.completedPromptSoundEnabled === "boolean") {
      settings.completedPromptSoundEnabled = loadedSettings.completedPromptSoundEnabled;
    }
    if (loadedSettings.completedPromptSoundMode === "single" || loadedSettings.completedPromptSoundMode === "all") {
      settings.completedPromptSoundMode = loadedSettings.completedPromptSoundMode;
    }
    if (
      loadedSettings.completedPromptSoundPreset === "chime"
      || loadedSettings.completedPromptSoundPreset === "marimba"
      || loadedSettings.completedPromptSoundPreset === "bubble"
      || loadedSettings.completedPromptSoundPreset === "crystal"
      || loadedSettings.completedPromptSoundPreset === "custom"
      || loadedSettings.completedPromptSoundPreset === "none"
    ) {
      settings.completedPromptSoundPreset = loadedSettings.completedPromptSoundPreset;
    }
    if (typeof loadedSettings.completedPromptSoundVolume === "number" && Number.isFinite(loadedSettings.completedPromptSoundVolume)) {
      settings.completedPromptSoundVolume = Math.min(100, Math.max(0, Math.round(loadedSettings.completedPromptSoundVolume)));
    }
    if (typeof loadedSettings.completedPromptSoundCustomPath === "string") {
      settings.completedPromptSoundCustomPath = loadedSettings.completedPromptSoundCustomPath;
    }
    // 自动关机为高风险一次性操作，每次启动软件强制重置为未开启。
    settings.completedAutoShutdownEnabled = false;

    if (typeof loadedSettings.defaultParameterPresetEnabled === "boolean") {
      settings.defaultParameterPresetEnabled = loadedSettings.defaultParameterPresetEnabled;
    }
    if (typeof loadedSettings.isolatedParameterPresetEnabled === "boolean") {
      settings.isolatedParameterPresetEnabled = loadedSettings.isolatedParameterPresetEnabled;
    }
    if (typeof loadedSettings.logPrintingEnabled === "boolean") {
      logPrintingEnabled.value = loadedSettings.logPrintingEnabled;
    }
    if (
      loadedSettings.defaultMediaMode === "av"
      || loadedSettings.defaultMediaMode === "video"
      || loadedSettings.defaultMediaMode === "audio"
    ) {
      settings.defaultMediaMode = loadedSettings.defaultMediaMode;
    }
    const defaultResolutionPreset = normalizeResolutionPreset(loadedSettings.defaultResolutionPreset);
    if (defaultResolutionPreset) {
      settings.defaultResolutionPreset = defaultResolutionPreset;
    }
    if (typeof loadedSettings.defaultContainerPreset === "string") {
      settings.defaultContainerPreset = loadedSettings.defaultContainerPreset as DefaultContainerPreset;
    }
    if (typeof loadedSettings.defaultAudioQualityPreset === "string") {
      settings.defaultAudioQualityPreset = loadedSettings.defaultAudioQualityPreset as DefaultAudioQualityPreset;
    }
    const defaultVideoCodecPreset = normalizeVideoCodecPreset(loadedSettings.defaultVideoCodecPreset);
    if (defaultVideoCodecPreset) {
      settings.defaultVideoCodecPreset = defaultVideoCodecPreset;
    }
    if (typeof loadedSettings.defaultAudioCodecPreset === "string") {
      settings.defaultAudioCodecPreset = loadedSettings.defaultAudioCodecPreset as DefaultAudioCodecPreset;
    }
    if (typeof loadedSettings.defaultDownloadThumbnail === "boolean") {
      settings.defaultDownloadThumbnail = loadedSettings.defaultDownloadThumbnail;
    }
    if (typeof loadedSettings.defaultDownloadSubtitle === "boolean") {
      settings.defaultDownloadSubtitle = loadedSettings.defaultDownloadSubtitle;
    }
    if (typeof loadedSettings.defaultSubtitlePreset === "string") {
      settings.defaultSubtitlePreset = loadedSettings.defaultSubtitlePreset as BiliSubtitlePreset;
    }
    if (
      loadedSettings.defaultSubtitleFormat === "srt"
      || loadedSettings.defaultSubtitleFormat === "vtt"
      || loadedSettings.defaultSubtitleFormat === "original"
    ) {
      settings.defaultSubtitleFormat = loadedSettings.defaultSubtitleFormat;
    }
    if (typeof loadedSettings.defaultDownloadDanmaku === "boolean") {
      settings.defaultDownloadDanmaku = loadedSettings.defaultDownloadDanmaku;
    }
    if (typeof loadedSettings.biliNamingOuterFolder === "boolean") {
      settings.biliNamingOuterFolder = loadedSettings.biliNamingOuterFolder;
    }
    if (typeof loadedSettings.biliNamingSubFolder === "boolean") {
      settings.biliNamingSubFolder = loadedSettings.biliNamingSubFolder;
    }
    if (typeof loadedSettings.biliNamingFileName === "boolean") {
      settings.biliNamingFileName = loadedSettings.biliNamingFileName;
    }
    const normalizedDownloadNamingTemplates = normalizeDownloadNamingTemplates(loadedSettings.downloadNamingTemplates);
    if (normalizedDownloadNamingTemplates) {
      settings.downloadNamingTemplates = normalizedDownloadNamingTemplates;
      settings.biliNamingOuterFolder =
        normalizedDownloadNamingTemplates.bili.outerFolder.single.length > 0
        || normalizedDownloadNamingTemplates.bili.outerFolder.collection.length > 0;
      settings.biliNamingSubFolder =
        normalizedDownloadNamingTemplates.bili.subFolder.single.length > 0
        || normalizedDownloadNamingTemplates.bili.subFolder.collection.length > 0;
      settings.biliNamingFileName =
        normalizedDownloadNamingTemplates.bili.fileName.single.length > 0
        || normalizedDownloadNamingTemplates.bili.fileName.collection.length > 0;
    }
    settings.defaultContainerPreset = normalizeContainerPresetForMediaMode(
      settings.defaultMediaMode,
      settings.defaultContainerPreset
    );

    if (
      loadedSettings.isolatedDefaultMediaMode === "av"
      || loadedSettings.isolatedDefaultMediaMode === "video"
      || loadedSettings.isolatedDefaultMediaMode === "audio"
    ) {
      settings.isolatedDefaultMediaMode = loadedSettings.isolatedDefaultMediaMode;
    }
    const isolatedDefaultResolutionPreset = normalizeResolutionPreset(loadedSettings.isolatedDefaultResolutionPreset);
    if (isolatedDefaultResolutionPreset) {
      settings.isolatedDefaultResolutionPreset = isolatedDefaultResolutionPreset;
    }
    if (typeof loadedSettings.isolatedDefaultContainerPreset === "string") {
      settings.isolatedDefaultContainerPreset = loadedSettings.isolatedDefaultContainerPreset as DefaultContainerPreset;
    }
    if (typeof loadedSettings.isolatedDefaultAudioQualityPreset === "string") {
      settings.isolatedDefaultAudioQualityPreset = loadedSettings.isolatedDefaultAudioQualityPreset as DefaultAudioQualityPreset;
    }
    const isolatedDefaultVideoCodecPreset = normalizeVideoCodecPreset(loadedSettings.isolatedDefaultVideoCodecPreset);
    if (isolatedDefaultVideoCodecPreset) {
      settings.isolatedDefaultVideoCodecPreset = isolatedDefaultVideoCodecPreset;
    }
    if (typeof loadedSettings.isolatedDefaultAudioCodecPreset === "string") {
      settings.isolatedDefaultAudioCodecPreset = loadedSettings.isolatedDefaultAudioCodecPreset as DefaultAudioCodecPreset;
    }
    if (typeof loadedSettings.isolatedDefaultThumbnailPreset === "string") {
      settings.isolatedDefaultThumbnailPreset = loadedSettings.isolatedDefaultThumbnailPreset as DefaultThumbnailPreset;
    }
    if (typeof loadedSettings.isolatedDefaultSubtitlePreset === "string") {
      settings.isolatedDefaultSubtitlePreset = loadedSettings.isolatedDefaultSubtitlePreset as DefaultSubtitlePreset;
    }
    if (typeof loadedSettings.isolatedLastEnabledSubtitlePreset === "string") {
      settings.isolatedLastEnabledSubtitlePreset = loadedSettings.isolatedLastEnabledSubtitlePreset as DefaultSubtitlePreset;
    } else if (settings.isolatedDefaultSubtitlePreset !== "none") {
      settings.isolatedLastEnabledSubtitlePreset = settings.isolatedDefaultSubtitlePreset;
    }
    if (
      loadedSettings.isolatedDefaultSubtitleFormat === "srt"
      || loadedSettings.isolatedDefaultSubtitleFormat === "vtt"
      || loadedSettings.isolatedDefaultSubtitleFormat === "original"
    ) {
      settings.isolatedDefaultSubtitleFormat = loadedSettings.isolatedDefaultSubtitleFormat;
    }
    if (typeof loadedSettings.youtubeNamingOuterFolder === "boolean") {
      settings.youtubeNamingOuterFolder = loadedSettings.youtubeNamingOuterFolder;
    }
    if (typeof loadedSettings.youtubeNamingSubFolder === "boolean") {
      settings.youtubeNamingSubFolder = loadedSettings.youtubeNamingSubFolder;
    }
    if (typeof loadedSettings.youtubeNamingFileName === "boolean") {
      settings.youtubeNamingFileName = loadedSettings.youtubeNamingFileName;
    }
    if (normalizedDownloadNamingTemplates) {
      settings.youtubeNamingOuterFolder =
        normalizedDownloadNamingTemplates.youtube.outerFolder.single.length > 0
        || normalizedDownloadNamingTemplates.youtube.outerFolder.collection.length > 0;
      settings.youtubeNamingSubFolder =
        normalizedDownloadNamingTemplates.youtube.subFolder.single.length > 0
        || normalizedDownloadNamingTemplates.youtube.subFolder.collection.length > 0;
      settings.youtubeNamingFileName =
        normalizedDownloadNamingTemplates.youtube.fileName.single.length > 0
        || normalizedDownloadNamingTemplates.youtube.fileName.collection.length > 0;
    }
    if (
      loadedSettings.clipboardRecordMode === "all"
      || loadedSettings.clipboardRecordMode === "bilibili"
      || loadedSettings.clipboardRecordMode === "youtube"
      || loadedSettings.clipboardRecordMode === "none"
    ) {
      settings.clipboardRecordMode = loadedSettings.clipboardRecordMode;
    }
    if (typeof loadedSettings.autoClipboardParsingEnabled === "boolean") {
      setAutoClipboardParsingEnabled(loadedSettings.autoClipboardParsingEnabled);
    }
    settings.isolatedDefaultContainerPreset = normalizeContainerPresetForMediaMode(
      settings.isolatedDefaultMediaMode,
      settings.isolatedDefaultContainerPreset
    );

    if (
      loadedSettings.proxyMode === "none"
      || loadedSettings.proxyMode === "system"
      || loadedSettings.proxyMode === "https"
      || loadedSettings.proxyMode === "socket"
    ) {
      settings.proxyMode = loadedSettings.proxyMode;
    } else if (loadedSettings.proxyMode === "http") {
      settings.proxyMode = "https";
    }
    if (typeof loadedSettings.httpsProxyAddress === "string") settings.httpsProxyAddress = loadedSettings.httpsProxyAddress;
    if (typeof loadedSettings.httpsProxyPort === "string") settings.httpsProxyPort = loadedSettings.httpsProxyPort;
    if (typeof loadedSettings.httpsProxyUsername === "string") settings.httpsProxyUsername = loadedSettings.httpsProxyUsername;
    if (typeof loadedSettings.httpsProxyPassword === "string") settings.httpsProxyPassword = loadedSettings.httpsProxyPassword;
    if (typeof loadedSettings.socketProxyAddress === "string") settings.socketProxyAddress = loadedSettings.socketProxyAddress;
    if (typeof loadedSettings.socketProxyPort === "string") settings.socketProxyPort = loadedSettings.socketProxyPort;
    if (typeof loadedSettings.socketProxyUsername === "string") settings.socketProxyUsername = loadedSettings.socketProxyUsername;
    if (typeof loadedSettings.socketProxyPassword === "string") settings.socketProxyPassword = loadedSettings.socketProxyPassword;
    if (
      loadedSettings.biliCdnMode === "default"
      || loadedSettings.biliCdnMode === "commercial"
      || loadedSettings.biliCdnMode === "custom"
    ) {
      settings.biliCdnMode = loadedSettings.biliCdnMode;
    }
    if (typeof loadedSettings.biliCommercialCdnHost === "string" && loadedSettings.biliCommercialCdnHost.trim()) {
      settings.biliCommercialCdnHost = loadedSettings.biliCommercialCdnHost.trim();
    }
    if (typeof loadedSettings.biliCustomCdnHost === "string") {
      settings.biliCustomCdnHost = loadedSettings.biliCustomCdnHost;
    }
    if (typeof loadedSettings.extraArgs === "string") settings.extraArgs = loadedSettings.extraArgs;
    if (
      loadedSettings.biliDirectConcurrentFragments === "auto"
      || loadedSettings.biliDirectConcurrentFragments === 0
      || loadedSettings.biliDirectConcurrentFragments === 1
      || loadedSettings.biliDirectConcurrentFragments === 2
      || loadedSettings.biliDirectConcurrentFragments === 4
      || loadedSettings.biliDirectConcurrentFragments === 8
      || loadedSettings.biliDirectConcurrentFragments === 16
    ) {
      settings.biliDirectConcurrentFragments = loadedSettings.biliDirectConcurrentFragments;
    }
    if (
      loadedSettings.ytDlpConcurrentFragments === "auto"
      || loadedSettings.ytDlpConcurrentFragments === 0
      || loadedSettings.ytDlpConcurrentFragments === 1
      || loadedSettings.ytDlpConcurrentFragments === 2
      || loadedSettings.ytDlpConcurrentFragments === 4
      || loadedSettings.ytDlpConcurrentFragments === 8
      || loadedSettings.ytDlpConcurrentFragments === 16
    ) {
      settings.ytDlpConcurrentFragments = loadedSettings.ytDlpConcurrentFragments;
    }

    const nextSpeedLimit = typeof loadedSettings.speedLimit === "string"
      ? loadedSettings.speedLimit as DownloadSpeedLimitOption
      : runtimeDownloadPreferences.speedLimit;
    const nextMaxConcurrentDownloads = loadedSettings.maxConcurrentDownloads === 1
      || loadedSettings.maxConcurrentDownloads === 2
      || loadedSettings.maxConcurrentDownloads === 3
      || loadedSettings.maxConcurrentDownloads === 4
      || loadedSettings.maxConcurrentDownloads === 5
      || loadedSettings.maxConcurrentDownloads === 10
      ? loadedSettings.maxConcurrentDownloads
      : runtimeDownloadPreferences.maxConcurrentDownloads;
    const nextWriteHistoryEnabled = typeof loadedSettings.writeHistoryEnabled === "boolean"
      ? loadedSettings.writeHistoryEnabled
      : runtimeDownloadPreferences.writeHistoryEnabled;

    runtimeDownloadPreferences.speedLimit = nextSpeedLimit;
    runtimeDownloadPreferences.maxConcurrentDownloads = nextMaxConcurrentDownloads;
    runtimeDownloadPreferences.writeHistoryEnabled = nextWriteHistoryEnabled;
    void setRuntimeDownloadPreferences(
      nextSpeedLimit,
      nextMaxConcurrentDownloads,
      nextWriteHistoryEnabled
    );

    if (!unmounted) {
      colorSchemeMedia = window.matchMedia("(prefers-color-scheme: dark)");
      colorSchemeMedia.addEventListener?.("change", handleSystemThemeChange);
    }
    applyThemeBackground(settings.themeBackground);
    applyCustomThemePreset(settings.customThemePreset);
    applyThemeBackgroundImage();
    void setBiliFailedRetryConfig({
      enabled: settings.biliFailedRetryEnabled,
      errorTypes: [...settings.biliFailedRetryErrorTypes],
      retryCount: Number(settings.biliFailedRetryCount)
    }).catch(() => {});
    void setYoutubeFailedRetryConfig({
      enabled: settings.youtubeFailedRetryEnabled,
      errorTypes: [...settings.youtubeFailedRetryErrorTypes],
      retryCount: Number(settings.youtubeFailedRetryCount)
    }).catch(() => {});
    void setYoutubePoTokenProviderEnabledCommand(settings.youtubePoTokenProviderEnabled).catch((error) => {
      console.warn("[pot-provider] startup sync failed:", error);
    });

    settingsHydrated = true;

    if (migratedFromLegacy) {
      schedulePersist();
    }
  });

  onBeforeUnmount(() => {
    unmounted = true;
    colorSchemeMedia?.removeEventListener?.("change", handleSystemThemeChange);
    stopSidebarResize();
    if (persistTimer !== null) {
      window.clearTimeout(persistTimer);
      persistTimer = null;
      const snapshot = pendingPersistSnapshot;
      pendingPersistSnapshot = null;
      if (snapshot) {
        void setAppSettings(snapshot as unknown as Record<string, unknown>).catch(() => {});
      }
    }
  });

  watch(
    () => settings.themeBackground,
    (value) => {
      applyThemeBackground(value);
    },
    { immediate: true }
  );

  watch(
    () => settings.customThemePreset,
    (value) => {
      applyCustomThemePreset(normalizeCustomThemePreset(value));
    },
    { immediate: true }
  );

  watch(
    () => [
      settings.customThemeBackgroundSource,
      settings.customThemeBackgroundLocalPath,
      settings.customThemeBackgroundRemoteUrl,
      settings.customThemeBackgroundFit,
      settings.customThemeBackgroundPositionX,
      settings.customThemeBackgroundPositionY,
      settings.customThemeBackgroundPositionXPercent,
      settings.customThemeBackgroundPositionYPercent
    ],
    () => {
      applyThemeBackgroundImage();
    },
    { immediate: true }
  );

  watch(
    () => [
      settings.biliFailedRetryEnabled,
      settings.biliFailedRetryCount,
      ...settings.biliFailedRetryErrorTypes
    ],
    () => {
      if (!settingsHydrated) {
        return;
      }
      void setBiliFailedRetryConfig({
        enabled: settings.biliFailedRetryEnabled,
        errorTypes: [...settings.biliFailedRetryErrorTypes],
        retryCount: Number(settings.biliFailedRetryCount)
      }).catch(() => {});
    }
  );

  watch(
    () => [
      settings.youtubeFailedRetryEnabled,
      settings.youtubeFailedRetryCount,
      ...settings.youtubeFailedRetryErrorTypes
    ],
    () => {
      if (!settingsHydrated) {
        return;
      }
      void setYoutubeFailedRetryConfig({
        enabled: settings.youtubeFailedRetryEnabled,
        errorTypes: [...settings.youtubeFailedRetryErrorTypes],
        retryCount: Number(settings.youtubeFailedRetryCount)
      }).catch(() => {});
    }
  );

  watch(
    [
      () => searchForm.outputDir,
      settings,
      logPrintingEnabled,
      autoClipboardParsingEnabled,
      runtimeDownloadPreferences
    ],
    () => {
      schedulePersist();
    },
    { deep: true }
  );

  return {
    sidebarWidth,
    startSidebarResize
  };
}
