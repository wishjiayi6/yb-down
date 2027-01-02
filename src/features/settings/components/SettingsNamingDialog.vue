<script setup lang="ts">
import { nextTick, onBeforeUnmount, onMounted, ref, watch } from "vue";
import bilibiliLogo from "../../../assets/bilibili-logo.svg";
import youtubeLogo from "../../../assets/youtube-logo.svg";
import type { DownloadNamingTemplates } from "../../downloader/types";
import { useSettingsPageContext } from "../context/settingsPageContext";
import {
  biliNamingFileNameDialogSections,
  biliNamingModeOptions,
  biliNamingOuterFolderDialogSections,
  biliNamingSubFolderDialogSections,
  normalizeBiliNamingTokens,
  normalizeYoutubeNamingTokens,
  youtubeNamingDialogSections,
  type NamingModeValue,
  type NamingSegmentKey
} from "./settingsPageOptions";

const props = useSettingsPageContext();

type NamingDialogSelectionState = {
  B站: Record<NamingSegmentKey, Record<NamingModeValue, string[]>>;
  YouTube: Record<NamingSegmentKey, Record<NamingModeValue, string[]>>;
};

function createEmptySelections(): NamingDialogSelectionState {
  return {
    B站: {
      outerFolder: { single: [], collection: [] },
      subFolder: { single: [], collection: [] },
      fileName: { single: [], collection: [] }
    },
    YouTube: {
      outerFolder: { single: [], collection: [] },
      subFolder: { single: [], collection: [] },
      fileName: { single: [], collection: [] }
    }
  };
}

const namingDialogOpen = ref(false);
const namingDialogTitle = ref("");
const namingDialogRef = ref<HTMLElement | null>(null);
const namingDialogPosition = ref({ x: 0, y: 0 });
const namingDialogDragging = ref(false);
const namingDialogSelections = ref<NamingDialogSelectionState>(createEmptySelections());
const namingDialogDraftSelections = ref<NamingDialogSelectionState>(createEmptySelections());
const namingDialogPlatform = ref<"B站" | "YouTube">("B站");
const namingDialogKey = ref<NamingSegmentKey>("outerFolder");
const biliNamingMode = ref<NamingModeValue>("single");
const namingTruncateDialogOpen = ref(false);
const namingAutoTruncateDraft = ref(true);

let activeDrag: { pointerId: number; offsetX: number; offsetY: number } | null = null;

function clampPos(nextX: number, nextY: number) {
  const el = namingDialogRef.value;
  const w = el?.offsetWidth ?? 520;
  const h = el?.offsetHeight ?? 440;
  const pad = 16;
  return {
    x: Math.min(Math.max(pad, nextX), Math.max(pad, window.innerWidth - w - pad)),
    y: Math.min(Math.max(pad, nextY), Math.max(pad, window.innerHeight - h - pad))
  };
}

async function centerDialog() {
  await nextTick();
  const el = namingDialogRef.value;
  if (!el) return;
  namingDialogPosition.value = clampPos(
    Math.round((window.innerWidth - el.offsetWidth) / 2),
    Math.round((window.innerHeight - el.offsetHeight) / 2)
  );
}

function stopDragging() {
  activeDrag = null;
  namingDialogDragging.value = false;
}

function handleDragStart(event: PointerEvent) {
  if (event.button !== 0) return;
  const target = event.target as HTMLElement | null;
  if (target?.closest("button, input, select, textarea, a")) return;
  activeDrag = {
    pointerId: event.pointerId,
    offsetX: event.clientX - namingDialogPosition.value.x,
    offsetY: event.clientY - namingDialogPosition.value.y
  };
  namingDialogDragging.value = true;
  (event.currentTarget as HTMLElement | null)?.setPointerCapture?.(event.pointerId);
}

function handlePointerMove(event: PointerEvent) {
  if (!activeDrag || activeDrag.pointerId !== event.pointerId) return;
  namingDialogPosition.value = clampPos(
    event.clientX - activeDrag.offsetX,
    event.clientY - activeDrag.offsetY
  );
}

function handlePointerUp(event: PointerEvent) {
  if (!activeDrag || activeDrag.pointerId !== event.pointerId) return;
  stopDragging();
}

