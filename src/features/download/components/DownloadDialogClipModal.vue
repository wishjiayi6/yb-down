<script setup lang="ts">
import { computed, onBeforeUnmount, ref, watch } from "vue";
import type {
  ClipMode,
  ClipSettingsUpdate,
  ClipSubtitleDanmakuMode
} from "../../downloader/types";
import {
  formatClipTimeDisplay,
  parseClipTimeInput,
  validateClipRange
} from "./clipTimeHelpers";

const props = defineProps<{
  open: boolean;
  clipModalOpen: boolean;
  isLightTheme: boolean;
  isCustomLightTheme: boolean;
  isCustomDarkTheme: boolean;
  isBilibiliSource: boolean;
  videoDuration?: number;
  clipEnabled: boolean;
  clipStart?: number | null;
  clipEnd?: number | null;
  clipMode: ClipMode;
  clipSubtitleDanmakuMode: ClipSubtitleDanmakuMode;
  onClose: () => void;
  onClipSettingsChange: (patch: ClipSettingsUpdate) => void;
}>();

const startInput = ref("00:00");
const endInput = ref("");
const localMode = ref<ClipMode>("fast");
const localAssetMode = ref<ClipSubtitleDanmakuMode>("clip");

const panelRef = ref<HTMLElement | null>(null);
const dragOffset = ref({ x: 0, y: 0 });
const dragging = ref(false);
let dragPointerId: number | null = null;
let dragStartClientX = 0;
let dragStartClientY = 0;
let dragStartOffsetX = 0;
let dragStartOffsetY = 0;
let dragBounds = { minX: 0, maxX: 0, minY: 0, maxY: 0 };

const panelStyle = computed(() => (
  dragOffset.value.x !== 0 || dragOffset.value.y !== 0
    ? { transform: `translate3d(${dragOffset.value.x}px, ${dragOffset.value.y}px, 0)` }
    : undefined
));

function handlePointerMove(event: PointerEvent) {
  if (!dragging.value || event.pointerId !== dragPointerId) return;
  const nextX = dragStartOffsetX + (event.clientX - dragStartClientX);
  const nextY = dragStartOffsetY + (event.clientY - dragStartClientY);
  dragOffset.value = {
    x: Math.min(dragBounds.maxX, Math.max(dragBounds.minX, nextX)),
    y: Math.min(dragBounds.maxY, Math.max(dragBounds.minY, nextY))
  };
}

function stopDrag() {
  if (!dragging.value) return;
  dragging.value = false;
  dragPointerId = null;
  window.removeEventListener("pointermove", handlePointerMove);
  window.removeEventListener("pointerup", handlePointerUp);
  window.removeEventListener("pointercancel", handlePointerUp);
}

function handlePointerUp(event: PointerEvent) {
  if (dragPointerId !== null && event.pointerId !== dragPointerId) return;
  stopDrag();
}

function handleHeadPointerDown(event: PointerEvent) {
  if (event.button !== 0) return;
  const target = event.target as HTMLElement | null;
  if (target?.closest("button, input, textarea, select, a")) return;
  const panel = panelRef.value;
  if (!panel) return;

  const rect = panel.getBoundingClientRect();
  const baseLeft = rect.left - dragOffset.value.x;
  const baseTop = rect.top - dragOffset.value.y;
  const margin = 8;
  dragBounds = {
    minX: margin - baseLeft,
    maxX: Math.max(margin - baseLeft, window.innerWidth - margin - rect.width - baseLeft),
    minY: margin - baseTop,
    maxY: Math.max(margin - baseTop, window.innerHeight - margin - rect.height - baseTop)
  };
  dragPointerId = event.pointerId;
  dragStartClientX = event.clientX;
  dragStartClientY = event.clientY;
  dragStartOffsetX = dragOffset.value.x;
  dragStartOffsetY = dragOffset.value.y;
  dragging.value = true;

  window.addEventListener("pointermove", handlePointerMove);
  window.addEventListener("pointerup", handlePointerUp);
  window.addEventListener("pointercancel", handlePointerUp);
}

onBeforeUnmount(() => {
  stopDrag();
});

const clipModeOptions: Array<{ value: ClipMode; label: string; desc: string }> = [
  {
    value: "fast",
    label: "⚡ 极速模式（关键帧无损）",
    desc: "流拷贝无损直切，速度极快（起止可能有 1~5 秒关键帧偏差）"
  },
  {
    value: "precise",
    label: "🎯 精准模式（帧级精准）",
    desc: "精确到帧/毫秒，无黑屏或多余画面（需重编码）"
  }
];

