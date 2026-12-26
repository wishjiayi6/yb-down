<script setup lang="ts">
import { ref } from "vue";
import { isMacOS } from "../../../shared/platform";
import { getCurrentWindow } from "../../../shared/tauri/window";
import projectLogo from "../../../assets/project-logo.png";

defineProps<{
  appCpuPercent?: number | null;
  processMemoryBytes?: number;
  totalSystemMemoryBytes?: number;
  availableSystemMemoryBytes?: number;
  refreshingMemoryStats?: boolean;
  formatBytes: (value?: number) => string;
  onRefreshMemoryStats?: () => Promise<void> | void;
}>();

const appWindow = getCurrentWindow();
const isMac = isMacOS();
const TITLEBAR_METRICS_VISIBLE_STORAGE_KEY = "video_downloader.titlebar_metrics_visible";
const metricsVisible = ref(readMetricsVisible());

/**
 * 读取对应的初始数据或状态。
 */
function readMetricsVisible() {
  try {
    return window.localStorage.getItem(TITLEBAR_METRICS_VISIBLE_STORAGE_KEY) !== "false";
  } catch (_) {
    return true;
  }
}

/**
 * 启动拖拽（仅响应左键单击，避免右键/中键或双击最大化被抢占）。
 */
function startDrag(event: PointerEvent) {
  if (event.button !== 0 || event.detail >= 2) {
    return;
  }
  void appWindow.startDragging();
}

/**
 * 将当前窗口最小化到任务栏。
 */
function minimizeWindow() {
  void appWindow.minimize();
}

/**
 * 切换maximize窗口。
 */
function toggleMaximizeWindow() {
  void appWindow.toggleMaximize();
}

/**
 * 关闭窗口。
 */
function closeWindow() {
  void appWindow.close();
}

/**
 * 切换metricsvisible。
 */
function toggleMetricsVisible() {
  metricsVisible.value = !metricsVisible.value;
  try {
    window.localStorage.setItem(
      TITLEBAR_METRICS_VISIBLE_STORAGE_KEY,
      metricsVisible.value ? "true" : "false"
    );
  } catch (_) {
    // Keep runtime state when storage is unavailable.
  }
}

/**
 * 格式化cpupercent。
 */
function formatCpuPercent(value?: number | null) {
  if (typeof value !== "number" || Number.isNaN(value)) {
    return "--";
  }
  if (value >= 10) {
    return `${value.toFixed(0)}%`;
  }
  return `${value.toFixed(1)}%`;
}
</script>

<template>
  <header class="app-titlebar" :class="{ 'is-mac': isMac }" @pointerdown.self="startDrag" @dblclick.self="toggleMaximizeWindow">
    <div class="app-titlebar-drag-region" @pointerdown="startDrag" @dblclick="toggleMaximizeWindow">
      <div v-if="isMac" class="app-titlebar-mac-controls" @pointerdown.stop @dblclick.stop>
        <button
          type="button"
          class="app-titlebar-mac-dot close"
          aria-label="关闭"
          title="关闭"
          @click.stop="closeWindow"
        >
          <span aria-hidden="true">×</span>
        </button>
        <button
          type="button"
          class="app-titlebar-mac-dot minimize"
          aria-label="最小化"
          title="最小化"
          @click.stop="minimizeWindow"
        >
          <span aria-hidden="true">−</span>
        </button>
        <button
          type="button"
          class="app-titlebar-mac-dot maximize"
          aria-label="缩放"
          title="缩放"
          @click.stop="toggleMaximizeWindow"
        >
          <span aria-hidden="true">+</span>
        </button>
      </div>
      <button
        type="button"
        class="app-titlebar-logo-toggle"
        :aria-label="metricsVisible ? '隐藏系统数据' : '显示系统数据'"
        :title="metricsVisible ? '隐藏系统数据' : '显示系统数据'"
        @pointerdown.stop
        @dblclick.stop
        @click.stop="toggleMetricsVisible"
      >
        <img :src="projectLogo" alt="" aria-hidden="true" class="app-titlebar-icon" />
      </button>
      <span class="app-titlebar-title">优哔Down</span>
    </div>

    <div
      class="app-titlebar-metrics"
      :class="{ hidden: !metricsVisible }"
      @pointerdown="startDrag"
      @dblclick="toggleMaximizeWindow"
    >
      <span class="app-titlebar-metric">
        <strong>应用CPU</strong>
        <span>{{ formatCpuPercent(appCpuPercent) }}</span>
      </span>
      <span class="app-titlebar-metric-separator">|</span>
      <span class="app-titlebar-metric">
        <strong>应用内存</strong>
        <span>{{ formatBytes(processMemoryBytes) }}</span>
      </span>
      <span class="app-titlebar-metric-separator">|</span>
      <span class="app-titlebar-metric">
        <strong>系统总内存</strong>
        <span>{{ formatBytes(totalSystemMemoryBytes) }}</span>
      </span>
      <span class="app-titlebar-metric-separator">|</span>
      <span class="app-titlebar-metric">
        <strong>可用内存</strong>
        <span>{{ formatBytes(availableSystemMemoryBytes) }}</span>
      </span>
      <span class="app-titlebar-metric-separator">|</span>
      <button
        type="button"
        class="app-titlebar-refresh"
        :disabled="refreshingMemoryStats"
        title="手动刷新系统数据"
        @pointerdown.stop
        @dblclick.stop
        @click.stop="onRefreshMemoryStats?.()"
      >
        {{ refreshingMemoryStats ? "刷新中" : "刷新" }}
      </button>
    </div>

    <div v-if="!isMac" class="app-titlebar-controls">
      <button type="button" class="app-titlebar-button" aria-label="最小化" @click="minimizeWindow">
        <span class="app-titlebar-minimize" aria-hidden="true"></span>
      </button>
      <button type="button" class="app-titlebar-button" aria-label="最大化" @click="toggleMaximizeWindow">
        <span class="app-titlebar-maximize" aria-hidden="true"></span>
      </button>
      <button type="button" class="app-titlebar-button close" aria-label="关闭" @click="closeWindow">
        <span class="app-titlebar-close" aria-hidden="true"></span>
      </button>
    </div>
    <div v-else class="app-titlebar-mac-spacer" @pointerdown="startDrag" @dblclick="toggleMaximizeWindow"></div>
  </header>
</template>
