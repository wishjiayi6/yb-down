<script setup lang="ts">
import { computed, onBeforeUnmount, onMounted, ref, watch } from "vue";
import projectLogo from "./assets/project-logo.png";
import { listen, type UnlistenFn } from "./shared/tauri/events";
import { openCompletedVideoFile, openOutputDir } from "./shared/tauri/filesystem";
import { getCurrentWindow } from "./shared/tauri/window";
import { formatBytes, normalizeThumbnailUrl } from "./features/downloader/utils/formatters";
import {
  COMPLETION_TOAST_STORAGE_KEY,
  COMPLETION_TOAST_UPDATE_EVENT,
  type CompletionToastPayload
} from "./features/app/completionToastWindow";

const AUTO_CLOSE_MS = 7000;

const payload = ref<CompletionToastPayload | null>(null);
const actionBusy = ref(false);
const hovering = ref(false);
const copiedPath = ref(false);
const coverLoadFailed = ref(false);
const countdownKey = ref(0);

let autoCloseTimer: number | null = null;
let copyResetTimer: number | null = null;
let unlistenUpdate: UnlistenFn | null = null;
let remainingMs = AUTO_CLOSE_MS;
let timerStartedAt = 0;

const statusBadgeText = computed(() => {
  if (payload.value?.kind === "failed") return "下载失败";
  if (payload.value?.kind === "all") return "全部完成";
  return "下载完成";
});

const statusTone = computed(() => {
  if (payload.value?.kind === "failed") return "failed";
  if (payload.value?.kind === "all") return "all";
  return "single";
});

const coverUrl = computed(() => {
  if (coverLoadFailed.value) return "";
  return normalizeThumbnailUrl(payload.value?.task?.thumbnail);
});

const fileSizeText = computed(() => {
  const task = payload.value?.task;
  const bytes = task?.totalBytes || task?.downloadedBytes || 0;
  if (bytes > 0) {
    return formatBytes(bytes);
  }
  return "";
});

const fullOutputDir = computed(() => {
  return (payload.value?.outputDir || payload.value?.task?.outputDir || "").trim();
});

const folderDisplayName = computed(() => {
  const dir = fullOutputDir.value;
  if (!dir) return "";
  const cleaned = dir.replace(/[\\/]+$/, "");
  if (!cleaned) return dir;
  const parts = cleaned.split(/[\\/]/).filter(Boolean);
  return parts[parts.length - 1] || cleaned;
});

const copyTargetPath = computed(() => {
  const dir = fullOutputDir.value;
  const fileName = (payload.value?.task?.fileName || payload.value?.fileName || "").trim();
  if (payload.value?.kind === "single" && dir && fileName) {
    const sep = dir.includes("\\") ? "\\" : "/";
    const normalizedDir = dir.replace(/[\\/]+$/, "");
    return `${normalizedDir}${sep}${fileName}`;
  }
  return dir || fileName;
});

const copyButtonTitle = computed(() => {
  if (copiedPath.value) return "已复制路径";
  return payload.value?.kind === "single" ? "复制文件路径" : "复制目录路径";
});

const cardThemeStyle = computed<Record<string, string>>(() => {
  const tokens = payload.value?.themeTokens;
  if (!tokens) return {};
  const style: Record<string, string> = {};
  if (tokens.cardBg) style["--toast-card-bg"] = tokens.cardBg;
  if (tokens.cardBorder) style["--toast-card-border"] = tokens.cardBorder;
  if (tokens.headingText) style["--toast-heading-text"] = tokens.headingText;
  if (tokens.softText) style["--toast-soft-text"] = tokens.softText;
  if (tokens.mutedText) style["--toast-muted-text"] = tokens.mutedText;
  if (tokens.secondaryBg) style["--toast-secondary-bg"] = tokens.secondaryBg;
  if (tokens.secondaryText) style["--toast-secondary-text"] = tokens.secondaryText;
  if (tokens.secondaryBorder) style["--toast-secondary-border"] = tokens.secondaryBorder;
  if (tokens.primaryBg) style["--toast-primary-bg"] = tokens.primaryBg;
  if (tokens.primaryText) style["--toast-primary-text"] = tokens.primaryText;
  if (tokens.chipBg) style["--toast-chip-bg"] = tokens.chipBg;
  if (tokens.chipText) style["--toast-chip-text"] = tokens.chipText;
  if (tokens.chipBorder) style["--toast-chip-border"] = tokens.chipBorder;
  if (tokens.progressBg) style["--toast-progress-bg"] = tokens.progressBg;
  return style;
});

