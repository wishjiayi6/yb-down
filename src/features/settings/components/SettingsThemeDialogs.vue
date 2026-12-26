<script setup lang="ts">
import { computed, nextTick, onBeforeUnmount, onMounted, ref } from "vue";
import type {
  CustomThemePreset,
  ThemeBackgroundImageFit,
  ThemeBackgroundImagePositionX,
  ThemeBackgroundImagePositionY,
  ThemeBackgroundImageSource
} from "../../downloader/types";
import { useSettingsPageContext } from "../context/settingsPageContext";
import {
  customThemePresetOptions,
  darkCustomThemePresetOptions,
  lightCustomThemePresetOptions,
  matchesThemeColorSearch,
  themeColorFilterOptions,
  themeImageFitOptions,
  themeImagePositionXOptions,
  themeImagePositionYOptions,
  themeImageSourceOptions
} from "./settingsPageOptions";
import { useSettingsThemeDialogs } from "./useSettingsThemeDialogs";

const RECENT_THEME_PRESETS_STORAGE_KEY = "video_downloader.recent_theme_presets";
const settingsCtx = useSettingsPageContext();

const themeColorDialogOpen = ref(false);
const themeColorFilter = ref<"all" | "dark" | "light">("all");
const themeColorSearch = ref("");
const themeColorPresetDraft = ref<CustomThemePreset>("aurora");
const recentThemePresets = ref<CustomThemePreset[]>([]);
const themeColorDialogRef = ref<HTMLElement | null>(null);
const themeColorDialogPosition = ref({ x: 0, y: 0 });
const themeColorDialogDragging = ref(false);

const themeImageDialogOpen = ref(false);
const themeImageSourceDraft = ref<ThemeBackgroundImageSource>("local");
const themeImageLocalPathDraft = ref("");
const themeImageRemoteUrlDraft = ref("");
const themeImageFitDraft = ref<ThemeBackgroundImageFit>("cover");
const themeImagePositionXDraft = ref<ThemeBackgroundImagePositionX>("center");
const themeImagePositionYDraft = ref<ThemeBackgroundImagePositionY>("center");
const themeImagePositionXPercentDraft = ref(50);
const themeImagePositionYPercentDraft = ref(50);
const themeImagePickerLoading = ref(false);
const themeImageDialogError = ref("");
const themeImageDialogRef = ref<HTMLElement | null>(null);
const themeImageDialogPosition = ref({ x: 0, y: 0 });
const themeImageDialogDragging = ref(false);

const filteredDarkCustomThemePresetOptions = computed(() =>
  darkCustomThemePresetOptions.filter((option) => matchesThemeColorSearch(option, themeColorSearch.value))
);
const filteredLightCustomThemePresetOptions = computed(() =>
  lightCustomThemePresetOptions.filter((option) => matchesThemeColorSearch(option, themeColorSearch.value))
);
const randomSelectableThemePresetOptions = computed(() => {
  if (themeColorFilter.value === "dark") return filteredDarkCustomThemePresetOptions.value;
  if (themeColorFilter.value === "light") return filteredLightCustomThemePresetOptions.value;
  return [...filteredDarkCustomThemePresetOptions.value, ...filteredLightCustomThemePresetOptions.value];
});
const filteredRecentThemePresetOptions = computed(() => {
  const recentOptions = recentThemePresets.value
    .map((value) => customThemePresetOptions.find((option) => option.value === value))
    .filter((option): option is (typeof customThemePresetOptions)[number] => Boolean(option));
  return recentOptions.filter((option) => {
    if (!matchesThemeColorSearch(option, themeColorSearch.value)) return false;
    if (themeColorFilter.value === "dark") return option.description.startsWith("深色");
    if (themeColorFilter.value === "light") return option.description.startsWith("浅色");
    return true;
  });
});

type LocalDialogKey = "theme-color" | "theme-image";
let activeDrag: { key: LocalDialogKey; pointerId: number; offsetX: number; offsetY: number } | null = null;

