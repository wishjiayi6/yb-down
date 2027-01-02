<script setup lang="ts">
import { nextTick, onBeforeUnmount, onMounted, ref, watch } from "vue";
import bilibiliLogo from "../../../assets/bilibili-logo.svg";
import youtubeLogo from "../../../assets/youtube-logo.svg";
import CenteredSelect from "../../download/components/CenteredSelect.vue";
import type {
  DefaultAudioCodecPreset,
  DefaultAudioQualityPreset,
  DefaultContainerPreset,
  DefaultResolutionPreset,
  DefaultVideoCodecPreset,
  MediaMode
} from "../../downloader/types";
import { pickSettingsContextBindings, useSettingsPageContext } from "../context/settingsPageContext";
import {
  audioCodecPresetOptions,
  audioContainerPresetOptions,
  audioQualityPresetOptions,
  biliSubtitlePresetOptions,
  mediaModeOptions,
  oneClickSelectStyle,
  resolutionPresetOptions,
  subtitleFormatOptions,
  subtitlePresetOptions,
  videoCodecPresetOptions,
  videoContainerPresetOptions
} from "./settingsPageOptions";

const props = useSettingsPageContext();
const {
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
  onUpdateIsolatedDefaultVideoCodecPreset
} = pickSettingsContextBindings(props, [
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
  "onUpdateIsolatedDefaultVideoCodecPreset"
] as const);

const defaultParameterPresetDialogOpen = ref(false);
const isolatedParameterPresetDialogOpen = ref(false);
const defaultSubtitleDialogOpen = ref(false);
const isolatedSubtitleDialogOpen = ref(false);

const defaultPresetDialogRef = ref<HTMLElement | null>(null);
const isolatedPresetDialogRef = ref<HTMLElement | null>(null);
const defaultPresetDialogPosition = ref({ x: 0, y: 0 });
const isolatedPresetDialogPosition = ref({ x: 0, y: 0 });
const defaultPresetDialogDragging = ref(false);
const isolatedPresetDialogDragging = ref(false);

type LocalKey = "default" | "isolated";
let activeDrag: { key: LocalKey; pointerId: number; offsetX: number; offsetY: number } | null = null;

function getBinding(key: LocalKey) {
  return key === "default"
    ? { open: defaultParameterPresetDialogOpen, el: defaultPresetDialogRef, pos: defaultPresetDialogPosition, dragging: defaultPresetDialogDragging }
    : { open: isolatedParameterPresetDialogOpen, el: isolatedPresetDialogRef, pos: isolatedPresetDialogPosition, dragging: isolatedPresetDialogDragging };
}

function clampPos(key: LocalKey, nextX: number, nextY: number) {
  const el = getBinding(key).el.value;
  const w = el?.offsetWidth ?? 360;
  const h = el?.offsetHeight ?? 420;
  const pad = 16;
  return {
    x: Math.min(Math.max(pad, nextX), Math.max(pad, window.innerWidth - w - pad)),
    y: Math.min(Math.max(pad, nextY), Math.max(pad, window.innerHeight - h - pad))
  };
}

async function centerDialog(key: LocalKey) {
  await nextTick();
  const binding = getBinding(key);
  const el = binding.el.value;
  if (!el) return;
  const bothOpen = defaultParameterPresetDialogOpen.value && isolatedParameterPresetDialogOpen.value;
  const splitOffset = bothOpen ? (key === "default" ? -190 : 190) : 0;
  binding.pos.value = clampPos(
    key,
    Math.round((window.innerWidth - el.offsetWidth) / 2) + splitOffset,
    Math.round((window.innerHeight - el.offsetHeight) / 2)
  );
}

function stopDraggingForKey(key: LocalKey) {
  if (activeDrag?.key !== key) return;
  activeDrag = null;
  getBinding(key).dragging.value = false;
}

