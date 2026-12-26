<script setup lang="ts">
import { onUnmounted, ref } from "vue";
import bilibiliLogo from "../../../assets/bilibili-logo.svg";
import youtubeLogo from "../../../assets/youtube-logo.svg";
import bilibiliLogLogo from "../../../assets/settings/name/bilibili.png";
import youtubeLogLogo from "../../../assets/settings/name/youtube.png";
import {
  runNetworkDiagnosticItem as requestNetworkDiagnosticItem,
  type NetworkDiagnosticRequest,
  type NetworkDiagnosticTarget
} from "../../../shared/tauri/tools";
import { resolveActiveProxySettings } from "../../downloader/composables/previewFlowRequestBuilders";
import { useProgressPageContext } from "../context/progressPageContext";
import {
  NETWORK_DIAGNOSTIC_TARGETS,
  type NetworkDiagnosticDisplayItem,
  createInitialNetworkDiagnosticItems
} from "./progressPageHelpers";

const props = useProgressPageContext();

const showNetworkDiagnosticDialog = ref(false);
const networkDiagnosticLoading = ref(false);
const networkDiagnosticError = ref("");
const networkDiagnosticItems = ref<NetworkDiagnosticDisplayItem[]>(createInitialNetworkDiagnosticItems());
const networkDiagnosticCheckedAt = ref("");
const networkDiagnosticDialogRef = ref<HTMLElement | null>(null);
const networkDiagnosticPosition = ref<{ x: number; y: number } | null>(null);
let networkDiagnosticRunId = 0;
let networkDiagnosticPointerId: number | null = null;
let networkDiagnosticDragOffsetX = 0;
let networkDiagnosticDragOffsetY = 0;
let networkDiagnosticProgressTimer: number | null = null;

function stopNetworkDiagnosticProgressTimer() {
  if (networkDiagnosticProgressTimer !== null) {
    window.clearInterval(networkDiagnosticProgressTimer);
    networkDiagnosticProgressTimer = null;
  }
}

function startNetworkDiagnosticProgressTimer(runId: number, targetKey: NetworkDiagnosticTarget) {
  stopNetworkDiagnosticProgressTimer();
  networkDiagnosticProgressTimer = window.setInterval(() => {
    if (runId !== networkDiagnosticRunId) {
      stopNetworkDiagnosticProgressTimer();
      return;
    }
    networkDiagnosticItems.value = networkDiagnosticItems.value.map((entry) => {
      if (entry.key !== targetKey || entry.status !== "checking") {
        return entry;
      }
      const remaining = Math.max(0, 92 - entry.progress);
      const step = remaining > 30 ? 7 : remaining > 12 ? 4 : remaining > 4 ? 2 : 1;
      const nextProgress = Math.min(92, entry.progress + step);
      return nextProgress === entry.progress ? entry : { ...entry, progress: nextProgress };
    });
  }, 240);
}

function openNetworkDiagnosticDialog() {
  showNetworkDiagnosticDialog.value = true;
  if (!networkDiagnosticPosition.value) {
    const dialogWidth = Math.min(560, Math.max(320, window.innerWidth - 32));
    networkDiagnosticPosition.value = {
      x: Math.max(16, Math.round((window.innerWidth - dialogWidth) / 2)),
      y: Math.max(24, Math.round((window.innerHeight - 430) / 2))
    };
  }
  void runNetworkDiagnosticCheck();
}

function closeNetworkDiagnosticDialog() {
  networkDiagnosticRunId += 1;
  stopNetworkDiagnosticProgressTimer();
  networkDiagnosticLoading.value = false;
  networkDiagnosticPointerId = null;
  window.removeEventListener("pointermove", moveNetworkDiagnosticDrag);
  window.removeEventListener("pointerup", endNetworkDiagnosticDrag);
  window.removeEventListener("pointercancel", endNetworkDiagnosticDrag);
  showNetworkDiagnosticDialog.value = false;
}

