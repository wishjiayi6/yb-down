<script setup lang="ts">
import { computed, nextTick, onBeforeUnmount, onMounted, ref, watch } from "vue";
import { diagnoseYoutubePoTokenProvider, getYtDlpPluginRuntime } from "../../../shared/tauri/environment";
import denoToolLogo from "../../../assets/settings/tool/deno.png";
import ffmpegToolLogo from "../../../assets/settings/tool/ffmpeg.png";
import poTokenProviderToolLogo from "../../../assets/settings/tool/po_token provider.png";
import ytDlpToolLogo from "../../../assets/settings/tool/yt_dlp.png";
import CenteredSelect from "../../download/components/CenteredSelect.vue";
import type {
  ToolUpdateMirror,
  ToolUpdateState,
  YtDlpPluginRuntimeInfo,
  YtDlpPoTokenDiagnostic,
  YtDlpUpdateChannel
} from "../../downloader/types";
import { pickSettingsContextBindings, useSettingsPageContext } from "../context/settingsPageContext";
import { formatToolUpdatePercent, toolUpdateMirrorOptions } from "./settingsPageOptions";

const props = useSettingsPageContext();
const {
  onInstallToolUpdate,
  onInstallYtDlpChannelUpdate,
  onRefreshToolUpdate,
  onRefreshYtDlpChannelUpdate,
  onUpdateToolUpdateMirror,
  toolUpdates,
  updateMirror,
  youtubePoTokenProviderEnabled,
  ytDlpNightlyUpdate,
  ytDlpStableUpdate
} = pickSettingsContextBindings(props, [
  "onInstallToolUpdate",
  "onInstallYtDlpChannelUpdate",
  "onRefreshToolUpdate",
  "onRefreshYtDlpChannelUpdate",
  "onUpdateToolUpdateMirror",
  "toolUpdates",
  "updateMirror",
  "youtubePoTokenProviderEnabled",
  "ytDlpNightlyUpdate",
  "ytDlpStableUpdate"
] as const);

const ytDlpChannelDialogOpen = ref(false);
const ffmpegDialogOpen = ref(false);
const denoDialogOpen = ref(false);
const poTokenRuntimeDialogOpen = ref(false);
const ytDlpDialogActiveChannel = ref<YtDlpUpdateChannel>("stable");

const ytDlpChannelDialogRef = ref<HTMLElement | null>(null);
const ffmpegDialogRef = ref<HTMLElement | null>(null);
const denoDialogRef = ref<HTMLElement | null>(null);
const poTokenDialogRef = ref<HTMLElement | null>(null);

const ytDlpChannelDialogPosition = ref({ x: 0, y: 0 });
const ffmpegDialogPosition = ref({ x: 0, y: 0 });
const denoDialogPosition = ref({ x: 0, y: 0 });
const poTokenDialogPosition = ref({ x: 0, y: 0 });

const ytDlpChannelDialogDragging = ref(false);
const ffmpegDialogDragging = ref(false);
const denoDialogDragging = ref(false);
const poTokenDialogDragging = ref(false);

const ytDlpPluginRuntime = ref<YtDlpPluginRuntimeInfo | null>(null);
const ytDlpPluginRuntimeLoading = ref(false);
const ytDlpPluginRuntimeError = ref("");
const poTokenDiagnostic = ref<YtDlpPoTokenDiagnostic | null>(null);
const poTokenDiagnosticLoading = ref(false);
const poTokenDiagnosticError = ref("");
const copiedServerUrl = ref(false);
const copiedDiagLog = ref(false);
let copyServerUrlTimer: number | null = null;
let copyDiagLogTimer: number | null = null;

type LocalToolDialogKey = "yt-dlp" | "ffmpeg" | "deno" | "po-token";
let activeDrag: { key: LocalToolDialogKey; pointerId: number; offsetX: number; offsetY: number } | null = null;

function getDialogBinding(key: LocalToolDialogKey) {
  switch (key) {
    case "yt-dlp":
      return { open: ytDlpChannelDialogOpen, el: ytDlpChannelDialogRef, pos: ytDlpChannelDialogPosition, dragging: ytDlpChannelDialogDragging };
    case "ffmpeg":
      return { open: ffmpegDialogOpen, el: ffmpegDialogRef, pos: ffmpegDialogPosition, dragging: ffmpegDialogDragging };
    case "deno":
      return { open: denoDialogOpen, el: denoDialogRef, pos: denoDialogPosition, dragging: denoDialogDragging };
    case "po-token":
      return { open: poTokenRuntimeDialogOpen, el: poTokenDialogRef, pos: poTokenDialogPosition, dragging: poTokenDialogDragging };
  }
}

function clampPos(key: LocalToolDialogKey, nextX: number, nextY: number) {
  const el = getDialogBinding(key).el.value;
  const w = el?.offsetWidth ?? 400;
  const h = el?.offsetHeight ?? 360;
  const pad = 16;
  return {
    x: Math.min(Math.max(pad, nextX), Math.max(pad, window.innerWidth - w - pad)),
    y: Math.min(Math.max(pad, nextY), Math.max(pad, window.innerHeight - h - pad))
  };
}

async function centerDialog(key: LocalToolDialogKey) {
  await nextTick();
  const binding = getDialogBinding(key);
  const el = binding.el.value;
  if (!el) return;
  binding.pos.value = clampPos(
    key,
    Math.round((window.innerWidth - el.offsetWidth) / 2),
    Math.round((window.innerHeight - el.offsetHeight) / 2)
  );
}

function stopDraggingForKey(key: LocalToolDialogKey) {
  if (activeDrag?.key !== key) return;
  activeDrag = null;
  getDialogBinding(key).dragging.value = false;
}

function handleDialogDragStart(key: LocalToolDialogKey, event: PointerEvent) {
  if (event.button !== 0) return;
  const target = event.target as HTMLElement | null;
  if (target?.closest("button, input, select, textarea, a")) return;
  const binding = getDialogBinding(key);
  activeDrag = {
    key,
    pointerId: event.pointerId,
    offsetX: event.clientX - binding.pos.value.x,
    offsetY: event.clientY - binding.pos.value.y
  };
  binding.dragging.value = true;
  (event.currentTarget as HTMLElement | null)?.setPointerCapture?.(event.pointerId);
}

