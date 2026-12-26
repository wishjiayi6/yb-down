<script setup lang="ts">
import { convertFileSrc } from "../../../shared/tauri/window";
import { computed, nextTick, onBeforeUnmount, onMounted, ref, watch, type CSSProperties } from "vue";
import BiliGeetestCaptcha from "./BiliGeetestCaptcha.vue";
import LocalQrCode from "./LocalQrCode.vue";
import SettingsAccountPanel from "./SettingsAccountPanel.vue";
import SettingsThemeDialogs from "./SettingsThemeDialogs.vue";
import SettingsNamingDialog from "./SettingsNamingDialog.vue";
import SettingsToolDialogs from "./SettingsToolDialogs.vue";
import SettingsOneClickPresetDialogs from "./SettingsOneClickPresetDialogs.vue";
import SettingsProxyCdnDialogs from "./SettingsProxyCdnDialogs.vue";
import SettingsToolsAndNamingSection from "./SettingsToolsAndNamingSection.vue";
import {
  formatCompactVersion,
  formatToolUpdatePercent,
  mediaModeOptions,
  resolutionPresetOptions,
  audioQualityPresetOptions,
  videoContainerPresetOptions,
  audioContainerPresetOptions,
  biliCommercialCdnOptions,
  thumbnailPresetOptions,
  subtitlePresetOptions,
  biliSubtitlePresetOptions,
  subtitleFormatOptions,
  videoCodecPresetOptions,
  audioCodecPresetOptions,
  oneClickSelectStyle,
  biliParseModeOptions,
  themeBackgroundOptions,
  darkCustomThemePresetOptions,
  lightCustomThemePresetOptions,
  themeColorFilterOptions,
  matchesThemeColorSearch,
  themeImageSourceOptions,
  themeImageFitOptions,
  themeImagePositionXOptions,
  themeImagePositionYOptions,
  ytDlpChannelOptions,
  toolUpdateMirrorOptions,
  namingSegmentOptions,
  normalizeBiliNamingTokens,
  normalizeYoutubeNamingTokens
} from "./settingsPageOptions";
import { useSettingsThemeDialogs } from "./useSettingsThemeDialogs";
import { pickSettingsContextBindings, useSettingsPageContext, type SettingsPageContext } from "../context/settingsPageContext";
import { probeBiliCdnHosts, type BiliCdnProbeResult } from "../../../shared/tauri/settings";
import CenteredSelect from "../../download/components/CenteredSelect.vue";
import bilibiliLogo from "../../../assets/bilibili-logo.svg";
import edgeBrowserLogo from "../../../assets/browser/edge.ico";
import firefoxBrowserLogo from "../../../assets/browser/Firefox.ico";
import bilibiliAnalysisLogo from "../../../assets/settings/general/bilibili_analysis.png";
import cloudflareRouteLogo from "../../../assets/route/Cloudflare .ico";
import githubRouteLogo from "../../../assets/route/github.ico";
import oneClickDownloadLogo from "../../../assets/settings/general/one_click_download.png";
import outputDirectoryLogo from "../../../assets/settings/general/output directory.png";
import themeSettingsLogo from "../../../assets/settings/general/theme_settings.png";
import proxySettingsLogo from "../../../assets/settings/network/proxy_settings.png";
import youtubeLogo from "../../../assets/youtube-logo.svg";
import { chooseThemeBackgroundImage, getDefaultOutputDir } from "../../../shared/tauri/filesystem";
import type {
  BiliNamingMode,
  CustomThemePreset,
  DefaultAudioCodecPreset,
  DefaultAudioQualityPreset,
  BiliAuthStatus,
  BiliSubtitlePreset,
  BiliSmsPrepare,
  BiliCollectionParseMode,
  BiliParseMode,
  DefaultContainerPreset,
  DefaultResolutionPreset,
  DefaultSubtitlePreset,
  DefaultThumbnailPreset,
  DefaultVideoCodecPreset,
  DownloadNamingTemplates,
  MediaMode,
  BiliCdnMode,
  ProxyMode,
  SubtitleFormat,
  ThemeBackgroundMode,
  ThemeBackgroundImageFit,
  ThemeBackgroundImagePositionX,
  ThemeBackgroundImagePositionY,
  ThemeBackgroundImageSource,
  ToolUpdateTarget,
  ToolUpdateState,
  ToolUpdateMirror,
  YoutubeAuthStatus,
  YtDlpPoTokenDiagnostic,
  YtDlpPluginRuntimeInfo,
  YtDlpUpdateChannel
} from "../../downloader/types";

