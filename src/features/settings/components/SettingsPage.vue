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
import cloudflareRouteLogo from "../../../assets/route/cloudflare.ico";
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

const settingsScrollRef = ref<HTMLElement | null>(null);
const activeSettingsNav = ref<"general" | "network" | "tools" | "naming" | "about">("general");
const settingsNavSections = [
  { id: "general", label: "通用设置" },
  { id: "network", label: "网络设置" },
  { id: "tools", label: "工具设置" },
  { id: "naming", label: "命名设置" },
  { id: "about", label: "关于软件" }
] as const;

let scrollSpyLockUntil = 0;
let attachedScrollContainer: HTMLElement | null = null;

function getSettingsScrollContainer(): HTMLElement | null {
  return (settingsScrollRef.value?.closest(".content-shell") as HTMLElement | null) ?? null;
}

function updateActiveSettingsNavOnScroll() {
  if (Date.now() < scrollSpyLockUntil) return;
  const container = attachedScrollContainer ?? getSettingsScrollContainer();
  if (!container) return;
  if (container.scrollTop < 24) {
    activeSettingsNav.value = "general";
    return;
  }
  const atBottom = container.scrollTop + container.clientHeight >= container.scrollHeight - 16;
  if (atBottom) {
    activeSettingsNav.value = "about";
    return;
  }
  const containerTop = container.getBoundingClientRect().top;
  const stickyNav = settingsScrollRef.value?.querySelector(".stg-sticky-nav-wrap") as HTMLElement | null;
  const offsetLine = containerTop + (stickyNav ? stickyNav.getBoundingClientRect().height + 28 : 84);
  let matched: (typeof settingsNavSections)[number]["id"] = "general";
  for (const item of settingsNavSections) {
    const el = document.getElementById(`settings-group-${item.id}`);
    if (!el) continue;
    if (el.getBoundingClientRect().top <= offsetLine) {
      matched = item.id;
    }
  }
  activeSettingsNav.value = matched;
}

function scrollToSettingsGroup(id: (typeof settingsNavSections)[number]["id"]) {
  activeSettingsNav.value = id;
  scrollSpyLockUntil = Date.now() + 560;
  const target = document.getElementById(`settings-group-${id}`);
  const container = getSettingsScrollContainer();
  if (!target || !container) return;
  const stickyNav = settingsScrollRef.value?.querySelector(".stg-sticky-nav-wrap") as HTMLElement | null;
  const navHeight = stickyNav ? stickyNav.getBoundingClientRect().height + 10 : 60;
  const containerTop = container.getBoundingClientRect().top;
  const targetTop = target.getBoundingClientRect().top;
  const nextScrollTop = Math.max(0, container.scrollTop + (targetTop - containerTop) - navHeight - 12);
  container.scrollTo({ top: nextScrollTop, behavior: "smooth" });
}

onMounted(() => {
  attachedScrollContainer = getSettingsScrollContainer();
  attachedScrollContainer?.addEventListener("scroll", updateActiveSettingsNavOnScroll, { passive: true });
  updateActiveSettingsNavOnScroll();
});

onBeforeUnmount(() => {
  attachedScrollContainer?.removeEventListener("scroll", updateActiveSettingsNavOnScroll);
  attachedScrollContainer = null;
});
</script>