function handleDialogPointerMove(event: PointerEvent) {
  if (!activeDrag || activeDrag.pointerId !== event.pointerId) return;
  const binding = getDialogBinding(activeDrag.key);
  binding.pos.value = clampPos(
    activeDrag.key,
    event.clientX - activeDrag.offsetX,
    event.clientY - activeDrag.offsetY
  );
}

function handleDialogPointerUp(event: PointerEvent) {
  if (!activeDrag || activeDrag.pointerId !== event.pointerId) return;
  stopDraggingForKey(activeDrag.key);
}

function handleWindowResize() {
  for (const key of ["yt-dlp", "ffmpeg", "deno", "po-token"] as const) {
    const binding = getDialogBinding(key);
    if (binding.open.value) {
      binding.pos.value = clampPos(key, binding.pos.value.x, binding.pos.value.y);
    }
  }
}

onMounted(() => {
  window.addEventListener("resize", handleWindowResize);
});

onBeforeUnmount(() => {
  window.removeEventListener("resize", handleWindowResize);
  if (copyServerUrlTimer !== null) window.clearTimeout(copyServerUrlTimer);
  if (copyDiagLogTimer !== null) window.clearTimeout(copyDiagLogTimer);
});

function formatDialogVersion(raw?: string | null, emptyLabel = "未安装"): string {
  const value = (raw || "").trim();
  if (!value) return emptyLabel;
  return /^v/i.test(value) ? value : `v${value}`;
}

function getUpdateStatusTone(state: ToolUpdateState): "available" | "latest" | "error" | "idle" {
  if (state.updateAvailable) return "available";
  const msg = (state.message || "").trim();
  if (msg.includes("当前已是最新版本") || msg.includes("已是最新")) return "latest";
  if (msg.includes("失败") || msg.includes("错误") || msg.includes("超时") || msg.includes("异常")) return "error";
  return "idle";
}

function parseDiagnosticDetail(raw: string): { tone: "success" | "info" | "error" | "warn"; text: string } {
  const trimmed = raw.trim();
  if (/^[✅✔☑]/.test(trimmed)) {
    return { tone: "success", text: trimmed.replace(/^[✅✔☑]\ufe0f?\s*/, "") };
  }
  if (/^[❌✖✕]/.test(trimmed)) {
    return { tone: "error", text: trimmed.replace(/^[❌✖✕]\ufe0f?\s*/, "") };
  }
  if (/^[⚠]/.test(trimmed)) {
    return { tone: "warn", text: trimmed.replace(/^[⚠]\ufe0f?\s*/, "") };
  }
  if (/^[ℹ]/.test(trimmed)) {
    return { tone: "info", text: trimmed.replace(/^[ℹ]\ufe0f?\s*/, "") };
  }
  if (trimmed.includes("失败") || trimmed.includes("不可连通") || trimmed.includes("缺失") || trimmed.includes("未就绪")) {
    return { tone: "error", text: trimmed };
  }
  if (trimmed.includes("已开启") || trimmed.includes("就绪") || trimmed.includes("成功") || trimmed.includes("可连通")) {
    return { tone: "success", text: trimmed };
  }
  return { tone: "info", text: trimmed };
}

function getDiagnosticSummaryTone(): "success" | "warn" | "error" {
  if (poTokenDiagnosticError.value) return "error";
  const diag = poTokenDiagnostic.value;
  if (!diag) return "warn";
  const summary = diag.summary || "";
  if (summary.includes("失败") || summary.includes("不可用") || summary.includes("异常")) return "error";
  if (diag.providerReachable && youtubePoTokenProviderEnabled.value) return "success";
  return "warn";
}

const diagnosticLogLines = computed(() => {
  const raw = poTokenDiagnostic.value?.logExcerpt || "";
  if (!raw) return [];
  return raw.split(/\r?\n/).map((line, index) => {
    let tone: "error" | "warn" | "debug" | "normal" = "normal";
    if (/\bERROR\b|Traceback|Exception/i.test(line)) {
      tone = "error";
    } else if (/\bWARNING\b|WARN\b/i.test(line)) {
      tone = "warn";
    } else if (/^\[debug\]/i.test(line.trim())) {
      tone = "debug";
    }
    return { index, line, tone };
  });
});

async function copyTextToClipboard(text: string): Promise<boolean> {
  if (!text) return false;
  try {
    await navigator.clipboard.writeText(text);
    return true;
  } catch {
    return false;
  }
}

async function handleCopyServerUrl() {
  const url = ytDlpPluginRuntime.value?.providerServerUrlHint?.trim();
  if (!url) return;
  if (await copyTextToClipboard(url)) {
    copiedServerUrl.value = true;
    if (copyServerUrlTimer !== null) window.clearTimeout(copyServerUrlTimer);
    copyServerUrlTimer = window.setTimeout(() => {
      copiedServerUrl.value = false;
    }, 1800);
  }
}

async function handleCopyDiagnosticLog() {
  const log = poTokenDiagnostic.value?.logExcerpt;
  if (!log) return;
  if (await copyTextToClipboard(log)) {
    copiedDiagLog.value = true;
    if (copyDiagLogTimer !== null) window.clearTimeout(copyDiagLogTimer);
    copyDiagLogTimer = window.setTimeout(() => {
      copiedDiagLog.value = false;
    }, 1800);
  }
}

async function handleFullPoTokenRecheck() {
  await refreshYtDlpPluginRuntime();
  await runPoTokenDiagnostic();
}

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

function selectedDenoUpdateState() {
  return denoToolUpdateState.value;
}

function hasToolUpdateBadge(state: ToolUpdateState) {
  return state.updateAvailable;
}

function dialogYtDlpUpdateState() {
  return ytDlpDialogActiveChannel.value === "stable"
    ? props.ytDlpStableUpdate
    : props.ytDlpNightlyUpdate;
}