function handleDragStart(key: LocalKey, event: PointerEvent) {
  if (event.button !== 0) return;
  const target = event.target as HTMLElement | null;
  if (target?.closest("button, input, select, textarea, a")) return;
  const binding = getBinding(key);
  activeDrag = {
    key,
    pointerId: event.pointerId,
    offsetX: event.clientX - binding.pos.value.x,
    offsetY: event.clientY - binding.pos.value.y
  };
  binding.dragging.value = true;
  (event.currentTarget as HTMLElement | null)?.setPointerCapture?.(event.pointerId);
}

function handlePointerMove(event: PointerEvent) {
  if (!activeDrag || activeDrag.pointerId !== event.pointerId) return;
  const binding = getBinding(activeDrag.key);
  binding.pos.value = clampPos(
    activeDrag.key,
    event.clientX - activeDrag.offsetX,
    event.clientY - activeDrag.offsetY
  );
}

function handlePointerUp(event: PointerEvent) {
  if (!activeDrag || activeDrag.pointerId !== event.pointerId) return;
  stopDraggingForKey(activeDrag.key);
}

function handleWindowResize() {
  if (defaultParameterPresetDialogOpen.value) {
    defaultPresetDialogPosition.value = clampPos("default", defaultPresetDialogPosition.value.x, defaultPresetDialogPosition.value.y);
  }
  if (isolatedParameterPresetDialogOpen.value) {
    isolatedPresetDialogPosition.value = clampPos("isolated", isolatedPresetDialogPosition.value.x, isolatedPresetDialogPosition.value.y);
  }
}

onMounted(() => {
  window.addEventListener("resize", handleWindowResize);
});

onBeforeUnmount(() => {
  window.removeEventListener("resize", handleWindowResize);
});

function closeDefaultParameterPresetDialog() {
  defaultParameterPresetDialogOpen.value = false;
  defaultSubtitleDialogOpen.value = false;
  stopDraggingForKey("default");
}

function closeIsolatedParameterPresetDialog() {
  isolatedParameterPresetDialogOpen.value = false;
  isolatedSubtitleDialogOpen.value = false;
  stopDraggingForKey("isolated");
}

function openDefaultSubtitleDialog() {
  if (!props.defaultDownloadSubtitle) return;
  defaultSubtitleDialogOpen.value = true;
}

function closeDefaultSubtitleDialog() {
  defaultSubtitleDialogOpen.value = false;
}

function closeIsolatedSubtitleDialog() {
  isolatedSubtitleDialogOpen.value = false;
}

function handleDefaultSubtitleChipToggle() {
  const nextChecked = !props.defaultDownloadSubtitle;
  props.onUpdateDefaultDownloadSubtitle(nextChecked);
  defaultSubtitleDialogOpen.value = nextChecked;
}

function handleIsolatedSubtitleChipToggle() {
  const isCurrentlyChecked = props.isolatedDefaultSubtitlePreset !== "none";
  if (isCurrentlyChecked) {
    props.onUpdateIsolatedDefaultSubtitlePreset("none");
    isolatedSubtitleDialogOpen.value = false;
    return;
  }

  props.onUpdateIsolatedDefaultSubtitlePreset(
    props.isolatedLastEnabledSubtitlePreset === "none"
      ? "zh-Han-json3"
      : props.isolatedLastEnabledSubtitlePreset
  );
  isolatedSubtitleDialogOpen.value = true;
}

function handleIsolatedSubtitleLabelClick() {
  if (props.isolatedDefaultSubtitlePreset === "none") {
    props.onUpdateIsolatedDefaultSubtitlePreset(
      props.isolatedLastEnabledSubtitlePreset === "none"
        ? "zh-Han-json3"
        : props.isolatedLastEnabledSubtitlePreset
    );
  }
  isolatedSubtitleDialogOpen.value = true;
}

function setDefaultOpen(open: boolean) {
  defaultParameterPresetDialogOpen.value = open;
  if (!open) {
    defaultSubtitleDialogOpen.value = false;
    stopDraggingForKey("default");
  }
}