watch(
  () => payload.value?.id,
  () => {
    coverLoadFailed.value = false;
    copiedPath.value = false;
  }
);

function clearAutoCloseTimer() {
  if (autoCloseTimer !== null) {
    window.clearTimeout(autoCloseTimer);
    autoCloseTimer = null;
  }
}

async function closeToastWindow() {
  clearAutoCloseTimer();
  try {
    await getCurrentWindow().destroy();
  } catch {
    try {
      await getCurrentWindow().close();
    } catch {
      window.close();
    }
  }
}

function startFreshCountdown() {
  clearAutoCloseTimer();
  remainingMs = AUTO_CLOSE_MS;
  countdownKey.value += 1;
  if (!hovering.value) {
    timerStartedAt = Date.now();
    autoCloseTimer = window.setTimeout(() => {
      void closeToastWindow();
    }, remainingMs);
  }
}

function handleMouseEnter() {
  if (hovering.value) return;
  hovering.value = true;
  if (autoCloseTimer !== null) {
    const elapsed = Date.now() - timerStartedAt;
    remainingMs = Math.max(400, remainingMs - elapsed);
    clearAutoCloseTimer();
  }
}

function handleMouseLeave() {
  if (!hovering.value) return;
  hovering.value = false;
  clearAutoCloseTimer();
  timerStartedAt = Date.now();
  autoCloseTimer = window.setTimeout(() => {
    void closeToastWindow();
  }, remainingMs);
}

function loadPayloadFromStorage() {
  try {
    const raw = window.localStorage.getItem(COMPLETION_TOAST_STORAGE_KEY);
    if (!raw) return;
    payload.value = JSON.parse(raw) as CompletionToastPayload;
  } catch {
    // 忽略解析异常
  }
}

async function handleOpenFile() {
  if (actionBusy.value || !payload.value?.task) return;
  actionBusy.value = true;
  clearAutoCloseTimer();
  try {
    await openCompletedVideoFile(payload.value.task);
  } catch (error) {
    console.error("打开已完成文件失败", error);
  } finally {
    actionBusy.value = false;
    void closeToastWindow();
  }
}

async function handleOpenFolder() {
  if (actionBusy.value) return;
  const targetDir = fullOutputDir.value;
  if (!targetDir) {
    void closeToastWindow();
    return;
  }
  actionBusy.value = true;
  clearAutoCloseTimer();
  try {
    await openOutputDir(targetDir);
  } catch (error) {
    console.error("打开文件夹失败", error);
  } finally {
    actionBusy.value = false;
    void closeToastWindow();
  }
}

async function handleCopyPath() {
  const target = copyTargetPath.value;
  if (!target) return;
  try {
    await navigator.clipboard.writeText(target);
  } catch {
    const input = document.createElement("textarea");
    input.value = target;
    input.style.position = "fixed";
    input.style.opacity = "0";
    document.body.appendChild(input);
    input.select();
    document.execCommand("copy");
    document.body.removeChild(input);
  }
  copiedPath.value = true;
  if (copyResetTimer !== null) {
    window.clearTimeout(copyResetTimer);
  }
  copyResetTimer = window.setTimeout(() => {
    copiedPath.value = false;
    copyResetTimer = null;
  }, 1600);
}

onMounted(async () => {
  loadPayloadFromStorage();
  startFreshCountdown();

  try {
    unlistenUpdate = await listen<CompletionToastPayload>(
      COMPLETION_TOAST_UPDATE_EVENT,
      (event) => {
        payload.value = event.payload;
        startFreshCountdown();
      }
    );
  } catch {
    // 忽略非 Tauri 环境监听异常
  }
});

onBeforeUnmount(() => {
  clearAutoCloseTimer();
  if (copyResetTimer !== null) {
    window.clearTimeout(copyResetTimer);
    copyResetTimer = null;
  }
  unlistenUpdate?.();
  unlistenUpdate = null;
});
</script>