function startNetworkDiagnosticDrag(event: PointerEvent) {
  if ((event.target as HTMLElement | null)?.closest("button")) {
    return;
  }
  const dialog = networkDiagnosticDialogRef.value;
  if (!dialog) return;

  const rect = dialog.getBoundingClientRect();
  networkDiagnosticPointerId = event.pointerId;
  networkDiagnosticDragOffsetX = event.clientX - rect.left;
  networkDiagnosticDragOffsetY = event.clientY - rect.top;
  window.addEventListener("pointermove", moveNetworkDiagnosticDrag);
  window.addEventListener("pointerup", endNetworkDiagnosticDrag);
  window.addEventListener("pointercancel", endNetworkDiagnosticDrag);
}

function moveNetworkDiagnosticDrag(event: PointerEvent) {
  if (networkDiagnosticPointerId !== event.pointerId) {
    return;
  }

  const dialog = networkDiagnosticDialogRef.value;
  if (!dialog) return;

  const maxX = Math.max(16, window.innerWidth - dialog.offsetWidth - 16);
  const maxY = Math.max(16, window.innerHeight - dialog.offsetHeight - 16);
  networkDiagnosticPosition.value = {
    x: Math.min(maxX, Math.max(16, Math.round(event.clientX - networkDiagnosticDragOffsetX))),
    y: Math.min(maxY, Math.max(16, Math.round(event.clientY - networkDiagnosticDragOffsetY)))
  };
}

function endNetworkDiagnosticDrag(event: PointerEvent) {
  if (networkDiagnosticPointerId !== event.pointerId) {
    return;
  }
  networkDiagnosticPointerId = null;
  window.removeEventListener("pointermove", moveNetworkDiagnosticDrag);
  window.removeEventListener("pointerup", endNetworkDiagnosticDrag);
  window.removeEventListener("pointercancel", endNetworkDiagnosticDrag);
}

function resolveNetworkDiagnosticLogIcon(targetKey: NetworkDiagnosticTarget) {
  if (targetKey === "bilibiliAccess" || targetKey === "bilibiliDownload") {
    return {
      iconSrc: bilibiliLogLogo,
      iconAlt: "B站 logo"
    };
  }
  if (
    targetKey === "youtubeAccess"
    || targetKey === "youtubeDownload"
    || targetKey === "youtubeBotCheck"
  ) {
    return {
      iconSrc: youtubeLogLogo,
      iconAlt: "YouTube logo"
    };
  }
  return undefined;
}