function selectYtDlpDialogChannel(channel: YtDlpUpdateChannel) {
  ytDlpDialogActiveChannel.value = channel;
  const state = channel === "stable" ? props.ytDlpStableUpdate : props.ytDlpNightlyUpdate;
  if (!state.checking && !state.updating) {
    props.onRefreshYtDlpChannelUpdate(channel);
  }
}

function ytDlpUpdateMessageClass(message?: string) {
  if (message?.includes("当前已是最新版本")) {
    return "tool-update-message-current";
  }
  if (message?.includes("检测到新版本")) {
    return "tool-update-message-available";
  }
  return "";
}

function toolUpdateMessageClass(message?: string) {
  return ytDlpUpdateMessageClass(message);
}

function openYtDlpChannelDialog(initialChannel: YtDlpUpdateChannel) {
  ytDlpDialogActiveChannel.value = initialChannel;
  ytDlpChannelDialogOpen.value = true;
  props.onRefreshYtDlpChannelUpdate(ytDlpDialogActiveChannel.value);
  void centerDialog("yt-dlp");
}

function closeYtDlpChannelDialog() {
  ytDlpChannelDialogOpen.value = false;
  stopDraggingForKey("yt-dlp");
}

function openFfmpegDialog() {
  ffmpegDialogOpen.value = true;
  props.onRefreshToolUpdate("ffmpeg");
  void centerDialog("ffmpeg");
}

function closeFfmpegDialog() {
  ffmpegDialogOpen.value = false;
  stopDraggingForKey("ffmpeg");
}

function openDenoDialog() {
  denoDialogOpen.value = true;
  props.onRefreshToolUpdate("deno");
  void centerDialog("deno");
}

function closeDenoDialog() {
  denoDialogOpen.value = false;
  stopDraggingForKey("deno");
}

async function refreshYtDlpPluginRuntime() {
  ytDlpPluginRuntimeLoading.value = true;
  ytDlpPluginRuntimeError.value = "";
  try {
    ytDlpPluginRuntime.value = await getYtDlpPluginRuntime();
  } catch (error) {
    ytDlpPluginRuntimeError.value = error instanceof Error ? error.message : String(error);
  } finally {
    ytDlpPluginRuntimeLoading.value = false;
  }
}

async function runPoTokenDiagnostic() {
  poTokenDiagnosticLoading.value = true;
  poTokenDiagnosticError.value = "";
  try {
    const result = await diagnoseYoutubePoTokenProvider();
    poTokenDiagnostic.value = result;
    if (ytDlpPluginRuntime.value) {
      ytDlpPluginRuntime.value = {
        ...ytDlpPluginRuntime.value,
        bgutilProviderRunning: result.providerReachable,
        providerError: result.providerReachable ? null : ytDlpPluginRuntime.value.providerError
      };
    }
  } catch (error) {
    poTokenDiagnostic.value = null;
    poTokenDiagnosticError.value = error instanceof Error ? error.message : String(error);
  } finally {
    poTokenDiagnosticLoading.value = false;
  }
}

async function openPoTokenRuntimeDialog() {
  poTokenRuntimeDialogOpen.value = true;
  poTokenDiagnostic.value = null;
  poTokenDiagnosticError.value = "";
  await nextTick();
  await centerDialog("po-token");
  await refreshYtDlpPluginRuntime();
  await runPoTokenDiagnostic();
}

function closePoTokenRuntimeDialog() {
  poTokenRuntimeDialogOpen.value = false;
  stopDraggingForKey("po-token");
}

async function refreshPoTokenRuntimeIfOpen() {
  if (poTokenRuntimeDialogOpen.value) {
    await refreshYtDlpPluginRuntime();
  }
}

watch(ytDlpChannelDialogOpen, (open) => {
  if (open && !ytDlpChannelDialogDragging.value) {
    void centerDialog("yt-dlp");
  }
});

watch(ffmpegDialogOpen, (open) => {
  if (open && !ffmpegDialogDragging.value) {
    void centerDialog("ffmpeg");
  }
});

watch(denoDialogOpen, (open) => {
  if (open && !denoDialogDragging.value) {
    void centerDialog("deno");
  }
});

watch(poTokenRuntimeDialogOpen, (open) => {
  if (open && !poTokenDialogDragging.value) {
    void centerDialog("po-token");
  }
});

defineExpose({
  openYtDlpChannelDialog,
  openFfmpegDialog,
  openDenoDialog,
  openPoTokenRuntimeDialog,
  refreshPoTokenRuntimeIfOpen,
  ytDlpPluginRuntimeLoading
});
</script>

