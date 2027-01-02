import { computed, inject, provide, type ComputedRef, type InjectionKey } from "vue";
import type {
  BiliAuthStatus,
  BiliCdnMode,
  BiliCollectionParseMode,
  BiliParseMode,
  BiliSmsPrepare,
  BiliSubtitlePreset,
  CompletedPromptSoundMode,
  CompletedPromptSoundPreset,
  CustomThemePreset,
  DefaultAudioCodecPreset,
  DefaultAudioQualityPreset,
  DefaultContainerPreset,
  DefaultResolutionPreset,
  DefaultSubtitlePreset,
  DefaultThumbnailPreset,
  DefaultVideoCodecPreset,
  DownloadNamingTemplates,
  MediaMode,
  ProxyMode,
  SubtitleFormat,
  ThemeBackgroundImageFit,
  ThemeBackgroundImagePositionX,
  ThemeBackgroundImagePositionY,
  ThemeBackgroundImageSource,
  ThemeBackgroundMode,
  ToolUpdateMirror,
  ToolUpdateState,
  ToolUpdateTarget,
  YoutubeAuthStatus,
  YtDlpUpdateChannel
} from "../../downloader/types";

export type SettingsAccountTab = "bilibili" | "youtube";
export type BiliLoginDialogRequestType = "qr" | "sms" | null;