const assetModeOptions = computed<Array<{ value: ClipSubtitleDanmakuMode; label: string; desc: string }>>(() => {
  const targetLabel = props.isBilibiliSource ? "字幕与弹幕" : "字幕";
  return [
    {
      value: "clip",
      label: "✂️ 同步裁剪",
      desc: `按时间片区间裁剪${targetLabel}并自动对齐时间轴`
    },
    {
      value: "full",
      label: "📄 下载全片",
      desc: `保留完整原视频的${targetLabel}文件`
    },
    {
      value: "skip",
      label: "⏭️ 跳过",
      desc: `下载时间片时跳过${targetLabel}`
    }
  ];
});

function syncLocalStateFromProps() {
  const duration = props.videoDuration && props.videoDuration > 0 ? props.videoDuration : undefined;
  const forceHours = Boolean(duration && duration >= 3600);
  const effectiveStart = props.clipStart !== undefined && props.clipStart !== null
    ? props.clipStart
    : 0;
  const effectiveEnd = props.clipEnd !== undefined && props.clipEnd !== null
    ? props.clipEnd
    : (duration ?? null);

  startInput.value = formatClipTimeDisplay(effectiveStart, forceHours) || "00:00";
  endInput.value = effectiveEnd !== null ? formatClipTimeDisplay(effectiveEnd, forceHours) : "";
  localMode.value = props.clipMode || "fast";
  localAssetMode.value = props.clipSubtitleDanmakuMode || "clip";
}

watch(
  () => props.clipModalOpen,
  (isOpen) => {
    stopDrag();
    if (isOpen) {
      dragOffset.value = { x: 0, y: 0 };
      syncLocalStateFromProps();
    }
  },
  { immediate: true }
);

watch(
  () => props.videoDuration,
  (duration) => {
    if (!props.clipModalOpen || !duration || duration <= 0) {
      return;
    }
    if (!endInput.value.trim()) {
      const forceHours = duration >= 3600;
      endInput.value = formatClipTimeDisplay(duration, forceHours);
    }
  }
);

const parsedStart = computed(() => parseClipTimeInput(startInput.value));
const parsedEnd = computed(() => parseClipTimeInput(endInput.value));
const validationError = computed(() => validateClipRange(parsedStart.value, parsedEnd.value, props.videoDuration));
const clipDurationSeconds = computed(() => {
  if (parsedStart.value === null || parsedEnd.value === null || parsedEnd.value <= parsedStart.value) {
    return 0;
  }
  return parsedEnd.value - parsedStart.value;
});
const clipDurationLabel = computed(() => (
  clipDurationSeconds.value > 0
    ? formatClipTimeDisplay(clipDurationSeconds.value)
    : "-"
));
const showLongPreciseHint = computed(() => (
  localMode.value === "precise" && clipDurationSeconds.value > 180
));
const totalDurationLabel = computed(() => (
  props.videoDuration && props.videoDuration > 0
    ? formatClipTimeDisplay(props.videoDuration)
    : "未知"
));

function fillFullDuration() {
  const duration = props.videoDuration && props.videoDuration > 0 ? props.videoDuration : undefined;
  const forceHours = Boolean(duration && duration >= 3600);
  startInput.value = formatClipTimeDisplay(0, forceHours);
  if (duration !== undefined) {
    endInput.value = formatClipTimeDisplay(duration, forceHours);
  }
}

function handleConfirm() {
  if (validationError.value || parsedStart.value === null || parsedEnd.value === null) {
    return;
  }
  const clampedEnd = props.videoDuration && props.videoDuration > 0
    ? Math.min(parsedEnd.value, props.videoDuration)
    : parsedEnd.value;
  props.onClipSettingsChange({
    clipEnabled: true,
    clipStart: parsedStart.value,
    clipEnd: clampedEnd,
    clipMode: localMode.value,
    clipSubtitleDanmakuMode: localAssetMode.value
  });
  props.onClose();
}

function handleDisableAndClose() {
  props.onClipSettingsChange({ clipEnabled: false });
  props.onClose();
}
</script>

