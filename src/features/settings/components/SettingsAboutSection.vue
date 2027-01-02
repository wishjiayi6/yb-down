<script setup lang="ts">
import { computed, onBeforeUnmount, onMounted, ref } from "vue";
import { getVersion } from "@tauri-apps/api/app";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";
import {
  cancelAppUpdateDownload,
  checkAppUpdate,
  downloadAndInstallAppUpdate,
  openExternalUrl,
  type AppUpdateInfo,
  type AppUpdateProgressEvent,
} from "../../../shared/tauri/tools";
import projectLogo from "../../../assets/project-logo.png";

const appVersion = ref("0.1.0");
const disclaimerDialogOpen = ref(false);
const checkingUpdate = ref(false);
const updateDialogOpen = ref(false);
const updateMessage = ref("");
const updateInfo = ref<AppUpdateInfo | null>(null);
const hasAppUpdate = computed(() => Boolean(updateInfo.value?.updateAvailable));

function notifyAppUpdateAvailability(available: boolean) {
  window.dispatchEvent(
    new CustomEvent("yb-down:app-update-available", { detail: { available } }),
  );
}
const updatingApp = ref(false);
const cancellingAppUpdate = ref(false);
const updateProgress = ref<AppUpdateProgressEvent | null>(null);
const updateError = ref("");
let unlistenAppUpdateProgress: UnlistenFn | null = null;

interface DisclaimerSegment {
  text: string;
  strong?: boolean;
}

interface DisclaimerItem {
  id: "local" | "scope" | "copyright" | "usage" | "liability";
  title: string;
  segments: DisclaimerSegment[];
}

const disclaimers: DisclaimerItem[] = [
  {
    id: "local",
    title: "本地解析",
    segments: [
      { text: "本软件" },
      { text: "仅在本地完成", strong: true },
      { text: "视频解析与下载，" },
      { text: "不会向任何第三方服务器上传、转发或存储", strong: true },
      { text: "用户的下载内容。" },
    ],
  },
  {
    id: "scope",
    title: "解析范围",
    segments: [
      { text: "本软件解析的内容来源于 Bilibili、YouTube 等" },
      { text: "公开平台", strong: true },
      { text: "，" },
      { text: "不对原始音视频进行二次编码", strong: true },
      { text: "，仅在必要时执行格式转换或音视频流合并。" },
    ],
  },
  {
    id: "copyright",
    title: "版权归属",
    segments: [
      { text: "解析得到的所有内容均由原平台的 UP 主、创作者等公开发布，" },
      { text: "版权完全归属其原作者", strong: true },
      { text: "；内容的合法性与合规性" },
      { text: "由内容提供者自行承担", strong: true },
      { text: "。" },
    ],
  },
  {
    id: "usage",
    title: "使用范围",
    segments: [
      { text: "下载内容" },
      { text: "仅供个人学习与交流", strong: true },
      { text: "，未经原作者授权禁止用于商业、转载或其它用途。请在" },
      { text: "下载后 24 小时内删除", strong: true },
      { text: "；如需长期观看，请前往原始平台支持创作者。" },
    ],
  },
  {
    id: "liability",
    title: "责任声明",
    segments: [
      { text: "用户应自行遵守 Bilibili、YouTube 及所在国家/地区的法律法规与平台服务条款；因使用本软件而产生的任何版权纠纷、账号风险或其它法律责任，" },
      { text: "均由使用者自行承担", strong: true },
      { text: "，" },
      { text: "软件作者概不负责", strong: true },
      { text: "。" },
    ],
  },
];

function formatDisclaimerIndex(index: number): string {
  return String(index + 1).padStart(2, "0");
}

function formatByteSize(bytes: number): string {
  if (!Number.isFinite(bytes) || bytes <= 0) return "0 B";
  const units = ["B", "KB", "MB", "GB"];
  let value = bytes;
  let unitIdx = 0;
  while (value >= 1024 && unitIdx < units.length - 1) {
    value /= 1024;
    unitIdx += 1;
  }
  return `${value >= 100 ? value.toFixed(0) : value.toFixed(1)} ${units[unitIdx]}`;
}

const updateProgressPercent = computed(() => {
  const pct = updateProgress.value?.percent ?? 0;
  return Math.max(0, Math.min(100, Math.round(pct)));
});

const updateProgressSizeLabel = computed(() => {
  const progress = updateProgress.value;
  if (!progress || progress.downloadedBytes <= 0) return "";
  if (progress.totalBytes && progress.totalBytes > 0) {
    return `${formatByteSize(progress.downloadedBytes)} / ${formatByteSize(progress.totalBytes)}`;
  }
  return formatByteSize(progress.downloadedBytes);
});

const updateProgressSpeedLabel = computed(() => {
  const speed = updateProgress.value?.speedBytesPerSec ?? 0;
  if (speed <= 0) return "";
  return `${formatByteSize(speed)}/s`;
});

const updateDialogState = computed<"updating" | "available" | "latest" | "error">(() => {
  if (updatingApp.value) return "updating";
  if (!updateInfo.value) return "error";
  return updateInfo.value.updateAvailable ? "available" : "latest";
});

const updateDialogTitle = computed(() => {
  switch (updateDialogState.value) {
    case "updating":
      return "正在下载更新";
    case "available":
      return "发现新版本";
    case "latest":
      return "当前已是最新版本";
    default:
      return "检查更新失败";
  }
});

const updateDialogBadge = computed(() => {
  switch (updateDialogState.value) {
    case "updating":
      return "下载中";
    case "available":
      return "可升级";
    case "latest":
      return "已是最新";
    default:
      return "检查失败";
  }
});

interface ParsedUpdateNoteItem {
  index: string;
  tag?: string;
  tagTone?: "add" | "improve" | "fix" | "other";
  text: string;
}

const parsedUpdateNotes = computed<ParsedUpdateNoteItem[]>(() => {
  const raw = updateInfo.value?.notes?.trim();
  if (!raw) return [];
  const lines = raw
    .split(/\r?\n/)
    .map((line) => line.trim())
    .filter((line) => line.length > 0);

  return lines.map((line, idx) => {
    const cleaned = line.replace(/^(?:\d+[.、)）]\s*|[-*•·]\s+)/, "").trim();
    const prefixMatch = cleaned.match(/^(新增|新功能|支持|优化|改进|提升|修复|解决|调整|移除|重构)[:：]?\s*(.+)$/);
    if (prefixMatch) {
      const tag = prefixMatch[1];
      const text = prefixMatch[2].trim();
      let tagTone: ParsedUpdateNoteItem["tagTone"] = "other";
      if (tag === "新增" || tag === "新功能" || tag === "支持") tagTone = "add";
      else if (tag === "优化" || tag === "改进" || tag === "提升") tagTone = "improve";
      else if (tag === "修复" || tag === "解决") tagTone = "fix";
      return {
        index: String(idx + 1).padStart(2, "0"),
        tag,
        tagTone,
        text: text || cleaned,
      };
    }
    return {
      index: String(idx + 1).padStart(2, "0"),
      text: cleaned || line,
    };
  });
});

const updateFooterHint = computed(() => {
  if (updatingApp.value) return "下载完成后将自动启动安装程序";
  if (updateInfo.value?.updateAvailable) {
    return updateInfo.value.directInstaller ? "支持软件内自动下载并安装" : "将前往发布页手动下载";
  }
  if (updateInfo.value) return `当前版本 v${updateInfo.value.currentVersion || appVersion.value}`;
  return "请检查网络连接后重试";
});