<template>
  <div class="yb-toast-viewport">
    <div
      class="yb-toast-card"
      :class="[payload?.themeMode === 'dark' ? 'is-dark' : 'is-light', `tone-${statusTone}`]"
      :style="cardThemeStyle"
      @mouseenter="handleMouseEnter"
      @mouseleave="handleMouseLeave"
    >
      <div class="yb-toast-ambient-glow" aria-hidden="true"></div>

      <!-- 顶部极简微眉 -->
      <header class="yb-toast-header">
        <div class="yb-toast-brand">
          <img :src="projectLogo" alt="优哔Down" class="yb-toast-logo" />
          <span class="yb-toast-app-name">优哔Down</span>
          <span class="yb-toast-dot" aria-hidden="true">·</span>
          <span class="yb-toast-status-pill" :class="`tone-${statusTone}`">
            <svg v-if="statusTone === 'failed'" viewBox="0 0 16 16" aria-hidden="true">
              <circle cx="8" cy="8" r="6" />
              <line x1="8" y1="5" x2="8" y2="8.5" />
              <circle cx="8" cy="11" r="0.6" fill="currentColor" stroke="none" />
            </svg>
            <svg v-else viewBox="0 0 16 16" aria-hidden="true">
              <path d="M3.5 8.3 6.5 11.2 12.6 5" />
            </svg>
            <span>{{ statusBadgeText }}</span>
          </span>
        </div>

        <button
          type="button"
          class="yb-toast-close"
          title="关闭"
          aria-label="关闭通知"
          @click="closeToastWindow"
        >
          <svg viewBox="0 0 24 24" aria-hidden="true">
            <path d="M18 6 6 18" />
            <path d="m6 6 12 12" />
          </svg>
        </button>
      </header>

      <!-- 中部核心内容区 -->
      <div class="yb-toast-body">
        <!-- 封面缩略图（存在且加载成功时） -->
        <div v-if="coverUrl" class="yb-toast-cover-wrap">
          <img
            :src="coverUrl"
            :alt="payload?.fileName || '视频封面'"
            class="yb-toast-cover"
            referrerpolicy="no-referrer"
            @error="coverLoadFailed = true"
          />
          <span class="yb-toast-cover-badge" :class="`tone-${statusTone}`" aria-hidden="true">
            <svg v-if="statusTone === 'failed'" viewBox="0 0 16 16">
              <line x1="8" y1="4.4" x2="8" y2="8.8" />
              <circle cx="8" cy="11.4" r="0.8" fill="currentColor" stroke="none" />
            </svg>
            <svg v-else viewBox="0 0 16 16">
              <path d="M3.8 8.2 6.6 11 12.2 5.2" />
            </svg>
          </span>
        </div>

        <!-- 无封面或加载失败时回退至双层徽章 -->
        <div v-else class="yb-toast-badge-outer" :class="`tone-${statusTone}`" aria-hidden="true">
          <div class="yb-toast-badge-inner">
            <svg v-if="statusTone === 'failed'" viewBox="0 0 24 24">
              <line x1="12" y1="7.5" x2="12" y2="13" />
              <circle cx="12" cy="16.5" r="1.1" fill="currentColor" stroke="none" />
            </svg>
            <svg v-else-if="statusTone === 'all'" viewBox="0 0 24 24">
              <path d="M5 12.5 9.5 17 19 7.5" />
            </svg>
            <svg v-else viewBox="0 0 24 24">
              <path d="M5 12.5 9.5 17 19 7.5" />
            </svg>
          </div>
        </div>

        <!-- 右侧标题 + 结构化元信息微胶囊 -->
        <div class="yb-toast-copy">
          <p class="yb-toast-title" :title="payload?.fileName || undefined">
            {{ payload?.fileName || "任务已完成" }}
          </p>

          <div v-if="statusTone === 'failed' && payload?.detailLine" class="yb-toast-error-row">
            <span class="yb-toast-error-text" :title="payload.detailLine">
              {{ payload.detailLine }}
            </span>
          </div>

          <div v-else class="yb-toast-meta-pills">
            <span v-if="fileSizeText" class="yb-toast-pill yb-toast-pill-size" :title="`文件大小：${fileSizeText}`">
              <svg viewBox="0 0 24 24" aria-hidden="true">
                <path d="M14 2H6a2 2 0 0 0-2 2v16a2 2 0 0 0 2 2h12a2 2 0 0 0 2-2V8z" />
                <polyline points="14 2 14 8 20 8" />
              </svg>
              <span>{{ fileSizeText }}</span>
            </span>

            <span v-if="folderDisplayName" class="yb-toast-pill yb-toast-pill-dir" :title="fullOutputDir">
              <svg viewBox="0 0 24 24" aria-hidden="true">
                <path d="M3 7a2 2 0 0 1 2-2h4l2 2h8a2 2 0 0 1 2 2v8a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2z" />
              </svg>
              <span class="yb-toast-pill-dir-text">{{ folderDisplayName }}</span>
            </span>

            <span
              v-if="!fileSizeText && !folderDisplayName && payload?.detailLine"
              class="yb-toast-pill yb-toast-pill-dir"
              :title="payload.detailLine"
            >
              <span class="yb-toast-pill-dir-text">{{ payload.detailLine }}</span>
            </span>
          </div>
        </div>
      </div>

      <!-- 底部轻量操作栏 -->
      <footer class="yb-toast-actions">
        <template v-if="payload?.kind === 'single'">
          <button
            type="button"
            class="yb-toast-btn yb-toast-btn-primary"
            :disabled="actionBusy || !payload?.task"
            @click="handleOpenFile"
          >
            <svg viewBox="0 0 24 24" aria-hidden="true">
              <polygon points="7 5 19 12 7 19 7 5" />
            </svg>
            <span>打开文件</span>
          </button>

          <button
            type="button"
            class="yb-toast-btn yb-toast-btn-secondary"
            :disabled="actionBusy || !fullOutputDir"
            @click="handleOpenFolder"
          >
            <svg viewBox="0 0 24 24" aria-hidden="true">
              <path d="M3 7a2 2 0 0 1 2-2h4l2 2h8a2 2 0 0 1 2 2v8a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2z" />
            </svg>
            <span>打开目录</span>
          </button>

          <button
            v-if="copyTargetPath"
            type="button"
            class="yb-toast-icon-btn"
            :class="{ 'is-copied': copiedPath }"
            :title="copyButtonTitle"
            :aria-label="copyButtonTitle"
            @click="handleCopyPath"
          >
            <svg v-if="copiedPath" viewBox="0 0 24 24" aria-hidden="true">
              <path d="M5 12.5 9.5 17 19 7.5" />
            </svg>
            <svg v-else viewBox="0 0 24 24" aria-hidden="true">
              <rect x="9" y="9" width="11" height="11" rx="2" />
              <path d="M5 15H4a2 2 0 0 1-2-2V4a2 2 0 0 1 2-2h9a2 2 0 0 1 2 2v1" />
            </svg>
          </button>
        </template>

        <template v-else-if="payload?.kind === 'all'">
          <button
            type="button"
            class="yb-toast-btn yb-toast-btn-primary"
            :disabled="actionBusy || !fullOutputDir"
            @click="handleOpenFolder"
          >
            <svg viewBox="0 0 24 24" aria-hidden="true">
              <path d="M3 7a2 2 0 0 1 2-2h4l2 2h8a2 2 0 0 1 2 2v8a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2z" />
            </svg>
            <span>打开目录</span>
          </button>

          <button
            type="button"
            class="yb-toast-btn yb-toast-btn-secondary"
            @click="closeToastWindow"
          >
            <span>知道了</span>
          </button>

          <button
            v-if="copyTargetPath"
            type="button"
            class="yb-toast-icon-btn"
            :class="{ 'is-copied': copiedPath }"
            :title="copyButtonTitle"
            :aria-label="copyButtonTitle"
            @click="handleCopyPath"
          >
            <svg v-if="copiedPath" viewBox="0 0 24 24" aria-hidden="true">
              <path d="M5 12.5 9.5 17 19 7.5" />
            </svg>
            <svg v-else viewBox="0 0 24 24" aria-hidden="true">
              <rect x="9" y="9" width="11" height="11" rx="2" />
              <path d="M5 15H4a2 2 0 0 1-2-2V4a2 2 0 0 1 2-2h9a2 2 0 0 1 2 2v1" />
            </svg>
          </button>
        </template>

        <template v-else>
          <button
            v-if="fullOutputDir"
            type="button"
            class="yb-toast-btn yb-toast-btn-secondary"
            :disabled="actionBusy"
            @click="handleOpenFolder"
          >
            <svg viewBox="0 0 24 24" aria-hidden="true">
              <path d="M3 7a2 2 0 0 1 2-2h4l2 2h8a2 2 0 0 1 2 2v8a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2z" />
            </svg>
            <span>打开目录</span>
          </button>
          <button
            type="button"
            class="yb-toast-btn yb-toast-btn-secondary"
            @click="closeToastWindow"
          >
            <span>关闭</span>
          </button>
        </template>
      </footer>

      <!-- 底部内嵌倒计时条 -->
      <div class="yb-toast-timer-track" aria-hidden="true">
        <div
          :key="countdownKey"
          class="yb-toast-timer-bar"
          :class="{ paused: hovering }"
          :style="{ animationDuration: `${AUTO_CLOSE_MS}ms` }"
        ></div>
      </div>
    </div>
  </div>