export interface SettingsPageContext {
  outputDir: string;
  url: string;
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
  completedPromptSoundEnabled: boolean;
  completedPromptSoundMode: CompletedPromptSoundMode;
  completedPromptSoundPreset: CompletedPromptSoundPreset;
  completedPromptSoundVolume: number;
  completedPromptSoundCustomPath: string;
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
  biliCookieMode: "browser" | "file";
  biliCookiesFromBrowser: string;
  biliCookiesFromBrowserProfile: string;
  biliCookiesFile: string;
  youtubeCookiesFile: string;
  youtubePoTokenProviderEnabled: boolean;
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
  ytDlpUpdateChannel: YtDlpUpdateChannel;
  updateMirror: ToolUpdateMirror;
  biliParseMode: BiliParseMode;
  biliCollectionParseMode: BiliCollectionParseMode;
  toolUpdates: Record<ToolUpdateTarget, ToolUpdateState>;
  ytDlpStableUpdate: ToolUpdateState;
  ytDlpNightlyUpdate: ToolUpdateState;
  biliAuthStatus: BiliAuthStatus;
  youtubeAuthStatus: YoutubeAuthStatus;
  biliCookieDialogRequestId: number;
  youtubeCookieDialogRequestId: number;
  youtubeAccountDialogRequestId: number;
  youtubeCookieSource: "webview" | "file";
  youtubeCookieMode: "browser" | "file";
  youtubeCookiesFromBrowser: string;
  youtubeCookiesFromBrowserProfile: string;
  activeAccountTab: SettingsAccountTab;
  biliLoginDialogRequestType: BiliLoginDialogRequestType;
  biliQrLoginRequestId: number;
  biliSmsLoginRequestId: number;
  biliQrLogin: {
    loading: boolean;
    polling: boolean;
    qrcodeKey: string;
    url: string;
    status: string;
    message: string;
  };
  biliSmsPrepare: BiliSmsPrepare | null;
  biliSmsForm: {
    countryCode: string;
    phone: string;
    challenge: string;
    validate: string;
    seccode: string;
    token: string;
    code: string;
    captchaKey: string;
    sending: boolean;
    submitting: boolean;
    cooldownSeconds?: number;
    message: string;
  };
  youtubeWebviewSyncing: boolean;
  onUpdateOutputDir: (value: string) => void;
  onUpdateThemeBackground: (value: ThemeBackgroundMode) => void;
  onUpdateCustomThemePreset: (value: CustomThemePreset) => void;
  onUpdateCustomThemeBackgroundSource: (value: ThemeBackgroundImageSource) => void;
  onUpdateCustomThemeBackgroundLocalPath: (value: string) => void;
  onUpdateCustomThemeBackgroundRemoteUrl: (value: string) => void;
  onUpdateCustomThemeBackgroundFit: (value: ThemeBackgroundImageFit) => void;
  onUpdateCustomThemeBackgroundPositionX: (value: ThemeBackgroundImagePositionX) => void;
  onUpdateCustomThemeBackgroundPositionY: (value: ThemeBackgroundImagePositionY) => void;
  onUpdateCustomThemeBackgroundPositionXPercent: (value: number) => void;
  onUpdateCustomThemeBackgroundPositionYPercent: (value: number) => void;
  onClearCustomThemeBackground: () => void;
  onUpdateDefaultMediaMode: (value: MediaMode) => void;
  onUpdateDefaultResolutionPreset: (value: DefaultResolutionPreset) => void;
  onUpdateDefaultContainerPreset: (value: DefaultContainerPreset) => void;
  onUpdateDefaultAudioQualityPreset: (value: DefaultAudioQualityPreset) => void;
  onUpdateDefaultVideoCodecPreset: (value: DefaultVideoCodecPreset) => void;
  onUpdateDefaultAudioCodecPreset: (value: DefaultAudioCodecPreset) => void;
  onUpdateDefaultParameterPresetEnabled: (value: boolean) => void;
  onUpdateIsolatedDefaultMediaMode: (value: MediaMode) => void;
  onUpdateIsolatedDefaultResolutionPreset: (value: DefaultResolutionPreset) => void;
  onUpdateIsolatedDefaultContainerPreset: (value: DefaultContainerPreset) => void;
  onUpdateIsolatedDefaultThumbnailPreset: (value: DefaultThumbnailPreset) => void;
  onUpdateIsolatedDefaultSubtitlePreset: (value: DefaultSubtitlePreset) => void;
  onUpdateIsolatedDefaultSubtitleFormat: (value: SubtitleFormat) => void;
  onUpdateIsolatedDefaultAudioQualityPreset: (value: DefaultAudioQualityPreset) => void;
  onUpdateIsolatedDefaultVideoCodecPreset: (value: DefaultVideoCodecPreset) => void;
  onUpdateIsolatedDefaultAudioCodecPreset: (value: DefaultAudioCodecPreset) => void;
  onUpdateIsolatedParameterPresetEnabled: (value: boolean) => void;
  onUpdateDefaultDownloadThumbnail: (value: boolean) => void;
  onUpdateDefaultDownloadSubtitle: (value: boolean) => void;
  onUpdateDefaultSubtitlePreset: (value: BiliSubtitlePreset) => void;
  onUpdateDefaultSubtitleFormat: (value: SubtitleFormat) => void;
  onUpdateDefaultDownloadDanmaku: (value: boolean) => void;
  onUpdateBiliNamingOuterFolder: (value: boolean) => void;
  onUpdateBiliNamingSubFolder: (value: boolean) => void;
  onUpdateBiliNamingFileName: (value: boolean) => void;
  onUpdateDownloadNamingTemplates: (value: DownloadNamingTemplates) => void;
  onUpdateBiliCookieMode: (value: "browser" | "file") => void;
  onUpdateBiliCookiesFromBrowser: (value: string) => void;
  onUpdateBiliCookiesFile: (value: string) => void;
  onImportBiliBrowserCookies: (browser: string, profile?: string) => Promise<BiliAuthStatus>;
  onPickBiliCookiesFile: () => void;
  onImportBiliCookiesFile: (path: string) => Promise<void>;
  onUpdateYoutubeCookieMode: (value: "browser" | "file") => void;
  onUpdateYoutubeCookiesFromBrowser: (value: string) => void;
  onUpdateYoutubeCookiesFromBrowserProfile: (value: string) => void;
  onUpdateYoutubeCookiesFile: (value: string) => void;
  onUpdateYoutubePoTokenProviderEnabled: (
    value: boolean
  ) => Promise<{ ok: boolean; error?: string }> | void;
  onUpdateYoutubeNamingOuterFolder: (value: boolean) => void;
  onUpdateYoutubeNamingSubFolder: (value: boolean) => void;
  onUpdateYoutubeNamingFileName: (value: boolean) => void;
  onImportYoutubeCookiesFile: (path: string) => Promise<void>;
  onImportYoutubeBrowserCookies: (browser: string, profile?: string) => Promise<string>;
  onPickYoutubeCookiesFile: () => void;
  onClearYoutubeCookies: () => void;
  onLogoutYoutubeWebviewAuth: () => void;
  onExportYoutubeCookiesTxt: () => void;
  onSyncYoutubeWebviewCookies: () => void;
  onOpenYoutubeLoginPage: (target: "youtube" | "google" | "studio") => void;
  onOpenYoutubeVerificationWindow: () => void;
  onRefreshYoutubeAuthStatus: () => void;
  onUpdateProxyMode: (value: string) => void;
  onUpdateProxyField: (
    mode: "https" | "socket",
    field: "address" | "port" | "username" | "password",
    value: string
  ) => void;
  onUpdateBiliCdnMode: (value: BiliCdnMode) => void;
  onUpdateBiliCommercialCdnHost: (value: string) => void;
  onUpdateBiliCustomCdnHost: (value: string) => void;
  onFillProxyFromSystem: (mode?: ProxyMode) => Promise<{ address: string; port: string } | null | undefined>;
  onUpdateYtDlpUpdateChannel: (value: YtDlpUpdateChannel) => void;
  onUpdateToolUpdateMirror: (value: ToolUpdateMirror) => void;
  onUpdateBiliParseMode: (value: BiliParseMode) => void;
  onUpdateBiliCollectionParseMode: (value: BiliCollectionParseMode) => void;
  onRefreshToolUpdate: (tool: ToolUpdateTarget) => void;
  onInstallToolUpdate: (tool: ToolUpdateTarget) => void;
  onRefreshYtDlpChannelUpdate: (channel: YtDlpUpdateChannel) => void;
  onInstallYtDlpChannelUpdate: (channel: YtDlpUpdateChannel) => void;
  onRefreshBiliAuthStatus: () => void;
  onStartBiliQrLogin: () => void;
  onCancelBiliQrLogin: () => void;
  onPrepareBiliSmsLogin: () => void;
  onUpdateBiliSmsField: (field: string, value: string) => void;
  onSendBiliSmsCode: () => void;
  onLoginBiliWithSms: () => void;
  onLogoutBiliAuth: () => void;
  onOpenOutputDir: (path?: string) => void | Promise<void>;
  onPickOutputDir: () => void;
  onUseDefaultOutputDir: () => void;
  onUpdateCompletedPromptSoundEnabled: (value: boolean) => void;
  onUpdateCompletedPromptSoundMode: (value: CompletedPromptSoundMode) => void;
  onUpdateCompletedPromptSoundPreset: (value: CompletedPromptSoundPreset) => void;
  onUpdateCompletedPromptSoundVolume: (value: number) => void;
  onUpdateCompletedPromptSoundCustomPath: (value: string) => void;
  onTestCompletedSound: (override?: {
    preset?: CompletedPromptSoundPreset;
    volume?: number;
    customPath?: string;
  }) => void;
}