function setIsolatedOpen(open: boolean) {
  isolatedParameterPresetDialogOpen.value = open;
  if (!open) {
    isolatedSubtitleDialogOpen.value = false;
    stopDraggingForKey("isolated");
  }
}

watch(defaultParameterPresetDialogOpen, (open) => {
  if (open) void centerDialog("default");
});

watch(isolatedParameterPresetDialogOpen, (open) => {
  if (open) void centerDialog("isolated");
});

watch(
  () => defaultParameterPresetDialogOpen.value && isolatedParameterPresetDialogOpen.value,
  () => {
    if (defaultParameterPresetDialogOpen.value && !defaultPresetDialogDragging.value) {
      void centerDialog("default");
    }
    if (isolatedParameterPresetDialogOpen.value && !isolatedPresetDialogDragging.value) {
      void centerDialog("isolated");
    }
  }
);

defineExpose({
  setDefaultOpen,
  setIsolatedOpen
});
</script>

<template>
  <!-- B 站一键下载预设弹窗 -->
  <div
      v-if="defaultParameterPresetDialogOpen"
      class="ocp-backdrop"
      @click="closeDefaultParameterPresetDialog"
  ></div>
  <div
      v-if="defaultParameterPresetDialogOpen"
      class="ocp-layer is-default"
      :class="{ 'is-split': isolatedParameterPresetDialogOpen }"
  >
    <div
        ref="defaultPresetDialogRef"
        class="ocp-dialog"
        :class="{ dragging: defaultPresetDialogDragging }"
        :style="{ left: `${defaultPresetDialogPosition.x}px`, top: `${defaultPresetDialogPosition.y}px` }"
        role="dialog"
        aria-modal="true"
        aria-label="B 站一键下载预设"
        @pointermove="handlePointerMove"
        @pointerup="handlePointerUp"
        @pointercancel="handlePointerUp"
        @click.stop
    >
      <header
          class="ocp-header dialog-drag-handle"
          @pointerdown="handleDragStart('default', $event)"
      >
        <div class="ocp-header-left">
          <span class="ocp-brand-icon is-bili" aria-hidden="true">
            <img :src="bilibiliLogo" alt="" class="ocp-brand-img" />
          </span>
          <div class="ocp-header-copy">
            <h3 class="ocp-title">B 站一键下载预设</h3>
            <p class="ocp-subtitle">开启一键下载后，解析完成将自动按以下参数下载</p>
          </div>
        </div>
        <button
            class="ocp-close-btn"
            type="button"
            title="关闭"
            aria-label="关闭 B 站一键下载预设"
            @click="closeDefaultParameterPresetDialog"
        >
          <svg viewBox="0 0 18 18" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" aria-hidden="true">
            <path d="M4.5 4.5 13.5 13.5M13.5 4.5l-9 9" />
          </svg>
        </button>
      </header>

      <div class="ocp-body">
        <!-- 区块一：基础配置 -->
        <section class="ocp-section-card">
          <h4 class="ocp-section-title">基础配置</h4>

          <div class="ocp-field">
            <span class="ocp-field-label">下载内容</span>
            <div class="ocp-segmented" role="tablist" aria-label="下载内容">
              <button
                  v-for="option in mediaModeOptions"
                  :key="`bili-mode-${option.value}`"
                  type="button"
                  role="tab"
                  :aria-selected="defaultMediaMode === option.value"
                  :class="['ocp-seg-btn', { active: defaultMediaMode === option.value }]"
                  @click="onUpdateDefaultMediaMode(option.value)"
              >
                {{ option.label }}
              </button>
            </div>
          </div>

          <div :class="['ocp-grid-2', { 'is-single': defaultMediaMode === 'audio' }]">
            <div v-if="defaultMediaMode !== 'audio'" class="ocp-field">
              <span class="ocp-field-label">质量</span>
              <CenteredSelect
                  class="ocp-select"
                  :style="oneClickSelectStyle"
                  :model-value="defaultResolutionPreset"
                  :options="resolutionPresetOptions"
                  @update:model-value="onUpdateDefaultResolutionPreset($event as DefaultResolutionPreset)"
              />
            </div>

            <div class="ocp-field">
              <span class="ocp-field-label">格式</span>
              <CenteredSelect
                  class="ocp-select"
                  :style="oneClickSelectStyle"
                  :model-value="defaultContainerPreset"
                  :options="defaultMediaMode === 'audio' ? audioContainerPresetOptions : videoContainerPresetOptions"
                  @update:model-value="onUpdateDefaultContainerPreset($event as DefaultContainerPreset)"
              />
            </div>
          </div>

          <div v-if="defaultMediaMode !== 'video'" class="ocp-field">
            <span class="ocp-field-label">音质</span>
            <CenteredSelect
                class="ocp-select"
                :style="oneClickSelectStyle"
                :model-value="defaultAudioQualityPreset"
                :options="audioQualityPresetOptions"
                @update:model-value="onUpdateDefaultAudioQualityPreset($event as DefaultAudioQualityPreset)"
            />
          </div>
        </section>

        <!-- 区块二：编码偏好 -->
        <section class="ocp-section-card">
          <h4 class="ocp-section-title">编码偏好</h4>

          <div :class="['ocp-grid-2', { 'is-single': defaultMediaMode !== 'av' }]">
            <div v-if="defaultMediaMode !== 'audio'" class="ocp-field">
              <span class="ocp-field-label">视频编码</span>
              <CenteredSelect
                  class="ocp-select"
                  :style="oneClickSelectStyle"
                  :model-value="defaultVideoCodecPreset"
                  :options="videoCodecPresetOptions"
                  @update:model-value="onUpdateDefaultVideoCodecPreset($event as DefaultVideoCodecPreset)"
              />
            </div>

            <div v-if="defaultMediaMode !== 'video'" class="ocp-field">
              <span class="ocp-field-label">音频编码</span>
              <CenteredSelect
                  class="ocp-select"
                  :style="oneClickSelectStyle"
                  :model-value="defaultAudioCodecPreset"
                  :options="audioCodecPresetOptions"
                  @update:model-value="onUpdateDefaultAudioCodecPreset($event as DefaultAudioCodecPreset)"
              />
            </div>
          </div>

          <p
              v-if="defaultMediaMode !== 'audio' && defaultResolutionPreset === 'highest'"
              class="ocp-hint-note"
          >
            最高画质模式下将自动放开视频编码以优先保证最高清晰度。
          </p>
        </section>

        <!-- 区块三：附带下载 -->
        <section class="ocp-extras-section">
          <h4 class="ocp-section-title">附带下载</h4>
          <div class="ocp-chips-grid is-cols-3" role="group" aria-label="B 站附带下载资源">
            <button
                type="button"
                :class="['ocp-chip', { active: defaultDownloadThumbnail }]"
                :aria-pressed="defaultDownloadThumbnail"
                @click="onUpdateDefaultDownloadThumbnail(!defaultDownloadThumbnail)"
            >
              <svg class="ocp-chip-icon" viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.55" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
                <rect x="2.2" y="3" width="11.6" height="10" rx="2" />
                <circle cx="5.8" cy="6.4" r="1.1" />
                <path d="m13.5 10.6-3-2.9a.9.9 0 0 0-1.25 0L4.8 12.2" />
              </svg>
              <span class="ocp-chip-label">封面</span>
              <svg v-if="defaultDownloadThumbnail" class="ocp-chip-check" viewBox="0 0 14 14" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
                <path d="m2.8 7.2 2.8 2.8 5.6-5.6" />
              </svg>
            </button>

            <div :class="['ocp-chip ocp-chip-split', { active: defaultDownloadSubtitle }]">
              <button
                  type="button"
                  class="ocp-chip-main"
                  :aria-pressed="defaultDownloadSubtitle"
                  @click="handleDefaultSubtitleChipToggle"
              >
                <svg class="ocp-chip-icon" viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.55" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
                  <rect x="2.2" y="3.2" width="11.6" height="9.6" rx="2" />
                  <path d="M5 8.8h2.5M9.5 8.8H11M5 10.8h6" />
                </svg>
                <span class="ocp-chip-label">字幕</span>
                <svg v-if="defaultDownloadSubtitle" class="ocp-chip-check" viewBox="0 0 14 14" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
                  <path d="m2.8 7.2 2.8 2.8 5.6-5.6" />
                </svg>
              </button>
              <button
                  v-if="defaultDownloadSubtitle"
                  type="button"
                  class="ocp-chip-gear"
                  title="配置字幕语言与格式"
                  aria-label="配置字幕语言与格式"
                  @click.stop="openDefaultSubtitleDialog"
              >
                <svg viewBox="0 0 14 14" fill="none" stroke="currentColor" stroke-width="1.5" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
                  <circle cx="7" cy="7" r="2" />
                  <path d="M7 1.8v1.3M7 10.9v1.3M1.8 7h1.3M10.9 7h1.3M3.3 3.3l.9.9M9.8 9.8l.9.9M10.7 3.3l-.9.9M4.2 9.8l-.9.9" />
                </svg>
              </button>
            </div>

            <button
                type="button"
                :class="['ocp-chip', { active: defaultDownloadDanmaku }]"
                :aria-pressed="defaultDownloadDanmaku"
                @click="onUpdateDefaultDownloadDanmaku(!defaultDownloadDanmaku)"
            >
              <svg class="ocp-chip-icon" viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.55" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
                <path d="M3 4.2A1.8 1.8 0 0 1 4.8 2.4h6.4A1.8 1.8 0 0 1 13 4.2v5.4a1.8 1.8 0 0 1-1.8 1.8H7.2L4.2 13.6v-2.2A1.8 1.8 0 0 1 3 9.6V4.2Z" />
                <path d="M5.6 6h4.8M5.6 8.4h3.2" />
              </svg>
              <span class="ocp-chip-label">弹幕</span>
              <svg v-if="defaultDownloadDanmaku" class="ocp-chip-check" viewBox="0 0 14 14" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
                <path d="m2.8 7.2 2.8 2.8 5.6-5.6" />
              </svg>
            </button>
          </div>
        </section>
      </div>

      <footer class="ocp-footer">
        <span class="ocp-autosave-tip">
          <span class="ocp-autosave-dot" aria-hidden="true"></span>
          <span>修改实时自动保存</span>
        </span>
        <button class="ocp-done-btn" type="button" @click="closeDefaultParameterPresetDialog">
          完成
        </button>
      </footer>
    </div>

    <div
        v-if="defaultSubtitleDialogOpen"
        class="settings-subtitle-dialog-mask"
        @click="closeDefaultSubtitleDialog"
    >
      <div class="settings-subtitle-dialog" @click.stop>
        <div class="settings-subtitle-dialog-head">
          <p class="settings-subtitle-dialog-title">字幕设置</p>
          <button class="settings-subtitle-dialog-close" type="button" @click="closeDefaultSubtitleDialog">关闭</button>
        </div>
        <div class="settings-subtitle-dialog-grid">
          <section class="settings-subtitle-dialog-section">
            <p class="settings-subtitle-dialog-section-title">字幕格式</p>
            <button
                v-for="option in subtitleFormatOptions"
                :key="`settings-bili-subtitle-format-${option.value}`"
                class="settings-subtitle-dialog-option"
                :class="{ active: defaultSubtitleFormat === option.value }"
                type="button"
                @click="onUpdateDefaultSubtitleFormat(option.value)"
            >
              <span class="settings-subtitle-dialog-radio" aria-hidden="true"></span>
              <span>{{ option.label }}</span>
            </button>
          </section>
          <section class="settings-subtitle-dialog-section">
            <p class="settings-subtitle-dialog-section-title">常用字幕</p>
            <button
                v-for="option in biliSubtitlePresetOptions"
                :key="`settings-bili-subtitle-preset-${option.value}`"
                class="settings-subtitle-dialog-option"
                :class="{ active: defaultSubtitlePreset === option.value }"
                type="button"
                @click="onUpdateDefaultSubtitlePreset(option.value)"
            >
              <span class="settings-subtitle-dialog-radio" aria-hidden="true"></span>
              <span>{{ option.label }}</span>
            </button>
          </section>
        </div>
      </div>
    </div>
  </div>

  <!-- YouTube 一键下载预设弹窗（与 B 站 100% 镜像一致） -->
  <div
      v-if="isolatedParameterPresetDialogOpen"
      class="ocp-backdrop"
      @click="closeIsolatedParameterPresetDialog"
  ></div>
  <div
      v-if="isolatedParameterPresetDialogOpen"
      class="ocp-layer is-isolated"
      :class="{ 'is-split': defaultParameterPresetDialogOpen }"
  >
    <div
        ref="isolatedPresetDialogRef"
        class="ocp-dialog"
        :class="{ dragging: isolatedPresetDialogDragging }"
        :style="{ left: `${isolatedPresetDialogPosition.x}px`, top: `${isolatedPresetDialogPosition.y}px` }"
        role="dialog"
        aria-modal="true"
        aria-label="YouTube 一键下载预设"
        @pointermove="handlePointerMove"
        @pointerup="handlePointerUp"
        @pointercancel="handlePointerUp"
        @click.stop
    >
      <header
          class="ocp-header dialog-drag-handle"
          @pointerdown="handleDragStart('isolated', $event)"
      >
        <div class="ocp-header-left">
          <span class="ocp-brand-icon is-yt" aria-hidden="true">
            <img :src="youtubeLogo" alt="" class="ocp-brand-img" />
          </span>
          <div class="ocp-header-copy">
            <h3 class="ocp-title">YouTube 一键下载预设</h3>
            <p class="ocp-subtitle">开启一键下载后，解析完成将自动按以下参数下载</p>
          </div>
        </div>
        <button
            class="ocp-close-btn"
            type="button"
            title="关闭"
            aria-label="关闭 YouTube 一键下载预设"
            @click="closeIsolatedParameterPresetDialog"
        >
          <svg viewBox="0 0 18 18" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" aria-hidden="true">
            <path d="M4.5 4.5 13.5 13.5M13.5 4.5l-9 9" />
          </svg>
        </button>
      </header>

      <div class="ocp-body">
        <!-- 区块一：基础配置 -->
        <section class="ocp-section-card">
          <h4 class="ocp-section-title">基础配置</h4>

          <div class="ocp-field">
            <span class="ocp-field-label">下载内容</span>
            <div class="ocp-segmented" role="tablist" aria-label="下载内容">
              <button
                  v-for="option in mediaModeOptions"
                  :key="`yt-mode-${option.value}`"
                  type="button"
                  role="tab"
                  :aria-selected="isolatedDefaultMediaMode === option.value"
                  :class="['ocp-seg-btn', { active: isolatedDefaultMediaMode === option.value }]"
                  @click="onUpdateIsolatedDefaultMediaMode(option.value)"
              >
                {{ option.label }}
              </button>
            </div>
          </div>

          <div :class="['ocp-grid-2', { 'is-single': isolatedDefaultMediaMode === 'audio' }]">
            <div v-if="isolatedDefaultMediaMode !== 'audio'" class="ocp-field">
              <span class="ocp-field-label">质量</span>
              <CenteredSelect
                  class="ocp-select"
                  :style="oneClickSelectStyle"
                  :model-value="isolatedDefaultResolutionPreset"
                  :options="resolutionPresetOptions"
                  @update:model-value="onUpdateIsolatedDefaultResolutionPreset($event as DefaultResolutionPreset)"
              />
            </div>

            <div class="ocp-field">
              <span class="ocp-field-label">格式</span>
              <CenteredSelect
                  class="ocp-select"
                  :style="oneClickSelectStyle"
                  :model-value="isolatedDefaultContainerPreset"
                  :options="isolatedDefaultMediaMode === 'audio' ? audioContainerPresetOptions : videoContainerPresetOptions"
                  @update:model-value="onUpdateIsolatedDefaultContainerPreset($event as DefaultContainerPreset)"
              />
            </div>
          </div>

          <div v-if="isolatedDefaultMediaMode !== 'video'" class="ocp-field">
            <span class="ocp-field-label">音质</span>
            <CenteredSelect
                class="ocp-select"
                :style="oneClickSelectStyle"
                :model-value="isolatedDefaultAudioQualityPreset"
                :options="audioQualityPresetOptions"
                @update:model-value="onUpdateIsolatedDefaultAudioQualityPreset($event as DefaultAudioQualityPreset)"
            />
          </div>
        </section>

        <!-- 区块二：编码偏好 -->
        <section class="ocp-section-card">
          <h4 class="ocp-section-title">编码偏好</h4>

          <div :class="['ocp-grid-2', { 'is-single': isolatedDefaultMediaMode !== 'av' }]">
            <div v-if="isolatedDefaultMediaMode !== 'audio'" class="ocp-field">
              <span class="ocp-field-label">视频编码</span>
              <CenteredSelect
                  class="ocp-select"
                  :style="oneClickSelectStyle"
                  :model-value="isolatedDefaultVideoCodecPreset"
                  :options="videoCodecPresetOptions"
                  @update:model-value="onUpdateIsolatedDefaultVideoCodecPreset($event as DefaultVideoCodecPreset)"
              />
            </div>

            <div v-if="isolatedDefaultMediaMode !== 'video'" class="ocp-field">
              <span class="ocp-field-label">音频编码</span>
              <CenteredSelect
                  class="ocp-select"
                  :style="oneClickSelectStyle"
                  :model-value="isolatedDefaultAudioCodecPreset"
                  :options="audioCodecPresetOptions"
                  @update:model-value="onUpdateIsolatedDefaultAudioCodecPreset($event as DefaultAudioCodecPreset)"
              />
            </div>
          </div>

          <p
              v-if="isolatedDefaultMediaMode !== 'audio' && isolatedDefaultResolutionPreset === 'highest'"
              class="ocp-hint-note"
          >
            最高画质模式下将自动放开格式与视频编码以优先保证最高清晰度。
          </p>
        </section>

        <!-- 区块三：附带下载 -->
        <section class="ocp-extras-section">
          <h4 class="ocp-section-title">附带下载</h4>
          <div class="ocp-chips-grid is-cols-2" role="group" aria-label="YouTube 附带下载资源">
            <button
                type="button"
                :class="['ocp-chip', { active: isolatedDefaultThumbnailPreset === 'jpg' }]"
                :aria-pressed="isolatedDefaultThumbnailPreset === 'jpg'"
                @click="onUpdateIsolatedDefaultThumbnailPreset(isolatedDefaultThumbnailPreset === 'jpg' ? 'none' : 'jpg')"
            >
              <svg class="ocp-chip-icon" viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.55" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
                <rect x="2.2" y="3" width="11.6" height="10" rx="2" />
                <circle cx="5.8" cy="6.4" r="1.1" />
                <path d="m13.5 10.6-3-2.9a.9.9 0 0 0-1.25 0L4.8 12.2" />
              </svg>
              <span class="ocp-chip-label">封面</span>
              <svg v-if="isolatedDefaultThumbnailPreset === 'jpg'" class="ocp-chip-check" viewBox="0 0 14 14" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
                <path d="m2.8 7.2 2.8 2.8 5.6-5.6" />
              </svg>
            </button>

            <div :class="['ocp-chip ocp-chip-split', { active: isolatedDefaultSubtitlePreset !== 'none' }]">
              <button
                  type="button"
                  class="ocp-chip-main"
                  :aria-pressed="isolatedDefaultSubtitlePreset !== 'none'"
                  @click="handleIsolatedSubtitleChipToggle"
              >
                <svg class="ocp-chip-icon" viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.55" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
                  <rect x="2.2" y="3.2" width="11.6" height="9.6" rx="2" />
                  <path d="M5 8.8h2.5M9.5 8.8H11M5 10.8h6" />
                </svg>
                <span class="ocp-chip-label">字幕</span>
                <svg v-if="isolatedDefaultSubtitlePreset !== 'none'" class="ocp-chip-check" viewBox="0 0 14 14" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
                  <path d="m2.8 7.2 2.8 2.8 5.6-5.6" />
                </svg>
              </button>
              <button
                  v-if="isolatedDefaultSubtitlePreset !== 'none'"
                  type="button"
                  class="ocp-chip-gear"
                  title="配置字幕语言与格式"
                  aria-label="配置字幕语言与格式"
                  @click.stop="handleIsolatedSubtitleLabelClick"
              >
                <svg viewBox="0 0 14 14" fill="none" stroke="currentColor" stroke-width="1.5" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
                  <circle cx="7" cy="7" r="2" />
                  <path d="M7 1.8v1.3M7 10.9v1.3M1.8 7h1.3M10.9 7h1.3M3.3 3.3l.9.9M9.8 9.8l.9.9M10.7 3.3l-.9.9M4.2 9.8l-.9.9" />
                </svg>
              </button>
            </div>
          </div>
        </section>
      </div>

      <footer class="ocp-footer">
        <span class="ocp-autosave-tip">
          <span class="ocp-autosave-dot" aria-hidden="true"></span>
          <span>修改实时自动保存</span>
        </span>
        <button class="ocp-done-btn" type="button" @click="closeIsolatedParameterPresetDialog">
          完成
        </button>
      </footer>
    </div>

    <div
        v-if="isolatedSubtitleDialogOpen"
        class="settings-subtitle-dialog-mask"
        @click="closeIsolatedSubtitleDialog"
    >
      <div class="settings-subtitle-dialog" @click.stop>
        <div class="settings-subtitle-dialog-head">
          <p class="settings-subtitle-dialog-title">字幕设置</p>
          <button class="settings-subtitle-dialog-close" type="button" @click="closeIsolatedSubtitleDialog">关闭</button>
        </div>
        <div class="settings-subtitle-dialog-grid">
          <section class="settings-subtitle-dialog-section">
            <p class="settings-subtitle-dialog-section-title">字幕格式</p>
            <button
                v-for="option in subtitleFormatOptions"
                :key="`settings-youtube-subtitle-format-${option.value}`"
                class="settings-subtitle-dialog-option"
                :class="{ active: isolatedDefaultSubtitleFormat === option.value }"
                type="button"
                @click="onUpdateIsolatedDefaultSubtitleFormat(option.value)"
            >
              <span class="settings-subtitle-dialog-radio" aria-hidden="true"></span>
              <span>{{ option.label }}</span>
            </button>
          </section>
          <section class="settings-subtitle-dialog-section">
            <p class="settings-subtitle-dialog-section-title">常用字幕</p>
            <button
                v-for="option in subtitlePresetOptions"
                :key="`settings-youtube-subtitle-preset-${option.value}`"
                class="settings-subtitle-dialog-option"
                :class="{ active: isolatedDefaultSubtitlePreset === option.value }"
                type="button"
                @click="onUpdateIsolatedDefaultSubtitlePreset(option.value)"
            >
              <span class="settings-subtitle-dialog-radio" aria-hidden="true"></span>
              <span>{{ option.label }}</span>
            </button>
          </section>
        </div>
      </div>
    </div>
  </div>
</template>