</template>

<style scoped>
.yb-toast-viewport {
  width: 100vw;
  height: 100vh;
  padding: 10px 14px 18px;
  box-sizing: border-box;
  background: transparent;
  display: flex;
  align-items: stretch;
  justify-content: center;
}

.yb-toast-card {
  position: relative;
  width: 100%;
  height: 100%;
  box-sizing: border-box;
  border-radius: 18px;
  overflow: hidden;
  display: flex;
  flex-direction: column;
  justify-content: space-between;
  padding: 12px 14px 14px;
  font-family: -apple-system, BlinkMacSystemFont, "SF Pro Text", "Segoe UI Variable Text", "Segoe UI", "PingFang SC", "Microsoft YaHei UI", sans-serif;
  user-select: none;
  animation: yb-toast-enter 220ms cubic-bezier(0.16, 1, 0.3, 1) both;
}

@keyframes yb-toast-enter {
  from {
    opacity: 0;
    transform: translateY(10px) scale(0.985);
  }
  to {
    opacity: 1;
    transform: translateY(0) scale(1);
  }
}

.yb-toast-card.is-light {
  background-color: #ffffff;
  background-image: var(--toast-card-bg, linear-gradient(180deg, #ffffff 0%, #fcfbf8 100%));
  border: 1px solid var(--toast-card-border, rgba(15, 23, 42, 0.08));
  box-shadow:
    0 10px 28px rgba(15, 23, 42, 0.14),
    0 2px 6px rgba(15, 23, 42, 0.06);
  color: var(--toast-heading-text, #1e293b);
}

.yb-toast-card.is-dark {
  background-color: #141b27;
  background-image: var(--toast-card-bg, linear-gradient(180deg, #1b2434 0%, #141b27 100%));
  border: 1px solid var(--toast-card-border, rgba(148, 163, 184, 0.2));
  box-shadow:
    0 12px 28px rgba(2, 6, 23, 0.48),
    0 2px 8px rgba(2, 6, 23, 0.28);
  color: var(--toast-heading-text, #f1f5f9);
}

/* 左上角极淡氛围柔光 */
.yb-toast-ambient-glow {
  position: absolute;
  inset: 0;
  pointer-events: none;
  background: radial-gradient(circle at 0% 0%, rgba(16, 185, 129, 0.08) 0%, transparent 56%);
}

.yb-toast-card.tone-all .yb-toast-ambient-glow {
  background: radial-gradient(circle at 0% 0%, rgba(59, 130, 246, 0.08) 0%, transparent 56%);
}

.yb-toast-card.tone-failed .yb-toast-ambient-glow {
  background: radial-gradient(circle at 0% 0%, rgba(239, 68, 68, 0.08) 0%, transparent 56%);
}

.yb-toast-card.is-dark .yb-toast-ambient-glow {
  background: radial-gradient(circle at 0% 0%, rgba(16, 185, 129, 0.14) 0%, transparent 56%);
}

.yb-toast-card.is-dark.tone-all .yb-toast-ambient-glow {
  background: radial-gradient(circle at 0% 0%, rgba(59, 130, 246, 0.15) 0%, transparent 56%);
}

.yb-toast-card.is-dark.tone-failed .yb-toast-ambient-glow {
  background: radial-gradient(circle at 0% 0%, rgba(239, 68, 68, 0.15) 0%, transparent 56%);
}

/* 顶部极简微眉 */
.yb-toast-header {
  position: relative;
  z-index: 1;
  height: 24px;
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 8px;
}

.yb-toast-brand {
  display: inline-flex;
  align-items: center;
  gap: 6px;
  min-width: 0;
}

.yb-toast-logo {
  width: 18px;
  height: 18px;
  border-radius: 5px;
  object-fit: cover;
  flex: none;
}

.yb-toast-app-name {
  font-size: 12.5px;
  font-weight: 600;
  color: var(--toast-soft-text, #64748b);
  line-height: 1;
}

.is-dark .yb-toast-app-name {
  color: var(--toast-soft-text, #cbd5e1);
}

.yb-toast-dot {
  font-size: 12px;
  color: #cbd5e1;
  line-height: 1;
}

.is-dark .yb-toast-dot {
  color: #475569;
}

.yb-toast-status-pill {
  display: inline-flex;
  align-items: center;
  gap: 4px;
  height: 20px;
  padding: 0 8px;
  border-radius: 999px;
  font-size: 11.5px;
  font-weight: 600;
  line-height: 1;
}

.yb-toast-status-pill svg {
  width: 11px;
  height: 11px;
  fill: none;
  stroke: currentColor;
  stroke-width: 2.2;
  stroke-linecap: round;
  stroke-linejoin: round;
  flex: none;
}

.yb-toast-status-pill.tone-single {
  background: #ecfdf5;
  color: #059669;
}

.yb-toast-status-pill.tone-all {
  background: #eff6ff;
  color: #2563eb;
}

.yb-toast-status-pill.tone-failed {
  background: #fef2f2;
  color: #dc2626;
}

.is-dark .yb-toast-status-pill.tone-single {
  background: rgba(16, 185, 129, 0.16);
  color: #6ee7b7;
}

.is-dark .yb-toast-status-pill.tone-all {
  background: rgba(59, 130, 246, 0.2);
  color: #93c5fd;
}

.is-dark .yb-toast-status-pill.tone-failed {
  background: rgba(239, 68, 68, 0.2);
  color: #fca5a5;
}

.yb-toast-close {
  width: 24px;
  height: 24px;
  padding: 0;
  border: none;
  border-radius: 999px;
  background: transparent;
  color: #94a3b8;
  display: inline-flex;
  align-items: center;
  justify-content: center;
  cursor: pointer;
  flex: none;
  transition: background 0.15s ease, color 0.15s ease, transform 0.14s ease;
}

.yb-toast-close svg {
  width: 13px;
  height: 13px;
  fill: none;
  stroke: currentColor;
  stroke-width: 2.2;
  stroke-linecap: round;
  stroke-linejoin: round;
}

.yb-toast-close:hover {
  background: #f1f5f9;
  color: #334155;
}

.is-dark .yb-toast-close:hover {
  background: rgba(255, 255, 255, 0.1);
  color: #f8fafc;
}

.yb-toast-close:active {
  transform: scale(0.92);
}

/* 中部核心内容区 */
.yb-toast-body {
  position: relative;
  z-index: 1;
  display: flex;
  align-items: center;
  gap: 12px;
  min-width: 0;
  margin: 6px 0 8px;
}

/* 有封面时：84x56 封面图 + 右下角 20x20 勾选徽章 */
.yb-toast-cover-wrap {
  position: relative;
  width: 84px;
  height: 56px;
  flex: 0 0 84px;
  border-radius: 10px;
}

.yb-toast-cover {
  width: 100%;
  height: 100%;
  border-radius: 10px;
  object-fit: cover;
  display: block;
  box-shadow: inset 0 0 0 1px rgba(15, 23, 42, 0.08);
  border: 1px solid rgba(15, 23, 42, 0.08);
  box-sizing: border-box;
}

.is-dark .yb-toast-cover {
  border-color: rgba(148, 163, 184, 0.2);
}

.yb-toast-cover-badge {
  position: absolute;
  right: -4px;
  bottom: -4px;
  width: 20px;
  height: 20px;
  border-radius: 999px;
  display: inline-flex;
  align-items: center;
  justify-content: center;
  border: 2px solid #ffffff;
  box-sizing: border-box;
  color: #ffffff;
  box-shadow: 0 2px 6px rgba(16, 185, 129, 0.35);
}

.is-dark .yb-toast-cover-badge {
  border-color: #161e2c;
}

.yb-toast-cover-badge.tone-single {
  background: #10b981;
}

.yb-toast-cover-badge.tone-all {
  background: #3b82f6;
  box-shadow: 0 2px 6px rgba(59, 130, 246, 0.35);
}

.yb-toast-cover-badge.tone-failed {
  background: #ef4444;
  box-shadow: 0 2px 6px rgba(239, 68, 68, 0.35);
}

.yb-toast-cover-badge svg {
  width: 11px;
  height: 11px;
  fill: none;
  stroke: currentColor;
  stroke-width: 2.5;
  stroke-linecap: round;
  stroke-linejoin: round;
}

/* 无封面时：双层成功徽章 */
.yb-toast-badge-outer {
  width: 52px;
  height: 52px;
  flex: 0 0 52px;
  border-radius: 14px;
  display: grid;
  place-items: center;
  box-sizing: border-box;
}

.yb-toast-badge-outer.tone-single {
  background: #ecfdf5;
  border: 1px solid #d1fae5;
}

.yb-toast-badge-outer.tone-all {
  background: #eff6ff;
  border: 1px solid #dbeafe;
}

.yb-toast-badge-outer.tone-failed {
  background: #fef2f2;
  border: 1px solid #fee2e2;
}

.is-dark .yb-toast-badge-outer.tone-single {
  background: rgba(16, 185, 129, 0.14);
  border-color: rgba(52, 211, 153, 0.28);
}

.is-dark .yb-toast-badge-outer.tone-all {
  background: rgba(59, 130, 246, 0.16);
  border-color: rgba(96, 165, 250, 0.3);
}

.is-dark .yb-toast-badge-outer.tone-failed {
  background: rgba(239, 68, 68, 0.16);
  border-color: rgba(248, 113, 113, 0.3);
}

.yb-toast-badge-inner {
  width: 32px;
  height: 32px;
  border-radius: 999px;
  display: grid;
  place-items: center;
  color: #ffffff;
  background: linear-gradient(135deg, #10b981 0%, #059669 100%);
  box-shadow: 0 4px 10px rgba(16, 185, 129, 0.32);
}

.yb-toast-badge-outer.tone-all .yb-toast-badge-inner {
  background: linear-gradient(135deg, #3b82f6 0%, #2563eb 100%);
  box-shadow: 0 4px 10px rgba(37, 99, 235, 0.3);
}

.yb-toast-badge-outer.tone-failed .yb-toast-badge-inner {
  background: linear-gradient(135deg, #f87171 0%, #dc2626 100%);
  box-shadow: 0 4px 10px rgba(220, 38, 38, 0.3);
}

.yb-toast-badge-inner svg {
  width: 17px;
  height: 17px;
  fill: none;
  stroke: currentColor;
  stroke-width: 2.6;
  stroke-linecap: round;
  stroke-linejoin: round;
}

/* 右侧标题与元信息 */
.yb-toast-copy {
  flex: 1 1 auto;
  min-width: 0;
  display: flex;
  flex-direction: column;
}

.yb-toast-title {
  margin: 0;
  font-size: 13.5px;
  font-weight: 600;
  line-height: 1.42;
  color: var(--toast-heading-text, #1e293b);
  display: -webkit-box;
  -webkit-box-orient: vertical;
  -webkit-line-clamp: 2;
  overflow: hidden;
  word-break: break-word;
}

.is-dark .yb-toast-title {
  color: var(--toast-heading-text, #f8fafc);
}

.yb-toast-meta-pills {
  margin-top: 6px;
  display: flex;
  align-items: center;
  gap: 6px;
  min-width: 0;
}

.yb-toast-pill {
  display: inline-flex;
  align-items: center;
  gap: 4px;
  height: 20px;
  padding: 0 6px;
  border-radius: 6px;
  font-size: 11.5px;
  line-height: 1;
  min-width: 0;
}

.yb-toast-pill svg {
  width: 11px;
  height: 11px;
  fill: none;
  stroke: currentColor;
  stroke-width: 2;
  stroke-linecap: round;
  stroke-linejoin: round;
  flex: none;
}

.yb-toast-pill-size {
  flex: none;
  background: var(--toast-chip-bg, #f1f5f9);
  border: 1px solid var(--toast-chip-border, transparent);
  color: var(--toast-chip-text, #475569);
  font-variant-numeric: tabular-nums;
}

.yb-toast-pill-dir {
  flex: 0 1 auto;
  background: var(--toast-chip-bg, #f8f7f4);
  border: 1px solid var(--toast-chip-border, transparent);
  color: var(--toast-muted-text, #64748b);
  overflow: hidden;
}

.yb-toast-pill-dir-text {
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.is-dark .yb-toast-pill-size {
  background: var(--toast-chip-bg, rgba(148, 163, 184, 0.14));
  border-color: var(--toast-chip-border, transparent);
  color: var(--toast-chip-text, #cbd5e1);
}

.is-dark .yb-toast-pill-dir {
  background: var(--toast-chip-bg, rgba(148, 163, 184, 0.1));
  border-color: var(--toast-chip-border, transparent);
  color: var(--toast-muted-text, #94a3b8);
}

.yb-toast-error-row {
  margin-top: 5px;
  min-width: 0;
}

.yb-toast-error-text {
  display: block;
  font-size: 11.5px;
  line-height: 1.35;
  color: #dc2626;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.is-dark .yb-toast-error-text {
  color: #fca5a5;
}

/* 底部轻量操作栏 */
.yb-toast-actions {
  position: relative;
  z-index: 1;
  display: flex;
  align-items: center;
  gap: 8px;
}

.yb-toast-btn {
  height: 34px;
  padding: 0 12px;
  border-radius: 10px;
  display: inline-flex;
  align-items: center;
  justify-content: center;
  gap: 6px;
  font-size: 13px;
  font-weight: 500;
  line-height: 1;
  cursor: pointer;
  transition:
    background 0.15s ease,
    border-color 0.15s ease,
    color 0.15s ease,
    box-shadow 0.15s ease,
    filter 0.15s ease,
    transform 0.12s ease;
}

.yb-toast-btn svg {
  width: 14px;
  height: 14px;
  fill: none;
  stroke: currentColor;
  stroke-width: 2;
  stroke-linecap: round;
  stroke-linejoin: round;
  flex: none;
}

.yb-toast-btn:active:not(:disabled),
.yb-toast-icon-btn:active:not(:disabled) {
  transform: scale(0.98);
}

.yb-toast-btn:disabled,
.yb-toast-icon-btn:disabled {
  opacity: 0.45;
  cursor: not-allowed;
}

.yb-toast-btn-primary {
  flex: 1.15 1 0;
  border: none;
  background: var(--toast-primary-bg, linear-gradient(135deg, #2563eb 0%, #3b82f6 100%));
  color: var(--toast-primary-text, #ffffff);
  box-shadow: 0 4px 12px rgba(37, 99, 235, 0.22);
}

.yb-toast-btn-primary:hover:not(:disabled) {
  filter: brightness(1.06);
  box-shadow: 0 6px 14px rgba(37, 99, 235, 0.28);
}

.yb-toast-btn-secondary {
  flex: 1 1 0;
  border: 1px solid var(--toast-secondary-border, #eae6df);
  background: var(--toast-secondary-bg, #f8f7f4);
  color: var(--toast-secondary-text, #334155);
}

.yb-toast-btn-secondary:hover:not(:disabled) {
  background: #eff6ff;
  border-color: #bfdbfe;
  color: #2563eb;
}

.is-dark .yb-toast-btn-secondary {
  border-color: var(--toast-secondary-border, rgba(148, 163, 184, 0.2));
  background: var(--toast-secondary-bg, rgba(30, 41, 59, 0.72));
  color: var(--toast-secondary-text, #e2e8f0);
}

.is-dark .yb-toast-btn-secondary:hover:not(:disabled) {
  background: rgba(37, 99, 235, 0.2);
  border-color: rgba(96, 165, 250, 0.45);
  color: #93c5fd;
}

/* 迷你复制路径图标按钮 */
.yb-toast-icon-btn {
  width: 34px;
  height: 34px;
  flex: 0 0 34px;
  padding: 0;
  border-radius: 10px;
  border: 1px solid var(--toast-secondary-border, #eae6df);
  background: var(--toast-secondary-bg, #f8f7f4);
  color: var(--toast-secondary-text, #334155);
  display: inline-flex;
  align-items: center;
  justify-content: center;
  cursor: pointer;
  transition:
    background 0.15s ease,
    border-color 0.15s ease,
    color 0.15s ease,
    transform 0.12s ease;
}

.yb-toast-icon-btn svg {
  width: 14px;
  height: 14px;
  fill: none;
  stroke: currentColor;
  stroke-width: 2;
  stroke-linecap: round;
  stroke-linejoin: round;
}

.yb-toast-icon-btn:hover:not(:disabled) {
  background: #eff6ff;
  border-color: #bfdbfe;
  color: #2563eb;
}

.yb-toast-icon-btn.is-copied {
  background: #ecfdf5;
  border-color: #a7f3d0;
  color: #059669;
}

.is-dark .yb-toast-icon-btn {
  border-color: var(--toast-secondary-border, rgba(148, 163, 184, 0.2));
  background: var(--toast-secondary-bg, rgba(30, 41, 59, 0.72));
  color: var(--toast-secondary-text, #e2e8f0);
}

.is-dark .yb-toast-icon-btn:hover:not(:disabled) {
  background: rgba(37, 99, 235, 0.2);
  border-color: rgba(96, 165, 250, 0.45);
  color: #93c5fd;
}

.is-dark .yb-toast-icon-btn.is-copied {
  background: rgba(16, 185, 129, 0.18);
  border-color: rgba(52, 211, 153, 0.4);
  color: #6ee7b7;
}

/* 底部内嵌倒计时条 */
.yb-toast-timer-track {
  position: absolute;
  left: 0;
  right: 0;
  bottom: 0;
  height: 3px;
  background: rgba(15, 23, 42, 0.05);
  overflow: hidden;
}

.is-dark .yb-toast-timer-track {
  background: rgba(255, 255, 255, 0.06);
}

.yb-toast-timer-bar {
  width: 100%;
  height: 100%;
  transform-origin: left center;
  background: var(--toast-progress-bg, linear-gradient(90deg, #10b981 0%, #3b82f6 100%));
  animation-name: yb-toast-countdown;
  animation-timing-function: linear;
  animation-fill-mode: forwards;
}

.yb-toast-card.tone-failed .yb-toast-timer-bar {
  background: linear-gradient(90deg, #f87171 0%, #ef4444 100%);
}

.yb-toast-timer-bar.paused {
  animation-play-state: paused;
}

@keyframes yb-toast-countdown {
  from {
    transform: scaleX(1);
  }
  to {
    transform: scaleX(0);
  }
}
</style>