function getEl(key: LocalDialogKey) {
  return key === "theme-color" ? themeColorDialogRef.value : themeImageDialogRef.value;
}
function getPos(key: LocalDialogKey) {
  return key === "theme-color" ? themeColorDialogPosition : themeImageDialogPosition;
}
function clampPos(key: LocalDialogKey, nextX: number, nextY: number) {
  const el = getEl(key);
  const w = el?.offsetWidth ?? 400;
  const h = el?.offsetHeight ?? 640;
  const pad = 16;
  return {
    x: Math.min(Math.max(pad, nextX), Math.max(pad, window.innerWidth - w - pad)),
    y: Math.min(Math.max(pad, nextY), Math.max(pad, window.innerHeight - h - pad))
  };
}
async function centerDialog(key: LocalDialogKey) {
  await nextTick();
  const el = getEl(key);
  if (!el) return;
  getPos(key).value = clampPos(
    key,
    Math.round((window.innerWidth - el.offsetWidth) / 2),
    Math.round((window.innerHeight - el.offsetHeight) / 2)
  );
}
function stopDrag() {
  themeColorDialogDragging.value = false;
  themeImageDialogDragging.value = false;
  activeDrag = null;
}
function stopDragForKey(key: LocalDialogKey) {
  if (activeDrag?.key === key) stopDrag();
}
function startDrag(key: LocalDialogKey, event: PointerEvent) {
  const target = event.target as HTMLElement | null;
  if (!target || target.closest("button, input, select, option, label, a, textarea")) return;
  const el = getEl(key);
  if (!el) return;
  const rect = el.getBoundingClientRect();
  activeDrag = { key, pointerId: event.pointerId, offsetX: event.clientX - rect.left, offsetY: event.clientY - rect.top };
  el.setPointerCapture?.(event.pointerId);
  (key === "theme-color" ? themeColorDialogDragging : themeImageDialogDragging).value = true;
  event.preventDefault();
}
function onPointerMove(event: PointerEvent) {
  if (!activeDrag || event.pointerId !== activeDrag.pointerId) return;
  getPos(activeDrag.key).value = clampPos(activeDrag.key, event.clientX - activeDrag.offsetX, event.clientY - activeDrag.offsetY);
}
function onPointerUp(event: PointerEvent) {
  if (!activeDrag || event.pointerId !== activeDrag.pointerId) return;
  const el = getEl(activeDrag.key);
  if (el?.hasPointerCapture(event.pointerId)) el.releasePointerCapture(event.pointerId);
  stopDrag();
}
function onResize() {
  if (themeColorDialogOpen.value) {
    themeColorDialogPosition.value = clampPos("theme-color", themeColorDialogPosition.value.x, themeColorDialogPosition.value.y);
  }
  if (themeImageDialogOpen.value) {
    themeImageDialogPosition.value = clampPos("theme-image", themeImageDialogPosition.value.x, themeImageDialogPosition.value.y);
  }
}

onMounted(() => {
  window.addEventListener("pointermove", onPointerMove);
  window.addEventListener("pointerup", onPointerUp);
  window.addEventListener("pointercancel", onPointerUp);
  window.addEventListener("resize", onResize);
});
onBeforeUnmount(() => {
  window.removeEventListener("pointermove", onPointerMove);
  window.removeEventListener("pointerup", onPointerUp);
  window.removeEventListener("pointercancel", onPointerUp);
  window.removeEventListener("resize", onResize);
});

const {
  currentThemeColorDraftMeta,
  isAppliedThemeColor,
  isDraftThemeColor,
  selectThemeColorPreset,
  openThemeColorDialog,
  closeThemeColorDialog,
  handleThemeColorDialogConfirm,
  randomPickThemeColor,
  openThemeImageDialog,
  currentThemeImagePreviewUrl,
  handleThemeImagePreviewError,
  handleThemeImagePreviewLoad,
  closeThemeImageDialog,
  handleThemeImagePick,
  handleThemeImageDialogConfirm,
  handleThemeImageDialogClear
} = useSettingsThemeDialogs({
  props: settingsCtx,
  storageKey: RECENT_THEME_PRESETS_STORAGE_KEY,
  themeColorDialogOpen,
  themeColorPresetDraft,
  themeColorFilter,
  themeColorSearch,
  recentThemePresets,
  randomSelectableThemePresetOptions,
  themeImageDialogOpen,
  themeImageSourceDraft,
  themeImageLocalPathDraft,
  themeImageRemoteUrlDraft,
  themeImageFitDraft,
  themeImagePositionXDraft,
  themeImagePositionYDraft,
  themeImagePositionXPercentDraft,
  themeImagePositionYPercentDraft,
  themeImagePickerLoading,
  themeImageDialogError,
  centerPresetDialog: (key) => centerDialog(key as LocalDialogKey),
  stopPresetDialogDraggingForKey: (key) => stopDragForKey(key as LocalDialogKey)
});