const oneClickPresetDialogsRef = ref<InstanceType<typeof SettingsOneClickPresetDialogs> | null>(null);
const toolDialogsRef = ref<InstanceType<typeof SettingsToolDialogs> | null>(null);
const ytDlpPluginRuntimeLoading = computed(() => Boolean(toolDialogsRef.value?.ytDlpPluginRuntimeLoading));
const namingDialogRef = ref<InstanceType<typeof SettingsNamingDialog> | null>(null);
const ytDlpSelectedChannel = ref<YtDlpUpdateChannel>("stable");
const poTokenToggleLoading = ref(false);
const poTokenToggleError = ref("");
const denoToolUpdateState = computed<ToolUpdateState>(() => (
    props.toolUpdates?.deno ?? {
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
));

/**
 * 返回当前选中的Deno更新状态。
 */
function selectedDenoUpdateState() {
  return denoToolUpdateState.value;
}

/**
 * 判断是否存在工具更新角标。
 */
function hasToolUpdateBadge(state: ToolUpdateState) {
  return state.updateAvailable;
}

const routeProps = defineProps<{
  pageMode: "settings" | "account";
}>();
const settingsCtx = useSettingsPageContext();
const props = new Proxy(
  settingsCtx as SettingsPageContext & { pageMode: "settings" | "account" },
  {
    get(target, prop, receiver) {
      if (prop === "pageMode") return routeProps.pageMode;
      return Reflect.get(target, prop, receiver);
    }
  }
);
const {
  biliAuthStatus,
  biliCdnMode,
  biliCookiesFile,
  biliParseMode,
  biliQrLogin,
  biliSmsForm,
  biliSmsPrepare,
  defaultAudioCodecPreset,
  defaultAudioQualityPreset,
  defaultContainerPreset,
  defaultDownloadDanmaku,
  defaultDownloadSubtitle,
  defaultDownloadThumbnail,
  defaultMediaMode,
  defaultResolutionPreset,
  defaultSubtitleFormat,
  defaultSubtitlePreset,
  defaultVideoCodecPreset,
  isolatedDefaultAudioCodecPreset,
  isolatedDefaultAudioQualityPreset,
  isolatedDefaultContainerPreset,
  isolatedDefaultMediaMode,
  isolatedDefaultResolutionPreset,
  isolatedDefaultSubtitleFormat,
  isolatedDefaultSubtitlePreset,
  isolatedDefaultThumbnailPreset,
  isolatedDefaultVideoCodecPreset,
  onCancelBiliQrLogin,
  onInstallToolUpdate,
  onInstallYtDlpChannelUpdate,
  onLoginBiliWithSms,
  onLogoutBiliAuth,
  onPickBiliCookiesFile,
  onPickOutputDir,
  onPickYoutubeCookiesFile,
  onPrepareBiliSmsLogin,
  onRefreshToolUpdate,
  onRefreshYtDlpChannelUpdate,
  onSendBiliSmsCode,
  onStartBiliQrLogin,
  onUpdateBiliCookiesFile,
  onUpdateBiliParseMode,
  onUpdateBiliSmsField,
  onUpdateDefaultAudioCodecPreset,
  onUpdateDefaultAudioQualityPreset,
  onUpdateDefaultContainerPreset,
  onUpdateDefaultDownloadDanmaku,
  onUpdateDefaultDownloadThumbnail,
  onUpdateDefaultMediaMode,
  onUpdateDefaultResolutionPreset,
  onUpdateDefaultSubtitleFormat,
  onUpdateDefaultSubtitlePreset,
  onUpdateDefaultVideoCodecPreset,
  onUpdateIsolatedDefaultAudioCodecPreset,
  onUpdateIsolatedDefaultAudioQualityPreset,
  onUpdateIsolatedDefaultContainerPreset,
  onUpdateIsolatedDefaultMediaMode,
  onUpdateIsolatedDefaultResolutionPreset,
  onUpdateIsolatedDefaultSubtitleFormat,
  onUpdateIsolatedDefaultSubtitlePreset,
  onUpdateIsolatedDefaultThumbnailPreset,
  onUpdateIsolatedDefaultVideoCodecPreset,
  onUpdateToolUpdateMirror,
  onUpdateYoutubeCookiesFile,
  onUseDefaultOutputDir,
  proxyMode,
  themeBackground,
  toolUpdates,
  updateMirror,
  url,
  youtubeAuthStatus,
  youtubeCookiesFile,
  youtubePoTokenProviderEnabled,
  youtubeWebviewSyncing,
  ytDlpNightlyUpdate,
  ytDlpStableUpdate
} = pickSettingsContextBindings(settingsCtx, [
  "biliAuthStatus",
  "biliCdnMode",
  "biliCookiesFile",
  "biliParseMode",
  "biliQrLogin",
  "biliSmsForm",
  "biliSmsPrepare",
  "defaultAudioCodecPreset",
  "defaultAudioQualityPreset",
  "defaultContainerPreset",
  "defaultDownloadDanmaku",
  "defaultDownloadSubtitle",
  "defaultDownloadThumbnail",
  "defaultMediaMode",
  "defaultResolutionPreset",
  "defaultSubtitleFormat",
  "defaultSubtitlePreset",
  "defaultVideoCodecPreset",
  "isolatedDefaultAudioCodecPreset",
  "isolatedDefaultAudioQualityPreset",
  "isolatedDefaultContainerPreset",
  "isolatedDefaultMediaMode",
  "isolatedDefaultResolutionPreset",
  "isolatedDefaultSubtitleFormat",
  "isolatedDefaultSubtitlePreset",
  "isolatedDefaultThumbnailPreset",
  "isolatedDefaultVideoCodecPreset",
  "onCancelBiliQrLogin",
  "onInstallToolUpdate",
  "onInstallYtDlpChannelUpdate",
  "onLoginBiliWithSms",
  "onLogoutBiliAuth",
  "onPickBiliCookiesFile",
  "onPickOutputDir",
  "onPickYoutubeCookiesFile",
  "onPrepareBiliSmsLogin",
  "onRefreshToolUpdate",
  "onRefreshYtDlpChannelUpdate",
  "onSendBiliSmsCode",
  "onStartBiliQrLogin",
  "onUpdateBiliCookiesFile",
  "onUpdateBiliParseMode",
  "onUpdateBiliSmsField",
  "onUpdateDefaultAudioCodecPreset",
  "onUpdateDefaultAudioQualityPreset",
  "onUpdateDefaultContainerPreset",
  "onUpdateDefaultDownloadDanmaku",
  "onUpdateDefaultDownloadThumbnail",
  "onUpdateDefaultMediaMode",
  "onUpdateDefaultResolutionPreset",
  "onUpdateDefaultSubtitleFormat",
  "onUpdateDefaultSubtitlePreset",
  "onUpdateDefaultVideoCodecPreset",
  "onUpdateIsolatedDefaultAudioCodecPreset",
  "onUpdateIsolatedDefaultAudioQualityPreset",
  "onUpdateIsolatedDefaultContainerPreset",
  "onUpdateIsolatedDefaultMediaMode",
  "onUpdateIsolatedDefaultResolutionPreset",
  "onUpdateIsolatedDefaultSubtitleFormat",
  "onUpdateIsolatedDefaultSubtitlePreset",
  "onUpdateIsolatedDefaultThumbnailPreset",
  "onUpdateIsolatedDefaultVideoCodecPreset",
  "onUpdateToolUpdateMirror",
  "onUpdateYoutubeCookiesFile",
  "onUseDefaultOutputDir",
  "proxyMode",
  "themeBackground",
  "toolUpdates",
  "updateMirror",
  "url",
  "youtubeAuthStatus",
  "youtubeCookiesFile",
  "youtubePoTokenProviderEnabled",
  "youtubeWebviewSyncing",
  "ytDlpNightlyUpdate",
  "ytDlpStableUpdate"
] as const);


const ytDlpUpdateCount = computed(() => (
  Number(Boolean(props.ytDlpStableUpdate.updateAvailable))
  + Number(Boolean(props.ytDlpNightlyUpdate.updateAvailable))
));

const defaultOutputDirPlaceholder = ref("留空则使用系统下载目录");
const displayedOutputDir = computed(() => props.outputDir.trim() || defaultOutputDirPlaceholder.value);

async function loadDefaultOutputDirPlaceholder() {
  try {
    const defaultOutputDir = await getDefaultOutputDir();
    if (defaultOutputDir.trim()) {
      defaultOutputDirPlaceholder.value = defaultOutputDir;
    }
  } catch {
    defaultOutputDirPlaceholder.value = "留空则使用系统下载目录";
  }
}

function hasCustomThemeBackground() {
  return Boolean(props.customThemeBackgroundLocalPath.trim())
      || Boolean(props.customThemeBackgroundRemoteUrl.trim());
}

const themeDialogsRef = ref<InstanceType<typeof SettingsThemeDialogs> | null>(null);

function currentThemeBackgroundImageSummary() {
  if (props.customThemeBackgroundSource === "local") {
    return props.customThemeBackgroundLocalPath.trim() || "未选择本地图片";
  }
  return props.customThemeBackgroundRemoteUrl.trim() || "未填写网络图片地址";
}

function openThemeColorDialog() {
  themeDialogsRef.value?.openThemeColorDialog();
}

function openThemeImageDialog() {
  themeDialogsRef.value?.openThemeImageDialog();
}

function handleThemeBackgroundChange(value: ThemeBackgroundMode) {
  if (value === "custom") {
    openThemeColorDialog();
    return;
  }
  props.onUpdateThemeBackground(value);
}

onMounted(() => {
  void loadDefaultOutputDirPlaceholder();
});

watch(
    () => props.ytDlpUpdateChannel,
    (channel) => {
      ytDlpSelectedChannel.value = channel;
    },
    { immediate: true }
);

/**
 * 格式化字节大小。
 */
function formatBytes(value?: number) {
  if (!value || value <= 0) return "未知";

  const units = ["B", "KB", "MB", "GB", "TB"];
  let size = value;
  let unitIndex = 0;

  while (size >= 1024 && unitIndex < units.length - 1) {
    size /= 1024;
    unitIndex += 1;
  }

  return `${size >= 100 || unitIndex === 0 ? size.toFixed(0) : size.toFixed(1)} ${units[unitIndex]}`;
}

/**
 * 响应对应事件并同步状态。
 */
function onDefaultParameterPresetChange(event: Event) {
  const checked = (event.target as HTMLInputElement).checked;
  props.onUpdateDefaultParameterPresetEnabled(checked);
  oneClickPresetDialogsRef.value?.setDefaultOpen(checked);
}

/**
 * 响应对应事件并同步状态。
 */
function onIsolatedParameterPresetChange(event: Event) {
  const checked = (event.target as HTMLInputElement).checked;
  props.onUpdateIsolatedParameterPresetEnabled(checked);
  oneClickPresetDialogsRef.value?.setIsolatedOpen(checked);
}

/**
 * 处理独立字幕文案click。
 */
function onDefaultParameterPresetLabelClick() {
  if (props.defaultParameterPresetEnabled) {
    oneClickPresetDialogsRef.value?.setDefaultOpen(true);
    return;
  }
  props.onUpdateDefaultParameterPresetEnabled(true);
  oneClickPresetDialogsRef.value?.setDefaultOpen(true);
}

function onIsolatedParameterPresetLabelClick() {
  if (props.isolatedParameterPresetEnabled) {
    oneClickPresetDialogsRef.value?.setIsolatedOpen(true);
    return;
  }
  props.onUpdateIsolatedParameterPresetEnabled(true);
  oneClickPresetDialogsRef.value?.setIsolatedOpen(true);
}

/**
 * 返回当前选中的yt-dlp更新状态。
 */
function selectedYtDlpUpdateState() {
  return ytDlpSelectedChannel.value === "stable"
      ? props.ytDlpStableUpdate
      : props.ytDlpNightlyUpdate;
}

async function handleYtDlpChannelChange(nextChannel: YtDlpUpdateChannel) {
  ytDlpSelectedChannel.value = nextChannel;
  await props.onUpdateYtDlpUpdateChannel(nextChannel);
  await toolDialogsRef.value?.refreshPoTokenRuntimeIfOpen();
}

function openYtDlpChannelDialog() {
  toolDialogsRef.value?.openYtDlpChannelDialog(ytDlpSelectedChannel.value);
}

/**
 * 处理开关YouTubePOToken提供器。
 */
async function handleToggleYoutubePoTokenProvider(event: Event) {
  const input = event.target as HTMLInputElement;
  if (poTokenToggleLoading.value) {
    input.checked = props.youtubePoTokenProviderEnabled;
    return;
  }

  const nextEnabled = input.checked;
  poTokenToggleLoading.value = true;
  poTokenToggleError.value = "";
  try {
    const result = await props.onUpdateYoutubePoTokenProviderEnabled(nextEnabled);
    if (result && !result.ok) {
      input.checked = props.youtubePoTokenProviderEnabled;
      poTokenToggleError.value = result.error || "切换 PO Token provider 失败";
      return;
    }
    await toolDialogsRef.value?.refreshPoTokenRuntimeIfOpen();
  } catch (error) {
    input.checked = props.youtubePoTokenProviderEnabled;
    poTokenToggleError.value = error instanceof Error ? error.message : String(error);
  } finally {
    poTokenToggleLoading.value = false;
  }
}

async function openPoTokenRuntimeDialog() {
  await toolDialogsRef.value?.openPoTokenRuntimeDialog();
}

function openFfmpegDialog() {
  toolDialogsRef.value?.openFfmpegDialog();
}

function openDenoDialog() {
  toolDialogsRef.value?.openDenoDialog();
}

const proxyCdnDialogsRef = ref<InstanceType<typeof SettingsProxyCdnDialogs> | null>(null);

async function openProxyDialog(mode: ProxyMode = props.proxyMode) {
  await proxyCdnDialogsRef.value?.openProxyDialog(mode);
}

function closeProxyDialog() {
  proxyCdnDialogsRef.value?.closeProxyDialog();
}

function handleProxyModeSelect(value: ProxyMode) {
  if (value === "https" || value === "socket") {
    void openProxyDialog(value);
    return;
  }
  props.onUpdateProxyMode(value);
  closeProxyDialog();
}

const activeBiliCdnSummary = computed(() => {
  if (props.biliCdnMode === "commercial") {
    const matched = biliCommercialCdnOptions.find((item) => item.value === props.biliCommercialCdnHost);
    return matched ? matched.label : props.biliCommercialCdnHost;
  }
  if (props.biliCdnMode === "custom") {
    return props.biliCustomCdnHost.trim();
  }
  return "";
});

async function openCdnDialog(mode: "commercial" | "custom") {
  await proxyCdnDialogsRef.value?.openCdnDialog(mode);
}

function closeCdnDialog() {
  proxyCdnDialogsRef.value?.closeCdnDialog();
}

function handleBiliCdnModeSelect(value: BiliCdnMode) {
  if (value === "commercial" || value === "custom") {
    void openCdnDialog(value);
    return;
  }
  props.onUpdateBiliCdnMode("default");
  closeCdnDialog();
}


/**
 * 判断 B 站命名片段是否处于勾选状态。
 */
function biliNamingSegmentChecked(key: typeof namingSegmentOptions[number]["key"]) {
  if (key === "outerFolder") return props.biliNamingOuterFolder;
  if (key === "subFolder") return props.biliNamingSubFolder;
  return props.biliNamingFileName;
}

/**
 * 判断 YouTube 命名片段是否处于勾选状态。
 */
function youtubeNamingSegmentChecked(key: typeof namingSegmentOptions[number]["key"]) {
  if (key === "outerFolder") return props.youtubeNamingOuterFolder;
  if (key === "subFolder") return props.youtubeNamingSubFolder;
  return props.youtubeNamingFileName;
}

/**
 * 设置Bilibili命名片段启用状态。
 */
function setBiliNamingSegmentEnabled(
  key: typeof namingSegmentOptions[number]["key"],
  enabled: boolean,
  openDialogIfEmpty = true
) {
  if (enabled && openDialogIfEmpty && biliNamingSegmentSavedModeCount(key) === 0) {
    void openNamingDialog("B站", key);
    return;
  }
  if (key === "outerFolder") {
    props.onUpdateBiliNamingOuterFolder(enabled);
    return;
  }
  if (key === "subFolder") {
    props.onUpdateBiliNamingSubFolder(enabled);
    return;
  }
  props.onUpdateBiliNamingFileName(enabled);
}

/**
 * 设置YouTube命名片段启用状态。
 */
function setYoutubeNamingSegmentEnabled(
  key: typeof namingSegmentOptions[number]["key"],
  enabled: boolean,
  openDialogIfEmpty = true
) {
  if (enabled && openDialogIfEmpty && youtubeNamingSegmentSavedModeCount(key) === 0) {
    void openNamingDialog("YouTube", key);
    return;
  }
  if (key === "outerFolder") {
    props.onUpdateYoutubeNamingOuterFolder(enabled);
    return;
  }
  if (key === "subFolder") {
    props.onUpdateYoutubeNamingSubFolder(enabled);
    return;
  }
  props.onUpdateYoutubeNamingFileName(enabled);
}

/**
 * 处理Bilibili命名片段click。
 */
function handleBiliNamingSegmentClick(key: typeof namingSegmentOptions[number]["key"]) {
  void openNamingDialog("B站", key);
}

/**
 * 处理YouTube命名片段click。
 */
function handleYoutubeNamingSegmentClick(key: typeof namingSegmentOptions[number]["key"]) {
  void openNamingDialog("YouTube", key);
}

/**
 * 返回命名片段键对应的展示文案。
 */
function namingSegmentLabel(key: typeof namingSegmentOptions[number]["key"]) {
  if (key === "outerFolder") return "最外层文件夹";
  if (key === "subFolder") return "子文件夹";
  return "文件名";
}

/**
 * 统计 B 站命名片段当前已保存的模式数量。
 */
function biliNamingSegmentSavedModeCount(key: typeof namingSegmentOptions[number]["key"]) {
  const single = normalizeBiliNamingTokens(props.downloadNamingTemplates.bili[key].single, key, "single");
  const collection = normalizeBiliNamingTokens(props.downloadNamingTemplates.bili[key].collection, key, "collection");
  let count = 0;
  if (single.length > 0) count += 1;
  if (collection.length > 0) count += 1;
  return count;
}

/**
 * 统计 YouTube 命名片段当前已保存的模式数量。
 */
function youtubeNamingSegmentSavedModeCount(key: typeof namingSegmentOptions[number]["key"]) {
  const single = normalizeYoutubeNamingTokens(props.downloadNamingTemplates.youtube[key].single);
  const collection = normalizeYoutubeNamingTokens(props.downloadNamingTemplates.youtube[key].collection);
  let count = 0;
  if (single.length > 0) count += 1;
  if (collection.length > 0) count += 1;
  return count;
}

async function openNamingDialog(platform: "B站" | "YouTube", key: typeof namingSegmentOptions[number]["key"]) {
  await namingDialogRef.value?.openNamingDialog(platform, key);
}
</script>

<template>
  <section class="page-grid settings-page">
    <div class="settings-content">
      <template v-if="props.pageMode === 'settings'">
        <div class="settings-download-list">
          <p class="section-label">通用设置</p>

          <div class="settings-download-row settings-theme-row">
            <div class="settings-download-meta">
              <span class="settings-download-icon settings-download-icon-static" aria-hidden="true">
                <img :src="themeSettingsLogo" alt="" class="settings-download-icon-image" />
              </span>
              <div class="settings-download-copy">
                <div class="settings-theme-head">
                  <span class="settings-path-label">主题设置</span>
                  <span class="settings-theme-head-description">
                    切换自己喜欢主题、总共40种主题、可以自定义背景图片
                  </span>
                </div>
              </div>
            </div>
            <div class="settings-download-controls">
              <div class="settings-defaults-card settings-theme-card">
                <div class="settings-segment-list settings-theme-segment-list">
                  <div class="settings-segment-row settings-theme-actions-row">
                    <CenteredSelect
                        class="settings-centered-select settings-defaults-select settings-theme-select"
                        :model-value="themeBackground === 'current' ? 'system' : themeBackground"
                        :options="themeBackgroundOptions"
                        @update:model-value="handleThemeBackgroundChange($event as ThemeBackgroundMode)"
                    />
                    <button class="ghost-btn settings-theme-image-trigger" type="button" @click="openThemeImageDialog">
                      自定义背景图片
                    </button>
                  </div>
                  <div v-if="hasCustomThemeBackground()" class="settings-segment-row settings-theme-image-row">
                    <span class="settings-theme-image-summary active">
                      {{ currentThemeBackgroundImageSummary() }}
                    </span>
                  </div>
                </div>
              </div>
            </div>
          </div>

          <div class="settings-download-row">
            <div class="settings-download-meta">
              <span class="settings-download-icon settings-download-icon-static" aria-hidden="true">
                <img :src="oneClickDownloadLogo" alt="" class="settings-download-icon-image" />
              </span>
              <div class="settings-download-copy">
                <div class="settings-defaults-head">
                  <div class="settings-defaults-title">
                    <span>一键下载</span>
                    <span class="settings-inline-head-description">
                      开启一键下载、下载视频无需每次选好下载选项才能下载
                    </span>
                  </div>
                </div>
              </div>
            </div>
            <div class="settings-download-controls">
              <div class="settings-defaults-card">
                <div class="settings-segment-list">
                  <div class="settings-segment-row">
                    <div class="settings-preset-picker" role="group" aria-label="一键下载">
                      <label
                          class="settings-preset-option"
                          :class="{ active: props.defaultParameterPresetEnabled }"
                      >
                        <input
                            class="settings-preset-check"
                            type="checkbox"
                            :checked="props.defaultParameterPresetEnabled"
                            @change="onDefaultParameterPresetChange"
                        />
                        <span
                            class="settings-preset-copy"
                            title="点击配置 B站一键下载 参数"
                            @click.prevent="onDefaultParameterPresetLabelClick"
                        >
                          <strong>B站一键下载</strong>
                        </span>
                      </label>
                      <label
                          class="settings-preset-option"
                          :class="{ active: props.isolatedParameterPresetEnabled }"
                      >
                        <input
                            class="settings-preset-check"
                            type="checkbox"
                            :checked="props.isolatedParameterPresetEnabled"
                            @change="onIsolatedParameterPresetChange"
                        />
                        <span
                            class="settings-preset-copy"
                            title="点击配置 YouTube一键下载 参数"
                            @click.prevent="onIsolatedParameterPresetLabelClick"
                        >
                          <strong>YouTube一键下载</strong>
                        </span>
                      </label>
                    </div>
                  </div>
                </div>
              </div>
            </div>
          </div>

          <div class="settings-download-row">
            <div class="settings-download-meta">
              <span class="settings-download-icon settings-download-icon-static" aria-hidden="true">
                <img :src="bilibiliAnalysisLogo" alt="" class="settings-download-icon-image" />
              </span>
              <div class="settings-download-copy">
                <div class="settings-defaults-head">
                  <div class="settings-defaults-title">
                    <span>B站解析</span>
                    <span class="settings-inline-head-description">
                      支持两种解析和下载方式、有双重保障、提高下载成功率
                    </span>
                  </div>
                </div>
              </div>
            </div>
            <div class="settings-download-controls">
              <div class="settings-defaults-card">
                <div class="settings-segment-list">
                  <div class="settings-segment-row">
                    <div class="settings-segmented" role="tablist" aria-label="B站解析">
                      <button
                          v-for="option in biliParseModeOptions"
                          :key="option.value"
                          class="settings-segmented-option"
                          :class="{ active: biliParseMode === option.value }"
                          type="button"
                          role="tab"
                          :aria-selected="biliParseMode === option.value"
                          @click="onUpdateBiliParseMode(option.value)"
                      >
                        {{ option.label }}
                      </button>
                    </div>
                  </div>
                </div>
              </div>
            </div>
          </div>

          <div class="settings-download-row settings-download-row-wide">
            <div class="settings-download-meta">
              <span class="settings-download-icon settings-download-icon-static" aria-hidden="true">
                <img :src="outputDirectoryLogo" alt="" class="settings-download-icon-image" />
              </span>
              <div class="settings-download-copy">
                <span class="settings-path-label">输出目录</span>
              </div>
            </div>
            <div class="settings-download-controls">
              <div class="settings-path-actions">
                <div class="settings-path-control">
                  <input
                      :value="displayedOutputDir"
                      class="settings-path-input"
                      readonly
                      spellcheck="false"
                      title="输出目录仅支持通过“更改目录”按钮修改"
                  />
                  <button
                      class="settings-path-button"
                      type="button"
                      title="选择下载目录"
                      aria-label="选择下载目录"
                      @click="onPickOutputDir"
                  >
                    <svg viewBox="0 0 24 24" aria-hidden="true">
                      <path d="M3 7.5A2.5 2.5 0 0 1 5.5 5H10l1.7 2H18.5A2.5 2.5 0 0 1 21 9.5v7A2.5 2.5 0 0 1 18.5 19h-13A2.5 2.5 0 0 1 3 16.5v-9z" />
                      <path d="M8 13h8" />
                    </svg>
                  </button>
                </div>
                <button class="ghost-btn settings-default-dir-btn" type="button" @click="onUseDefaultOutputDir">
                  使用系统默认目录
                </button>
              </div>
            </div>
          </div>

          <p class="section-label">网络设置</p>

          <div class="settings-download-row settings-download-row-wide">
            <div class="settings-download-meta">
              <span class="settings-download-icon settings-download-icon-static" aria-hidden="true">
                <img :src="proxySettingsLogo" alt="" class="settings-download-icon-image" />
              </span>
              <div class="settings-download-copy">
                <div class="settings-theme-head">
                  <span class="settings-path-label">代理设置</span>
                  <span class="settings-theme-head-description">YouTube下载需要设置下代理</span>
                </div>
              </div>
            </div>
            <div class="settings-download-controls">
              <div class="settings-defaults-card">
                <div class="settings-proxy-mode-group" role="radiogroup" aria-label="代理选项">
                  <button
                      class="settings-proxy-mode-option"
                      :class="{ active: proxyMode === 'none' }"
                      type="button"
                      role="radio"
                      :aria-checked="proxyMode === 'none'"
                      @click="handleProxyModeSelect('none')"
                  >
                    <span class="settings-proxy-mode-dot"></span>
                    <span>不设置代理</span>
                  </button>
                  <button
                      class="settings-proxy-mode-option"
                      :class="{ active: proxyMode === 'system' }"
                      type="button"
                      role="radio"
                      :aria-checked="proxyMode === 'system'"
                      @click="handleProxyModeSelect('system')"
                  >
                    <span class="settings-proxy-mode-dot"></span>
                    <span>系统代理</span>
                  </button>
                  <button
                      class="settings-proxy-mode-option"
                      :class="{ active: proxyMode === 'https' }"
                      type="button"
                      role="radio"
                      :aria-checked="proxyMode === 'https'"
                      @click="handleProxyModeSelect('https')"
                  >
                    <span class="settings-proxy-mode-dot"></span>
                    <span>Https代理</span>
                  </button>
                  <button
                      class="settings-proxy-mode-option"
                      :class="{ active: proxyMode === 'socket' }"
                      type="button"
                      role="radio"
                      :aria-checked="proxyMode === 'socket'"
                      @click="handleProxyModeSelect('socket')"
                  >
                    <span class="settings-proxy-mode-dot"></span>
                    <span>socket代理</span>
                  </button>
                </div>
              </div>
            </div>
          </div>

          <div class="settings-download-row settings-download-row-wide">
            <div class="settings-download-meta">
              <span class="settings-download-icon settings-download-icon-static" aria-hidden="true">
                <svg viewBox="0 0 24 24" class="settings-download-icon-svg" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round">
                  <circle cx="12" cy="12" r="9"></circle>
                  <path d="M3.6 9h16.8"></path>
                  <path d="M3.6 15h16.8"></path>
                  <path d="M12 3a13.5 13.5 0 0 1 0 18"></path>
                  <path d="M12 3a13.5 13.5 0 0 0 0 18"></path>
                </svg>
              </span>
              <div class="settings-download-copy">
                <div class="settings-theme-head">
                  <span class="settings-path-label">CDN设置</span>
                  <span class="settings-theme-head-description">设置B站CDN，提高下载速度</span>
                  <span v-if="activeBiliCdnSummary" class="settings-cdn-active-pill" :title="activeBiliCdnSummary">
                    当前：{{ activeBiliCdnSummary }}
                  </span>
                </div>
              </div>
            </div>
            <div class="settings-download-controls">
              <div class="settings-defaults-card">
                <div class="settings-proxy-mode-group" role="radiogroup" aria-label="B站CDN选项">
                  <button
                      class="settings-proxy-mode-option"
                      :class="{ active: biliCdnMode === 'default' }"
                      type="button"
                      role="radio"
                      :aria-checked="biliCdnMode === 'default'"
                      @click="handleBiliCdnModeSelect('default')"
                  >
                    <span class="settings-proxy-mode-dot"></span>
                    <span>官方默认CDN</span>
                  </button>
                  <button
                      class="settings-proxy-mode-option"
                      :class="{ active: biliCdnMode === 'commercial' }"
                      type="button"
                      role="radio"
                      :aria-checked="biliCdnMode === 'commercial'"
                      @click="handleBiliCdnModeSelect('commercial')"
                  >
                    <span class="settings-proxy-mode-dot"></span>
                    <span>优质商业 CDN</span>
                  </button>
                  <button
                      class="settings-proxy-mode-option"
                      :class="{ active: biliCdnMode === 'custom' }"
                      type="button"
                      role="radio"
                      :aria-checked="biliCdnMode === 'custom'"
                      @click="handleBiliCdnModeSelect('custom')"
                  >
                    <span class="settings-proxy-mode-dot"></span>
                    <span>自定义 CDN</span>
                  </button>
                </div>
              </div>
            </div>
          </div>

          <SettingsToolsAndNamingSection
              :yt-dlp-selected-channel="ytDlpSelectedChannel"
              :yt-dlp-stable-update="ytDlpStableUpdate"
              :yt-dlp-nightly-update="ytDlpNightlyUpdate"
              :yt-dlp-update-count="ytDlpUpdateCount"
              :tool-updates="toolUpdates"
              :deno-tool-update-state="denoToolUpdateState"
              :youtube-po-token-provider-enabled="youtubePoTokenProviderEnabled"
              :po-token-toggle-loading="poTokenToggleLoading"
              :po-token-toggle-error="poTokenToggleError"
              :yt-dlp-plugin-runtime-loading="ytDlpPluginRuntimeLoading"
              :selected-yt-dlp-update-state="selectedYtDlpUpdateState"
              :has-tool-update-badge="hasToolUpdateBadge"
              :bili-naming-segment-checked="biliNamingSegmentChecked"
              :bili-naming-segment-saved-mode-count="biliNamingSegmentSavedModeCount"
              :youtube-naming-segment-checked="youtubeNamingSegmentChecked"
              :youtube-naming-segment-saved-mode-count="youtubeNamingSegmentSavedModeCount"
              :on-yt-dlp-channel-change="handleYtDlpChannelChange"
              :on-open-yt-dlp-channel-dialog="openYtDlpChannelDialog"
              :on-open-ffmpeg-dialog="openFfmpegDialog"
              :on-open-deno-dialog="openDenoDialog"
              :on-toggle-youtube-po-token-provider="handleToggleYoutubePoTokenProvider"
              :on-open-po-token-runtime-dialog="openPoTokenRuntimeDialog"
              :on-bili-naming-segment-click="handleBiliNamingSegmentClick"
              :on-youtube-naming-segment-click="handleYoutubeNamingSegmentClick"
          />

        </div>
      </template>

      <SettingsAccountPanel :visible="props.pageMode !== 'settings'" />
    </div>

    <SettingsOneClickPresetDialogs ref="oneClickPresetDialogsRef" />
    <SettingsToolDialogs ref="toolDialogsRef" />
    <SettingsNamingDialog ref="namingDialogRef" />
    <SettingsProxyCdnDialogs ref="proxyCdnDialogsRef" />
    <SettingsThemeDialogs ref="themeDialogsRef" />
  </section>
</template>

<style src="./SettingsPage.css"></style>
