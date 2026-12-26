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

function handleDefaultSubtitleToggle(event: Event) {
  const checked = (event.target as HTMLInputElement).checked;
  props.onUpdateDefaultDownloadSubtitle(checked);
  defaultSubtitleDialogOpen.value = checked;
}

function handleIsolatedSubtitleToggle(event: Event) {
  const checked = (event.target as HTMLInputElement).checked;
  if (!checked) {
    props.onUpdateIsolatedDefaultSubtitlePreset("none");
    isolatedSubtitleDialogOpen.value = false;
    return;
  }

  if (props.isolatedDefaultSubtitlePreset === "none") {
    props.onUpdateIsolatedDefaultSubtitlePreset(
      props.isolatedLastEnabledSubtitlePreset === "none"
        ? "zh-Han-json3"
        : props.isolatedLastEnabledSubtitlePreset
    );
  }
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
  <div
      v-if="defaultParameterPresetDialogOpen"
      class="settings-preset-dialog-backdrop one-click-download-dialog-backdrop"
      @click="closeDefaultParameterPresetDialog"
  ></div>
  <div
      v-if="defaultParameterPresetDialogOpen"
      class="settings-preset-dialog-layer is-default"
      :class="{ 'is-split': isolatedParameterPresetDialogOpen }"
  >
    <div
        ref="defaultPresetDialogRef"
        class="settings-preset-dialog"
        :class="{ dragging: defaultPresetDialogDragging }"
        :style="{ left: `${defaultPresetDialogPosition.x}px`, top: `${defaultPresetDialogPosition.y}px` }"
        role="dialog"
        aria-modal="true"
        aria-label="B站一键下载设置"
        @pointermove="handlePointerMove"
        @pointerup="handlePointerUp"
        @pointercancel="handlePointerUp"
        @click.stop
    >
      <div
          class="settings-preset-dialog-head dialog-drag-handle"
          @pointerdown="handleDragStart('default', $event)"
      >
        <div class="settings-defaults-head">
          <div class="settings-defaults-title">
            <img :src="bilibiliLogo" alt="" aria-hidden="true" class="settings-defaults-logo" />
            <span>B站一键下载</span>
          </div>
        </div>

        <button class="settings-preset-dialog-close" type="button" aria-label="关闭B站一键下载弹窗" @click="closeDefaultParameterPresetDialog">
          ×
        </button>
      </div>

      <div class="settings-defaults-list">
        <label class="settings-defaults-row">
          <span class="settings-defaults-label">下载</span>
          <CenteredSelect
              class="settings-centered-select settings-defaults-select settings-one-click-select"
              :style="oneClickSelectStyle"
              :model-value="defaultMediaMode"
              :options="mediaModeOptions"
              @update:model-value="onUpdateDefaultMediaMode($event as MediaMode)"
          />
        </label>

        <label v-if="defaultMediaMode !== 'audio'" class="settings-defaults-row">
          <span class="settings-defaults-label">质量</span>
          <CenteredSelect
              class="settings-centered-select settings-defaults-select settings-one-click-select"
              :style="oneClickSelectStyle"
              :model-value="defaultResolutionPreset"
              :options="resolutionPresetOptions"
              @update:model-value="onUpdateDefaultResolutionPreset($event as DefaultResolutionPreset)"
          />
        </label>

        <label v-if="defaultMediaMode !== 'video'" class="settings-defaults-row">
          <span class="settings-defaults-label">音质</span>
          <CenteredSelect
              class="settings-centered-select settings-defaults-select settings-one-click-select"
              :style="oneClickSelectStyle"
              :model-value="defaultAudioQualityPreset"
              :options="audioQualityPresetOptions"
              @update:model-value="onUpdateDefaultAudioQualityPreset($event as DefaultAudioQualityPreset)"
          />
        </label>

        <label class="settings-defaults-row">
          <span class="settings-defaults-label">格式</span>
          <CenteredSelect
              class="settings-centered-select settings-defaults-select settings-one-click-select"
              :style="oneClickSelectStyle"
              :model-value="defaultContainerPreset"
              :options="defaultMediaMode === 'audio' ? audioContainerPresetOptions : videoContainerPresetOptions"
              @update:model-value="onUpdateDefaultContainerPreset($event as DefaultContainerPreset)"
          />
        </label>

        <label v-if="defaultMediaMode !== 'audio'" class="settings-defaults-row">
          <span class="settings-defaults-label">视频编码</span>
          <CenteredSelect
              class="settings-centered-select settings-defaults-select settings-one-click-select"
              :style="oneClickSelectStyle"
              :model-value="defaultVideoCodecPreset"
              :options="videoCodecPresetOptions"
              @update:model-value="onUpdateDefaultVideoCodecPreset($event as DefaultVideoCodecPreset)"
          />
        </label>

        <label v-if="defaultMediaMode !== 'video'" class="settings-defaults-row">
          <span class="settings-defaults-label">音频编码</span>
          <CenteredSelect
              class="settings-centered-select settings-defaults-select settings-one-click-select"
              :style="oneClickSelectStyle"
              :model-value="defaultAudioCodecPreset"
              :options="audioCodecPresetOptions"
              @update:model-value="onUpdateDefaultAudioCodecPreset($event as DefaultAudioCodecPreset)"
          />
        </label>

        <p
            v-if="defaultMediaMode !== 'audio' && defaultResolutionPreset === 'highest'"
            class="settings-cdn-hint"
            style="margin: 2px 0 4px;"
        >
          最高画质模式下将自动放开视频编码以优先保证最高清晰度。
        </p>

        <div class="settings-defaults-toggles" role="group" aria-label="默认附加内容">
          <label class="settings-defaults-toggle">
            <input
                type="checkbox"
                :checked="defaultDownloadThumbnail"
                @change="onUpdateDefaultDownloadThumbnail(($event.target as HTMLInputElement).checked)"
            />
            <span>封面</span>
          </label>

          <label class="settings-defaults-toggle">
            <input
                type="checkbox"
                :checked="defaultDownloadSubtitle"
                @change="handleDefaultSubtitleToggle"
            />
            <span @click.prevent="openDefaultSubtitleDialog">字幕</span>
          </label>

          <label class="settings-defaults-toggle">
            <input
                type="checkbox"
                :checked="defaultDownloadDanmaku"
                @change="onUpdateDefaultDownloadDanmaku(($event.target as HTMLInputElement).checked)"
            />
            <span>弹幕</span>
          </label>
        </div>
      </div>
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

  <div
      v-if="isolatedParameterPresetDialogOpen"
      class="settings-preset-dialog-backdrop one-click-download-dialog-backdrop"
      @click="closeIsolatedParameterPresetDialog"
  ></div>
  <div
      v-if="isolatedParameterPresetDialogOpen"
      class="settings-preset-dialog-layer is-isolated"
      :class="{ 'is-split': defaultParameterPresetDialogOpen }"
  >
    <div
        ref="isolatedPresetDialogRef"
        class="settings-preset-dialog"
        :class="{ dragging: isolatedPresetDialogDragging }"
        :style="{ left: `${isolatedPresetDialogPosition.x}px`, top: `${isolatedPresetDialogPosition.y}px` }"
        role="dialog"
        aria-modal="true"
        aria-label="YouTube一键下载设置"
        @pointermove="handlePointerMove"
        @pointerup="handlePointerUp"
        @pointercancel="handlePointerUp"
        @click.stop
    >
      <div
          class="settings-preset-dialog-head dialog-drag-handle"
          @pointerdown="handleDragStart('isolated', $event)"
      >
        <div class="settings-defaults-head">
          <div class="settings-defaults-title">
            <img :src="youtubeLogo" alt="" aria-hidden="true" class="settings-defaults-logo" />
            <span>YouTube一键下载</span>
          </div>
        </div>

        <button class="settings-preset-dialog-close" type="button" aria-label="关闭YouTube一键下载弹窗" @click="closeIsolatedParameterPresetDialog">
          ×
        </button>
      </div>

      <div class="settings-defaults-list">
        <label class="settings-defaults-row">
          <span class="settings-defaults-label">下载</span>
          <CenteredSelect
              class="settings-centered-select settings-defaults-select settings-one-click-select"
              :style="oneClickSelectStyle"
              :model-value="isolatedDefaultMediaMode"
              :options="mediaModeOptions"
              @update:model-value="onUpdateIsolatedDefaultMediaMode($event as MediaMode)"
          />
        </label>

        <label v-if="isolatedDefaultMediaMode !== 'audio'" class="settings-defaults-row">
          <span class="settings-defaults-label">质量</span>
          <CenteredSelect
              class="settings-centered-select settings-defaults-select settings-one-click-select"
              :style="oneClickSelectStyle"
              :model-value="isolatedDefaultResolutionPreset"
              :options="resolutionPresetOptions"
              @update:model-value="onUpdateIsolatedDefaultResolutionPreset($event as DefaultResolutionPreset)"
          />
        </label>

        <label class="settings-defaults-row">
          <span class="settings-defaults-label">格式</span>
          <CenteredSelect
              class="settings-centered-select settings-defaults-select settings-one-click-select"
              :style="oneClickSelectStyle"
              :model-value="isolatedDefaultContainerPreset"
              :options="isolatedDefaultMediaMode === 'audio' ? audioContainerPresetOptions : videoContainerPresetOptions"
              @update:model-value="onUpdateIsolatedDefaultContainerPreset($event as DefaultContainerPreset)"
          />
        </label>

        <label v-if="isolatedDefaultMediaMode !== 'video'" class="settings-defaults-row">
          <span class="settings-defaults-label">音质</span>
          <CenteredSelect
              class="settings-centered-select settings-defaults-select settings-one-click-select"
              :style="oneClickSelectStyle"
              :model-value="isolatedDefaultAudioQualityPreset"
              :options="audioQualityPresetOptions"
              @update:model-value="onUpdateIsolatedDefaultAudioQualityPreset($event as DefaultAudioQualityPreset)"
          />
        </label>

        <label v-if="isolatedDefaultMediaMode !== 'audio'" class="settings-defaults-row">
          <span class="settings-defaults-label">视频编码</span>
          <CenteredSelect
              class="settings-centered-select settings-defaults-select settings-one-click-select"
              :style="oneClickSelectStyle"
              :model-value="isolatedDefaultVideoCodecPreset"
              :options="videoCodecPresetOptions"
              @update:model-value="onUpdateIsolatedDefaultVideoCodecPreset($event as DefaultVideoCodecPreset)"
          />
        </label>

        <label v-if="isolatedDefaultMediaMode !== 'video'" class="settings-defaults-row">
          <span class="settings-defaults-label">音频编码</span>
          <CenteredSelect
              class="settings-centered-select settings-defaults-select settings-one-click-select"
              :style="oneClickSelectStyle"
              :model-value="isolatedDefaultAudioCodecPreset"
              :options="audioCodecPresetOptions"
              @update:model-value="onUpdateIsolatedDefaultAudioCodecPreset($event as DefaultAudioCodecPreset)"
          />
        </label>

        <p
            v-if="isolatedDefaultMediaMode !== 'audio' && isolatedDefaultResolutionPreset === 'highest'"
            class="settings-cdn-hint"
            style="margin: 2px 0 4px;"
        >
          最高画质模式下将自动放开格式与视频编码以优先保证最高清晰度。
        </p>

        <div class="settings-defaults-row settings-defaults-row-double">
          <label class="settings-defaults-inline-field settings-defaults-inline-toggle">
            <span class="settings-defaults-label">封面</span>
            <span class="settings-defaults-toggle settings-defaults-toggle-compact">
              <input
                  type="checkbox"
                  :checked="isolatedDefaultThumbnailPreset === 'jpg'"
                  @change="onUpdateIsolatedDefaultThumbnailPreset(($event.target as HTMLInputElement).checked ? 'jpg' : 'none')"
              />
            </span>
          </label>

          <label class="settings-defaults-inline-field settings-defaults-inline-toggle settings-defaults-inline-toggle-subtitle">
            <span
                class="settings-defaults-label"
                style="cursor: pointer"
                title="点击配置字幕语言与格式"
                @click.prevent="handleIsolatedSubtitleLabelClick"
            >字幕</span>
            <span class="settings-defaults-toggle settings-defaults-toggle-compact">
              <input
                  type="checkbox"
                  :checked="isolatedDefaultSubtitlePreset !== 'none'"
                  @change="handleIsolatedSubtitleToggle"
              />
            </span>
          </label>
        </div>
      </div>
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
