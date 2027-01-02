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

const themeImagePreviewObjectStyle = computed(() => {
  const posX =
    themeImagePositionXDraft.value === "left"
      ? "0%"
      : themeImagePositionXDraft.value === "right"
        ? "100%"
        : themeImagePositionXDraft.value === "custom"
          ? `${themeImagePositionXPercentDraft.value}%`
          : "50%";
  const posY =
    themeImagePositionYDraft.value === "top"
      ? "0%"
      : themeImagePositionYDraft.value === "bottom"
        ? "100%"
        : themeImagePositionYDraft.value === "custom"
          ? `${themeImagePositionYPercentDraft.value}%`
          : "50%";
  return {
    objectFit: (themeImageFitDraft.value === "contain" ? "contain" : "cover") as "contain" | "cover",
    objectPosition: `${posX} ${posY}`
  };
});

const themeImageLocalFileName = computed(() => {
  const raw = themeImageLocalPathDraft.value.trim();
  if (!raw) return "";
  const parts = raw.split(/[\\/]/);
  return parts[parts.length - 1] || raw;
});
</script>

<template>
    <!-- 自定义主题画廊弹窗 -->
    <div
        v-if="themeColorDialogOpen"
        class="thc-backdrop"
        @click="closeThemeColorDialog"
    >
      <div
          ref="themeColorDialogRef"
          class="thc-dialog"
          :class="{ dragging: themeColorDialogDragging }"
          :style="{ left: `${themeColorDialogPosition.x}px`, top: `${themeColorDialogPosition.y}px` }"
          role="dialog"
          aria-modal="true"
          aria-label="自定义主题"
          @click.stop
      >
        <!-- 固定顶栏 -->
        <header
            class="thc-header dialog-drag-handle"
            @pointerdown="startDrag('theme-color', $event)"
        >
          <div class="thc-header-left">
            <span class="thc-header-icon" aria-hidden="true">
              <svg viewBox="0 0 20 20" fill="none" stroke="currentColor" stroke-width="1.65" stroke-linecap="round" stroke-linejoin="round">
                <path d="M10 2.8a7.2 7.2 0 1 0 0 14.4h.9a1.8 1.8 0 0 0 1.4-2.9 1.6 1.6 0 0 1 1.2-2.6h1.3a2.4 2.4 0 0 0 2.4-2.4A6.5 6.5 0 0 0 10 2.8Z" />
                <circle cx="6.8" cy="8.5" r="0.9" fill="currentColor" stroke="none" />
                <circle cx="9.6" cy="6.2" r="0.9" fill="currentColor" stroke="none" />
                <circle cx="13.1" cy="7.4" r="0.9" fill="currentColor" stroke="none" />
                <circle cx="7.4" cy="12" r="0.9" fill="currentColor" stroke="none" />
              </svg>
            </span>
            <div class="thc-header-copy">
              <h3 class="thc-title">自定义主题</h3>
              <p class="thc-subtitle">内置 40 款精选配色方案，自由切换深浅视觉风格</p>
            </div>
          </div>

          <button
              class="thc-close-btn"
              type="button"
              title="关闭"
              aria-label="关闭自定义主题"
              @click="closeThemeColorDialog"
          >
            <svg viewBox="0 0 18 18" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" aria-hidden="true">
              <path d="M4.5 4.5 13.5 13.5M13.5 4.5l-9 9" />
            </svg>
          </button>
        </header>

        <!-- 固定顶部控制带（筛选 + 搜索 + 精简当前选择条） -->
        <div class="thc-toolbar">
          <div class="thc-toolbar-row">
            <div class="thc-segmented" role="tablist" aria-label="主题类型筛选">
              <button
                  v-for="option in themeColorFilterOptions"
                  :key="option.value"
                  class="thc-seg-btn"
                  :class="{ active: themeColorFilter === option.value }"
                  type="button"
                  role="tab"
                  :aria-selected="themeColorFilter === option.value"
                  @click="themeColorFilter = option.value"
              >
                {{ option.label }}
              </button>
            </div>

            <div class="thc-search-wrap">
              <svg class="thc-search-icon" viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.65" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
                <circle cx="7.2" cy="7.2" r="4.6" />
                <path d="m10.8 10.8 2.8 2.8" />
              </svg>
              <input
                  v-model.trim="themeColorSearch"
                  class="thc-search-input"
                  type="text"
                  placeholder="搜索主题名称或描述"
              />
              <button
                  v-if="themeColorSearch"
                  class="thc-search-clear"
                  type="button"
                  title="清空搜索"
                  aria-label="清空搜索"
                  @click="themeColorSearch = ''"
              >
                <svg viewBox="0 0 14 14" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" aria-hidden="true">
                  <path d="M4 4 10 10M10 4 4 10" />
                </svg>
              </button>
            </div>
          </div>

          <div class="thc-current-bar">
            <div class="thc-current-left">
              <span
                  class="thc-current-swatch"
                  :style="{ background: currentThemeColorDraftMeta().preview }"
                  aria-hidden="true"
              ></span>
              <div class="thc-current-copy">
                <span class="thc-current-label">
                  当前选择：<strong>{{ currentThemeColorDraftMeta().label }}</strong>
                </span>
                <span class="thc-current-desc">{{ currentThemeColorDraftMeta().description }}</span>
              </div>
            </div>
            <span class="thc-count-pill">共 {{ randomSelectableThemePresetOptions.length }} 款</span>
          </div>
        </div>

        <!-- 中部可滚动主题画廊区 -->
        <div class="thc-gallery">
          <template v-if="randomSelectableThemePresetOptions.length > 0">
            <!-- 最近使用 -->
            <section v-if="filteredRecentThemePresetOptions.length > 0" class="thc-group">
              <div class="thc-group-head">
                <strong class="thc-group-title">最近使用</strong>
                <span class="thc-group-count">{{ filteredRecentThemePresetOptions.length }} 款</span>
              </div>
              <div class="thc-grid">
                <button
                    v-for="option in filteredRecentThemePresetOptions"
                    :key="`recent-${option.value}`"
                    class="thc-card"
                    :class="{
                      active: isDraftThemeColor(option.value),
                      applied: isAppliedThemeColor(option.value)
                    }"
                    type="button"
                    @click="selectThemeColorPreset(option.value)"
                >
                  <span class="thc-card-swatch" :style="{ background: option.preview }">
                    <span class="thc-mock-ui" aria-hidden="true">
                      <span class="thc-mock-side"></span>
                      <span class="thc-mock-main">
                        <span class="thc-mock-bar is-top"></span>
                        <span class="thc-mock-bar is-mid"></span>
                      </span>
                    </span>
                    <span v-if="isAppliedThemeColor(option.value)" class="thc-badge-applied">
                      <span class="thc-badge-dot" aria-hidden="true"></span>
                      <span>已应用</span>
                    </span>
                    <span
                        v-else-if="isDraftThemeColor(option.value)"
                        class="thc-badge-selected"
                        aria-label="当前选中"
                    >
                      <svg viewBox="0 0 12 12" fill="none" stroke="currentColor" stroke-width="2.2" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
                        <path d="m2.4 6.2 2.4 2.4 4.8-4.8" />
                      </svg>
                    </span>
                  </span>
                  <span class="thc-card-meta">
                    <span class="thc-card-name-row">
                      <strong class="thc-card-name">{{ option.label }}</strong>
                      <span class="thc-card-tone">{{ option.description.startsWith("深色") ? "深" : "浅" }}</span>
                    </span>
                    <small class="thc-card-desc" :title="option.description">{{ option.description }}</small>
                  </span>
                </button>
              </div>
            </section>

            <!-- 深色主题 -->
            <section v-if="themeColorFilter !== 'light' && filteredDarkCustomThemePresetOptions.length > 0" class="thc-group">
              <div class="thc-group-head">
                <strong class="thc-group-title">深色主题</strong>
                <span class="thc-group-count">{{ filteredDarkCustomThemePresetOptions.length }} 款</span>
              </div>
              <div class="thc-grid">
                <button
                    v-for="option in filteredDarkCustomThemePresetOptions"
                    :key="option.value"
                    class="thc-card"
                    :class="{
                      active: isDraftThemeColor(option.value),
                      applied: isAppliedThemeColor(option.value)
                    }"
                    type="button"
                    @click="selectThemeColorPreset(option.value)"
                >
                  <span class="thc-card-swatch" :style="{ background: option.preview }">
                    <span class="thc-mock-ui" aria-hidden="true">
                      <span class="thc-mock-side"></span>
                      <span class="thc-mock-main">
                        <span class="thc-mock-bar is-top"></span>
                        <span class="thc-mock-bar is-mid"></span>
                      </span>
                    </span>
                    <span v-if="isAppliedThemeColor(option.value)" class="thc-badge-applied">
                      <span class="thc-badge-dot" aria-hidden="true"></span>
                      <span>已应用</span>
                    </span>
                    <span
                        v-else-if="isDraftThemeColor(option.value)"
                        class="thc-badge-selected"
                        aria-label="当前选中"
                    >
                      <svg viewBox="0 0 12 12" fill="none" stroke="currentColor" stroke-width="2.2" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
                        <path d="m2.4 6.2 2.4 2.4 4.8-4.8" />
                      </svg>
                    </span>
                  </span>
                  <span class="thc-card-meta">
                    <span class="thc-card-name-row">
                      <strong class="thc-card-name">{{ option.label }}</strong>
                      <span class="thc-card-tone">深</span>
                    </span>
                    <small class="thc-card-desc" :title="option.description">{{ option.description }}</small>
                  </span>
                </button>
              </div>
            </section>

            <!-- 浅色主题 -->
            <section v-if="themeColorFilter !== 'dark' && filteredLightCustomThemePresetOptions.length > 0" class="thc-group">
              <div class="thc-group-head">
                <strong class="thc-group-title">浅色主题</strong>
                <span class="thc-group-count">{{ filteredLightCustomThemePresetOptions.length }} 款</span>
              </div>
              <div class="thc-grid">
                <button
                    v-for="option in filteredLightCustomThemePresetOptions"
                    :key="option.value"
                    class="thc-card"
                    :class="{
                      active: isDraftThemeColor(option.value),
                      applied: isAppliedThemeColor(option.value)
                    }"
                    type="button"
                    @click="selectThemeColorPreset(option.value)"
                >
                  <span class="thc-card-swatch" :style="{ background: option.preview }">
                    <span class="thc-mock-ui" aria-hidden="true">
                      <span class="thc-mock-side"></span>
                      <span class="thc-mock-main">
                        <span class="thc-mock-bar is-top"></span>
                        <span class="thc-mock-bar is-mid"></span>
                      </span>
                    </span>
                    <span v-if="isAppliedThemeColor(option.value)" class="thc-badge-applied">
                      <span class="thc-badge-dot" aria-hidden="true"></span>
                      <span>已应用</span>
                    </span>
                    <span
                        v-else-if="isDraftThemeColor(option.value)"
                        class="thc-badge-selected"
                        aria-label="当前选中"
                    >
                      <svg viewBox="0 0 12 12" fill="none" stroke="currentColor" stroke-width="2.2" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
                        <path d="m2.4 6.2 2.4 2.4 4.8-4.8" />
                      </svg>
                    </span>
                  </span>
                  <span class="thc-card-meta">
                    <span class="thc-card-name-row">
                      <strong class="thc-card-name">{{ option.label }}</strong>
                      <span class="thc-card-tone">浅</span>
                    </span>
                    <small class="thc-card-desc" :title="option.description">{{ option.description }}</small>
                  </span>
                </button>
              </div>
            </section>
          </template>

          <!-- 搜索无结果空态 -->
          <div v-else class="thc-empty">
            <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.6" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
              <circle cx="11" cy="11" r="7" />
              <path d="m20 20-3.8-3.8" />
            </svg>
            <p class="thc-empty-title">未找到匹配的主题</p>
            <button class="thc-empty-reset" type="button" @click="themeColorSearch = ''; themeColorFilter = 'all'">
              清空搜索与筛选
            </button>
          </div>
        </div>

        <!-- 固定底栏：左「随机一款」，右「取消」+「应用」 -->
        <footer class="thc-footer">
          <button
              class="thc-random-btn"
              type="button"
              :disabled="randomSelectableThemePresetOptions.length <= 0"
              @click="randomPickThemeColor"
          >
            <svg viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.6" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
              <rect x="2.4" y="2.4" width="11.2" height="11.2" rx="2.4" />
              <circle cx="5.8" cy="5.8" r="0.85" fill="currentColor" stroke="none" />
              <circle cx="10.2" cy="5.8" r="0.85" fill="currentColor" stroke="none" />
              <circle cx="8" cy="8" r="0.85" fill="currentColor" stroke="none" />
              <circle cx="5.8" cy="10.2" r="0.85" fill="currentColor" stroke="none" />
              <circle cx="10.2" cy="10.2" r="0.85" fill="currentColor" stroke="none" />
            </svg>
            <span>随机一款</span>
          </button>

          <div class="thc-footer-actions">
            <button class="thc-cancel-btn" type="button" @click="closeThemeColorDialog">取消</button>
            <button class="thc-apply-btn" type="button" @click="handleThemeColorDialogConfirm">应用</button>
          </div>
        </footer>
      </div>
    </div>

    <div
        v-if="themeImageDialogOpen"
        class="tbg-modal-backdrop"
        @click="closeThemeImageDialog"
    >
      <div
          ref="themeImageDialogRef"
          class="tbg-dialog"
          :class="{ dragging: themeImageDialogDragging }"
          :style="{ left: `${themeImageDialogPosition.x}px`, top: `${themeImageDialogPosition.y}px` }"
          role="dialog"
          aria-modal="true"
          aria-label="自定义背景图片"
          @click.stop
      >
        <!-- 顶部标题栏（可拖拽） -->
        <header
            class="tbg-header dialog-drag-handle"
            @pointerdown="startDrag('theme-image', $event)"
        >
          <div class="tbg-header-left">
            <span class="tbg-header-icon" aria-hidden="true">
              <svg viewBox="0 0 20 20" fill="none" stroke="currentColor" stroke-width="1.7" stroke-linecap="round" stroke-linejoin="round">
                <rect x="2.8" y="3.8" width="14.4" height="12.4" rx="2.6" />
                <circle cx="7.2" cy="7.9" r="1.35" />
                <path d="m17 13.2-3.8-3.7a1.1 1.1 0 0 0-1.55 0L6.2 15.2" />
              </svg>
            </span>
            <div class="tbg-header-copy">
              <h3 class="tbg-title">自定义背景图片</h3>
              <p class="tbg-subtitle">选择本地或网络图片，实时预览背景显示效果</p>
            </div>
          </div>
          <button
              class="tbg-close-btn"
              type="button"
              title="关闭"
              aria-label="关闭"
              @click="closeThemeImageDialog"
          >
            <svg viewBox="0 0 18 18" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" aria-hidden="true">
              <path d="M4.5 4.5 13.5 13.5M13.5 4.5l-9 9" />
            </svg>
          </button>
        </header>

        <!-- 主体内容区 -->
        <div class="tbg-body">
          <!-- 图片来源分段切换 -->
          <div class="tbg-segmented tbg-source-segmented" role="tablist" aria-label="背景图片来源">
            <button
                v-for="option in themeImageSourceOptions"
                :key="option.value"
                class="tbg-seg-btn"
                :class="{ active: themeImageSourceDraft === option.value }"
                type="button"
                role="tab"
                :aria-selected="themeImageSourceDraft === option.value"
                @click="themeImageSourceDraft = option.value"
            >
              <svg v-if="option.value === 'local'" viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.6" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
                <path d="M2.2 4.6A1.4 1.4 0 0 1 3.6 3.2h2.8l1.2 1.4h4.8a1.4 1.4 0 0 1 1.4 1.4v5.6a1.4 1.4 0 0 1-1.4 1.4H3.6a1.4 1.4 0 0 1-1.4-1.4V4.6Z" />
              </svg>
              <svg v-else viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.6" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
                <circle cx="8" cy="8" r="5.8" />
                <path d="M2.5 8h11M8 2.2a8.5 8.5 0 0 1 0 11.6M8 2.2a8.5 8.5 0 0 0 0 11.6" />
              </svg>
              <span>{{ option.label }}</span>
            </button>
          </div>

          <!-- 本地图片模式：16:9 实时预览 / 虚线上传舞台 -->
          <div v-if="themeImageSourceDraft === 'local'" class="tbg-stage-section">
            <div
                v-if="currentThemeImagePreviewUrl()"
                class="tbg-preview-stage"
                :title="themeImageLocalPathDraft"
                @click="handleThemeImagePick"
            >
              <img
                  class="tbg-preview-img"
                  :style="themeImagePreviewObjectStyle"
                  :src="currentThemeImagePreviewUrl()"
                  alt="本地背景预览"
                  @error="handleThemeImagePreviewError"
                  @load="handleThemeImagePreviewLoad"
              />
              <span v-if="themeImageLocalFileName" class="tbg-preview-filename">
                {{ themeImageLocalFileName }}
              </span>
              <button
                  class="tbg-replace-btn"
                  type="button"
                  :disabled="themeImagePickerLoading"
                  @click.stop="handleThemeImagePick"
              >
                <svg viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.65" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
                  <path d="M13 8a5 5 0 1 1-1.45-3.55" />
                  <path d="M13 3.2v2.9h-2.9" />
                </svg>
                <span>{{ themeImagePickerLoading ? "选择中..." : "更换图片" }}</span>
              </button>
            </div>

            <button
                v-else
                class="tbg-dropzone"
                type="button"
                :disabled="themeImagePickerLoading"
                @click="handleThemeImagePick"
            >
              <span class="tbg-dropzone-icon" aria-hidden="true">
                <svg viewBox="0 0 22 22" fill="none" stroke="currentColor" stroke-width="1.75" stroke-linecap="round" stroke-linejoin="round">
                  <path d="M11 14.5V5.5" />
                  <path d="m7.5 8.8 3.5-3.5 3.5 3.5" />
                  <path d="M4.5 15.2v1.3a2 2 0 0 0 2 2h9a2 2 0 0 0 2-2v-1.3" />
                </svg>
              </span>
              <span class="tbg-dropzone-title">
                {{ themeImagePickerLoading ? "正在打开文件选择器..." : "点击选择本地图片" }}
              </span>
              <span class="tbg-dropzone-hint">支持 JPG、PNG、WebP 等常见格式</span>
            </button>
          </div>

          <!-- 网络图片模式：URL 输入框 + 16:9 实时预览舞台 -->
          <div v-else class="tbg-stage-section">
            <div class="tbg-url-field">
              <span class="tbg-url-icon" aria-hidden="true">
                <svg viewBox="0 0 18 18" fill="none" stroke="currentColor" stroke-width="1.65" stroke-linecap="round" stroke-linejoin="round">
                  <path d="M7.6 10.4a3.4 3.4 0 0 0 4.8 0l2.1-2.1a3.4 3.4 0 0 0-4.8-4.8l-1.2 1.2" />
                  <path d="M10.4 7.6a3.4 3.4 0 0 0-4.8 0L3.5 9.7a3.4 3.4 0 0 0 4.8 4.8l1.2-1.2" />
                </svg>
              </span>
              <input
                  v-model.trim="themeImageRemoteUrlDraft"
                  class="tbg-url-input"
                  type="text"
                  placeholder="请输入网络图片链接（https://...）"
              />
              <button
                  v-if="themeImageRemoteUrlDraft"
                  class="tbg-url-clear"
                  type="button"
                  title="清空链接"
                  aria-label="清空链接"
                  @click="themeImageRemoteUrlDraft = ''"
              >
                <svg viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" aria-hidden="true">
                  <path d="M4.5 4.5 11.5 11.5M11.5 4.5l-7 7" />
                </svg>
              </button>
            </div>

            <div class="tbg-preview-stage is-remote">
              <img
                  v-if="currentThemeImagePreviewUrl()"
                  class="tbg-preview-img"
                  :style="themeImagePreviewObjectStyle"
                  :src="currentThemeImagePreviewUrl()"
                  alt="网络背景预览"
                  @error="handleThemeImagePreviewError"
                  @load="handleThemeImagePreviewLoad"
              />
              <div v-else class="tbg-remote-empty">
                <svg viewBox="0 0 22 22" fill="none" stroke="currentColor" stroke-width="1.6" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
                  <rect x="3" y="4.2" width="16" height="13.6" rx="2.6" />
                  <circle cx="8" cy="8.8" r="1.4" />
                  <path d="m18.5 14.5-4.1-4a1.1 1.1 0 0 0-1.55 0L6.8 16.5" />
                </svg>
                <span>输入有效图片链接后将在此实时预览显示效果</span>
              </div>
            </div>
          </div>

          <p v-if="themeImageDialogError" class="tbg-error-tip">{{ themeImageDialogError }}</p>

          <!-- 显示方式 / 水平位置 / 垂直位置 -->
          <div class="tbg-controls-stack">
            <!-- 显示方式 -->
            <div class="tbg-control-group">
              <span class="tbg-control-label">显示方式</span>
              <div class="tbg-segmented" role="group" aria-label="背景图片显示方式">
                <button
                    v-for="option in themeImageFitOptions"
                    :key="option.value"
                    class="tbg-seg-btn"
                    :class="{ active: themeImageFitDraft === option.value }"
                    type="button"
                    @click="themeImageFitDraft = option.value"
                >
                  <svg v-if="option.value === 'cover'" viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.55" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
                    <rect x="2.2" y="3" width="11.6" height="10" rx="1.8" />
                    <path d="M5 6h2.2V3.8M11 10H8.8v2.2" />
                  </svg>
                  <svg v-else viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.55" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
                    <rect x="2.2" y="3" width="11.6" height="10" rx="1.8" />
                    <rect x="4.8" y="5.2" width="6.4" height="5.6" rx="1" />
                  </svg>
                  <span>{{ option.label }}</span>
                </button>
              </div>
            </div>

            <!-- 水平位置 -->
            <div class="tbg-control-group">
              <span class="tbg-control-label">水平位置</span>
              <div class="tbg-segmented" role="group" aria-label="背景图片水平位置">
                <button
                    v-for="option in themeImagePositionXOptions"
                    :key="option.value"
                    class="tbg-seg-btn"
                    :class="{ active: themeImagePositionXDraft === option.value }"
                    type="button"
                    @click="themeImagePositionXDraft = option.value"
                >
                  {{ option.label }}
                </button>
              </div>
              <div v-if="themeImagePositionXDraft === 'custom'" class="tbg-slider-bar">
                <div class="tbg-slider-head">
                  <span>自定义水平偏移</span>
                  <span class="tbg-slider-val">{{ themeImagePositionXPercentDraft }}%</span>
                </div>
                <input
                    v-model.number="themeImagePositionXPercentDraft"
                    class="tbg-slider-input"
                    type="range"
                    min="0"
                    max="100"
                    step="1"
                />
              </div>
            </div>

            <!-- 垂直位置 -->
            <div class="tbg-control-group">
              <span class="tbg-control-label">垂直位置</span>
              <div class="tbg-segmented" role="group" aria-label="背景图片垂直位置">
                <button
                    v-for="option in themeImagePositionYOptions"
                    :key="option.value"
                    class="tbg-seg-btn"
                    :class="{ active: themeImagePositionYDraft === option.value }"
                    type="button"
                    @click="themeImagePositionYDraft = option.value"
                >
                  {{ option.label }}
                </button>
              </div>
              <div v-if="themeImagePositionYDraft === 'custom'" class="tbg-slider-bar">
                <div class="tbg-slider-head">
                  <span>自定义垂直偏移</span>
                  <span class="tbg-slider-val">{{ themeImagePositionYPercentDraft }}%</span>
                </div>
                <input
                    v-model.number="themeImagePositionYPercentDraft"
                    class="tbg-slider-input"
                    type="range"
                    min="0"
                    max="100"
                    step="1"
                />
              </div>
            </div>
          </div>
        </div>

        <!-- 底部操作栏：左危险清除，右取消/确定 -->
        <footer class="tbg-footer">
          <button
              class="tbg-clear-btn"
              type="button"
              @click="handleThemeImageDialogClear"
          >
            <svg viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.6" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
              <path d="M3 4.5h10M6.2 4.5V3.3a1 1 0 0 1 1-1h1.6a1 1 0 0 1 1 1v1.2M4.5 4.5l.6 8.1a1.3 1.3 0 0 0 1.3 1.2h3.2a1.3 1.3 0 0 0 1.3-1.2l.6-8.1" />
            </svg>
            <span>清除背景</span>
          </button>
          <div class="tbg-footer-right">
            <button class="tbg-cancel-btn" type="button" @click="closeThemeImageDialog">取消</button>
            <button class="tbg-confirm-btn" type="button" @click="handleThemeImageDialogConfirm">确定</button>
          </div>
        </footer>
      </div>
    </div>
</template>