async function runNetworkDiagnosticCheck() {
  if (networkDiagnosticLoading.value) return;

  const runId = ++networkDiagnosticRunId;
  networkDiagnosticLoading.value = true;
  networkDiagnosticError.value = "";
  networkDiagnosticItems.value = createInitialNetworkDiagnosticItems();
  try {
    const activeProxy = resolveActiveProxySettings({
      proxyMode: props.proxyMode,
      httpsProxyAddress: props.httpsProxyAddress,
      httpsProxyPort: props.httpsProxyPort,
      httpsProxyUsername: props.httpsProxyUsername,
      httpsProxyPassword: props.httpsProxyPassword,
      socketProxyAddress: props.socketProxyAddress,
      socketProxyPort: props.socketProxyPort,
      socketProxyUsername: props.socketProxyUsername,
      socketProxyPassword: props.socketProxyPassword
    });
    const request: NetworkDiagnosticRequest = {
      proxyMode: activeProxy.proxyMode,
      proxyAddress: activeProxy.proxyAddress,
      proxyPort: activeProxy.proxyPort,
      proxyUsername: activeProxy.proxyUsername,
      proxyPassword: activeProxy.proxyPassword
    };
    const checkedAt = String(Math.floor(Date.now() / 1000));
    const readableTime = new Date().toLocaleTimeString();
    networkDiagnosticCheckedAt.value = checkedAt;
    props.onAppendLog(`[网络检测] 开始 (${readableTime})`);

    for (const target of NETWORK_DIAGNOSTIC_TARGETS) {
      if (runId !== networkDiagnosticRunId) {
        return;
      }

      networkDiagnosticItems.value = networkDiagnosticItems.value.map((entry) => (
        entry.key === target.key
          ? {
              ...entry,
              status: "checking",
              progress: 12,
              message: target.checkingMessage
            }
          : entry
      ));
      startNetworkDiagnosticProgressTimer(runId, target.key);

      try {
        const item = await requestNetworkDiagnosticItem(request, target.key);
        stopNetworkDiagnosticProgressTimer();
        if (runId !== networkDiagnosticRunId) {
          return;
        }
        networkDiagnosticItems.value = networkDiagnosticItems.value.map((entry) => (
          entry.key === target.key
            ? {
                ...item,
                key: target.key,
                status: item.ok ? "ok" : "failed",
                progress: 100
              }
            : entry
        ));
        const logIcon = resolveNetworkDiagnosticLogIcon(target.key);
        const statusEmoji = item.ok ? "✅" : "❌";
        const statusText = item.ok ? "正常" : "异常";
        props.onAppendLog(
          `[网络检测] ${item.label}: ${statusEmoji} ${statusText} | ${item.message}`,
          {
            rawLine: `[网络检测] ${item.label}: ${statusText} | ${item.message}`,
            ...logIcon
          }
        );
      } catch (error) {
        stopNetworkDiagnosticProgressTimer();
        if (runId !== networkDiagnosticRunId) {
          return;
        }
        const errorText = String(error);
        networkDiagnosticItems.value = networkDiagnosticItems.value.map((entry) => (
          entry.key === target.key
            ? {
                ...entry,
                ok: false,
                status: "failed",
                progress: 100,
                message: `检测失败：${errorText}`
              }
            : entry
        ));
        const logIcon = resolveNetworkDiagnosticLogIcon(target.key);
        props.onAppendLog(
          `[网络检测] ${target.label}: ❌ 异常 | ${errorText}`,
          {
            rawLine: `[网络检测] ${target.label}: 异常 | ${errorText}`,
            ...logIcon
          }
        );
      }
    }
  } catch (error) {
    stopNetworkDiagnosticProgressTimer();
    if (runId !== networkDiagnosticRunId) {
      return;
    }
    networkDiagnosticCheckedAt.value = "";
    networkDiagnosticError.value = String(error);
    props.onAppendLog(`[网络检测] ❌ 失败: ${String(error)}`, {
      rawLine: `[网络检测] 失败: ${String(error)}`
    });
  } finally {
    if (runId === networkDiagnosticRunId) {
      stopNetworkDiagnosticProgressTimer();
      networkDiagnosticLoading.value = false;
    }
  }
}

onUnmounted(() => {
  stopNetworkDiagnosticProgressTimer();
  window.removeEventListener("pointermove", moveNetworkDiagnosticDrag);
  window.removeEventListener("pointerup", endNetworkDiagnosticDrag);
  window.removeEventListener("pointercancel", endNetworkDiagnosticDrag);
});

defineExpose({
  open: openNetworkDiagnosticDialog,
  close: closeNetworkDiagnosticDialog
});
</script>