export const SETTINGS_PAGE_CONTEXT_KEY: InjectionKey<SettingsPageContext> = Symbol("SettingsPageContext");

export function provideSettingsPageContext(context: SettingsPageContext) {
  provide(SETTINGS_PAGE_CONTEXT_KEY, context);
}

export function useSettingsPageContext(): SettingsPageContext {
  const ctx = inject(SETTINGS_PAGE_CONTEXT_KEY);
  if (!ctx) {
    throw new Error("useSettingsPageContext() must be called inside a provider (App.vue)");
  }
  return ctx;
}

export type SettingsContextBindings<K extends keyof SettingsPageContext> = {
  [P in K]: SettingsPageContext[P] extends (...args: never[]) => unknown
    ? SettingsPageContext[P]
    : ComputedRef<SettingsPageContext[P]>;
};

export function pickSettingsContextBindings<K extends keyof SettingsPageContext>(
  ctx: SettingsPageContext,
  keys: readonly K[]
): SettingsContextBindings<K> {
  const result = {} as Record<string, unknown>;
  for (const key of keys) {
    const val = ctx[key];
    if (typeof val === "function") {
      result[key as string] = val;
    } else {
      result[key as string] = computed(() => ctx[key]);
    }
  }
  return result as SettingsContextBindings<K>;
}