function handleWindowResize() {
  if (namingDialogOpen.value) {
    namingDialogPosition.value = clampPos(namingDialogPosition.value.x, namingDialogPosition.value.y);
  }
}

onMounted(() => {
  window.addEventListener("resize", handleWindowResize);
});

onBeforeUnmount(() => {
  window.removeEventListener("resize", handleWindowResize);
});

function namingSegmentLabel(key: NamingSegmentKey) {
  if (key === "outerFolder") return "最外层文件夹";
  if (key === "subFolder") return "子文件夹";
  return "文件名";
}

function biliNamingSegmentSavedModeCount(key: NamingSegmentKey) {
  const single = normalizeBiliNamingTokens(props.downloadNamingTemplates.bili[key].single, key, "single");
  const collection = normalizeBiliNamingTokens(props.downloadNamingTemplates.bili[key].collection, key, "collection");
  let count = 0;
  if (single.length > 0) count += 1;
  if (collection.length > 0) count += 1;
  return count;
}

function youtubeNamingSegmentSavedModeCount(key: NamingSegmentKey) {
  const single = normalizeYoutubeNamingTokens(props.downloadNamingTemplates.youtube[key].single);
  const collection = normalizeYoutubeNamingTokens(props.downloadNamingTemplates.youtube[key].collection);
  let count = 0;
  if (single.length > 0) count += 1;
  if (collection.length > 0) count += 1;
  return count;
}

function currentNamingDialogSavedModeCount() {
  if (namingDialogPlatform.value === "B站") {
    return biliNamingSegmentSavedModeCount(namingDialogKey.value);
  }
  return youtubeNamingSegmentSavedModeCount(namingDialogKey.value);
}

function namingDialogSections() {
  if (namingDialogPlatform.value === "B站") {
    if (namingDialogKey.value === "outerFolder") {
      return biliNamingOuterFolderDialogSections[biliNamingMode.value];
    }
    if (namingDialogKey.value === "subFolder") {
      return biliNamingSubFolderDialogSections[biliNamingMode.value];
    }
    if (namingDialogKey.value === "fileName") {
      return biliNamingFileNameDialogSections[biliNamingMode.value];
    }
  }
  return youtubeNamingDialogSections[namingDialogKey.value][biliNamingMode.value];
}

function namingDialogSelectedItems(): string[] {
  if (namingDialogPlatform.value === "B站" && namingDialogKey.value === "outerFolder") {
    return namingDialogDraftSelections.value.B站.outerFolder[biliNamingMode.value];
  }
  if (namingDialogPlatform.value === "B站" && namingDialogKey.value === "subFolder") {
    return namingDialogDraftSelections.value.B站.subFolder[biliNamingMode.value];
  }
  if (namingDialogPlatform.value === "B站" && namingDialogKey.value === "fileName") {
    return namingDialogDraftSelections.value.B站.fileName[biliNamingMode.value];
  }
  return namingDialogDraftSelections.value.YouTube[namingDialogKey.value][biliNamingMode.value];
}

function namingModeLabel(mode: NamingModeValue) {
  return mode === "single" ? "单视频" : "合集";
}

function resolveRuleSetAutoTruncate(
  platform: "B站" | "YouTube",
  key: NamingSegmentKey,
  mode: NamingModeValue,
  templates: DownloadNamingTemplates = props.downloadNamingTemplates
): boolean {
  const fallback = templates.autoTruncate ?? true;
  const ruleSet = platform === "B站" ? templates.bili[key] : templates.youtube[key];
  const value = mode === "single" ? ruleSet.singleAutoTruncate : ruleSet.collectionAutoTruncate;
  return typeof value === "boolean" ? value : fallback;
}