function closeUpdateDialog() {
  if (updatingApp.value) return;
  updateDialogOpen.value = false;
}

function handleGlobalKeydown(event: KeyboardEvent) {
  if (event.key !== "Escape") return;
  if (disclaimerDialogOpen.value) {
    disclaimerDialogOpen.value = false;
    return;
  }
  if (updateDialogOpen.value && !updatingApp.value) {
    closeUpdateDialog();
  }
}

onMounted(async () => {
  window.addEventListener("keydown", handleGlobalKeydown);
  try {
    unlistenAppUpdateProgress = await listen<AppUpdateProgressEvent>(
      "app-update-progress",
      (event) => {
        updateProgress.value = event.payload;
      },
    );
  } catch {
    // 非 Tauri 环境忽略事件监听
  }
  try {
    const version = await getVersion();
    if (version?.trim()) {
      appVersion.value = version.trim();
    }
  } catch {
    // 非 Tauri 环境回退默认版本号
  }
  // 启动时静默检查一次软件更新，有新版本时在「检查更新」按钮显示红点角标
  void checkAppUpdateSilently();
});

async function checkAppUpdateSilently() {
  if (checkingUpdate.value || updatingApp.value) return;
  try {
    const result = await checkAppUpdate();
    updateInfo.value = result;
    updateMessage.value = result.message;
    notifyAppUpdateAvailability(Boolean(result.updateAvailable));
  } catch {
    // 静默检查失败不打扰用户
  }
}

onBeforeUnmount(() => {
  window.removeEventListener("keydown", handleGlobalKeydown);
  unlistenAppUpdateProgress?.();
  unlistenAppUpdateProgress = null;
});

async function handleCheckAppUpdate() {
  if (checkingUpdate.value || updatingApp.value) return;
  checkingUpdate.value = true;
  updateInfo.value = null;
  updateProgress.value = null;
  updateError.value = "";
  try {
    const result = await checkAppUpdate();
    updateInfo.value = result;
    updateMessage.value = result.message;
    notifyAppUpdateAvailability(Boolean(result.updateAvailable));
    updateDialogOpen.value = true;
  } catch (error) {
    updateMessage.value = `检查更新失败：${String(error)}`;
    updateDialogOpen.value = true;
  } finally {
    checkingUpdate.value = false;
  }
}

async function handleDownloadAppUpdate() {
  const info = updateInfo.value;
  const url = info?.downloadUrl?.trim();
  if (!info || !url || updatingApp.value) return;

  if (!info.directInstaller) {
    try {
      await openExternalUrl(url);
      closeUpdateDialog();
    } catch (error) {
      updateError.value = `打开下载链接失败：${String(error)}`;
    }
    return;
  }

  updatingApp.value = true;
  cancellingAppUpdate.value = false;
  updateError.value = "";
  updateProgress.value = {
    stage: "connecting",
    downloadedBytes: 0,
    totalBytes: null,
    percent: 0,
    speedBytesPerSec: 0,
    message: "正在连接更新服务器...",
  };
  try {
    const result = await downloadAndInstallAppUpdate({
      url,
      version: info.latestVersion,
      expectedSha256: info.sha256 ?? null,
    });
    updateMessage.value = result.message;
  } catch (error) {
    const errText = String(error);
    if (!errText.includes("已取消")) {
      updateError.value = `更新失败：${errText}`;
    }
  } finally {
    updatingApp.value = false;
    cancellingAppUpdate.value = false;
  }
}

async function handleCancelAppUpdate() {
  if (!updatingApp.value || cancellingAppUpdate.value) return;
  cancellingAppUpdate.value = true;
  try {
    await cancelAppUpdateDownload();
  } catch {
    // 忽略取消指令异常
  }
}

async function handleOpenExternalUpdateFallback() {
  const url = updateInfo.value?.downloadUrl?.trim();
  if (!url) return;
  try {
    await openExternalUrl(url);
    closeUpdateDialog();
  } catch (error) {
    updateError.value = `打开下载链接失败：${String(error)}`;
  }
}
</script>