defineExpose({
  openThemeColorDialog,
  openThemeImageDialog
});
</script>

<template>
    <div
        v-if="themeColorDialogOpen"
        class="settings-subtitle-dialog-mask"
    >
      <div
          ref="themeColorDialogRef"
          class="settings-subtitle-dialog settings-theme-color-dialog"
          :class="{ dragging: themeColorDialogDragging }"
          :style="{ left: `${themeColorDialogPosition.x}px`, top: `${themeColorDialogPosition.y}px` }"
          @click.stop
      >
        <div
            class="settings-subtitle-dialog-head settings-theme-color-dialog-head dialog-drag-handle"
            @pointerdown="startDrag('theme-color', $event)"
        >
          <p class="settings-subtitle-dialog-title">自定义主题</p>
          <div class="settings-segmented settings-theme-color-filter" role="tablist" aria-label="主题类型筛选">
            <button
                v-for="option in themeColorFilterOptions"
                :key="option.value"
                class="settings-segmented-option settings-theme-color-filter-option"
                :class="{ active: themeColorFilter === option.value }"
                type="button"
                role="tab"
                :aria-selected="themeColorFilter === option.value"
                @click="themeColorFilter = option.value"
            >
              {{ option.label }}
            </button>
          </div>
          <button class="settings-subtitle-dialog-close" type="button" @click="closeThemeColorDialog">关闭</button>
        </div>
        <div class="settings-theme-color-dialog-body">
          <div class="settings-theme-color-current">
            <span
                class="settings-theme-color-current-preview"
                :style="{ background: currentThemeColorDraftMeta().preview }"
            />
            <div class="settings-theme-color-current-copy">
              <strong>当前选择：{{ currentThemeColorDraftMeta().label }}</strong>
              <small>{{ currentThemeColorDraftMeta().description }}</small>
            </div>
          </div>

          <input
              v-model.trim="themeColorSearch"
              class="settings-theme-color-search"
              type="text"
              placeholder="搜索主题名称或描述"
          />

          <div class="settings-theme-color-toolbar">
            <span class="settings-theme-color-toolbar-count">
              当前可选 {{ randomSelectableThemePresetOptions.length }} 款
            </span>
          </div>

          <section v-if="filteredRecentThemePresetOptions.length > 0" class="settings-theme-color-group">
            <div class="settings-theme-color-group-head">
              <strong>最近使用</strong>
              <span>{{ filteredRecentThemePresetOptions.length }} 款</span>
            </div>
            <div class="settings-theme-color-grid">
              <button
                  v-for="option in filteredRecentThemePresetOptions"
                  :key="`recent-${option.value}`"
                  class="settings-theme-color-card"
                  :class="{
                    active: isDraftThemeColor(option.value),
                    applied: isAppliedThemeColor(option.value)
                  }"
                  type="button"
                  @click="selectThemeColorPreset(option.value)"
              >
                <span v-if="isAppliedThemeColor(option.value)" class="settings-theme-color-badge settings-theme-color-badge-applied">
                  已应用
                </span>
                <span v-if="isDraftThemeColor(option.value) && !isAppliedThemeColor(option.value)" class="settings-theme-color-badge settings-theme-color-badge-draft">
                  当前草稿
                </span>
                <span class="settings-theme-color-card-preview" :style="{ background: option.preview }" />
                <span class="settings-theme-color-card-copy">
                  <strong>{{ option.label }}</strong>
                  <small>{{ option.description }}</small>
                </span>
              </button>
            </div>
          </section>

          <section v-if="themeColorFilter !== 'light'" class="settings-theme-color-group">
            <div class="settings-theme-color-group-head">
              <strong>深色主题</strong>
              <span>{{ filteredDarkCustomThemePresetOptions.length }} 款</span>
            </div>
            <div class="settings-theme-color-grid">
              <button
                  v-for="option in filteredDarkCustomThemePresetOptions"
                  :key="option.value"
                  class="settings-theme-color-card"
                  :class="{
                    active: isDraftThemeColor(option.value),
                    applied: isAppliedThemeColor(option.value)
                  }"
                  type="button"
                  @click="selectThemeColorPreset(option.value)"
              >
                <span v-if="isAppliedThemeColor(option.value)" class="settings-theme-color-badge settings-theme-color-badge-applied">
                  已应用
                </span>
                <span v-if="isDraftThemeColor(option.value) && !isAppliedThemeColor(option.value)" class="settings-theme-color-badge settings-theme-color-badge-draft">
                  当前草稿
                </span>
                <span class="settings-theme-color-card-preview" :style="{ background: option.preview }" />
                <span class="settings-theme-color-card-copy">
                  <strong>{{ option.label }}</strong>
                  <small>{{ option.description }}</small>
                </span>
              </button>
            </div>
          </section>

          <section v-if="themeColorFilter !== 'dark'" class="settings-theme-color-group">
            <div class="settings-theme-color-group-head">
              <strong>浅色主题</strong>
              <span>{{ filteredLightCustomThemePresetOptions.length }} 款</span>
            </div>
            <div class="settings-theme-color-grid">
              <button
                  v-for="option in filteredLightCustomThemePresetOptions"
                  :key="option.value"
                  class="settings-theme-color-card"
                  :class="{
                    active: isDraftThemeColor(option.value),
                    applied: isAppliedThemeColor(option.value)
                  }"
                  type="button"
                  @click="selectThemeColorPreset(option.value)"
              >
                <span v-if="isAppliedThemeColor(option.value)" class="settings-theme-color-badge settings-theme-color-badge-applied">
                  已应用
                </span>
                <span v-if="isDraftThemeColor(option.value) && !isAppliedThemeColor(option.value)" class="settings-theme-color-badge settings-theme-color-badge-draft">
                  当前草稿
                </span>
                <span class="settings-theme-color-card-preview" :style="{ background: option.preview }" />
                <span class="settings-theme-color-card-copy">
                  <strong>{{ option.label }}</strong>
                  <small>{{ option.description }}</small>
                </span>
              </button>
            </div>
          </section>
        </div>
        <div class="settings-theme-image-dialog-actions">
          <button class="ghost-btn" type="button" @click="closeThemeColorDialog">取消</button>
          <button
              class="ghost-btn settings-theme-color-random"
              type="button"
              :disabled="randomSelectableThemePresetOptions.length <= 0"
              @click="randomPickThemeColor"
          >
            随机
          </button>
          <button class="primary-btn" type="button" @click="handleThemeColorDialogConfirm">应用</button>
        </div>
      </div>
    </div>

    <div
        v-if="themeImageDialogOpen"
        class="settings-subtitle-dialog-mask"
    >
      <div
          ref="themeImageDialogRef"
          class="settings-subtitle-dialog settings-theme-image-dialog"
          :class="{ dragging: themeImageDialogDragging }"
          :style="{ left: `${themeImageDialogPosition.x}px`, top: `${themeImageDialogPosition.y}px` }"
          @click.stop
      >
        <div
            class="settings-subtitle-dialog-head settings-theme-image-dialog-head dialog-drag-handle"
            @pointerdown="startDrag('theme-image', $event)"
        >
          <p class="settings-subtitle-dialog-title">自定义背景图片</p>
          <div class="settings-segmented settings-theme-image-source-picker" role="tablist" aria-label="背景图片来源">
            <button
                v-for="option in themeImageSourceOptions"
                :key="option.value"
                class="settings-segmented-option settings-theme-image-source-option"
                :class="{ active: themeImageSourceDraft === option.value }"
                type="button"
                role="tab"
                :aria-selected="themeImageSourceDraft === option.value"
                @click="themeImageSourceDraft = option.value"
            >
              {{ option.label }}
            </button>
          </div>
          <button class="settings-subtitle-dialog-close" type="button" @click="closeThemeImageDialog">关闭</button>
        </div>
        <div class="settings-theme-image-dialog-body">
          <div v-if="themeImageSourceDraft === 'local'" class="settings-theme-image-panel">
            <button
                class="settings-theme-image-plus"
                :class="{ 'has-preview': Boolean(currentThemeImagePreviewUrl()) }"
                type="button"
                :title="themeImageLocalPathDraft || '选择本地图片'"
                :aria-label="themeImageLocalPathDraft || '选择本地图片'"
                :disabled="themeImagePickerLoading"
                @click="handleThemeImagePick"
            >
              <img
                  v-if="currentThemeImagePreviewUrl()"
                  class="settings-theme-image-plus-preview"
                  :src="currentThemeImagePreviewUrl()"
                  alt="本地背景预览"
                  @error="handleThemeImagePreviewError"
                  @load="handleThemeImagePreviewLoad"
              />
              <span v-else>+</span>
            </button>
            <p class="settings-theme-image-local-path">
              {{ themeImageLocalPathDraft || "点击左侧按钮选择本地图片" }}
            </p>
          </div>

          <div v-else class="settings-theme-image-panel">
            <input
                v-model.trim="themeImageRemoteUrlDraft"
                class="settings-theme-image-input"
                type="text"
                placeholder="请输入网络图片链接"
            />
            <img
                v-if="currentThemeImagePreviewUrl()"
                class="settings-theme-image-plus-preview"
                style="max-height: 72px; border-radius: 8px; object-fit: cover;"
                :src="currentThemeImagePreviewUrl()"
                alt="网络背景预览"
                @error="handleThemeImagePreviewError"
                @load="handleThemeImagePreviewLoad"
            />
          </div>

          <p v-if="themeImageDialogError" class="settings-theme-image-error">{{ themeImageDialogError }}</p>

          <div class="settings-theme-image-controls">
            <div class="settings-theme-image-control-group">
              <span class="settings-theme-image-control-label">显示方式</span>
              <div class="settings-segmented settings-theme-image-inline-picker" role="group" aria-label="背景图片显示方式">
                <button
                    v-for="option in themeImageFitOptions"
                    :key="option.value"
                    class="settings-segmented-option settings-theme-image-inline-option"
                    :class="{ active: themeImageFitDraft === option.value }"
                    type="button"
                    @click="themeImageFitDraft = option.value"
                >
                  {{ option.label }}
                </button>
              </div>
            </div>

            <div class="settings-theme-image-control-group">
              <span class="settings-theme-image-control-label">水平位置</span>
              <div class="settings-segmented settings-theme-image-inline-picker" role="group" aria-label="背景图片水平位置">
                <button
                    v-for="option in themeImagePositionXOptions"
                    :key="option.value"
                    class="settings-segmented-option settings-theme-image-inline-option"
                    :class="{ active: themeImagePositionXDraft === option.value }"
                    type="button"
                    @click="themeImagePositionXDraft = option.value"
                >
                  {{ option.label }}
                </button>
              </div>
              <label v-if="themeImagePositionXDraft === 'custom'" class="settings-theme-image-slider-field">
                <span>自定义水平偏移 {{ themeImagePositionXPercentDraft }}%</span>
                <input
                    v-model.number="themeImagePositionXPercentDraft"
                    class="settings-theme-image-slider"
                    type="range"
                    min="0"
                    max="100"
                    step="1"
                />
              </label>
            </div>

            <div class="settings-theme-image-control-group">
              <span class="settings-theme-image-control-label">垂直位置</span>
              <div class="settings-segmented settings-theme-image-inline-picker" role="group" aria-label="背景图片垂直位置">
                <button
                    v-for="option in themeImagePositionYOptions"
                    :key="option.value"
                    class="settings-segmented-option settings-theme-image-inline-option"
                    :class="{ active: themeImagePositionYDraft === option.value }"
                    type="button"
                    @click="themeImagePositionYDraft = option.value"
                >
                  {{ option.label }}
                </button>
              </div>
              <label v-if="themeImagePositionYDraft === 'custom'" class="settings-theme-image-slider-field">
                <span>自定义垂直偏移 {{ themeImagePositionYPercentDraft }}%</span>
                <input
                    v-model.number="themeImagePositionYPercentDraft"
                    class="settings-theme-image-slider"
                    type="range"
                    min="0"
                    max="100"
                    step="1"
                />
              </label>
            </div>
          </div>
        </div>
        <div class="settings-theme-image-dialog-actions">
          <button class="ghost-btn" type="button" @click="handleThemeImageDialogClear">清除</button>
          <button class="ghost-btn" type="button" @click="closeThemeImageDialog">取消</button>
          <button class="primary-btn" type="button" @click="handleThemeImageDialogConfirm">确定</button>
        </div>
      </div>
    </div>
</template>