function cloneDownloadNamingTemplates(): DownloadNamingTemplates {
  const fallback = props.downloadNamingTemplates.autoTruncate ?? true;
  return {
    autoTruncate: fallback,
    bili: {
      outerFolder: {
        single: normalizeBiliNamingTokens(props.downloadNamingTemplates.bili.outerFolder.single, "outerFolder", "single"),
        collection: normalizeBiliNamingTokens(props.downloadNamingTemplates.bili.outerFolder.collection, "outerFolder", "collection"),
        singleAutoTruncate: resolveRuleSetAutoTruncate("B站", "outerFolder", "single"),
        collectionAutoTruncate: resolveRuleSetAutoTruncate("B站", "outerFolder", "collection")
      },
      subFolder: {
        single: normalizeBiliNamingTokens(props.downloadNamingTemplates.bili.subFolder.single, "subFolder", "single"),
        collection: normalizeBiliNamingTokens(props.downloadNamingTemplates.bili.subFolder.collection, "subFolder", "collection"),
        singleAutoTruncate: resolveRuleSetAutoTruncate("B站", "subFolder", "single"),
        collectionAutoTruncate: resolveRuleSetAutoTruncate("B站", "subFolder", "collection")
      },
      fileName: {
        single: normalizeBiliNamingTokens(props.downloadNamingTemplates.bili.fileName.single, "fileName", "single"),
        collection: normalizeBiliNamingTokens(props.downloadNamingTemplates.bili.fileName.collection, "fileName", "collection"),
        singleAutoTruncate: resolveRuleSetAutoTruncate("B站", "fileName", "single"),
        collectionAutoTruncate: resolveRuleSetAutoTruncate("B站", "fileName", "collection")
      }
    },
    youtube: {
      outerFolder: {
        single: normalizeYoutubeNamingTokens(props.downloadNamingTemplates.youtube.outerFolder.single),
        collection: normalizeYoutubeNamingTokens(props.downloadNamingTemplates.youtube.outerFolder.collection),
        singleAutoTruncate: resolveRuleSetAutoTruncate("YouTube", "outerFolder", "single"),
        collectionAutoTruncate: resolveRuleSetAutoTruncate("YouTube", "outerFolder", "collection")
      },
      subFolder: {
        single: normalizeYoutubeNamingTokens(props.downloadNamingTemplates.youtube.subFolder.single),
        collection: normalizeYoutubeNamingTokens(props.downloadNamingTemplates.youtube.subFolder.collection),
        singleAutoTruncate: resolveRuleSetAutoTruncate("YouTube", "subFolder", "single"),
        collectionAutoTruncate: resolveRuleSetAutoTruncate("YouTube", "subFolder", "collection")
      },
      fileName: {
        single: normalizeYoutubeNamingTokens(props.downloadNamingTemplates.youtube.fileName.single),
        collection: normalizeYoutubeNamingTokens(props.downloadNamingTemplates.youtube.fileName.collection),
        singleAutoTruncate: resolveRuleSetAutoTruncate("YouTube", "fileName", "single"),
        collectionAutoTruncate: resolveRuleSetAutoTruncate("YouTube", "fileName", "collection")
      }
    }
  };
}

function cloneNamingDialogSelectionsFromTemplates(value: DownloadNamingTemplates): NamingDialogSelectionState {
  return {
    B站: {
      outerFolder: {
        single: normalizeBiliNamingTokens(value.bili.outerFolder.single, "outerFolder", "single"),
        collection: normalizeBiliNamingTokens(value.bili.outerFolder.collection, "outerFolder", "collection")
      },
      subFolder: {
        single: normalizeBiliNamingTokens(value.bili.subFolder.single, "subFolder", "single"),
        collection: normalizeBiliNamingTokens(value.bili.subFolder.collection, "subFolder", "collection")
      },
      fileName: {
        single: normalizeBiliNamingTokens(value.bili.fileName.single, "fileName", "single"),
        collection: normalizeBiliNamingTokens(value.bili.fileName.collection, "fileName", "collection")
      }
    },
    YouTube: {
      outerFolder: {
        single: normalizeYoutubeNamingTokens(value.youtube.outerFolder.single),
        collection: normalizeYoutubeNamingTokens(value.youtube.outerFolder.collection)
      },
      subFolder: {
        single: normalizeYoutubeNamingTokens(value.youtube.subFolder.single),
        collection: normalizeYoutubeNamingTokens(value.youtube.subFolder.collection)
      },
      fileName: {
        single: normalizeYoutubeNamingTokens(value.youtube.fileName.single),
        collection: normalizeYoutubeNamingTokens(value.youtube.fileName.collection)
      }
    }
  };
}

