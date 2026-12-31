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
import bilibiliLogo from "../../../assets/bilibili-logo.svg";
import projectLogo from "../../../assets/project-logo.png";
import youtubeLogo from "../../../assets/youtube-logo.svg";

const appVersion = ref("0.1.0");
const checkingUpdate = ref(false);
const updateDialogOpen = ref(false);
const updateMessage = ref("");
const updateInfo = ref<AppUpdateInfo | null>(null);
const updatingApp = ref(false);
const cancellingAppUpdate = ref(false);
const updateProgress = ref<AppUpdateProgressEvent | null>(null);
const updateError = ref("");
let unlistenAppUpdateProgress: UnlistenFn | null = null;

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

function closeUpdateDialog() {
  if (updatingApp.value) return;
  updateDialogOpen.value = false;
}

function handleGlobalKeydown(event: KeyboardEvent) {
  if (event.key === "Escape" && updateDialogOpen.value && !updatingApp.value) {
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
      }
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
});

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
    message: "正在连接更新服务器..."
  };
  try {
    const result = await downloadAndInstallAppUpdate({
      url,
      version: info.latestVersion,
      expectedSha256: info.sha256 ?? null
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

interface FeatureDetailItem {
  label: string;
  desc: string;
}

const biliFeatureItems: FeatureDetailItem[] = [
  { label: "全场景解析", desc: "单视频、多P、合集、UP 主空间、收藏夹、番剧与课堂" },
  { label: "画质与配套", desc: "最高 8K/4K 画质与编码自选，封面、字幕内嵌、弹幕及片段裁剪" },
  { label: "多方式登录", desc: "扫码登录、短信验证码登录、浏览器及本地 Cookie 导入" },
  { label: "双引擎加速", desc: "官方直连分片与 yt-dlp 切换，支持商业/自定义 CDN 测速优选" },
  { label: "归档与预设", desc: "单视频 / 合集目录与自定义命名模板，支持默认参数预设" },
  { label: "传输与续传", desc: "多任务并发、限速、硬件加速、断点续传与按错误类型自动重试" },
];

const ytFeatureItems: FeatureDetailItem[] = [
  { label: "全类型解析", desc: "单视频、播放列表、Shorts 短视频及频道分类筛选解析" },
  { label: "画质与音轨", desc: "最高 8K/4K（H.264/VP9/AV1）、多音轨切换、字幕内嵌与片段裁剪" },
  { label: "账号与 Cookie", desc: "内置 WebView 账号登录、浏览器 Cookie 导出及本地文件导入" },
  { label: "防风控增强", desc: "内置 Deno 与 PO Token Provider（支持诊断），有效降低风控拦截" },
  { label: "独立预设归档", desc: "支持 YouTube 独立参数预设、单视频 / 合集目录与命名模板" },
  { label: "代理与节流", desc: "HTTP/SOCKS 代理、合集请求节流策略、并发分片与失败自动重试" },
];

const disclaimers = [
  {
    title: "本地解析",
    text: "本软件仅在本地完成视频解析与下载，不会向任何第三方服务器上传、转发或存储用户的下载内容。",
  },
  {
    title: "解析范围",
    text: "本软件解析的内容来源于 Bilibili、YouTube 等公开平台，不对原始音视频进行二次编码，仅在必要时执行格式转换或音视频流合并。",
  },
  {
    title: "版权归属",
    text: "解析得到的所有内容均由原平台的 UP 主、创作者等公开发布，版权完全归属其原作者；内容的合法性与合规性由内容提供者自行承担。",
  },
  {
    title: "使用范围",
    text: "下载内容仅供个人学习与交流，未经原作者授权禁止用于商业、转载或其它用途。请在下载后 24 小时内删除；如需长期观看，请前往原始平台支持创作者。",
  },
  {
    title: "责任声明",
    text: "用户应自行遵守 Bilibili、YouTube 及所在国家/地区的法律法规与平台服务条款；因使用本软件而产生的任何版权纠纷、账号风险或其它法律责任，均由使用者自行承担，软件作者概不负责。",
  },
];

function formatDisclaimerIndex(index: number): string {
  return String(index + 1).padStart(2, "0");
}
</script>

<template>
  <section class="page-grid about-page">
    <!-- Hero -->
    <article class="panel about-hero-panel">
      <div class="about-hero">
        <div class="about-hero-brand">
          <div class="about-hero-logo" aria-hidden="true">
            <img :src="projectLogo" alt="项目 logo" class="about-hero-logo-image" />
          </div>
          <div class="about-hero-meta">
            <div class="about-hero-title-row">
              <h2 class="about-hero-title">优哔Down</h2>
              <span class="about-micro-tag">本地解析</span>
              <span class="about-micro-tag">Tauri + Rust</span>
            </div>
            <p class="about-hero-tagline">
              轻量、高速的 B站与 YouTube 本地音视频下载工具
            </p>
          </div>
        </div>

        <div class="about-hero-actions">
          <span class="about-chip about-chip-version">
            <span class="about-chip-dot" aria-hidden="true"></span>
            <span>当前版本 v{{ appVersion }}</span>
          </span>
          <button
            type="button"
            class="about-update-btn"
            :disabled="checkingUpdate"
            @click="handleCheckAppUpdate"
          >
            <svg
              viewBox="0 0 16 16"
              fill="none"
              class="about-update-btn-icon"
              :class="{ spinning: checkingUpdate }"
              aria-hidden="true"
            >
              <path
                d="M13.5 8a5.5 5.5 0 1 1-1.45-3.72"
                stroke="currentColor"
                stroke-width="1.6"
                stroke-linecap="round"
              />
              <path
                d="M13.5 2.75v2.75h-2.75"
                stroke="currentColor"
                stroke-width="1.6"
                stroke-linecap="round"
                stroke-linejoin="round"
              />
            </svg>
            <span>{{ checkingUpdate ? "检查中..." : "检查更新" }}</span>
          </button>
        </div>
      </div>
    </article>

    <!-- 2-column golden split -->
    <div class="about-cards">
      <article class="panel about-card about-card-bili">
        <header class="about-card-head">
          <div class="about-card-head-left">
            <span class="about-card-emoji about-card-emoji-bili" aria-hidden="true">
              <img :src="bilibiliLogo" alt="" class="about-card-brand-logo" />
            </span>
            <div class="about-card-head-meta">
              <h3 class="about-card-title">B站支持</h3>
              <span class="about-card-subtitle">Bilibili 全场景解析与高速下载</span>
            </div>
          </div>
          <div class="about-card-tags">
            <span class="about-engine-tag about-engine-tag-bili">官方直连</span>
            <span class="about-engine-tag about-engine-tag-bili">yt-dlp</span>
          </div>
        </header>
        <ul class="about-card-list">
          <li v-for="item in biliFeatureItems" :key="item.label" class="about-card-list-item">
            <span class="about-card-check about-card-check-bili" aria-hidden="true">
              <svg viewBox="0 0 16 16" fill="none">
                <path
                  d="M3.5 8.3l3 3 6-6.2"
                  stroke="currentColor"
                  stroke-width="1.75"
                  stroke-linecap="round"
                  stroke-linejoin="round"
                />
              </svg>
            </span>
            <span class="about-card-item-text">
              <strong class="about-card-item-key">{{ item.label }}</strong>
              <span class="about-card-item-sep"> — </span>
              <span class="about-card-item-desc">{{ item.desc }}</span>
            </span>
          </li>
        </ul>
      </article>

      <article class="panel about-card about-card-yt">
        <header class="about-card-head">
          <div class="about-card-head-left">
            <span class="about-card-emoji about-card-emoji-yt" aria-hidden="true">
              <img :src="youtubeLogo" alt="" class="about-card-brand-logo" />
            </span>
            <div class="about-card-head-meta">
              <h3 class="about-card-title">YouTube 支持</h3>
              <span class="about-card-subtitle">高画质流合并与防风控增强</span>
            </div>
          </div>
          <div class="about-card-tags">
            <span class="about-engine-tag about-engine-tag-yt">yt-dlp</span>
            <span class="about-engine-tag about-engine-tag-yt">PO Token</span>
          </div>
        </header>
        <ul class="about-card-list">
          <li v-for="item in ytFeatureItems" :key="item.label" class="about-card-list-item">
            <span class="about-card-check about-card-check-yt" aria-hidden="true">
              <svg viewBox="0 0 16 16" fill="none">
                <path
                  d="M3.5 8.3l3 3 6-6.2"
                  stroke="currentColor"
                  stroke-width="1.75"
                  stroke-linecap="round"
                  stroke-linejoin="round"
                />
              </svg>
            </span>
            <span class="about-card-item-text">
              <strong class="about-card-item-key">{{ item.label }}</strong>
              <span class="about-card-item-sep"> — </span>
              <span class="about-card-item-desc">{{ item.desc }}</span>
            </span>
          </li>
        </ul>
      </article>
    </div>

    <!-- Disclaimer (de-emphasized 2-column compact grid) -->
    <article class="panel about-disclaimer">
      <header class="about-disclaimer-head">
        <span class="about-disclaimer-icon" aria-hidden="true">
          <svg viewBox="0 0 24 24" fill="none">
            <path d="M12 4.2L20.4 19a1.2 1.2 0 0 1-1.04 1.8H4.64A1.2 1.2 0 0 1 3.6 19L12 4.2z" stroke="currentColor" stroke-width="1.8" stroke-linejoin="round" />
            <path d="M12 9.5v4.5" stroke="currentColor" stroke-width="1.9" stroke-linecap="round" />
            <circle cx="12" cy="17" r="1" fill="currentColor" />
          </svg>
        </span>
        <h3 class="about-disclaimer-title">免责声明</h3>
        <span class="about-disclaimer-sub">请在使用前阅读</span>
      </header>
      <ol class="about-disclaimer-list">
        <li
          v-for="(item, index) in disclaimers"
          :key="item.title"
          class="about-disclaimer-list-item"
          :class="{ 'about-disclaimer-list-item-full': index === disclaimers.length - 1 }"
        >
          <span class="about-disclaimer-index" aria-hidden="true">{{ formatDisclaimerIndex(index) }}</span>
          <div class="about-disclaimer-content">
            <strong class="about-disclaimer-list-title">{{ item.title }}</strong>
            <span class="about-disclaimer-list-text">{{ item.text }}</span>
          </div>
        </li>
      </ol>
    </article>

    <Teleport to="body">
      <div
        v-if="updateDialogOpen"
        class="confirm-backdrop"
        @click="closeUpdateDialog"
      >
        <div class="confirm-panel about-update-dialog" @click.stop>
          <p class="task-title about-update-dialog-title">检查更新</p>
          <p class="helper-text">{{ updateMessage }}</p>
          <pre v-if="updateInfo?.updateAvailable && updateInfo?.notes" class="about-update-notes">{{ updateInfo.notes }}</pre>

          <div v-if="updatingApp || updateProgress" class="about-update-progress-wrap">
            <div class="about-update-progress-head">
              <span class="about-update-progress-stage">{{ updateProgress?.message || "正在准备更新..." }}</span>
              <span class="about-update-progress-percent">{{ updateProgressPercent }}%</span>
            </div>
            <div class="about-update-progress-bar">
              <div
                class="about-update-progress-fill"
                :class="{ indeterminate: updatingApp && !updateProgress?.totalBytes }"
                :style="{ width: `${updateProgressPercent}%` }"
              ></div>
            </div>
            <div v-if="updateProgressSizeLabel || updateProgressSpeedLabel" class="about-update-progress-meta">
              <span>{{ updateProgressSizeLabel }}</span>
              <span>{{ updateProgressSpeedLabel }}</span>
            </div>
          </div>

          <p v-if="updateError" class="about-update-error">{{ updateError }}</p>

          <div class="inline-actions">
            <template v-if="updatingApp">
              <button
                type="button"
                class="ghost-btn"
                :disabled="cancellingAppUpdate"
                @click="handleCancelAppUpdate"
              >
                {{ cancellingAppUpdate ? "正在取消..." : "取消下载" }}
              </button>
            </template>
            <template v-else>
              <button
                v-if="updateInfo?.updateAvailable && updateInfo?.downloadUrl"
                type="button"
                class="primary-btn"
                @click="handleDownloadAppUpdate"
              >
                {{ updateInfo.directInstaller ? (updateError ? "重试更新" : "立即更新") : "前往下载页" }}
              </button>
              <button
                v-if="updateError && updateInfo?.directInstaller && updateInfo?.downloadUrl"
                type="button"
                class="ghost-btn"
                @click="handleOpenExternalUpdateFallback"
              >
                浏览器下载
              </button>
              <button
                type="button"
                :class="updateInfo?.updateAvailable && updateInfo?.downloadUrl ? 'ghost-btn' : 'primary-btn'"
                @click="closeUpdateDialog"
              >
                {{ updateInfo?.updateAvailable && updateInfo?.downloadUrl ? "稍后再说" : "确定" }}
              </button>
            </template>
          </div>
        </div>
      </div>
    </Teleport>
  </section>
</template>