<template>
  <!-- yt-dlp 更新弹窗 -->
  <div
      v-if="ytDlpChannelDialogOpen"
      class="tld-backdrop"
      @click="closeYtDlpChannelDialog"
  >
    <div
        ref="ytDlpChannelDialogRef"
        class="tld-dialog tld-dialog-update"
        data-update-dialog="yt-dlp"
        :class="{ dragging: ytDlpChannelDialogDragging }"
        :style="{ left: `${ytDlpChannelDialogPosition.x}px`, top: `${ytDlpChannelDialogPosition.y}px` }"
        role="dialog"
        aria-modal="true"
        aria-label="yt-dlp 更新"
        @pointermove="handleDialogPointerMove"
        @pointerup="handleDialogPointerUp"
        @pointercancel="handleDialogPointerUp"
        @click.stop
    >
      <header class="tld-header dialog-drag-handle" @pointerdown="handleDialogDragStart('yt-dlp', $event)">
        <div class="tld-header-left">
          <span class="tld-header-icon" aria-hidden="true">
            <img :src="ytDlpToolLogo" alt="" class="tld-header-icon-img" />
          </span>
          <div class="tld-header-copy">
            <h3 class="tld-title">yt-dlp 更新</h3>
            <p class="tld-subtitle">管理视频解析核心通道与版本更新</p>
          </div>
        </div>
        <button class="tld-close-btn" type="button" title="关闭" aria-label="关闭 yt-dlp 更新弹窗" @click="closeYtDlpChannelDialog">
          <svg viewBox="0 0 18 18" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" aria-hidden="true">
            <path d="M4.5 4.5 13.5 13.5M13.5 4.5l-9 9" />
          </svg>
        </button>
      </header>

      <div class="tld-body">
        <!-- 更新通道双卡 -->
        <div class="tld-field">
          <span class="tld-field-label">更新通道</span>
          <div class="tld-channel-grid" role="tablist" aria-label="yt-dlp 更新通道">
            <button
                type="button"
                role="tab"
                class="tld-channel-card"
                :class="{ active: ytDlpDialogActiveChannel === 'stable' }"
                :aria-selected="ytDlpDialogActiveChannel === 'stable'"
                @click="selectYtDlpDialogChannel('stable')"
            >
              <span class="tld-channel-top">
                <span class="tld-channel-title">yt-dlp stable</span>
                <span class="tld-channel-rec">推荐</span>
              </span>
              <span class="tld-channel-sub">稳定版通道</span>
              <span v-if="ytDlpStableUpdate.updateAvailable" class="tld-channel-new">NEW</span>
              <span v-if="ytDlpDialogActiveChannel === 'stable'" class="tld-channel-check" aria-hidden="true">
                <svg viewBox="0 0 12 12" fill="none" stroke="currentColor" stroke-width="2.1" stroke-linecap="round" stroke-linejoin="round">
                  <path d="m2.4 6.2 2.4 2.4 4.8-4.8" />
                </svg>
              </span>
            </button>

            <button
                type="button"
                role="tab"
                class="tld-channel-card"
                :class="{ active: ytDlpDialogActiveChannel === 'nightly' }"
                :aria-selected="ytDlpDialogActiveChannel === 'nightly'"
                @click="selectYtDlpDialogChannel('nightly')"
            >
              <span class="tld-channel-top">
                <span class="tld-channel-title">yt-dlp nightly</span>
              </span>
              <span class="tld-channel-sub">每日构建通道</span>
              <span v-if="ytDlpNightlyUpdate.updateAvailable" class="tld-channel-new">NEW</span>
              <span v-if="ytDlpDialogActiveChannel === 'nightly'" class="tld-channel-check" aria-hidden="true">
                <svg viewBox="0 0 12 12" fill="none" stroke="currentColor" stroke-width="2.1" stroke-linecap="round" stroke-linejoin="round">
                  <path d="m2.4 6.2 2.4 2.4 4.8-4.8" />
                </svg>
              </span>
            </button>
          </div>
        </div>

        <!-- 更新线路 -->
        <div class="tld-field">
          <span class="tld-field-label">更新线路</span>
          <CenteredSelect
              class="tld-select"
              :model-value="updateMirror"
              :options="toolUpdateMirrorOptions"
              @update:model-value="onUpdateToolUpdateMirror($event as ToolUpdateMirror)"
          />
        </div>

        <!-- 左右版本对比仪表卡 -->
        <div class="tld-version-card">
          <div class="tld-version-compare">
            <div class="tld-ver-col">
              <span class="tld-ver-label">当前版本</span>
              <span class="tld-ver-num">{{ formatDialogVersion(dialogYtDlpUpdateState().installedVersion, "未安装") }}</span>
            </div>
            <span :class="['tld-ver-arrow', { 'is-upgrade': dialogYtDlpUpdateState().updateAvailable }]" aria-hidden="true">
              <svg viewBox="0 0 20 20" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round">
                <path d="M4.5 10h11M11.2 5.8 15.5 10l-4.3 4.2" />
              </svg>
            </span>
            <div class="tld-ver-col">
              <span class="tld-ver-label">最新版本</span>
              <span :class="['tld-ver-num', { 'is-highlight': dialogYtDlpUpdateState().updateAvailable }]">
                {{ formatDialogVersion(dialogYtDlpUpdateState().latestVersion, "未获取") }}
              </span>
            </div>
          </div>

          <div class="tld-version-status-area">
            <!-- 进度态与静态状态严格互斥 -->
            <div v-if="dialogYtDlpUpdateState().checking || dialogYtDlpUpdateState().updating" class="tld-progress-wrap">
              <div class="tld-progress-head">
                <span class="tld-progress-text">
                  {{ dialogYtDlpUpdateState().progressMessage || (dialogYtDlpUpdateState().checking ? "正在检查更新..." : "准备更新...") }}
                </span>
                <span class="tld-progress-pct">{{ formatToolUpdatePercent(dialogYtDlpUpdateState().progress) }}%</span>
              </div>
              <div class="tld-progress-track">
                <div class="tld-progress-fill" :style="{ width: `${dialogYtDlpUpdateState().progress || 0}%` }"></div>
              </div>
            </div>

            <div v-else :class="['tld-status-pill', `is-${getUpdateStatusTone(dialogYtDlpUpdateState())}`]">
              <svg v-if="getUpdateStatusTone(dialogYtDlpUpdateState()) === 'latest'" viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.9" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
                <path d="m3.5 8.2 3 3 6-6.2" />
              </svg>
              <svg v-else-if="getUpdateStatusTone(dialogYtDlpUpdateState()) === 'available'" viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.9" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
                <path d="M8 12.5V3.5M4.5 7 8 3.5 11.5 7" />
              </svg>
              <svg v-else-if="getUpdateStatusTone(dialogYtDlpUpdateState()) === 'error'" viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
                <circle cx="8" cy="8" r="5.8" />
                <path d="M8 5.2v3.3M8 10.9h.01" />
              </svg>
              <span>{{ dialogYtDlpUpdateState().message || `可独立检查 ${ytDlpDialogActiveChannel} 通道版本` }}</span>
            </div>
          </div>
        </div>
      </div>

      <footer class="tld-footer">
        <button
            class="tld-btn-secondary"
            type="button"
            :disabled="dialogYtDlpUpdateState().checking || dialogYtDlpUpdateState().updating"
            @click="onRefreshYtDlpChannelUpdate(ytDlpDialogActiveChannel)"
        >
          <svg :class="{ spinning: dialogYtDlpUpdateState().checking }" viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.7" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
            <path d="M13 8a5 5 0 1 1-1.5-3.6" />
            <path d="M13 3.2v2.9h-2.9" />
          </svg>
          <span>{{ dialogYtDlpUpdateState().checking ? "检查中..." : "检查更新" }}</span>
        </button>
        <button
            class="tld-btn-primary"
            type="button"
            :disabled="dialogYtDlpUpdateState().checking || dialogYtDlpUpdateState().updating || !dialogYtDlpUpdateState().updateAvailable"
            @click="onInstallYtDlpChannelUpdate(ytDlpDialogActiveChannel)"
        >
          <svg viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.75" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
            <path d="M8 2.8v7.4M4.8 7.4 8 10.6l3.2-3.2M3 12.8h10" />
          </svg>
          <span>
            {{ dialogYtDlpUpdateState().updating ? (dialogYtDlpUpdateState().installedVersion ? "更新中..." : "安装中...") : (dialogYtDlpUpdateState().installedVersion ? "立即更新" : "立即安装") }}
          </span>
        </button>
      </footer>
    </div>
  </div>

  <!-- FFmpeg 更新弹窗 -->
  <div
      v-if="ffmpegDialogOpen"
      class="tld-backdrop"
      @click="closeFfmpegDialog"
  >
    <div
        ref="ffmpegDialogRef"
        class="tld-dialog tld-dialog-update"
        data-update-dialog="ffmpeg"
        :class="{ dragging: ffmpegDialogDragging }"
        :style="{ left: `${ffmpegDialogPosition.x}px`, top: `${ffmpegDialogPosition.y}px` }"
        role="dialog"
        aria-modal="true"
        aria-label="FFmpeg 更新"
        @pointermove="handleDialogPointerMove"
        @pointerup="handleDialogPointerUp"
        @pointercancel="handleDialogPointerUp"
        @click.stop
    >
      <header class="tld-header dialog-drag-handle" @pointerdown="handleDialogDragStart('ffmpeg', $event)">
        <div class="tld-header-left">
          <span class="tld-header-icon" aria-hidden="true">
            <img :src="ffmpegToolLogo" alt="" class="tld-header-icon-img" />
          </span>
          <div class="tld-header-copy">
            <h3 class="tld-title">FFmpeg 更新</h3>
            <p class="tld-subtitle">管理音视频合成与剪辑转码引擎版本</p>
          </div>
        </div>
        <button class="tld-close-btn" type="button" title="关闭" aria-label="关闭 FFmpeg 更新弹窗" @click="closeFfmpegDialog">
          <svg viewBox="0 0 18 18" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" aria-hidden="true">
            <path d="M4.5 4.5 13.5 13.5M13.5 4.5l-9 9" />
          </svg>
        </button>
      </header>

      <div class="tld-body">
        <div class="tld-field">
          <span class="tld-field-label">更新线路</span>
          <CenteredSelect
              class="tld-select"
              :model-value="updateMirror"
              :options="toolUpdateMirrorOptions"
              @update:model-value="onUpdateToolUpdateMirror($event as ToolUpdateMirror)"
          />
        </div>

        <div class="tld-version-card">
          <div class="tld-version-compare">
            <div class="tld-ver-col">
              <span class="tld-ver-label">当前版本</span>
              <span class="tld-ver-num">{{ formatDialogVersion(toolUpdates.ffmpeg.installedVersion, "未安装") }}</span>
            </div>
            <span :class="['tld-ver-arrow', { 'is-upgrade': toolUpdates.ffmpeg.updateAvailable }]" aria-hidden="true">
              <svg viewBox="0 0 20 20" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round">
                <path d="M4.5 10h11M11.2 5.8 15.5 10l-4.3 4.2" />
              </svg>
            </span>
            <div class="tld-ver-col">
              <span class="tld-ver-label">最新版本</span>
              <span :class="['tld-ver-num', { 'is-highlight': toolUpdates.ffmpeg.updateAvailable }]">
                {{ formatDialogVersion(toolUpdates.ffmpeg.latestVersion, "未获取") }}
              </span>
            </div>
          </div>

          <div class="tld-version-status-area">
            <div v-if="toolUpdates.ffmpeg.checking || toolUpdates.ffmpeg.updating" class="tld-progress-wrap">
              <div class="tld-progress-head">
                <span class="tld-progress-text">
                  {{ toolUpdates.ffmpeg.progressMessage || (toolUpdates.ffmpeg.checking ? "正在检查更新..." : "准备更新...") }}
                </span>
                <span class="tld-progress-pct">{{ formatToolUpdatePercent(toolUpdates.ffmpeg.progress) }}%</span>
              </div>
              <div class="tld-progress-track">
                <div class="tld-progress-fill" :style="{ width: `${toolUpdates.ffmpeg.progress || 0}%` }"></div>
              </div>
            </div>

            <div v-else :class="['tld-status-pill', `is-${getUpdateStatusTone(toolUpdates.ffmpeg)}`]">
              <svg v-if="getUpdateStatusTone(toolUpdates.ffmpeg) === 'latest'" viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.9" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
                <path d="m3.5 8.2 3 3 6-6.2" />
              </svg>
              <svg v-else-if="getUpdateStatusTone(toolUpdates.ffmpeg) === 'available'" viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.9" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
                <path d="M8 12.5V3.5M4.5 7 8 3.5 11.5 7" />
              </svg>
              <svg v-else-if="getUpdateStatusTone(toolUpdates.ffmpeg) === 'error'" viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
                <circle cx="8" cy="8" r="5.8" />
                <path d="M8 5.2v3.3M8 10.9h.01" />
              </svg>
              <span>{{ toolUpdates.ffmpeg.message || "点击下方按钮检查最新 FFmpeg 版本" }}</span>
            </div>
          </div>
        </div>
      </div>

      <footer class="tld-footer">
        <button
            class="tld-btn-secondary"
            type="button"
            :disabled="toolUpdates.ffmpeg.checking || toolUpdates.ffmpeg.updating"
            @click="onRefreshToolUpdate('ffmpeg')"
        >
          <svg :class="{ spinning: toolUpdates.ffmpeg.checking }" viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.7" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
            <path d="M13 8a5 5 0 1 1-1.5-3.6" />
            <path d="M13 3.2v2.9h-2.9" />
          </svg>
          <span>{{ toolUpdates.ffmpeg.checking ? "检查中..." : "检查更新" }}</span>
        </button>
        <button
            class="tld-btn-primary"
            type="button"
            :disabled="toolUpdates.ffmpeg.checking || toolUpdates.ffmpeg.updating || !toolUpdates.ffmpeg.updateAvailable"
            @click="onInstallToolUpdate('ffmpeg')"
        >
          <svg viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.75" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
            <path d="M8 2.8v7.4M4.8 7.4 8 10.6l3.2-3.2M3 12.8h10" />
          </svg>
          <span>
            {{ toolUpdates.ffmpeg.updating ? (toolUpdates.ffmpeg.installedVersion ? "更新中..." : "安装中...") : (toolUpdates.ffmpeg.installedVersion ? "立即更新" : "立即安装") }}
          </span>
        </button>
      </footer>
    </div>
  </div>

  <!-- Deno 更新弹窗 -->
  <div
      v-if="denoDialogOpen"
      class="tld-backdrop"
      @click="closeDenoDialog"
  >
    <div
        ref="denoDialogRef"
        class="tld-dialog tld-dialog-update"
        data-update-dialog="deno"
        :class="{ dragging: denoDialogDragging }"
        :style="{ left: `${denoDialogPosition.x}px`, top: `${denoDialogPosition.y}px` }"
        role="dialog"
        aria-modal="true"
        aria-label="Deno 更新"
        @pointermove="handleDialogPointerMove"
        @pointerup="handleDialogPointerUp"
        @pointercancel="handleDialogPointerUp"
        @click.stop
    >
      <header class="tld-header dialog-drag-handle" @pointerdown="handleDialogDragStart('deno', $event)">
        <div class="tld-header-left">
          <span class="tld-header-icon" aria-hidden="true">
            <img :src="denoToolLogo" alt="" class="tld-header-icon-img" />
          </span>
          <div class="tld-header-copy">
            <h3 class="tld-title">Deno 更新</h3>
            <p class="tld-subtitle">管理 yt-dlp 与 PO Token 的 JavaScript 运行环境</p>
          </div>
        </div>
        <button class="tld-close-btn" type="button" title="关闭" aria-label="关闭 Deno 更新弹窗" @click="closeDenoDialog">
          <svg viewBox="0 0 18 18" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" aria-hidden="true">
            <path d="M4.5 4.5 13.5 13.5M13.5 4.5l-9 9" />
          </svg>
        </button>
      </header>

      <div class="tld-body">
        <div class="tld-field">
          <span class="tld-field-label">更新线路</span>
          <CenteredSelect
              class="tld-select"
              :model-value="updateMirror"
              :options="toolUpdateMirrorOptions"
              @update:model-value="onUpdateToolUpdateMirror($event as ToolUpdateMirror)"
          />
        </div>

        <div class="tld-version-card">
          <div class="tld-version-compare">
            <div class="tld-ver-col">
              <span class="tld-ver-label">当前版本</span>
              <span class="tld-ver-num">{{ formatDialogVersion(selectedDenoUpdateState().installedVersion, "未安装") }}</span>
            </div>
            <span :class="['tld-ver-arrow', { 'is-upgrade': selectedDenoUpdateState().updateAvailable }]" aria-hidden="true">
              <svg viewBox="0 0 20 20" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round">
                <path d="M4.5 10h11M11.2 5.8 15.5 10l-4.3 4.2" />
              </svg>
            </span>
            <div class="tld-ver-col">
              <span class="tld-ver-label">最新版本</span>
              <span :class="['tld-ver-num', { 'is-highlight': selectedDenoUpdateState().updateAvailable }]">
                {{ formatDialogVersion(selectedDenoUpdateState().latestVersion, "未获取") }}
              </span>
            </div>
          </div>

          <div class="tld-version-status-area">
            <div v-if="selectedDenoUpdateState().checking || selectedDenoUpdateState().updating" class="tld-progress-wrap">
              <div class="tld-progress-head">
                <span class="tld-progress-text">
                  {{ selectedDenoUpdateState().progressMessage || (selectedDenoUpdateState().checking ? "正在检查更新..." : "准备更新...") }}
                </span>
                <span class="tld-progress-pct">{{ formatToolUpdatePercent(selectedDenoUpdateState().progress) }}%</span>
              </div>
              <div class="tld-progress-track">
                <div class="tld-progress-fill" :style="{ width: `${selectedDenoUpdateState().progress || 0}%` }"></div>
              </div>
            </div>

            <div v-else :class="['tld-status-pill', `is-${getUpdateStatusTone(selectedDenoUpdateState())}`]">
              <svg v-if="getUpdateStatusTone(selectedDenoUpdateState()) === 'latest'" viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.9" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
                <path d="m3.5 8.2 3 3 6-6.2" />
              </svg>
              <svg v-else-if="getUpdateStatusTone(selectedDenoUpdateState()) === 'available'" viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.9" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
                <path d="M8 12.5V3.5M4.5 7 8 3.5 11.5 7" />
              </svg>
              <svg v-else-if="getUpdateStatusTone(selectedDenoUpdateState()) === 'error'" viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
                <circle cx="8" cy="8" r="5.8" />
                <path d="M8 5.2v3.3M8 10.9h.01" />
              </svg>
              <span>{{ selectedDenoUpdateState().message || "点击下方按钮检查最新 Deno 版本" }}</span>
            </div>
          </div>
        </div>
      </div>

      <footer class="tld-footer">
        <button
            class="tld-btn-secondary"
            type="button"
            :disabled="selectedDenoUpdateState().checking || selectedDenoUpdateState().updating"
            @click="onRefreshToolUpdate('deno')"
        >
          <svg :class="{ spinning: selectedDenoUpdateState().checking }" viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.7" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
            <path d="M13 8a5 5 0 1 1-1.5-3.6" />
            <path d="M13 3.2v2.9h-2.9" />
          </svg>
          <span>{{ selectedDenoUpdateState().checking ? "检查中..." : "检查更新" }}</span>
        </button>
        <button
            class="tld-btn-primary"
            type="button"
            :disabled="selectedDenoUpdateState().checking || selectedDenoUpdateState().updating || !selectedDenoUpdateState().updateAvailable"
            @click="onInstallToolUpdate('deno')"
        >
          <svg viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.75" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
            <path d="M8 2.8v7.4M4.8 7.4 8 10.6l3.2-3.2M3 12.8h10" />
          </svg>
          <span>
            {{ selectedDenoUpdateState().updating ? (selectedDenoUpdateState().installedVersion ? "更新中..." : "安装中...") : (selectedDenoUpdateState().installedVersion ? "立即更新" : "立即安装") }}
          </span>
        </button>
      </footer>
    </div>
  </div>

  <!-- PO Token provider 环境检测弹窗 -->
  <div
      v-if="poTokenRuntimeDialogOpen"
      class="tld-backdrop"
      @click="closePoTokenRuntimeDialog"
  >
    <div
        ref="poTokenDialogRef"
        class="tld-dialog tld-dialog-po"
        :class="{ dragging: poTokenDialogDragging }"
        :style="{ left: `${poTokenDialogPosition.x}px`, top: `${poTokenDialogPosition.y}px` }"
        role="dialog"
        aria-modal="true"
        aria-label="PO Token provider 环境检测"
        @click.stop
        @pointermove="handleDialogPointerMove"
        @pointerup="handleDialogPointerUp"
        @pointercancel="handleDialogPointerUp"
    >
      <header class="tld-header dialog-drag-handle" @pointerdown="handleDialogDragStart('po-token', $event)">
        <div class="tld-header-left">
          <span class="tld-header-icon" aria-hidden="true">
            <img :src="poTokenProviderToolLogo" alt="" class="tld-header-icon-img" />
          </span>
          <div class="tld-header-copy">
            <h3 class="tld-title">PO Token provider 环境检测</h3>
            <p class="tld-subtitle">检查运行时组件、服务连通性与完整诊断日志</p>
          </div>
        </div>
        <button class="tld-close-btn" type="button" title="关闭" aria-label="关闭环境检测弹窗" @click="closePoTokenRuntimeDialog">
          <svg viewBox="0 0 18 18" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" aria-hidden="true">
            <path d="M4.5 4.5 13.5 13.5M13.5 4.5l-9 9" />
          </svg>
        </button>
      </header>

      <div class="tld-body tld-po-body">
        <!-- 区块一：状态总览网格卡 -->
        <section class="tld-po-overview">
          <div class="tld-po-grid">
            <div class="tld-po-kv">
              <span class="tld-po-k">通道</span>
              <span class="tld-po-mono-pill">
                {{ ytDlpPluginRuntimeLoading ? "检测中..." : (ytDlpPluginRuntime?.channel || "-") }}
              </span>
            </div>

            <div class="tld-po-kv">
              <span class="tld-po-k">开关状态</span>
              <span :class="['tld-po-state-pill', youtubePoTokenProviderEnabled ? 'is-ok' : 'is-off']">
                <span class="tld-po-dot" aria-hidden="true"></span>
                <span>{{ youtubePoTokenProviderEnabled ? "已启用" : "已关闭" }}</span>
              </span>
            </div>

            <div class="tld-po-kv">
              <span class="tld-po-k">bgutil-server</span>
              <span
                  :class="[
                    'tld-po-state-pill',
                    ytDlpPluginRuntime ? (ytDlpPluginRuntime.bgutilServerReady ? 'is-ok' : 'is-err') : 'is-off'
                  ]"
              >
                <span class="tld-po-dot" aria-hidden="true"></span>
                <span>
                  {{ ytDlpPluginRuntime ? (ytDlpPluginRuntime.bgutilServerReady ? "就绪" : "未就绪") : "未读取" }}
                </span>
              </span>
            </div>

            <div class="tld-po-kv">
              <span class="tld-po-k">provider 服务</span>
              <span
                  :class="[
                    'tld-po-state-pill',
                    ytDlpPluginRuntime ? (ytDlpPluginRuntime.bgutilProviderRunning ? 'is-ok' : 'is-err') : 'is-off'
                  ]"
              >
                <span class="tld-po-dot" aria-hidden="true"></span>
                <span>
                  {{ ytDlpPluginRuntime ? (ytDlpPluginRuntime.bgutilProviderRunning ? "可连通" : "不可连通") : "未读取" }}
                </span>
              </span>
            </div>
          </div>

          <!-- 服务地址独立底行 + 一键复制 -->
          <div class="tld-po-addr-row">
            <span class="tld-po-k">服务地址</span>
            <div class="tld-po-addr-right">
              <code class="tld-po-addr-code">{{ ytDlpPluginRuntime?.providerServerUrlHint || "-" }}</code>
              <button
                  v-if="ytDlpPluginRuntime?.providerServerUrlHint"
                  class="tld-mini-copy-btn"
                  :class="{ copied: copiedServerUrl }"
                  type="button"
                  :title="copiedServerUrl ? '已复制地址' : '复制服务地址'"
                  @click="handleCopyServerUrl"
              >
                <svg v-if="copiedServerUrl" viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
                  <path d="m3.5 8.2 3 3 6-6.2" />
                </svg>
                <svg v-else viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.6" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
                  <rect x="5.2" y="5.2" width="7.8" height="7.8" rx="1.6" />
                  <path d="M10.5 5.2V3.8A1.5 1.5 0 0 0 9 2.3H3.8A1.5 1.5 0 0 0 2.3 3.8V9a1.5 1.5 0 0 0 1.5 1.5h1.4" />
                </svg>
              </button>
            </div>
          </div>
        </section>

        <!-- 启动异常提示 -->
        <div
            v-if="ytDlpPluginRuntimeError || (ytDlpPluginRuntime && !ytDlpPluginRuntime.bgutilProviderRunning && ytDlpPluginRuntime.providerError)"
            class="tld-po-banner is-error"
        >
          <svg viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
            <circle cx="8" cy="8" r="5.8" />
            <path d="M8 5.2v3.3M8 10.9h.01" />
          </svg>
          <span>启动异常原因：{{ ytDlpPluginRuntimeError || ytDlpPluginRuntime?.providerError }}</span>
        </div>

        <!-- 区块二：一键诊断检查清单 -->
        <section v-if="poTokenDiagnosticLoading || poTokenDiagnostic || poTokenDiagnosticError" class="tld-po-diag-card">
          <div class="tld-po-diag-head">
            <h4 class="tld-po-diag-title">一键诊断</h4>
            <span v-if="poTokenDiagnosticLoading" class="tld-po-diag-loading">正在诊断链路...</span>
          </div>

          <div
              v-if="poTokenDiagnostic || poTokenDiagnosticError"
              :class="['tld-po-banner', `is-${getDiagnosticSummaryTone()}`]"
          >
            <svg v-if="getDiagnosticSummaryTone() === 'success'" viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.9" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
              <circle cx="8" cy="8" r="5.8" />
              <path d="m5.4 8.2 1.8 1.8 3.4-3.6" />
            </svg>
            <svg v-else viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
              <circle cx="8" cy="8" r="5.8" />
              <path d="M8 5.2v3.3M8 10.9h.01" />
            </svg>
            <span>{{ poTokenDiagnostic ? poTokenDiagnostic.summary : poTokenDiagnosticError }}</span>
          </div>

          <ul v-if="poTokenDiagnostic?.details?.length" class="tld-po-checklist">
            <li
                v-for="(rawDetail, idx) in poTokenDiagnostic.details"
                :key="`${idx}-${rawDetail}`"
                class="tld-po-check-item"
            >
              <span :class="['tld-po-check-icon', `is-${parseDiagnosticDetail(rawDetail).tone}`]" aria-hidden="true">
                <svg v-if="parseDiagnosticDetail(rawDetail).tone === 'success'" viewBox="0 0 14 14" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round">
                  <path d="m3 7.2 2.6 2.6 5.4-5.4" />
                </svg>
                <svg v-else-if="parseDiagnosticDetail(rawDetail).tone === 'error'" viewBox="0 0 14 14" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round">
                  <path d="M4.2 4.2 9.8 9.8M9.8 4.2l-5.6 5.6" />
                </svg>
                <svg v-else-if="parseDiagnosticDetail(rawDetail).tone === 'warn'" viewBox="0 0 14 14" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round">
                  <path d="M7 4v3.4M7 10h.01" />
                </svg>
                <svg v-else viewBox="0 0 14 14" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round">
                  <path d="M7 6.2v3.6M7 4.2h.01" />
                </svg>
              </span>
              <span class="tld-po-check-text">{{ parseDiagnosticDetail(rawDetail).text }}</span>
            </li>
          </ul>
        </section>

        <!-- 区块三：深色终端输出框（含一键复制 + 日志高亮） -->
        <section v-if="diagnosticLogLines.length > 0" class="tld-terminal">
          <div class="tld-terminal-head">
            <div class="tld-terminal-title">
              <span class="tld-term-dots" aria-hidden="true">
                <i></i><i></i><i></i>
              </span>
              <span>诊断原始输出</span>
            </div>
            <button
                class="tld-term-copy-btn"
                :class="{ copied: copiedDiagLog }"
                type="button"
                @click="handleCopyDiagnosticLog"
            >
              <svg v-if="copiedDiagLog" viewBox="0 0 14 14" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
                <path d="m2.8 7.2 2.8 2.8 5.6-5.6" />
              </svg>
              <svg v-else viewBox="0 0 14 14" fill="none" stroke="currentColor" stroke-width="1.55" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
                <rect x="4.5" y="4.5" width="7" height="7" rx="1.4" />
                <path d="M9.2 4.5V3.4A1.2 1.2 0 0 0 8 2.2H3.4A1.2 1.2 0 0 0 2.2 3.4V8A1.2 1.2 0 0 0 3.4 9.2h1.1" />
              </svg>
              <span>{{ copiedDiagLog ? "已复制" : "复制日志" }}</span>
            </button>
          </div>
          <pre class="tld-terminal-body"><template v-for="entry in diagnosticLogLines" :key="entry.index"><span :class="['tld-term-line', `is-${entry.tone}`]">{{ entry.line }}
</span></template></pre>
        </section>
      </div>

      <footer class="tld-footer is-between">
        <span class="tld-footer-note">
          {{ ytDlpPluginRuntimeLoading || poTokenDiagnosticLoading ? "正在检测环境与诊断链路..." : "可随时重新检测当前环境" }}
        </span>
        <div class="tld-footer-right">
          <button
              class="tld-btn-soft-blue"
              type="button"
              :disabled="ytDlpPluginRuntimeLoading || poTokenDiagnosticLoading"
              @click="handleFullPoTokenRecheck"
          >
            <svg :class="{ spinning: ytDlpPluginRuntimeLoading || poTokenDiagnosticLoading }" viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.7" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
              <path d="M13 8a5 5 0 1 1-1.5-3.6" />
              <path d="M13 3.2v2.9h-2.9" />
            </svg>
            <span>{{ ytDlpPluginRuntimeLoading || poTokenDiagnosticLoading ? "检测中..." : "重新检测" }}</span>
          </button>
          <button
              class="tld-btn-secondary"
              type="button"
              @click="closePoTokenRuntimeDialog"
          >
            关闭
          </button>
        </div>
      </footer>
    </div>
  </div>
</template>
