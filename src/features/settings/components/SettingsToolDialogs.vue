<script setup lang="ts">
import { computed, nextTick, onBeforeUnmount, onMounted, ref, watch } from "vue";
import { diagnoseYoutubePoTokenProvider, getYtDlpPluginRuntime } from "../../../shared/tauri/environment";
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
});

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
  <div
      v-if="ytDlpChannelDialogOpen"
      class="settings-subtitle-dialog-mask"
      @click="closeYtDlpChannelDialog"
  >
    <div
        ref="ytDlpChannelDialogRef"
        class="tool-update-card"
        data-update-dialog="yt-dlp"
        :class="{ dragging: ytDlpChannelDialogDragging }"
        :style="{ left: `${ytDlpChannelDialogPosition.x}px`, top: `${ytDlpChannelDialogPosition.y}px`, width: '420px', maxWidth: 'calc(100vw - 48px)', padding: '1.25rem', opacity: '1', position: 'fixed', zIndex: '40' }"
        @pointermove="handleDialogPointerMove"
        @pointerup="handleDialogPointerUp"
        @pointercancel="handleDialogPointerUp"
        @click.stop
    >
      <div class="tool-update-head dialog-drag-handle" @pointerdown="handleDialogDragStart('yt-dlp', $event)">
        <strong>yt-dlp 更新</strong>
        <button class="tool-update-close-btn" type="button" aria-label="关闭 yt-dlp 更新弹窗" @click="closeYtDlpChannelDialog">×</button>
      </div>
      <div class="yt-dlp-channel-cards" role="tablist" aria-label="yt-dlp 更新通道">
        <button
            type="button"
            role="tab"
            class="yt-dlp-channel-card"
            :class="{ active: ytDlpDialogActiveChannel === 'stable' }"
            :aria-selected="ytDlpDialogActiveChannel === 'stable'"
            @click="selectYtDlpDialogChannel('stable')"
        >
          <span class="yt-dlp-channel-card-title">yt-dlp stable</span>
          <span class="yt-dlp-channel-card-sub">稳定版通道</span>
          <span v-if="ytDlpStableUpdate.updateAvailable" class="yt-dlp-channel-card-badge">新</span>
        </button>
        <button
            type="button"
            role="tab"
            class="yt-dlp-channel-card"
            :class="{ active: ytDlpDialogActiveChannel === 'nightly' }"
            :aria-selected="ytDlpDialogActiveChannel === 'nightly'"
            @click="selectYtDlpDialogChannel('nightly')"
        >
          <span class="yt-dlp-channel-card-title">yt-dlp nightly</span>
          <span class="yt-dlp-channel-card-sub">每日构建通道</span>
          <span v-if="ytDlpNightlyUpdate.updateAvailable" class="yt-dlp-channel-card-badge">新</span>
        </button>
      </div>
      <label class="tool-update-field" style="text-align: center;">
        更新线路
        <CenteredSelect
            class="tool-update-mirror-select"
            :model-value="updateMirror"
            :options="toolUpdateMirrorOptions"
            @update:model-value="onUpdateToolUpdateMirror($event as ToolUpdateMirror)"
        />
      </label>
      <p class="content-tip" style="text-align: center;">当前版本: {{ dialogYtDlpUpdateState().installedVersion || "未安装 / 未识别" }}</p>
      <p class="content-tip" style="text-align: center;">最新版本: {{ dialogYtDlpUpdateState().latestVersion || "未获取" }}</p>
      <p
          class="content-tip tool-update-message"
          :class="ytDlpUpdateMessageClass(dialogYtDlpUpdateState().message)"
          style="text-align: center;"
      >
        {{ dialogYtDlpUpdateState().message || `可独立检查 ${ytDlpDialogActiveChannel} 通道版本。` }}
      </p>
      <p v-if="dialogYtDlpUpdateState().checking || dialogYtDlpUpdateState().updating" class="content-tip" style="text-align: center;">
        {{ dialogYtDlpUpdateState().progressMessage || (dialogYtDlpUpdateState().checking ? "正在检查更新..." : "准备更新...") }} {{ formatToolUpdatePercent(dialogYtDlpUpdateState().progress) }}%
      </p>
      <div v-if="dialogYtDlpUpdateState().checking || dialogYtDlpUpdateState().updating" class="tool-update-progress">
        <div class="tool-update-progress-fill" :style="{ width: `${dialogYtDlpUpdateState().progress || 0}%` }"></div>
      </div>
      <div class="inline-actions" style="justify-content: center;">
        <button
            class="ghost-btn"
            type="button"
            :disabled="dialogYtDlpUpdateState().checking || dialogYtDlpUpdateState().updating"
            @click="onRefreshYtDlpChannelUpdate(ytDlpDialogActiveChannel)"
        >
          {{ dialogYtDlpUpdateState().checking ? "检查中..." : "检查更新" }}
        </button>
        <button
            class="primary-btn tool-update-check-btn"
            type="button"
            :disabled="dialogYtDlpUpdateState().checking || dialogYtDlpUpdateState().updating || !dialogYtDlpUpdateState().updateAvailable"
            @click="onInstallYtDlpChannelUpdate(ytDlpDialogActiveChannel)"
        >
          {{ dialogYtDlpUpdateState().updating ? (dialogYtDlpUpdateState().installedVersion ? "更新中..." : "安装中...") : (dialogYtDlpUpdateState().installedVersion ? "立即更新" : "立即安装") }}
          <span v-if="hasToolUpdateBadge(dialogYtDlpUpdateState())" class="tool-update-new-badge">更新</span>
        </button>
      </div>
    </div>
  </div>

  <div
      v-if="ffmpegDialogOpen"
      class="settings-subtitle-dialog-mask"
      @click="closeFfmpegDialog"
  >
    <div
        ref="ffmpegDialogRef"
        class="tool-update-card"
        data-update-dialog="ffmpeg"
        :class="{ dragging: ffmpegDialogDragging }"
        :style="{ left: `${ffmpegDialogPosition.x}px`, top: `${ffmpegDialogPosition.y}px`, width: '380px', maxWidth: 'calc(100vw - 48px)', padding: '1.25rem', opacity: '1', position: 'fixed', zIndex: '40' }"
        @pointermove="handleDialogPointerMove"
        @pointerup="handleDialogPointerUp"
        @pointercancel="handleDialogPointerUp"
        @click.stop
    >
      <div class="tool-update-head dialog-drag-handle" @pointerdown="handleDialogDragStart('ffmpeg', $event)">
        <strong>{{ toolUpdates.ffmpeg.displayName }}</strong>
        <button class="tool-update-close-btn" type="button" aria-label="关闭 FFmpeg 更新弹窗" @click="closeFfmpegDialog">×</button>
      </div>
      <label class="tool-update-field" style="text-align: center;">
        更新线路
        <CenteredSelect
            class="tool-update-mirror-select"
            :model-value="updateMirror"
            :options="toolUpdateMirrorOptions"
            @update:model-value="onUpdateToolUpdateMirror($event as ToolUpdateMirror)"
        />
      </label>
      <p class="content-tip" style="text-align: center;">当前版本: {{ toolUpdates.ffmpeg.installedVersion || "未安装 / 未识别" }}</p>
      <p class="content-tip" style="text-align: center;">最新版本: {{ toolUpdates.ffmpeg.latestVersion || "未获取" }}</p>
      <p
          class="content-tip tool-update-message"
          :class="toolUpdateMessageClass(toolUpdates.ffmpeg.message)"
          style="text-align: center;"
      >
        {{ toolUpdates.ffmpeg.message }}
      </p>
      <p v-if="toolUpdates.ffmpeg.checking || toolUpdates.ffmpeg.updating" class="content-tip" style="text-align: center;">
        {{ toolUpdates.ffmpeg.progressMessage || (toolUpdates.ffmpeg.checking ? "正在检查更新..." : "准备更新...") }} {{ formatToolUpdatePercent(toolUpdates.ffmpeg.progress) }}%
      </p>
      <div v-if="toolUpdates.ffmpeg.checking || toolUpdates.ffmpeg.updating" class="tool-update-progress">
        <div class="tool-update-progress-fill" :style="{ width: `${toolUpdates.ffmpeg.progress || 0}%` }"></div>
      </div>
      <div class="inline-actions" style="justify-content: center;">
        <button
            class="ghost-btn"
            type="button"
            :disabled="toolUpdates.ffmpeg.checking || toolUpdates.ffmpeg.updating"
            @click="onRefreshToolUpdate('ffmpeg')"
        >
          {{ toolUpdates.ffmpeg.checking ? "检查中..." : "检查更新" }}
        </button>
        <button
            class="primary-btn tool-update-check-btn"
            type="button"
            :disabled="toolUpdates.ffmpeg.checking || toolUpdates.ffmpeg.updating || !toolUpdates.ffmpeg.updateAvailable"
            @click="onInstallToolUpdate('ffmpeg')"
        >
          {{ toolUpdates.ffmpeg.updating ? (toolUpdates.ffmpeg.installedVersion ? "更新中..." : "安装中...") : (toolUpdates.ffmpeg.installedVersion ? "立即更新" : "立即安装") }}
          <span v-if="hasToolUpdateBadge(toolUpdates.ffmpeg)" class="tool-update-new-badge">更新</span>
        </button>
      </div>
    </div>
  </div>

  <div
      v-if="denoDialogOpen"
      class="settings-subtitle-dialog-mask"
      @click="closeDenoDialog"
  >
    <div
        ref="denoDialogRef"
        class="tool-update-card"
        data-update-dialog="deno"
        :class="{ dragging: denoDialogDragging }"
        :style="{ left: `${denoDialogPosition.x}px`, top: `${denoDialogPosition.y}px`, width: '380px', maxWidth: 'calc(100vw - 48px)', padding: '1.25rem', opacity: '1', position: 'fixed', zIndex: '40' }"
        @pointermove="handleDialogPointerMove"
        @pointerup="handleDialogPointerUp"
        @pointercancel="handleDialogPointerUp"
        @click.stop
    >
      <div class="tool-update-head dialog-drag-handle" @pointerdown="handleDialogDragStart('deno', $event)">
        <strong>{{ selectedDenoUpdateState().displayName }}</strong>
        <button class="tool-update-close-btn" type="button" aria-label="关闭 Deno 更新弹窗" @click="closeDenoDialog">×</button>
      </div>
      <label class="tool-update-field" style="text-align: center;">
        更新线路
        <CenteredSelect
            class="tool-update-mirror-select"
            :model-value="updateMirror"
            :options="toolUpdateMirrorOptions"
            @update:model-value="onUpdateToolUpdateMirror($event as ToolUpdateMirror)"
        />
      </label>
      <p class="content-tip" style="text-align: center;">当前版本: {{ selectedDenoUpdateState().installedVersion || "未安装 / 未识别" }}</p>
      <p class="content-tip" style="text-align: center;">最新版本: {{ selectedDenoUpdateState().latestVersion || "未获取" }}</p>
      <p
          class="content-tip tool-update-message"
          :class="toolUpdateMessageClass(selectedDenoUpdateState().message)"
          style="text-align: center;"
      >
        {{ selectedDenoUpdateState().message }}
      </p>
      <p v-if="selectedDenoUpdateState().checking || selectedDenoUpdateState().updating" class="content-tip" style="text-align: center;">
        {{ selectedDenoUpdateState().progressMessage || (selectedDenoUpdateState().checking ? "正在检查更新..." : "准备更新...") }} {{ formatToolUpdatePercent(selectedDenoUpdateState().progress) }}%
      </p>
      <div v-if="selectedDenoUpdateState().checking || selectedDenoUpdateState().updating" class="tool-update-progress">
        <div class="tool-update-progress-fill" :style="{ width: `${selectedDenoUpdateState().progress || 0}%` }"></div>
      </div>
      <div class="inline-actions" style="justify-content: center;">
        <button
            class="ghost-btn"
            type="button"
            :disabled="selectedDenoUpdateState().checking || selectedDenoUpdateState().updating"
            @click="onRefreshToolUpdate('deno')"
        >
          {{ selectedDenoUpdateState().checking ? "检查中..." : "检查更新" }}
        </button>
        <button
            class="primary-btn tool-update-check-btn"
            type="button"
            :disabled="selectedDenoUpdateState().checking || selectedDenoUpdateState().updating || !selectedDenoUpdateState().updateAvailable"
            @click="onInstallToolUpdate('deno')"
        >
          {{ selectedDenoUpdateState().updating ? (selectedDenoUpdateState().installedVersion ? "更新中..." : "安装中...") : (selectedDenoUpdateState().installedVersion ? "立即更新" : "立即安装") }}
          <span v-if="hasToolUpdateBadge(selectedDenoUpdateState())" class="tool-update-new-badge">更新</span>
        </button>
      </div>
    </div>
  </div>

  <div
      v-if="poTokenRuntimeDialogOpen"
      class="settings-subtitle-dialog-mask"
      @click="closePoTokenRuntimeDialog"
  >
    <div
        ref="poTokenDialogRef"
        class="settings-subtitle-dialog settings-po-token-dialog"
        :class="{ dragging: poTokenDialogDragging }"
        :style="{ left: `${poTokenDialogPosition.x}px`, top: `${poTokenDialogPosition.y}px` }"
        @click.stop
        @pointermove="handleDialogPointerMove"
        @pointerup="handleDialogPointerUp"
        @pointercancel="handleDialogPointerUp"
    >
      <div class="settings-subtitle-dialog-head dialog-drag-handle" @pointerdown="handleDialogDragStart('po-token', $event)">
        <p class="settings-subtitle-dialog-title">PO Token provider 环境检测</p>
        <button class="settings-subtitle-dialog-close" type="button" @click="closePoTokenRuntimeDialog">关闭</button>
      </div>
      <div class="settings-po-token-dialog-grid">
        <div class="settings-po-token-dialog-row">
          <span class="settings-po-token-dialog-key">通道</span>
          <span class="settings-po-token-dialog-value">
            {{ ytDlpPluginRuntimeLoading ? "环境检测中..." : (ytDlpPluginRuntime?.channel || "-") }}
          </span>
        </div>
        <div class="settings-po-token-dialog-row">
          <span class="settings-po-token-dialog-key">开关状态</span>
          <span class="settings-po-token-dialog-value">
            {{ youtubePoTokenProviderEnabled ? "已启用" : "已关闭" }}
          </span>
        </div>
        <div class="settings-po-token-dialog-row">
          <span class="settings-po-token-dialog-key">bgutil-server</span>
          <span class="settings-po-token-dialog-value">
            {{
              ytDlpPluginRuntime
                ? (ytDlpPluginRuntime.bgutilServerReady ? "就绪" : "未就绪")
                : "未读取运行时"
            }}
          </span>
        </div>
        <div class="settings-po-token-dialog-row">
          <span class="settings-po-token-dialog-key">provider 服务</span>
          <span class="settings-po-token-dialog-value">
            {{
              ytDlpPluginRuntime
                ? (ytDlpPluginRuntime.bgutilProviderRunning ? "可连通" : "不可连通")
                : "未读取服务状态"
            }}
          </span>
        </div>
        <div class="settings-po-token-dialog-row">
          <span class="settings-po-token-dialog-key">服务地址</span>
          <span class="settings-po-token-dialog-value">
            {{ ytDlpPluginRuntime?.providerServerUrlHint || "-" }}
          </span>
        </div>
      </div>
      <div
          v-if="ytDlpPluginRuntimeError || (ytDlpPluginRuntime && !ytDlpPluginRuntime.bgutilProviderRunning && ytDlpPluginRuntime.providerError)"
          class="settings-po-token-diagnostic"
      >
        <p class="settings-po-token-diagnostic-title">启动异常原因</p>
        <p class="settings-po-token-diagnostic-summary settings-po-token-diagnostic-error">
          {{ ytDlpPluginRuntimeError || ytDlpPluginRuntime?.providerError }}
        </p>
      </div>
      <div v-if="poTokenDiagnosticLoading || poTokenDiagnostic || poTokenDiagnosticError" class="settings-po-token-diagnostic">
        <p class="settings-po-token-diagnostic-title">一键诊断</p>
        <p v-if="poTokenDiagnosticLoading && !poTokenDiagnostic" class="settings-po-token-diagnostic-summary">
          正在诊断 PO Token provider 链路...
        </p>
        <p v-else-if="poTokenDiagnostic" class="settings-po-token-diagnostic-summary">
          {{ poTokenDiagnostic.summary }}
        </p>
        <p v-else class="settings-po-token-diagnostic-summary settings-po-token-diagnostic-error">
          {{ poTokenDiagnosticError }}
        </p>
        <div v-if="poTokenDiagnostic" class="settings-po-token-diagnostic-list">
          <p
              v-for="detail in poTokenDiagnostic.details"
              :key="detail"
              class="settings-po-token-diagnostic-item"
          >
            {{ detail }}
          </p>
        </div>
        <pre
            v-if="poTokenDiagnostic?.logExcerpt"
            class="settings-po-token-diagnostic-log"
        >{{ poTokenDiagnostic.logExcerpt }}</pre>
      </div>
      <div class="settings-po-token-dialog-footer">
        <button
            class="ghost-btn"
            type="button"
            :disabled="ytDlpPluginRuntimeLoading"
            @click="refreshYtDlpPluginRuntime"
        >
          {{ ytDlpPluginRuntimeLoading ? "检测中..." : "重新检测" }}
        </button>
        <button
            class="ghost-btn"
            type="button"
            :disabled="poTokenDiagnosticLoading"
            @click="runPoTokenDiagnostic"
        >
          {{ poTokenDiagnosticLoading ? "诊断中..." : "运行诊断" }}
        </button>
      </div>
    </div>
  </div>
</template>