<template>
  <Teleport to="body">
    <div
      v-if="open && clipModalOpen"
      class="subtitle-modal-mask"
      :class="{
        'theme-light': isLightTheme,
        'theme-custom-light': isCustomLightTheme,
        'theme-custom-dark': isCustomDarkTheme
      }"
      @click="onClose"
    >
      <div
        ref="panelRef"
        class="subtitle-modal-panel clip-modal-panel"
        :class="{ dragging }"
        :style="panelStyle"
        @click.stop
        @pointerdown.stop
      >
        <div class="subtitle-modal-head clip-modal-drag-head" @pointerdown="handleHeadPointerDown">
          <p class="subtitle-modal-title">时间片下载设置</p>
          <button
            class="subtitle-modal-close"
            type="button"
            @pointerdown.stop
            @click="onClose"
          >
            关闭
          </button>
        </div>

        <div class="clip-modal-body">
          <section class="subtitle-modal-section clip-modal-time-section">
            <div class="clip-modal-time-head">
              <p class="subtitle-modal-section-title">
                时间范围
                <span class="subtitle-modal-section-hint">（总时长 {{ totalDurationLabel }} · 片段 {{ clipDurationLabel }}）</span>
              </p>
              <button
                v-if="videoDuration && videoDuration > 0"
                type="button"
                class="clip-modal-reset-btn"
                @click="fillFullDuration"
              >
                重置为全片
              </button>
            </div>
            <div class="clip-time-inputs">
              <label class="clip-time-field">
                <span class="clip-time-field-label">▶️ 开始时间</span>
                <input
                  v-model="startInput"
                  class="clip-time-input"
                  type="text"
                  placeholder="00:00 或 00:01:20.5"
                  autocomplete="off"
                />
              </label>
              <span class="clip-time-separator">—</span>
              <label class="clip-time-field">
                <span class="clip-time-field-label">⏹️ 结束时间</span>
                <input
                  v-model="endInput"
                  class="clip-time-input"
                  type="text"
                  placeholder="01:30 或 00:02:45"
                  autocomplete="off"
                />
              </label>
            </div>
            <p v-if="validationError" class="clip-modal-error" role="alert">{{ validationError }}</p>
            <p v-else-if="showLongPreciseHint" class="clip-modal-warn" role="status">
              片段超过 3 分钟，精准重编码耗时较久；若需秒级导出可切换为极速无损模式
            </p>
            <p v-else class="clip-modal-tip">支持 MM:SS、HH:MM:SS 或秒数（可带小数，如 01:23.5）</p>
          </section>

          <div class="clip-modal-options-grid">
            <section class="subtitle-modal-section">
              <p class="subtitle-modal-section-title">裁剪精度</p>
              <button
                v-for="option in clipModeOptions"
                :key="`clip-mode-${option.value}`"
                class="subtitle-modal-option clip-modal-option-card"
                :class="{ active: localMode === option.value }"
                type="button"
                @click="localMode = option.value"
              >
                <span class="subtitle-modal-radio" aria-hidden="true"></span>
                <span class="clip-modal-option-copy">
                  <span class="clip-modal-option-title">{{ option.label }}</span>
                  <span class="clip-modal-option-desc">{{ option.desc }}</span>
                </span>
              </button>
            </section>

            <section class="subtitle-modal-section">
              <p class="subtitle-modal-section-title">
                {{ isBilibiliSource ? "字幕 / 弹幕处理" : "字幕处理" }}
              </p>
              <button
                v-for="option in assetModeOptions"
                :key="`clip-asset-${option.value}`"
                class="subtitle-modal-option clip-modal-option-card"
                :class="{ active: localAssetMode === option.value }"
                type="button"
                @click="localAssetMode = option.value"
              >
                <span class="subtitle-modal-radio" aria-hidden="true"></span>
                <span class="clip-modal-option-copy">
                  <span class="clip-modal-option-title">{{ option.label }}</span>
                  <span class="clip-modal-option-desc">{{ option.desc }}</span>
                </span>
              </button>
            </section>
          </div>
        </div>

        <div class="clip-modal-footer">
          <button
            v-if="clipEnabled"
            type="button"
            class="ghost-btn clip-modal-footer-btn"
            @click="handleDisableAndClose"
          >
            关闭时间片
          </button>
          <button
            type="button"
            class="primary-btn clip-modal-footer-btn"
            :disabled="Boolean(validationError)"
            @click="handleConfirm"
          >
            应用时间片
          </button>
        </div>
      </div>
    </div>
  </Teleport>
</template>

<style scoped src="./DownloadDialog.css"></style>