function buildDownloadNamingTemplatesFromDraft(): DownloadNamingTemplates {
  return {
    autoTruncate: props.downloadNamingTemplates.autoTruncate ?? true,
    bili: {
      outerFolder: {
        single: normalizeBiliNamingTokens(namingDialogDraftSelections.value.B站.outerFolder.single, "outerFolder", "single"),
        collection: normalizeBiliNamingTokens(namingDialogDraftSelections.value.B站.outerFolder.collection, "outerFolder", "collection"),
        singleAutoTruncate: resolveRuleSetAutoTruncate("B站", "outerFolder", "single"),
        collectionAutoTruncate: resolveRuleSetAutoTruncate("B站", "outerFolder", "collection")
      },
      subFolder: {
        single: normalizeBiliNamingTokens(namingDialogDraftSelections.value.B站.subFolder.single, "subFolder", "single"),
        collection: normalizeBiliNamingTokens(namingDialogDraftSelections.value.B站.subFolder.collection, "subFolder", "collection"),
        singleAutoTruncate: resolveRuleSetAutoTruncate("B站", "subFolder", "single"),
        collectionAutoTruncate: resolveRuleSetAutoTruncate("B站", "subFolder", "collection")
      },
      fileName: {
        single: normalizeBiliNamingTokens(namingDialogDraftSelections.value.B站.fileName.single, "fileName", "single"),
        collection: normalizeBiliNamingTokens(namingDialogDraftSelections.value.B站.fileName.collection, "fileName", "collection"),
        singleAutoTruncate: resolveRuleSetAutoTruncate("B站", "fileName", "single"),
        collectionAutoTruncate: resolveRuleSetAutoTruncate("B站", "fileName", "collection")
      }
    },
    youtube: {
      outerFolder: {
        single: normalizeYoutubeNamingTokens(namingDialogDraftSelections.value.YouTube.outerFolder.single),
        collection: normalizeYoutubeNamingTokens(namingDialogDraftSelections.value.YouTube.outerFolder.collection),
        singleAutoTruncate: resolveRuleSetAutoTruncate("YouTube", "outerFolder", "single"),
        collectionAutoTruncate: resolveRuleSetAutoTruncate("YouTube", "outerFolder", "collection")
      },
      subFolder: {
        single: normalizeYoutubeNamingTokens(namingDialogDraftSelections.value.YouTube.subFolder.single),
        collection: normalizeYoutubeNamingTokens(namingDialogDraftSelections.value.YouTube.subFolder.collection),
        singleAutoTruncate: resolveRuleSetAutoTruncate("YouTube", "subFolder", "single"),
        collectionAutoTruncate: resolveRuleSetAutoTruncate("YouTube", "subFolder", "collection")
      },
      fileName: {
        single: normalizeYoutubeNamingTokens(namingDialogDraftSelections.value.YouTube.fileName.single),
        collection: normalizeYoutubeNamingTokens(namingDialogDraftSelections.value.YouTube.fileName.collection),
        singleAutoTruncate: resolveRuleSetAutoTruncate("YouTube", "fileName", "single"),
        collectionAutoTruncate: resolveRuleSetAutoTruncate("YouTube", "fileName", "collection")
      }
    }
  };
}

function namingTagSelected(item: string) {
  return namingDialogSelectedItems().includes(item);
}

function toggleNamingTag(item: string) {
  const values = namingDialogSelectedItems();
  const nextValues = values.includes(item)
    ? values.filter((value) => value !== item)
    : [...values, item];
  if (namingDialogPlatform.value === "B站" && (
    namingDialogKey.value === "outerFolder"
    || namingDialogKey.value === "subFolder"
    || namingDialogKey.value === "fileName"
  )) {
    namingDialogDraftSelections.value = {
      ...namingDialogDraftSelections.value,
      B站: {
        ...namingDialogDraftSelections.value.B站,
        [namingDialogKey.value]: {
          ...namingDialogDraftSelections.value.B站[namingDialogKey.value],
          [biliNamingMode.value]: normalizeBiliNamingTokens(nextValues, namingDialogKey.value, biliNamingMode.value)
        }
      }
    };
    return;
  }
  namingDialogDraftSelections.value = {
    ...namingDialogDraftSelections.value,
    [namingDialogPlatform.value]: {
      ...namingDialogDraftSelections.value[namingDialogPlatform.value],
      [namingDialogKey.value]: {
        ...namingDialogDraftSelections.value[namingDialogPlatform.value][namingDialogKey.value],
        [biliNamingMode.value]: nextValues
      }
    }
  };
}