<template>
  <section class="page-grid settings-page">
    <div ref="settingsScrollRef" class="settings-content stg-scroll-container">
      <template v-if="props.pageMode === 'settings'">
        <!-- 吸顶悬浮磨砂胶囊导航岛 -->
        <div class="stg-sticky-nav-wrap">
          <nav class="stg-sticky-nav" aria-label="设置分组导航">
            <button
              v-for="item in settingsNavSections"
              :key="item.id"
              type="button"
              :class="['stg-nav-pill', { active: activeSettingsNav === item.id }]"
              @click="scrollToSettingsGroup(item.id)"
            >
              {{ item.label }}
            </button>
          </nav>
        </div>

        <div class="stg-groups-stack">
          <!-- 分组 1：通用设置 -->
          <section id="settings-group-general" class="stg-group">
            <h2 class="stg-group-title">
              <span class="stg-group-bar" aria-hidden="true"></span>
              <span>通用设置</span>
            </h2>

            <div class="stg-card">
              <!-- 主题设置 -->
              <div class="stg-row">
                <div class="stg-row-left">
                  <span class="stg-icon-box tone-violet" aria-hidden="true">
                    <img :src="themeSettingsLogo" alt="" class="stg-icon-img" />
                  </span>
                  <div class="stg-row-copy">
                    <span class="stg-row-title">主题设置</span>
                    <span class="stg-row-desc">
                      切换喜爱的界面主题，内置 40 套配色并支持自定义背景图片
                    </span>
                    <span v-if="hasCustomThemeBackground()" class="stg-sub-badge">
                      已选背景：{{ currentThemeBackgroundImageSummary() }}
                    </span>
                  </div>
                </div>
                <div class="stg-row-right">
                  <CenteredSelect
                    class="settings-centered-select settings-defaults-select stg-select"
                    :model-value="themeBackground === 'current' ? 'system' : themeBackground"
                    :options="themeBackgroundOptions"
                    @update:model-value="handleThemeBackgroundChange($event as ThemeBackgroundMode)"
                  />
                  <button class="stg-btn-secondary" type="button" @click="openThemeImageDialog">
                    <svg viewBox="0 0 18 18" fill="none" stroke="currentColor" stroke-width="1.65" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
                      <rect x="2.5" y="3.5" width="13" height="11" rx="2.2" />
                      <circle cx="6.5" cy="7.2" r="1.2" />
                      <path d="m15.5 11.8-3.4-3.3a1 1 0 0 0-1.4 0L5.5 14" />
                    </svg>
                    <span>自定义背景图片</span>
                  </button>
                </div>
              </div>

              <!-- 一键下载 -->
              <div class="stg-row">
                <div class="stg-row-left">
                  <span class="stg-icon-box tone-blue" aria-hidden="true">
                    <img :src="oneClickDownloadLogo" alt="" class="stg-icon-img" />
                  </span>
                  <div class="stg-row-copy">
                    <span class="stg-row-title">一键下载</span>
                    <span class="stg-row-desc">
                      开启后下载视频无需每次手动选择参数，点击名称可编辑预设
                    </span>
                  </div>
                </div>
                <div class="stg-row-right">
                  <div class="stg-toggle-chips" role="group" aria-label="一键下载">
                    <div :class="['stg-toggle-chip', { active: props.defaultParameterPresetEnabled }]">
                      <label class="stg-chip-check-wrap" title="开关 B 站一键下载">
                        <input
                          class="stg-sr-checkbox"
                          type="checkbox"
                          :checked="props.defaultParameterPresetEnabled"
                          @change="onDefaultParameterPresetChange"
                        />
                        <span class="stg-chip-indicator" aria-hidden="true">
                          <svg v-if="props.defaultParameterPresetEnabled" viewBox="0 0 12 12" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round">
                            <path d="m2.4 6.2 2.4 2.4 4.8-4.8" />
                          </svg>
                        </span>
                      </label>
                      <button
                        type="button"
                        class="stg-chip-label-btn"
                        title="点击配置 B 站一键下载参数"
                        @click="onDefaultParameterPresetLabelClick"
                      >
                        B 站一键下载
                      </button>
                      <button
                        type="button"
                        class="stg-chip-preset-btn"
                        title="编辑 B 站一键下载预设"
                        aria-label="编辑 B 站一键下载预设"
                        @click="onDefaultParameterPresetLabelClick"
                      >
                        <svg viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.55" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
                          <circle cx="8" cy="8" r="2.2" />
                          <path d="M8 2.2v1.4M8 12.4v1.4M2.2 8h1.4M12.4 8h1.4M3.9 3.9l1 1M11.1 11.1l1 1M12.1 3.9l-1 1M4.9 11.1l-1 1" />
                        </svg>
                      </button>
                    </div>

                    <div :class="['stg-toggle-chip', { active: props.isolatedParameterPresetEnabled }]">
                      <label class="stg-chip-check-wrap" title="开关 YouTube 一键下载">
                        <input
                          class="stg-sr-checkbox"
                          type="checkbox"
                          :checked="props.isolatedParameterPresetEnabled"
                          @change="onIsolatedParameterPresetChange"
                        />
                        <span class="stg-chip-indicator" aria-hidden="true">
                          <svg v-if="props.isolatedParameterPresetEnabled" viewBox="0 0 12 12" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round">
                            <path d="m2.4 6.2 2.4 2.4 4.8-4.8" />
                          </svg>
                        </span>
                      </label>
                      <button
                        type="button"
                        class="stg-chip-label-btn"
                        title="点击配置 YouTube 一键下载参数"
                        @click="onIsolatedParameterPresetLabelClick"
                      >
                        YouTube 一键下载
                      </button>
                      <button
                        type="button"
                        class="stg-chip-preset-btn"
                        title="编辑 YouTube 一键下载预设"
                        aria-label="编辑 YouTube 一键下载预设"
                        @click="onIsolatedParameterPresetLabelClick"
                      >
                        <svg viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.55" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
                          <circle cx="8" cy="8" r="2.2" />
                          <path d="M8 2.2v1.4M8 12.4v1.4M2.2 8h1.4M12.4 8h1.4M3.9 3.9l1 1M11.1 11.1l1 1M12.1 3.9l-1 1M4.9 11.1l-1 1" />
                        </svg>
                      </button>
                    </div>
                  </div>
                </div>
              </div>

              <!-- B 站解析 -->
              <div class="stg-row">
                <div class="stg-row-left">
                  <span class="stg-icon-box tone-bili" aria-hidden="true">
                    <img :src="bilibiliAnalysisLogo" alt="" class="stg-icon-img" />
                  </span>
                  <div class="stg-row-copy">
                    <span class="stg-row-title">B 站解析</span>
                    <span class="stg-row-desc">
                      支持两种解析和下载方式，双重保障提升下载成功率
                    </span>
                  </div>
                </div>
                <div class="stg-row-right">
                  <div class="stg-segmented" role="tablist" aria-label="B 站解析">
                    <button
                      v-for="option in biliParseModeOptions"
                      :key="option.value"
                      :class="['stg-seg-item', { active: biliParseMode === option.value }]"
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

              <!-- 输出目录 -->
              <div class="stg-row">
                <div class="stg-row-left">
                  <span class="stg-icon-box tone-amber" aria-hidden="true">
                    <svg viewBox="0 0 24 24" class="stg-icon-svg" fill="none" stroke="currentColor" stroke-width="1.85" stroke-linecap="round" stroke-linejoin="round">
                      <path d="M3.5 6.8A2.2 2.2 0 0 1 5.7 4.6h4.1l1.9 2.2h6.6a2.2 2.2 0 0 1 2.2 2.2v8.2a2.2 2.2 0 0 1-2.2 2.2H5.7a2.2 2.2 0 0 1-2.2-2.2V6.8Z" />
                    </svg>
                  </span>
                  <div class="stg-row-copy">
                    <span class="stg-row-title">输出目录</span>
                    <span class="stg-row-desc">下载完成的视频与音频默认保存位置</span>
                  </div>
                </div>
                <div class="stg-row-right stg-path-right">
                  <div class="stg-path-bar" :title="displayedOutputDir">
                    <input
                      :value="displayedOutputDir"
                      class="stg-path-input"
                      readonly
                      spellcheck="false"
                    />
                    <button
                      class="stg-path-pick-btn"
                      type="button"
                      title="选择输出目录"
                      aria-label="选择输出目录"
                      @click="onPickOutputDir"
                    >
                      <svg viewBox="0 0 20 20" fill="none" stroke="currentColor" stroke-width="1.65" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
                        <path d="M2.8 5.5A1.7 1.7 0 0 1 4.5 3.8h3.4l1.5 1.8h6.1a1.7 1.7 0 0 1 1.7 1.7v7.2a1.7 1.7 0 0 1-1.7 1.7h-11a1.7 1.7 0 0 1-1.7-1.7v-9Z" />
                      </svg>
                    </button>
                  </div>
                  <button class="stg-btn-secondary" type="button" @click="onUseDefaultOutputDir">
                    恢复默认目录
                  </button>
                </div>
              </div>
            </div>
          </section>

          <!-- 分组 2：网络设置 -->
          <section id="settings-group-network" class="stg-group">
            <h2 class="stg-group-title">
              <span class="stg-group-bar" aria-hidden="true"></span>
              <span>网络设置</span>
            </h2>

            <div class="stg-card">
              <!-- 代理设置 -->
              <div class="stg-row">
                <div class="stg-row-left">
                  <span class="stg-icon-box tone-cyan" aria-hidden="true">
                    <svg viewBox="0 0 24 24" class="stg-icon-svg" fill="none" stroke="currentColor" stroke-width="1.85" stroke-linecap="round" stroke-linejoin="round">
                      <circle cx="5.5" cy="12" r="2.3" />
                      <circle cx="18.5" cy="7" r="2.3" />
                      <circle cx="18.5" cy="17" r="2.3" />
                      <path d="M7.8 11.2 16.2 7.8M7.8 12.8l8.4 3.4" />
                    </svg>
                  </span>
                  <div class="stg-row-copy">
                    <span class="stg-row-title">代理设置</span>
                    <span class="stg-row-desc">访问或下载 YouTube 视频时建议配置网络代理</span>
                  </div>
                </div>
                <div class="stg-row-right">
                  <div class="stg-segmented" role="radiogroup" aria-label="代理选项">
                    <button
                      :class="['stg-seg-item', { active: proxyMode === 'none' }]"
                      type="button"
                      role="radio"
                      :aria-checked="proxyMode === 'none'"
                      @click="handleProxyModeSelect('none')"
                    >
                      不设置代理
                    </button>
                    <button
                      :class="['stg-seg-item', { active: proxyMode === 'system' }]"
                      type="button"
                      role="radio"
                      :aria-checked="proxyMode === 'system'"
                      @click="handleProxyModeSelect('system')"
                    >
                      系统代理
                    </button>
                    <button
                      :class="['stg-seg-item', { active: proxyMode === 'https' }]"
                      type="button"
                      role="radio"
                      :aria-checked="proxyMode === 'https'"
                      @click="handleProxyModeSelect('https')"
                    >
                      HTTPS 代理
                    </button>
                    <button
                      :class="['stg-seg-item', { active: proxyMode === 'socket' }]"
                      type="button"
                      role="radio"
                      :aria-checked="proxyMode === 'socket'"
                      @click="handleProxyModeSelect('socket')"
                    >
                      SOCKS 代理
                    </button>
                  </div>
                </div>
              </div>

              <!-- CDN 设置 -->
              <div class="stg-row">
                <div class="stg-row-left">
                  <span class="stg-icon-box tone-sky" aria-hidden="true">
                    <svg viewBox="0 0 24 24" class="stg-icon-svg" fill="none" stroke="currentColor" stroke-width="1.85" stroke-linecap="round" stroke-linejoin="round">
                      <path d="M6.8 16.5H6a4 4 0 0 1-.6-7.95A5.5 5.5 0 0 1 16.1 7.2a3.8 3.8 0 0 1 1.6 7.25" />
                      <path d="M13 11.2 9.8 15.8h3.1l-.9 4.2 3.4-4.8h-3.1l.7-4Z" />
                    </svg>
                  </span>
                  <div class="stg-row-copy">
                    <span class="stg-row-title">CDN 设置</span>
                    <span class="stg-row-desc">切换 B 站下载加速节点，提升拉流与直连速度</span>
                  </div>
                </div>
                <div class="stg-row-right">
                  <div class="stg-segmented" role="radiogroup" aria-label="B 站 CDN 选项">
                    <button
                      :class="['stg-seg-item', { active: biliCdnMode === 'default' }]"
                      type="button"
                      role="radio"
                      :aria-checked="biliCdnMode === 'default'"
                      @click="handleBiliCdnModeSelect('default')"
                    >
                      官方默认 CDN
                    </button>
                    <button
                      :class="['stg-seg-item', { active: biliCdnMode === 'commercial' }]"
                      type="button"
                      role="radio"
                      :aria-checked="biliCdnMode === 'commercial'"
                      @click="handleBiliCdnModeSelect('commercial')"
                    >
                      优质商业 CDN
                    </button>
                    <button
                      :class="['stg-seg-item', { active: biliCdnMode === 'custom' }]"
                      type="button"
                      role="radio"
                      :aria-checked="biliCdnMode === 'custom'"
                      @click="handleBiliCdnModeSelect('custom')"
                    >
                      自定义 CDN
                    </button>
                  </div>
                </div>
              </div>
            </div>
          </section>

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