<template>
  <!-- 分组 5：关于软件 -->
  <section id="settings-group-about" class="stg-group">
    <h2 class="stg-group-title">
      <span class="stg-group-bar" aria-hidden="true"></span>
      <span>关于软件</span>
    </h2>

    <div class="stg-card stg-about-card">
      <div class="stg-row stg-about-row">
        <div class="stg-row-left">
          <span class="stg-about-logo-box" aria-hidden="true">
            <img :src="projectLogo" alt="优哔Down logo" class="stg-about-logo-img" />
          </span>
          <div class="stg-row-copy">
            <div class="stg-title-line">
              <span class="stg-row-title is-brand">优哔Down</span>
              <span class="stg-ver-pill is-brand">v{{ appVersion }}</span>
            </div>
            <span class="stg-row-desc">免费高性能多线程 B 站与 YouTube 视频下载器</span>
          </div>
        </div>
        <div class="stg-row-right">
          <button
            class="stg-btn-secondary"
            type="button"
            @click="disclaimerDialogOpen = true"
          >
            <svg viewBox="0 0 18 18" fill="none" stroke="currentColor" stroke-width="1.65" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
              <path d="M9 2.5 14.5 4.8v4.5c0 3.5-2.3 6.2-5.5 7.2-3.2-1-5.5-3.7-5.5-7.2V4.8L9 2.5Z" />
              <path d="M9 6.6v3.2" />
              <circle cx="9" cy="12" r="0.7" fill="currentColor" stroke="none" />
            </svg>
            <span>免责声明</span>
          </button>
          <button
            :class="['stg-btn-secondary', { 'has-update': hasAppUpdate }]"
            type="button"
            :disabled="checkingUpdate || updatingApp"
            @click="handleCheckAppUpdate"
          >
            <svg
              :class="{ spinning: checkingUpdate }"
              viewBox="0 0 18 18"
              fill="none"
              stroke="currentColor"
              stroke-width="1.75"
              stroke-linecap="round"
              stroke-linejoin="round"
              aria-hidden="true"
            >
              <path d="M14.6 9a5.6 5.6 0 1 1-1.6-4" />
              <path d="M14.6 3.5v3.2h-3.2" />
            </svg>
            <span>{{ checkingUpdate ? "检查中..." : "检查更新" }}</span>
            <span v-if="hasAppUpdate" class="stg-update-dot-badge">NEW</span>
          </button>
        </div>
      </div>
    </div>
  </section>

  <Teleport to="body">
    <div
      v-if="disclaimerDialogOpen"
      class="settings-disclaimer-backdrop"
      @click="disclaimerDialogOpen = false"
    >
      <div
        class="settings-disclaimer-dialog"
        role="dialog"
        aria-modal="true"
        aria-label="免责声明"
        @click.stop
      >
        <header class="settings-disclaimer-head">
          <div class="settings-disclaimer-head-left">
            <span class="settings-disclaimer-icon" aria-hidden="true">
              <svg viewBox="0 0 24 24" fill="none">
                <path
                  d="M12 3.5 5 6.5v5.8c0 4.6 3 7.9 7 9.2 4-1.3 7-4.6 7-9.2V6.5l-7-3Z"
                  stroke="currentColor"
                  stroke-width="1.8"
                  stroke-linejoin="round"
                />
                <path d="M12 9v4.2" stroke="currentColor" stroke-width="1.9" stroke-linecap="round" />
                <circle cx="12" cy="16.3" r="1" fill="currentColor" />
              </svg>
            </span>
            <div class="settings-disclaimer-head-copy">
              <h3 class="settings-disclaimer-title">免责声明</h3>
              <p class="settings-disclaimer-subtitle">使用 优哔Down 前请了解以下条款与合规要求</p>
            </div>
          </div>
          <span class="settings-disclaimer-badge">
            <span class="settings-disclaimer-badge-dot" aria-hidden="true"></span>
            <span>请在使用前阅读</span>
          </span>
        </header>

        <ol class="settings-disclaimer-list">
          <li
            v-for="(item, index) in disclaimers"
            :key="item.id"
            class="settings-disclaimer-item"
            :class="{ 'is-full': index === disclaimers.length - 1 }"
          >
            <div class="settings-disclaimer-content">
              <div class="settings-disclaimer-item-head">
                <span
                  class="settings-disclaimer-item-icon"
                  :class="`is-${item.id}`"
                  aria-hidden="true"
                >
                  <svg v-if="item.id === 'local'" viewBox="0 0 20 20" fill="none">
                    <rect x="3" y="4.5" width="14" height="9.5" rx="2" stroke="currentColor" stroke-width="1.55" />
                    <path d="M2 16h16" stroke="currentColor" stroke-width="1.55" stroke-linecap="round" />
                    <path d="M7.5 14v2m5-2v2" stroke="currentColor" stroke-width="1.55" stroke-linecap="round" />
                  </svg>
                  <svg v-else-if="item.id === 'scope'" viewBox="0 0 20 20" fill="none">
                    <circle cx="10" cy="10" r="7" stroke="currentColor" stroke-width="1.55" />
                    <path d="M3.4 10h13.2M10 3c2 2 2.8 4.4 2.8 7s-.8 5-2.8 7c-2-2-2.8-4.4-2.8-7S8 5 10 3Z" stroke="currentColor" stroke-width="1.45" />
                  </svg>
                  <svg v-else-if="item.id === 'copyright'" viewBox="0 0 20 20" fill="none">
                    <path d="M6 3.25h5.8L15.75 7.2v9.55a1.5 1.5 0 0 1-1.5 1.5H6a1.5 1.5 0 0 1-1.5-1.5V4.75a1.5 1.5 0 0 1 1.5-1.5Z" stroke="currentColor" stroke-width="1.5" stroke-linejoin="round" />
                    <path d="M11.5 3.5v4h4M7.5 11.25h5M7.5 14h3.5" stroke="currentColor" stroke-width="1.5" stroke-linecap="round" stroke-linejoin="round" />
                  </svg>
                  <svg v-else-if="item.id === 'usage'" viewBox="0 0 20 20" fill="none">
                    <path d="M3.5 5.25A1.75 1.75 0 0 1 5.25 3.5h3.5A2.25 2.25 0 0 1 11 5.75v10.5a1.75 1.75 0 0 0-1.75-1.75h-4A1.75 1.75 0 0 1 3.5 12.75v-7.5Z" stroke="currentColor" stroke-width="1.5" stroke-linejoin="round" />
                    <path d="M16.5 5.25a1.75 1.75 0 0 0-1.75-1.75h-1.5A2.25 2.25 0 0 0 11 5.75v10.5a1.75 1.75 0 0 1 1.75-1.75h2a1.75 1.75 0 0 0 1.75-1.75v-7.5Z" stroke="currentColor" stroke-width="1.5" stroke-linejoin="round" />
                  </svg>
                  <svg v-else viewBox="0 0 20 20" fill="none">
                    <path d="M10 3.4 17 15.6a1.1 1.1 0 0 1-.95 1.65H3.95A1.1 1.1 0 0 1 3 15.6L10 3.4Z" stroke="currentColor" stroke-width="1.55" stroke-linejoin="round" />
                    <path d="M10 8v3.6" stroke="currentColor" stroke-width="1.65" stroke-linecap="round" />
                    <circle cx="10" cy="14.2" r="0.9" fill="currentColor" />
                  </svg>
                </span>
                <strong class="settings-disclaimer-item-title">{{ item.title }}</strong>
                <span class="settings-disclaimer-index" aria-hidden="true">{{ formatDisclaimerIndex(index) }}</span>
              </div>
              <p class="settings-disclaimer-item-text">
                <template v-for="(seg, segIndex) in item.segments" :key="segIndex">
                  <span v-if="seg.strong" class="settings-disclaimer-highlight">{{ seg.text }}</span>
                  <template v-else>{{ seg.text }}</template>
                </template>
              </p>
            </div>
          </li>
        </ol>

        <footer class="settings-disclaimer-footer">
          <span class="settings-disclaimer-foot-note">
            <svg class="settings-disclaimer-foot-icon" viewBox="0 0 20 20" fill="none" aria-hidden="true">
              <circle cx="10" cy="10" r="7.25" stroke="currentColor" stroke-width="1.5" />
              <path
                d="m7 10.2 2 2 4.1-4.3"
                stroke="currentColor"
                stroke-width="1.55"
                stroke-linecap="round"
                stroke-linejoin="round"
              />
            </svg>
            <span>继续使用即表示你已了解并同意遵守上述说明</span>
          </span>
          <button
            type="button"
            class="settings-disclaimer-confirm-btn"
            @click="disclaimerDialogOpen = false"
          >
            <svg class="settings-disclaimer-confirm-icon" viewBox="0 0 20 20" fill="none" aria-hidden="true">
              <path
                d="m4.75 10.5 3.4 3.4L15.5 6.5"
                stroke="currentColor"
                stroke-width="2"
                stroke-linecap="round"
                stroke-linejoin="round"
              />
            </svg>
            <span>我已阅读</span>
          </button>
        </footer>
      </div>
    </div>

    <div
      v-if="updateDialogOpen"
      class="settings-update-backdrop"
      @click="closeUpdateDialog"
    >
      <div
        class="settings-update-dialog"
        :class="`is-${updateDialogState}`"
        role="dialog"
        aria-modal="true"
        aria-label="检查更新"
        @click.stop
      >
        <header class="settings-update-head">
          <div class="settings-update-head-left">
            <span class="settings-update-logo-box" aria-hidden="true">
              <img :src="projectLogo" alt="" class="settings-update-logo-img" />
            </span>
            <div class="settings-update-head-copy">
              <h3 class="settings-update-title">{{ updateDialogTitle }}</h3>
              <p class="settings-update-subtitle">优哔Down · 软件版本更新</p>
            </div>
          </div>
          <span class="settings-update-badge" :class="`is-${updateDialogState}`">
            <span class="settings-update-badge-dot" aria-hidden="true"></span>
            <span>{{ updateDialogBadge }}</span>
          </span>
        </header>

        <div class="settings-update-body">
          <div v-if="updateInfo" class="settings-update-version-card">
            <div class="settings-update-ver-col">
              <span class="settings-update-ver-label">当前版本</span>
              <strong class="settings-update-ver-value is-current">
                v{{ updateInfo.currentVersion || appVersion }}
              </strong>
            </div>

            <span
              class="settings-update-ver-arrow-wrap"
              :class="{
                'is-highlight': updateInfo.updateAvailable,
                'is-latest': !updateInfo.updateAvailable,
              }"
              aria-hidden="true"
            >
              <svg v-if="updateInfo.updateAvailable" viewBox="0 0 20 20" fill="none">
                <path
                  d="M4.5 10h11m0 0-4-4m4 4-4 4"
                  stroke="currentColor"
                  stroke-width="1.8"
                  stroke-linecap="round"
                  stroke-linejoin="round"
                />
              </svg>
              <svg v-else viewBox="0 0 20 20" fill="none">
                <path
                  d="m5 10.5 3.2 3.2L15 6.8"
                  stroke="currentColor"
                  stroke-width="1.9"
                  stroke-linecap="round"
                  stroke-linejoin="round"
                />
              </svg>
            </span>

            <div class="settings-update-ver-col">
              <span class="settings-update-ver-label">最新版本</span>
              <span
                class="settings-update-ver-pill"
                :class="{
                  'is-new': updateInfo.updateAvailable,
                  'is-latest': !updateInfo.updateAvailable,
                }"
              >
                <strong class="settings-update-ver-value">v{{ updateInfo.latestVersion }}</strong>
                <span v-if="updateInfo.updateAvailable" class="settings-update-new-tag">NEW</span>
              </span>
            </div>
          </div>

          <div
            v-if="updateDialogState === 'latest' || updateDialogState === 'error'"
            class="settings-update-status-box"
            :class="`is-${updateDialogState}`"
          >
            <span class="settings-update-status-icon" :class="`is-${updateDialogState}`" aria-hidden="true">
              <svg v-if="updateDialogState === 'latest'" viewBox="0 0 20 20" fill="none">
                <circle cx="10" cy="10" r="7.5" stroke="currentColor" stroke-width="1.6" />
                <path
                  d="m6.8 10.2 2.2 2.2 4.3-4.6"
                  stroke="currentColor"
                  stroke-width="1.7"
                  stroke-linecap="round"
                  stroke-linejoin="round"
                />
              </svg>
              <svg v-else viewBox="0 0 20 20" fill="none">
                <circle cx="10" cy="10" r="7.5" stroke="currentColor" stroke-width="1.6" />
                <path d="M10 6.5v4.2" stroke="currentColor" stroke-width="1.7" stroke-linecap="round" />
                <circle cx="10" cy="13.5" r="0.95" fill="currentColor" />
              </svg>
            </span>
            <p class="settings-update-status-text">
              {{ updateMessage || (updateDialogState === "latest" ? "您正在使用最新版本，无需更新。" : "无法获取最新版本信息，请稍后重试。") }}
            </p>
          </div>

          <div v-if="updateInfo?.updateAvailable && parsedUpdateNotes.length > 0" class="settings-update-notes-card">
            <div class="settings-update-notes-head">
              <span class="settings-update-notes-icon" aria-hidden="true">
                <svg viewBox="0 0 20 20" fill="none">
                  <path
                    d="M10 2.75 11.7 7.1l4.55 1.65-4.55 1.65L10 14.75 8.3 10.4 3.75 8.75 8.3 7.1 10 2.75Z"
                    stroke="currentColor"
                    stroke-width="1.5"
                    stroke-linejoin="round"
                  />
                  <path
                    d="M15.4 13.4 16 15l1.6.6-1.6.6-.6 1.6-.6-1.6-1.6-.6 1.6-.6.6-1.6Z"
                    fill="currentColor"
                  />
                </svg>
              </span>
              <strong class="settings-update-notes-title">更新内容</strong>
            </div>
            <ul class="settings-update-notes-list">
              <li
                v-for="note in parsedUpdateNotes"
                :key="`${note.index}-${note.text}`"
                class="settings-update-note-item"
              >
                <span
                  v-if="note.tag"
                  class="settings-update-note-tag"
                  :class="`is-${note.tagTone}`"
                >
                  {{ note.tag }}
                </span>
                <span v-else class="settings-update-note-index" aria-hidden="true">{{ note.index }}</span>
                <span class="settings-update-note-text">{{ note.text }}</span>
              </li>
            </ul>
          </div>

          <div v-if="updatingApp || updateProgress" class="settings-update-progress-card">
            <div class="settings-update-progress-head">
              <span class="settings-update-progress-stage">
                <svg class="settings-update-progress-icon" viewBox="0 0 20 20" fill="none" aria-hidden="true">
                  <path
                    d="M10 3.75v8.5m0 0-3.25-3.25M10 12.25l3.25-3.25M4.25 14.5v1a1.25 1.25 0 0 0 1.25 1.25h9a1.25 1.25 0 0 0 1.25-1.25v-1"
                    stroke="currentColor"
                    stroke-width="1.6"
                    stroke-linecap="round"
                    stroke-linejoin="round"
                  />
                </svg>
                <span>{{ updateProgress?.message || "正在准备更新..." }}</span>
              </span>
              <span class="settings-update-progress-percent">{{ updateProgressPercent }}%</span>
            </div>
            <div class="settings-update-progress-bar">
              <div
                class="settings-update-progress-fill"
                :class="{ indeterminate: updatingApp && !updateProgress?.totalBytes }"
                :style="{ width: `${updateProgressPercent}%` }"
              ></div>
            </div>
            <div v-if="updateProgressSizeLabel || updateProgressSpeedLabel" class="settings-update-progress-meta">
              <span>{{ updateProgressSizeLabel }}</span>
              <span>{{ updateProgressSpeedLabel }}</span>
            </div>
          </div>

          <div v-if="updateError" class="settings-update-error">
            <svg class="settings-update-error-icon" viewBox="0 0 20 20" fill="none" aria-hidden="true">
              <circle cx="10" cy="10" r="7.5" stroke="currentColor" stroke-width="1.6" />
              <path d="M10 6.5v4.2" stroke="currentColor" stroke-width="1.7" stroke-linecap="round" />
              <circle cx="10" cy="13.5" r="0.95" fill="currentColor" />
            </svg>
            <span>{{ updateError }}</span>
          </div>
        </div>

        <footer class="settings-update-footer">
          <span class="settings-update-foot-note">
            <svg class="settings-update-foot-icon" viewBox="0 0 20 20" fill="none" aria-hidden="true">
              <path
                d="M10 2.75 4.25 5.1v4.6c0 3.7 2.4 6.45 5.75 7.55 3.35-1.1 5.75-3.85 5.75-7.55V5.1L10 2.75Z"
                stroke="currentColor"
                stroke-width="1.5"
                stroke-linejoin="round"
              />
              <path
                d="m7.5 10.1 1.75 1.75 3.5-3.75"
                stroke="currentColor"
                stroke-width="1.5"
                stroke-linecap="round"
                stroke-linejoin="round"
              />
            </svg>
            <span>{{ updateFooterHint }}</span>
          </span>
          <div class="settings-update-actions">
            <template v-if="updatingApp">
              <button
                type="button"
                class="settings-update-ghost-btn"
                :disabled="cancellingAppUpdate"
                @click="handleCancelAppUpdate"
              >
                {{ cancellingAppUpdate ? "正在取消..." : "取消下载" }}
              </button>
              <button type="button" class="settings-update-primary-btn" disabled>
                <span>下载中...</span>
              </button>
            </template>
            <template v-else-if="updateDialogState === 'error'">
              <button
                type="button"
                class="settings-update-ghost-btn"
                @click="closeUpdateDialog"
              >
                关闭
              </button>
              <button
                type="button"
                class="settings-update-primary-btn"
                :disabled="checkingUpdate"
                @click="handleCheckAppUpdate"
              >
                <svg class="settings-update-btn-icon" viewBox="0 0 20 20" fill="none" aria-hidden="true">
                  <path
                    d="M15.75 10a5.75 5.75 0 1 1-1.45-3.82M15.75 4.5v2.75H13"
                    stroke="currentColor"
                    stroke-width="1.7"
                    stroke-linecap="round"
                    stroke-linejoin="round"
                  />
                </svg>
                <span>{{ checkingUpdate ? "检查中..." : "重新检查" }}</span>
              </button>
            </template>
            <template v-else>
              <button
                v-if="updateError && updateInfo?.directInstaller && updateInfo?.downloadUrl"
                type="button"
                class="settings-update-ghost-btn"
                @click="handleOpenExternalUpdateFallback"
              >
                浏览器下载
              </button>
              <button
                v-if="updateInfo?.updateAvailable && updateInfo?.downloadUrl"
                type="button"
                class="settings-update-ghost-btn"
                @click="closeUpdateDialog"
              >
                稍后再说
              </button>
              <button
                v-if="updateInfo?.updateAvailable && updateInfo?.downloadUrl"
                type="button"
                class="settings-update-primary-btn"
                @click="handleDownloadAppUpdate"
              >
                <svg class="settings-update-btn-icon" viewBox="0 0 20 20" fill="none" aria-hidden="true">
                  <path
                    d="M10 3.75v8.5m0 0-3.25-3.25M10 12.25l3.25-3.25M4.25 14.5v1a1.25 1.25 0 0 0 1.25 1.25h9a1.25 1.25 0 0 0 1.25-1.25v-1"
                    stroke="currentColor"
                    stroke-width="1.7"
                    stroke-linecap="round"
                    stroke-linejoin="round"
                  />
                </svg>
                <span>{{ updateInfo.directInstaller ? (updateError ? "重试更新" : "立即更新") : "前往下载页" }}</span>
              </button>
              <button
                v-else
                type="button"
                class="settings-update-primary-btn"
                @click="closeUpdateDialog"
              >
                <span>确定</span>
              </button>
            </template>
          </div>
        </footer>
      </div>
    </div>
  </Teleport>