function clearNamingDialogSelections() {
  if (namingDialogPlatform.value === "B站" && (
    namingDialogKey.value === "outerFolder"
    || namingDialogKey.value === "subFolder"
    || namingDialogKey.value === "fileName"
  )) {
    namingDialogDraftSelections.value = {
      ...namingDialogDraftSelections.value,
      B站: {
        ...namingDialogDraftSelections.value.B站,
        [namingDialogKey.value]: {
          ...namingDialogDraftSelections.value.B站[namingDialogKey.value],
          [biliNamingMode.value]: []
        }
      }
    };
    return;
  }

  namingDialogDraftSelections.value = {
    ...namingDialogDraftSelections.value,
    [namingDialogPlatform.value]: {
      ...namingDialogDraftSelections.value[namingDialogPlatform.value],
      [namingDialogKey.value]: {
        ...namingDialogDraftSelections.value[namingDialogPlatform.value][namingDialogKey.value],
        [biliNamingMode.value]: []
      }
    }
  };
}

function currentNamingDialogDraftSavedModeCount() {
  const values = namingDialogPlatform.value === "B站"
    ? namingDialogDraftSelections.value.B站[namingDialogKey.value]
    : namingDialogDraftSelections.value.YouTube[namingDialogKey.value];
  let count = 0;
  if (values.single.length > 0) count += 1;
  if (values.collection.length > 0) count += 1;
  return count;
}

function syncCurrentNamingSegmentEnabledState() {
  const enabled = currentNamingDialogDraftSavedModeCount() > 0;
  const key = namingDialogKey.value;
  if (namingDialogPlatform.value === "B站") {
    if (key === "outerFolder") {
      props.onUpdateBiliNamingOuterFolder(enabled);
    } else if (key === "subFolder") {
      props.onUpdateBiliNamingSubFolder(enabled);
    } else {
      props.onUpdateBiliNamingFileName(enabled);
    }
    return;
  }
  if (key === "outerFolder") {
    props.onUpdateYoutubeNamingOuterFolder(enabled);
  } else if (key === "subFolder") {
    props.onUpdateYoutubeNamingSubFolder(enabled);
  } else {
    props.onUpdateYoutubeNamingFileName(enabled);
  }
}

function saveNamingDialogSelections() {
  const nextTemplates = buildDownloadNamingTemplatesFromDraft();
  props.onUpdateDownloadNamingTemplates(nextTemplates);
  syncCurrentNamingSegmentEnabledState();
  closeNamingDialog();
}

async function openNamingDialog(platform: "B站" | "YouTube", key: NamingSegmentKey) {
  namingDialogDraftSelections.value = cloneNamingDialogSelectionsFromTemplates(cloneDownloadNamingTemplates());
  namingDialogPlatform.value = platform;
  namingDialogKey.value = key;
  namingDialogTitle.value = `${platform}命名 - ${namingSegmentLabel(key)}`;
  namingDialogOpen.value = true;
  await centerDialog();
}

function openNamingTruncateDialog() {
  namingAutoTruncateDraft.value = resolveRuleSetAutoTruncate(
    namingDialogPlatform.value,
    namingDialogKey.value,
    biliNamingMode.value
  );
  namingTruncateDialogOpen.value = true;
}

function closeNamingTruncateDialog() {
  namingTruncateDialogOpen.value = false;
}

function saveNamingTruncateDialog() {
  const nextTemplates = cloneDownloadNamingTemplates();
  const targetPlatform = namingDialogPlatform.value === "B站" ? nextTemplates.bili : nextTemplates.youtube;
  const targetRuleSet = targetPlatform[namingDialogKey.value];
  if (biliNamingMode.value === "single") {
    targetRuleSet.singleAutoTruncate = namingAutoTruncateDraft.value;
  } else {
    targetRuleSet.collectionAutoTruncate = namingAutoTruncateDraft.value;
  }
  props.onUpdateDownloadNamingTemplates(nextTemplates);
  namingTruncateDialogOpen.value = false;
}

function closeNamingDialog() {
  namingTruncateDialogOpen.value = false;
  namingDialogOpen.value = false;
  stopDragging();
}

watch(
  () => props.downloadNamingTemplates,
  (value) => {
    namingDialogSelections.value = cloneNamingDialogSelectionsFromTemplates(value);
    if (!namingDialogOpen.value) {
      namingDialogDraftSelections.value = cloneNamingDialogSelectionsFromTemplates(value);
    }
  },
  { deep: true, immediate: true }
);