<template>
  <div
      v-if="showNetworkDiagnosticDialog"
      class="confirm-backdrop"
      @click="closeNetworkDiagnosticDialog"
  >
    <div
        ref="networkDiagnosticDialogRef"
        class="confirm-panel network-diagnostic-dialog"
        :style="networkDiagnosticPosition ? {
          position: 'fixed',
          left: `${networkDiagnosticPosition.x}px`,
          top: `${networkDiagnosticPosition.y}px`,
          margin: '0'
        } : undefined"
        @click.stop
    >
      <div
          class="network-diagnostic-head"
          @pointerdown="startNetworkDiagnosticDrag"
          @pointermove="moveNetworkDiagnosticDrag"
          @pointerup="endNetworkDiagnosticDrag"
        @pointercancel="endNetworkDiagnosticDrag"
      >
        <div class="network-diagnostic-heading">
          <p class="task-title network-diagnostic-title">
            <span class="network-diagnostic-title-emoji" aria-hidden="true">🌐</span>
            <span>网络检测</span>
          </p>
        </div>
        <button
            type="button"
            class="network-diagnostic-close"
            @click="closeNetworkDiagnosticDialog"
        >
          ×
        </button>
      </div>

      <p v-if="networkDiagnosticError" class="helper-text delete-feedback">{{ networkDiagnosticError }}</p>

      <div v-if="networkDiagnosticItems.length" class="network-diagnostic-list">
        <article
            v-for="item in networkDiagnosticItems"
            :key="item.key"
            class="network-diagnostic-item"
            :class="{
              'is-pending': item.status === 'pending',
              'is-checking': item.status === 'checking',
              'is-failed': item.status === 'failed'
            }"
        >
          <div class="network-diagnostic-item-head">
            <span
                v-if="item.status === 'checking'"
                class="network-diagnostic-spinner"
                aria-hidden="true"
            ></span>
            <span
                v-else
                class="network-diagnostic-status"
                :class="{
                  'is-pending': item.status === 'pending',
                  'is-failed': item.status === 'failed'
                }"
            ></span>
            <strong>{{ item.label }}</strong>
            <span v-if="item.status === 'ok'" class="network-diagnostic-item-emoji">✅</span>
            <span v-else-if="item.status === 'failed'" class="network-diagnostic-item-emoji">❌</span>
            <span
              class="network-diagnostic-result-text"
              :class="{
                'is-pending': item.status === 'pending',
                'is-checking': item.status === 'checking',
                'is-ok': item.status === 'ok',
                'is-failed': item.status === 'failed'
              }"
            >
              <template v-if="item.status === 'checking'">
                <span class="network-diagnostic-spinner network-diagnostic-spinner-sm" aria-hidden="true"></span>
                <span>检测中 {{ item.progress }}%</span>
              </template>
              <template v-else-if="item.status === 'pending'">等待检测 0%</template>
              <template v-else>{{ item.ok ? "正常 100%" : "异常 100%" }}</template>
            </span>
          </div>
          <div class="network-diagnostic-message-row">
            <img
                v-if="item.key === 'bilibiliAccess' || item.key === 'bilibiliDownload'"
                :src="bilibiliLogo"
                alt="B站 logo"
                class="network-diagnostic-platform-logo"
            />
            <img
                v-else-if="item.key === 'youtubeAccess' || item.key === 'youtubeDownload' || item.key === 'youtubeBotCheck'"
                :src="youtubeLogo"
                alt="YouTube logo"
                class="network-diagnostic-platform-logo"
            />
            <p class="helper-text network-diagnostic-message">{{ item.message }}</p>
          </div>
          <div class="network-diagnostic-progress-track" aria-hidden="true">
            <div
                class="network-diagnostic-progress-fill"
                :class="{
                  'is-pending': item.status === 'pending',
                  'is-checking': item.status === 'checking',
                  'is-ok': item.status === 'ok',
                  'is-failed': item.status === 'failed'
                }"
                :style="{ width: `${item.progress}%` }"
            ></div>
          </div>
        </article>
      </div>

      <div class="inline-actions network-diagnostic-actions">
        <button
            type="button"
            class="ghost-btn"
            @click="closeNetworkDiagnosticDialog"
        >
          关闭
        </button>
        <button
            type="button"
            class="ghost-btn"
            :disabled="networkDiagnosticLoading"
            @click="runNetworkDiagnosticCheck"
        >
          {{ networkDiagnosticLoading ? "检测中..." : "重新检测" }}
        </button>
      </div>
    </div>
  </div>

</template>