</template>

<style scoped>
.settings-about-title-with-ver {
  display: inline-flex;
  align-items: baseline;
  gap: 6px;
}

.settings-about-actions-card {
  display: flex;
  align-items: center;
  justify-content: flex-end;
}

.settings-disclaimer-backdrop {
  position: fixed;
  inset: 0;
  z-index: 240;
  display: grid;
  place-items: center;
  padding: 24px;
  background: rgba(15, 23, 42, 0.3);
}

.settings-disclaimer-dialog {
  position: relative;
  width: min(692px, calc(100vw - 44px));
  max-height: calc(100vh - 56px);
  display: flex;
  flex-direction: column;
  border-radius: 18px;
  border: 1px solid var(--panel-border);
  border-color: light-dark(rgba(15, 23, 42, 0.08), rgba(255, 255, 255, 0.1));
  background: var(--panel-bg);
  background: light-dark(rgba(252, 251, 249, 0.97), rgba(19, 25, 36, 0.97));
  color: var(--app-text);
  box-shadow:
    inset 0 1px 0 light-dark(rgba(255, 255, 255, 0.88), rgba(255, 255, 255, 0.06)),
    0 22px 48px -12px rgba(15, 23, 42, 0.24),
    0 4px 14px -2px rgba(15, 23, 42, 0.08);
  text-align: left;
  overflow: hidden;
}