watch(namingDialogOpen, (open) => {
  if (open && !namingDialogDragging.value) {
    void centerDialog();
  }
});

defineExpose({
  openNamingDialog,
  closeNamingDialog
});
</script>

<template>
  <!-- 命名规则主弹窗 -->
  <div
      v-if="namingDialogOpen"
      class="nmd-backdrop"
      @click="closeNamingDialog"
  >
    <div
        ref="namingDialogRef"
        class="nmd-dialog"
        :class="{ dragging: namingDialogDragging }"
        :style="{ left: `${namingDialogPosition.x}px`, top: `${namingDialogPosition.y}px` }"
        role="dialog"
        aria-modal="true"
        :aria-label="namingDialogTitle"
        @pointermove="handlePointerMove"
        @pointerup="handlePointerUp"
        @pointercancel="handlePointerUp"
        @click.stop
    >
      <!-- 顶部品牌标题栏 -->
      <header
          class="nmd-header dialog-drag-handle"
          @pointerdown="handleDragStart($event)"
      >
        <div class="nmd-header-left">
          <span :class="['nmd-brand-icon', namingDialogPlatform === 'B站' ? 'is-bili' : 'is-yt']" aria-hidden="true">
            <img :src="namingDialogPlatform === 'B站' ? bilibiliLogo : youtubeLogo" alt="" class="nmd-brand-img" />
          </span>
          <div class="nmd-header-copy">
            <div class="nmd-title-row">
              <h3 class="nmd-title">{{ namingDialogPlatform === "B站" ? "B 站命名规则" : "YouTube 命名规则" }}</h3>
              <span class="nmd-scope-pill">{{ namingSegmentLabel(namingDialogKey) }}</span>
              <span
                  v-if="currentNamingDialogSavedModeCount() > 0"
                  class="nmd-saved-checks"
                  aria-label="已保存命名配置"
              >
                <span
                    v-for="index in currentNamingDialogSavedModeCount()"
                    :key="`naming-dialog-saved-${namingDialogKey}-${index}`"
                    aria-hidden="true"
                >✓</span>
              </span>
            </div>
            <p class="nmd-subtitle">点击下方字段自由组合，按选择顺序拼接命名格式</p>
          </div>
        </div>

        <button
            class="nmd-close-btn"
            type="button"
            title="关闭"
            aria-label="关闭命名规则弹窗"
            @click="closeNamingDialog"
        >
          <svg viewBox="0 0 18 18" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" aria-hidden="true">
            <path d="M4.5 4.5 13.5 13.5M13.5 4.5l-9 9" />
          </svg>
        </button>
      </header>

      <!-- 主体区 -->
      <div class="nmd-body">
        <!-- 单条视频 / 集合视频 分段滑块 -->
        <div
            v-if="namingDialogKey === 'outerFolder' || namingDialogKey === 'subFolder' || namingDialogKey === 'fileName'"
            class="nmd-segmented"
            role="tablist"
            :aria-label="`${namingDialogPlatform}命名类型`"
        >
          <button
              v-for="option in biliNamingModeOptions"
              :key="option.value"
              class="nmd-seg-btn"
              :class="{ active: biliNamingMode === option.value }"
              type="button"
              role="tab"
              :aria-selected="biliNamingMode === option.value"
              @click="biliNamingMode = option.value"
          >
            <svg v-if="option.value === 'single'" viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.6" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
              <rect x="2.2" y="3.2" width="11.6" height="9.6" rx="2" />
              <path d="m6.8 6.2 3.2 1.8-3.2 1.8V6.2Z" />
            </svg>
            <svg v-else viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.6" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
              <rect x="2.2" y="4.6" width="9.8" height="8" rx="1.8" />
              <path d="M4.6 4.6V3.5A1.5 1.5 0 0 1 6.1 2h6.2a1.5 1.5 0 0 1 1.5 1.5v5.8a1.5 1.5 0 0 1-1.5 1.5H12" />
            </svg>
            <span>{{ option.label }}</span>
          </button>
        </div>

        <!-- 字段矩阵卡片（严格左对齐 2 列网格） -->
        <section class="nmd-matrix-card">
          <div
              v-for="section in namingDialogSections()"
              :key="section.title"
              class="nmd-matrix-row"
          >
            <span class="nmd-matrix-label">{{ section.title }}</span>
            <div class="nmd-matrix-tags">
              <button
                  v-for="item in section.items"
                  :key="`${section.title}-${item}`"
                  class="nmd-tag-chip"
                  :class="{ active: namingTagSelected(item) }"
                  type="button"
                  @click="toggleNamingTag(item)"
              >
                <svg v-if="namingTagSelected(item)" class="nmd-tag-icon" viewBox="0 0 14 14" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
                  <path d="m2.8 7.2 2.8 2.8 5.6-5.6" />
                </svg>
                <svg v-else class="nmd-tag-icon is-plus" viewBox="0 0 14 14" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" aria-hidden="true">
                  <path d="M7 3.2v7.6M3.2 7h7.6" />
                </svg>
                <span>{{ item }}</span>
              </button>
            </div>
          </div>
        </section>

        <!-- 当前命名组合预览区 -->
        <section class="nmd-preview-section">
          <div class="nmd-preview-head">
            <span class="nmd-preview-label">当前命名组合</span>
            <button
                v-if="namingDialogSelectedItems().length > 0"
                class="nmd-clear-btn"
                type="button"
                title="清空当前命名组合"
                @click="clearNamingDialogSelections"
            >
              <svg viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.6" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
                <path d="M3 4.5h10M6.2 4.5V3.3a1 1 0 0 1 1-1h1.6a1 1 0 0 1 1 1v1.2M4.5 4.5l.6 8.1a1.3 1.3 0 0 0 1.3 1.2h3.2a1.3 1.3 0 0 0 1.3-1.2l.6-8.1" />
              </svg>
              <span>清空</span>
            </button>
          </div>

          <div class="nmd-preview-box">
            <template v-if="namingDialogSelectedItems().length > 0">
              <template v-for="(item, index) in namingDialogSelectedItems()" :key="`${item}-${index}`">
                <button
                    type="button"
                    class="nmd-preview-token"
                    :title="`点击移除「${item}」`"
                    @click="toggleNamingTag(item)"
                >
                  <span>{{ item }}</span>
                  <svg class="nmd-preview-token-x" viewBox="0 0 12 12" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" aria-hidden="true">
                    <path d="M3.5 3.5 8.5 8.5M8.5 3.5l-5 5" />
                  </svg>
                </button>
                <span
                    v-if="index < namingDialogSelectedItems().length - 1"
                    class="nmd-preview-plus"
                    aria-hidden="true"
                >+</span>
              </template>
            </template>
            <span v-else class="nmd-preview-empty">请点击上方字段组合命名格式</span>
          </div>
        </section>
      </div>

      <!-- 底部操作栏：左「长度截断设置」，右「取消」+「保存」 -->
      <footer class="nmd-footer">
        <button class="nmd-length-btn" type="button" @click="openNamingTruncateDialog">
          <svg viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.6" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
            <circle cx="4.5" cy="4.5" r="1.8" />
            <circle cx="4.5" cy="11.5" r="1.8" />
            <path d="M6 5.6 13.2 12M6 10.4 13.2 4" />
          </svg>
          <span>长度截断设置</span>
        </button>

        <div class="nmd-footer-actions">
          <button class="nmd-cancel-btn" type="button" @click="closeNamingDialog">取消</button>
          <button class="nmd-confirm-btn" type="button" @click="saveNamingDialogSelections">保存</button>
        </div>
      </footer>
    </div>

    <!-- 子弹窗：命名长度设置 -->
    <div
        v-if="namingTruncateDialogOpen"
        class="nmd-sub-backdrop"
        @click.stop="closeNamingTruncateDialog"
    >
      <div
          class="nmd-sub-dialog"
          role="dialog"
          aria-modal="true"
          aria-label="命名长度设置"
          @click.stop
      >
        <header class="nmd-header is-static">
          <div class="nmd-header-left">
            <span class="nmd-sub-header-icon" aria-hidden="true">
              <svg viewBox="0 0 20 20" fill="none" stroke="currentColor" stroke-width="1.7" stroke-linecap="round" stroke-linejoin="round">
                <circle cx="5.6" cy="5.6" r="2.2" />
                <circle cx="5.6" cy="14.4" r="2.2" />
                <path d="M7.5 7 16 15M7.5 13 16 5" />
              </svg>
            </span>
            <div class="nmd-header-copy">
              <h3 class="nmd-title">命名长度设置</h3>
              <p class="nmd-subtitle">
                {{ namingDialogPlatform === "B站" ? "B 站" : "YouTube" }} · {{ namingSegmentLabel(namingDialogKey) }} · {{ namingModeLabel(biliNamingMode) }}
              </p>
            </div>
          </div>
          <button
              class="nmd-close-btn"
              type="button"
              title="关闭"
              aria-label="关闭命名长度设置"
              @click="closeNamingTruncateDialog"
          >
            <svg viewBox="0 0 18 18" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" aria-hidden="true">
              <path d="M4.5 4.5 13.5 13.5M13.5 4.5l-9 9" />
            </svg>
          </button>
        </header>

        <div class="nmd-sub-body">
          <button
              class="nmd-strategy-card"
              :class="{ active: namingAutoTruncateDraft }"
              type="button"
              @click="namingAutoTruncateDraft = true"
          >
            <span class="nmd-strategy-icon is-accent" aria-hidden="true">
              <svg viewBox="0 0 20 20" fill="none" stroke="currentColor" stroke-width="1.7" stroke-linecap="round" stroke-linejoin="round">
                <circle cx="5.6" cy="5.6" r="2.2" />
                <circle cx="5.6" cy="14.4" r="2.2" />
                <path d="M7.5 7 16 15M7.5 13 16 5" />
              </svg>
            </span>
            <span class="nmd-strategy-copy">
              <span class="nmd-strategy-title-row">
                <strong class="nmd-strategy-title">自动安全截断</strong>
                <span class="nmd-strategy-rec">推荐</span>
              </span>
              <span class="nmd-strategy-desc">
                {{ namingDialogKey === "fileName" ? "文件名最多保留 120 字符" : "文件夹最多保留 90 字符" }}，避免触发系统路径长度限制
              </span>
            </span>
            <span class="nmd-radio-check" aria-hidden="true">
              <svg v-if="namingAutoTruncateDraft" viewBox="0 0 12 12" fill="none" stroke="currentColor" stroke-width="2.1" stroke-linecap="round" stroke-linejoin="round">
                <path d="m2.4 6.2 2.4 2.4 4.8-4.8" />
              </svg>
            </span>
          </button>

          <button
              class="nmd-strategy-card"
              :class="{ active: !namingAutoTruncateDraft }"
              type="button"
              @click="namingAutoTruncateDraft = false"
          >
            <span class="nmd-strategy-icon is-neutral" aria-hidden="true">
              <svg viewBox="0 0 20 20" fill="none" stroke="currentColor" stroke-width="1.75" stroke-linecap="round" stroke-linejoin="round">
                <path d="M13.6 7a3 3 0 1 1 0 6c-2.2 0-3.6-2-4.6-3s-2.4-3-4.6-3a3 3 0 1 0 0 6c2.2 0 3.6-2 4.6-3s2.4-3 4.6-3Z" />
              </svg>
            </span>
            <span class="nmd-strategy-copy">
              <span class="nmd-strategy-title-row">
                <strong class="nmd-strategy-title">不自动截断</strong>
              </span>
              <span class="nmd-strategy-desc">
                完整保留拼接后的{{ namingDialogKey === "fileName" ? "文件名" : "文件夹名" }}（路径过长时可能受系统限制）
              </span>
            </span>
            <span class="nmd-radio-check" aria-hidden="true">
              <svg v-if="!namingAutoTruncateDraft" viewBox="0 0 12 12" fill="none" stroke="currentColor" stroke-width="2.1" stroke-linecap="round" stroke-linejoin="round">
                <path d="m2.4 6.2 2.4 2.4 4.8-4.8" />
              </svg>
            </span>
          </button>
        </div>

        <footer class="nmd-footer is-end">
          <div class="nmd-footer-actions">
            <button class="nmd-cancel-btn" type="button" @click="closeNamingTruncateDialog">取消</button>
            <button class="nmd-confirm-btn" type="button" @click="saveNamingTruncateDialog">确定</button>
          </div>
        </footer>
      </div>
    </div>
  </div>
</template>