.settings-disclaimer-dialog::before {
  content: "";
  position: absolute;
  inset: 0;
  background:
    radial-gradient(ellipse 72% 34% at 14% 0%, rgba(245, 158, 11, 0.068), transparent 66%),
    radial-gradient(ellipse 56% 28% at 92% 0%, rgba(37, 99, 235, 0.045), transparent 64%);
  pointer-events: none;
  z-index: 0;
}

.settings-disclaimer-head {
  position: relative;
  z-index: 1;
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 12px;
  padding: 18px 24px 15px;
  border-bottom: 1px solid light-dark(rgba(15, 23, 42, 0.07), rgba(255, 255, 255, 0.08));
  flex-wrap: wrap;
}

.settings-disclaimer-head-left {
  display: flex;
  align-items: center;
  gap: 12px;
  min-width: 0;
}

.settings-disclaimer-icon {
  width: 38px;
  height: 38px;
  border-radius: 12px;
  display: inline-grid;
  place-items: center;
  background: light-dark(rgba(254, 243, 199, 0.72), rgba(245, 158, 11, 0.16));
  border: 1px solid rgba(217, 119, 6, 0.24);
  box-shadow:
    inset 0 1px 0 rgba(255, 255, 255, 0.6),
    0 4px 12px rgba(217, 119, 6, 0.12);
  color: light-dark(#d97706, #fbbf24);
  flex: 0 0 auto;
}

.settings-disclaimer-icon svg {
  width: 19px;
  height: 19px;
}

.settings-disclaimer-head-copy {
  display: flex;
  flex-direction: column;
  gap: 1px;
  min-width: 0;
}

.settings-disclaimer-title {
  margin: 0;
  font-size: 16.5px;
  font-weight: 800;
  color: var(--heading-text);
  color: light-dark(#0f172a, #f8fafc);
  line-height: 1.25;
}

.settings-disclaimer-subtitle {
  margin: 0;
  font-size: 12px;
  color: light-dark(#64748b, #94a3b8);
  line-height: 1.4;
}

.settings-disclaimer-badge {
  display: inline-flex;
  align-items: center;
  gap: 6px;
  padding: 4px 10px;
  border-radius: 999px;
  border: 1px solid rgba(217, 119, 6, 0.22);
  background: light-dark(#fffbeb, rgba(245, 158, 11, 0.14));
  color: light-dark(#b45309, #fcd34d);
  font-size: 11.5px;
  font-weight: 700;
  white-space: nowrap;
}

.settings-disclaimer-badge-dot {
  width: 5.5px;
  height: 5.5px;
  border-radius: 999px;
  background: currentColor;
  box-shadow: 0 0 0 2.5px color-mix(in srgb, currentColor 18%, transparent);
}

.settings-disclaimer-list {
  position: relative;
  z-index: 1;
  margin: 0;
  padding: 18px 24px 20px;
  display: grid;
  grid-template-columns: repeat(2, minmax(0, 1fr));
  gap: 14px 16px;
  max-height: calc(100vh - 220px);
  overflow-y: auto;
  scrollbar-width: thin;
  scrollbar-color: rgba(148, 163, 184, 0.38) transparent;
}

.settings-disclaimer-list::-webkit-scrollbar {
  width: 6px;
}

.settings-disclaimer-list::-webkit-scrollbar-track {
  background: transparent;
}

.settings-disclaimer-list::-webkit-scrollbar-thumb {
  border-radius: 999px;
  background: rgba(148, 163, 184, 0.38);
}

.settings-disclaimer-item {
  position: relative;
  list-style: none;
  display: flex;
  align-items: flex-start;
  padding: 13px 15px;
  border-radius: 13px;
  border: 1px solid light-dark(rgba(15, 23, 42, 0.06), rgba(255, 255, 255, 0.08));
  background: light-dark(#ffffff, rgba(255, 255, 255, 0.04));
  box-shadow: 0 2px 8px rgba(15, 23, 42, 0.03);
  transition: border-color 0.16s ease, box-shadow 0.16s ease;
}

.settings-disclaimer-item:hover {
  border-color: light-dark(rgba(15, 23, 42, 0.13), rgba(255, 255, 255, 0.16));
  box-shadow: 0 6px 16px rgba(15, 23, 42, 0.06);
}

.settings-disclaimer-item.is-full {
  grid-column: 1 / -1;
  overflow: hidden;
  padding-left: 18px;
  background: light-dark(
    linear-gradient(135deg, #fffdf7 0%, #fffbeb 100%),
    linear-gradient(135deg, rgba(245, 158, 11, 0.08) 0%, rgba(245, 158, 11, 0.13) 100%)
  );
  border-color: rgba(217, 119, 6, 0.24);
}

.settings-disclaimer-item.is-full::before {
  content: "";
  position: absolute;
  left: 0;
  top: 0;
  bottom: 0;
  width: 3px;
  background: linear-gradient(180deg, #f59e0b, #d97706);
}

.settings-disclaimer-item.is-full:hover {
  border-color: rgba(217, 119, 6, 0.36);
}

.settings-disclaimer-item-head {
  display: flex;
  align-items: center;
  gap: 9px;
}

.settings-disclaimer-item-icon {
  width: 28px;
  height: 28px;
  border-radius: 8px;
  display: inline-grid;
  place-items: center;
  flex: 0 0 auto;
}

.settings-disclaimer-item-icon svg {
  width: 15px;
  height: 15px;
}

.settings-disclaimer-item-icon.is-local {
  background: light-dark(#eff6ff, rgba(37, 99, 235, 0.18));
  color: light-dark(#2563eb, #60a5fa);
}

.settings-disclaimer-item-icon.is-scope {
  background: light-dark(#ecfeff, rgba(8, 145, 178, 0.18));
  color: light-dark(#0891b2, #22d3ee);
}

.settings-disclaimer-item-icon.is-copyright {
  background: light-dark(#eef2ff, rgba(79, 70, 229, 0.18));
  color: light-dark(#4f46e5, #818cf8);
}

.settings-disclaimer-item-icon.is-usage {
  background: light-dark(#ecfdf5, rgba(5, 150, 105, 0.18));
  color: light-dark(#059669, #34d399);
}

.settings-disclaimer-item-icon.is-liability {
  background: light-dark(#fef3c7, rgba(217, 119, 6, 0.22));
  color: light-dark(#d97706, #fbbf24);
}

.settings-disclaimer-index {
  margin-left: auto;
  padding: 2px 6px;
  border-radius: 6px;
  background: light-dark(rgba(15, 23, 42, 0.045), rgba(255, 255, 255, 0.07));
  color: light-dark(#94a3b8, #64748b);
  font-size: 10.5px;
  font-weight: 700;
  font-variant-numeric: tabular-nums;
  line-height: 1.35;
  flex: 0 0 auto;
  transition: color 0.16s ease, background-color 0.16s ease;
}

.settings-disclaimer-item:hover .settings-disclaimer-index {
  color: light-dark(#475569, #cbd5e1);
  background: light-dark(rgba(15, 23, 42, 0.07), rgba(255, 255, 255, 0.12));
}

.settings-disclaimer-content {
  display: flex;
  flex-direction: column;
  gap: 8px;
  min-width: 0;
  flex: 1;
}

.settings-disclaimer-item-title {
  font-size: 14px;
  font-weight: 800;
  color: var(--heading-text);
  color: light-dark(#0f172a, #f8fafc);
  line-height: 1.3;
}

.settings-disclaimer-item-text {
  margin: 0;
  font-size: 13px;
  color: light-dark(#475569, #94a3b8);
  line-height: 1.68;
}

.settings-disclaimer-highlight {
  color: light-dark(#1e293b, #e2e8f0);
  font-weight: 600;
}

.settings-disclaimer-footer {
  position: relative;
  z-index: 1;
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 12px;
  padding: 14px 24px 16px;
  border-top: 1px solid light-dark(rgba(15, 23, 42, 0.06), rgba(255, 255, 255, 0.08));
  flex-wrap: wrap;
}

.settings-disclaimer-foot-note {
  display: inline-flex;
  align-items: center;
  gap: 6px;
  font-size: 12px;
  color: light-dark(#64748b, #94a3b8);
}

.settings-disclaimer-foot-icon {
  width: 14px;
  height: 14px;
  color: light-dark(#94a3b8, #64748b);
  flex: 0 0 auto;
}

.settings-disclaimer-confirm-btn {
  appearance: none;
  display: inline-flex;
  align-items: center;
  justify-content: center;
  gap: 6px;
  height: 34px;
  padding: 0 20px;
  border: none;
  border-radius: 999px;
  background: linear-gradient(135deg, #2563eb, #1d4ed8);
  color: #ffffff;
  font-size: 13px;
  font-weight: 650;
  cursor: pointer;
  box-shadow: 0 4px 12px rgba(37, 99, 235, 0.26);
  transition: transform 0.16s ease, box-shadow 0.16s ease, filter 0.16s ease;
}

.settings-disclaimer-confirm-btn:hover {
  transform: translateY(-1px);
  box-shadow: 0 7px 18px rgba(37, 99, 235, 0.34);
  filter: brightness(1.03);
}

.settings-disclaimer-confirm-btn:active {
  transform: translateY(0);
}

.settings-disclaimer-confirm-icon {
  width: 15px;
  height: 15px;
  flex: 0 0 auto;
}

@media (max-width: 680px) {
  .settings-disclaimer-list {
    grid-template-columns: 1fr;
  }
}

.settings-update-backdrop {
  position: fixed;
  inset: 0;
  z-index: 245;
  display: grid;
  place-items: center;
  padding: 24px;
  background: rgba(15, 23, 42, 0.28);
}

.settings-update-dialog {
  position: relative;
  width: min(504px, calc(100vw - 44px));
  max-height: calc(100vh - 60px);
  display: flex;
  flex-direction: column;
  border-radius: 18px;
  border: 1px solid var(--panel-border);
  border-color: light-dark(rgba(15, 23, 42, 0.08), rgba(255, 255, 255, 0.1));
  background: var(--panel-bg);
  background: light-dark(rgba(252, 251, 249, 0.97), rgba(19, 25, 36, 0.97));
  color: var(--app-text);
  box-shadow:
    inset 0 1px 0 light-dark(rgba(255, 255, 255, 0.88), rgba(255, 255, 255, 0.06)),
    0 22px 48px -12px rgba(15, 23, 42, 0.24),
    0 4px 14px -2px rgba(15, 23, 42, 0.08);
  text-align: left;
  overflow: hidden;
}

.settings-update-dialog::before {
  content: "";
  position: absolute;
  inset: 0;
  background:
    radial-gradient(ellipse 85% 36% at 50% 0%, rgba(37, 99, 235, 0.065), transparent 68%);
  pointer-events: none;
  z-index: 0;
}

.settings-update-dialog.is-latest::before {
  background:
    radial-gradient(ellipse 85% 36% at 50% 0%, rgba(16, 185, 129, 0.065), transparent 68%);
}

.settings-update-dialog.is-error::before {
  background:
    radial-gradient(ellipse 85% 36% at 50% 0%, rgba(239, 68, 68, 0.065), transparent 68%);
}

.settings-update-head {
  position: relative;
  z-index: 1;
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 12px;
  padding: 18px 22px 15px;
  border-bottom: 1px solid light-dark(rgba(15, 23, 42, 0.07), rgba(255, 255, 255, 0.08));
  flex-wrap: wrap;
}

.settings-update-head-left {
  display: flex;
  align-items: center;
  gap: 12px;
  min-width: 0;
}

.settings-update-logo-box {
  width: 40px;
  height: 40px;
  border-radius: 12px;
  display: inline-grid;
  place-items: center;
  background: light-dark(#ffffff, rgba(255, 255, 255, 0.06));
  border: 1px solid light-dark(rgba(15, 23, 42, 0.07), rgba(255, 255, 255, 0.09));
  box-shadow: 0 3px 10px rgba(15, 23, 42, 0.07);
  overflow: hidden;
  flex: 0 0 auto;
}

.settings-update-logo-img {
  width: 26px;
  height: 26px;
  object-fit: contain;
}

.settings-update-head-copy {
  display: flex;
  flex-direction: column;
  gap: 2px;
  min-width: 0;
}

.settings-update-title {
  margin: 0;
  font-size: 16px;
  font-weight: 800;
  color: var(--heading-text);
  color: light-dark(#0f172a, #f8fafc);
  line-height: 1.25;
}

.settings-update-subtitle {
  margin: 0;
  font-size: 12px;
  color: var(--muted-text);
  line-height: 1.4;
}

.settings-update-badge {
  display: inline-flex;
  align-items: center;
  gap: 6px;
  padding: 4px 10px;
  border-radius: 999px;
  font-size: 11.5px;
  font-weight: 700;
  white-space: nowrap;
  border: 1px solid transparent;
}

.settings-update-badge-dot {
  width: 6px;
  height: 6px;
  border-radius: 999px;
  background: currentColor;
  box-shadow: 0 0 0 3px color-mix(in srgb, currentColor 18%, transparent);
}

.settings-update-badge.is-available {
  background: rgba(239, 68, 68, 0.1);
  border-color: rgba(239, 68, 68, 0.24);
  color: light-dark(#dc2626, #fca5a5);
}

.settings-update-badge.is-updating {
  background: rgba(37, 99, 235, 0.09);
  border-color: rgba(37, 99, 235, 0.2);
  color: light-dark(#2563eb, #93c5fd);
}

.settings-update-badge.is-updating .settings-update-badge-dot {
  animation: settings-update-dot-pulse 1.4s ease-in-out infinite;
}

@keyframes settings-update-dot-pulse {
  0%,
  100% {
    opacity: 1;
    transform: scale(1);
  }
  50% {
    opacity: 0.45;
    transform: scale(0.82);
  }
}

.settings-update-badge.is-latest {
  background: rgba(16, 185, 129, 0.1);
  border-color: rgba(16, 185, 129, 0.22);
  color: light-dark(#059669, #6ee7b7);
}

.settings-update-badge.is-error {
  background: rgba(239, 68, 68, 0.1);
  border-color: rgba(239, 68, 68, 0.22);
  color: light-dark(#dc2626, #fca5a5);
}

.settings-update-body {
  position: relative;
  z-index: 1;
  padding: 18px 22px;
  display: flex;
  flex-direction: column;
  gap: 14px;
  overflow-y: auto;
}

.settings-update-version-card {
  display: grid;
  grid-template-columns: minmax(0, 1fr) auto minmax(0, 1fr);
  align-items: center;
  gap: 12px;
  padding: 14px 18px;
  border-radius: 14px;
  border: 1px solid light-dark(rgba(15, 23, 42, 0.07), rgba(255, 255, 255, 0.08));
  background: light-dark(#ffffff, rgba(255, 255, 255, 0.04));
  box-shadow: 0 2px 8px rgba(15, 23, 42, 0.03);
}

.settings-update-ver-col {
  display: flex;
  flex-direction: column;
  align-items: center;
  gap: 5px;
  min-width: 0;
}

.settings-update-ver-label {
  font-size: 11.5px;
  font-weight: 500;
  color: light-dark(#64748b, #94a3b8);
}

.settings-update-ver-value {
  font-size: 15.5px;
  font-weight: 800;
  font-variant-numeric: tabular-nums;
  line-height: 1.2;
}

.settings-update-ver-value.is-current {
  color: light-dark(#475569, #cbd5e1);
}

.settings-update-ver-pill {
  display: inline-flex;
  align-items: center;
  gap: 6px;
  padding: 3px 10px;
  border-radius: 999px;
}

.settings-update-ver-pill.is-new {
  background: rgba(239, 68, 68, 0.1);
  color: light-dark(#dc2626, #f87171);
}

.settings-update-ver-pill.is-latest {
  background: rgba(16, 185, 129, 0.1);
  color: light-dark(#059669, #34d399);
}

.settings-update-new-tag {
  padding: 1px 5px;
  border-radius: 999px;
  background: linear-gradient(135deg, #ef4444, #dc2626);
  color: #ffffff;
  font-size: 9.5px;
  font-weight: 800;
  letter-spacing: 0.04em;
  line-height: 1.35;
}

.settings-update-ver-arrow-wrap {
  width: 32px;
  height: 32px;
  border-radius: 999px;
  display: inline-grid;
  place-items: center;
  background: light-dark(rgba(148, 163, 184, 0.12), rgba(148, 163, 184, 0.16));
  color: light-dark(#64748b, #94a3b8);
}

.settings-update-ver-arrow-wrap svg {
  width: 16px;
  height: 16px;
}

.settings-update-ver-arrow-wrap.is-highlight {
  background: rgba(37, 99, 235, 0.1);
  color: light-dark(#2563eb, #60a5fa);
}

.settings-update-ver-arrow-wrap.is-highlight svg {
  animation: settings-update-arrow-nudge 2.2s ease-in-out infinite;
}

@keyframes settings-update-arrow-nudge {
  0%,
  100% {
    transform: translateX(0);
  }
  50% {
    transform: translateX(2px);
  }
}

.settings-update-ver-arrow-wrap.is-latest {
  background: rgba(16, 185, 129, 0.12);
  color: light-dark(#059669, #34d399);
}

.settings-update-status-box {
  display: flex;
  align-items: flex-start;
  gap: 9px;
  padding: 11px 14px;
  border-radius: 12px;
  border: 1px solid light-dark(rgba(15, 23, 42, 0.07), rgba(255, 255, 255, 0.08));
  background: light-dark(#ffffff, rgba(255, 255, 255, 0.04));
}

.settings-update-status-box.is-latest {
  background: light-dark(rgba(16, 185, 129, 0.07), rgba(16, 185, 129, 0.12));
  border-color: rgba(16, 185, 129, 0.22);
}

.settings-update-status-box.is-error {
  background: light-dark(rgba(239, 68, 68, 0.07), rgba(239, 68, 68, 0.12));
  border-color: rgba(239, 68, 68, 0.24);
}

.settings-update-status-icon {
  width: 17px;
  height: 17px;
  margin-top: 1px;
  display: inline-grid;
  place-items: center;
  flex: 0 0 auto;
}

.settings-update-status-icon svg {
  width: 16px;
  height: 16px;
}

.settings-update-status-icon.is-latest {
  color: light-dark(#059669, #34d399);
}

.settings-update-status-icon.is-error {
  color: light-dark(#dc2626, #f87171);
}

.settings-update-status-text {
  margin: 0;
  font-size: 13px;
  line-height: 1.6;
  color: light-dark(#334155, #e2e8f0);
  word-break: break-word;
}

.settings-update-notes-card {
  display: flex;
  flex-direction: column;
  gap: 10px;
  padding: 14px 16px;
  border-radius: 14px;
  border: 1px solid light-dark(rgba(15, 23, 42, 0.07), rgba(255, 255, 255, 0.08));
  background: light-dark(#ffffff, rgba(255, 255, 255, 0.04));
  box-shadow: 0 2px 8px rgba(15, 23, 42, 0.03);
}

.settings-update-notes-head {
  display: flex;
  align-items: center;
  gap: 7px;
}

.settings-update-notes-icon {
  width: 16px;
  height: 16px;
  display: inline-grid;
  place-items: center;
  color: light-dark(#2563eb, #60a5fa);
  flex: 0 0 auto;
}

.settings-update-notes-icon svg {
  width: 15px;
  height: 15px;
}

.settings-update-notes-title {
  font-size: 13.5px;
  font-weight: 800;
  color: var(--heading-text);
  color: light-dark(#0f172a, #f8fafc);
}

.settings-update-notes-list {
  margin: 0;
  padding: 0 4px 0 0;
  list-style: none;
  display: flex;
  flex-direction: column;
  gap: 9px;
  max-height: 200px;
  overflow-y: auto;
  scrollbar-width: thin;
  scrollbar-color: rgba(148, 163, 184, 0.38) transparent;
}

.settings-update-notes-list::-webkit-scrollbar {
  width: 6px;
}

.settings-update-notes-list::-webkit-scrollbar-track {
  background: transparent;
}

.settings-update-notes-list::-webkit-scrollbar-thumb {
  border-radius: 999px;
  background: rgba(148, 163, 184, 0.38);
}

.settings-update-note-item {
  display: flex;
  align-items: flex-start;
  gap: 9px;
}

.settings-update-note-index {
  margin-top: 2px;
  padding: 1px 6px;
  border-radius: 6px;
  background: light-dark(rgba(15, 23, 42, 0.05), rgba(255, 255, 255, 0.08));
  color: light-dark(#64748b, #94a3b8);
  font-size: 10.5px;
  font-weight: 700;
  font-variant-numeric: tabular-nums;
  line-height: 1.45;
  flex: 0 0 auto;
}

.settings-update-note-tag {
  margin-top: 2px;
  padding: 1px 7px;
  border-radius: 6px;
  font-size: 11px;
  font-weight: 700;
  line-height: 1.5;
  flex: 0 0 auto;
}

.settings-update-note-tag.is-add {
  background: rgba(37, 99, 235, 0.1);
  color: light-dark(#2563eb, #93c5fd);
}

.settings-update-note-tag.is-improve {
  background: rgba(14, 165, 233, 0.11);
  color: light-dark(#0284c7, #7dd3fc);
}

.settings-update-note-tag.is-fix {
  background: rgba(16, 185, 129, 0.11);
  color: light-dark(#059669, #6ee7b7);
}

.settings-update-note-tag.is-other {
  background: rgba(245, 158, 11, 0.12);
  color: light-dark(#b45309, #fcd34d);
}

.settings-update-note-text {
  font-size: 13px;
  line-height: 1.7;
  color: light-dark(#334155, #cbd5e1);
  word-break: break-word;
}

.settings-update-progress-card {
  display: flex;
  flex-direction: column;
  gap: 8px;
  padding: 13px 15px;
  border-radius: 13px;
  border: 1px solid rgba(37, 99, 235, 0.2);
  background: light-dark(rgba(37, 99, 235, 0.05), rgba(37, 99, 235, 0.12));
}

.settings-update-progress-head {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 10px;
  font-size: 12.5px;
}

.settings-update-progress-stage {
  display: inline-flex;
  align-items: center;
  gap: 6px;
  color: light-dark(#1e293b, #e2e8f0);
  font-weight: 600;
  min-width: 0;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.settings-update-progress-icon {
  width: 15px;
  height: 15px;
  color: light-dark(#2563eb, #60a5fa);
  flex: 0 0 auto;
}

.settings-update-progress-percent {
  color: light-dark(#2563eb, #60a5fa);
  font-weight: 800;
  font-variant-numeric: tabular-nums;
  flex: 0 0 auto;
}

.settings-update-progress-bar {
  position: relative;
  height: 7px;
  border-radius: 999px;
  background: light-dark(rgba(37, 99, 235, 0.12), rgba(255, 255, 255, 0.1));
  overflow: hidden;
}

.settings-update-progress-fill {
  height: 100%;
  border-radius: 999px;
  background: linear-gradient(90deg, #2563eb, #3b82f6);
  transition: width 0.22s ease;
}

.settings-update-progress-fill.indeterminate {
  width: 40% !important;
  animation: settings-update-indeterminate 1.2s ease-in-out infinite;
}

@keyframes settings-update-indeterminate {
  0% {
    transform: translateX(-110%);
  }
  100% {
    transform: translateX(260%);
  }
}

.settings-update-progress-meta {
  display: flex;
  align-items: center;
  justify-content: space-between;
  font-size: 11.5px;
  color: var(--muted-text);
  font-variant-numeric: tabular-nums;
}

.settings-update-error {
  display: flex;
  align-items: flex-start;
  gap: 8px;
  margin: 0;
  padding: 10px 12px;
  border-radius: 11px;
  border: 1px solid rgba(239, 68, 68, 0.26);
  background: light-dark(rgba(239, 68, 68, 0.08), rgba(239, 68, 68, 0.14));
  color: light-dark(#b91c1c, #fca5a5);
  font-size: 12.25px;
  line-height: 1.55;
  word-break: break-word;
}

.settings-update-error-icon {
  width: 15px;
  height: 15px;
  margin-top: 2px;
  flex: 0 0 auto;
}

.settings-update-footer {
  position: relative;
  z-index: 1;
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 12px;
  padding: 14px 22px 16px;
  border-top: 1px solid light-dark(rgba(15, 23, 42, 0.07), rgba(255, 255, 255, 0.08));
  flex-wrap: wrap;
}

.settings-update-foot-note {
  display: inline-flex;
  align-items: center;
  gap: 6px;
  font-size: 12px;
  color: light-dark(#64748b, #94a3b8);
}

.settings-update-foot-icon {
  width: 14px;
  height: 14px;
  color: light-dark(#10b981, #34d399);
  flex: 0 0 auto;
}

.settings-update-actions {
  display: flex;
  align-items: center;
  gap: 8px;
  margin-left: auto;
}

.settings-update-ghost-btn {
  appearance: none;
  height: 34px;
  padding: 0 16px;
  border-radius: 999px;
  border: 1px solid light-dark(rgba(15, 23, 42, 0.12), rgba(255, 255, 255, 0.14));
  background: light-dark(#ffffff, rgba(255, 255, 255, 0.05));
  color: light-dark(#334155, #e2e8f0);
  font-size: 13px;
  font-weight: 600;
  cursor: pointer;
  transition: background-color 0.16s ease, border-color 0.16s ease;
}

.settings-update-ghost-btn:hover:not(:disabled) {
  background: light-dark(#f1f5f9, rgba(255, 255, 255, 0.1));
  border-color: light-dark(rgba(15, 23, 42, 0.18), rgba(255, 255, 255, 0.22));
}

.settings-update-ghost-btn:disabled {
  opacity: 0.55;
  cursor: not-allowed;
}

.settings-update-primary-btn {
  appearance: none;
  display: inline-flex;
  align-items: center;
  justify-content: center;
  gap: 6px;
  height: 34px;
  padding: 0 18px;
  border: none;
  border-radius: 999px;
  background: linear-gradient(135deg, #2563eb, #1d4ed8);
  color: #ffffff;
  font-size: 13px;
  font-weight: 650;
  cursor: pointer;
  box-shadow: 0 4px 12px rgba(37, 99, 235, 0.25);
  transition: transform 0.16s ease, box-shadow 0.16s ease, filter 0.16s ease;
}

.settings-update-primary-btn:hover:not(:disabled) {
  transform: translateY(-1px);
  box-shadow: 0 7px 18px rgba(37, 99, 235, 0.34);
  filter: brightness(1.03);
}

.settings-update-primary-btn:active:not(:disabled) {
  transform: translateY(0);
}

.settings-update-primary-btn:disabled {
  opacity: 0.65;
  cursor: not-allowed;
}

.settings-update-btn-icon {
  width: 14px;
  height: 14px;
  flex: 0 0 auto;
}
</style>
