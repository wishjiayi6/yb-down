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
  <div
      v-if="namingDialogOpen"
      class="settings-subtitle-dialog-mask"
      @click="closeNamingDialog"
  >
    <div
        ref="namingDialogRef"
        class="settings-subtitle-dialog settings-naming-dialog"
        :class="{ dragging: namingDialogDragging }"
        :style="{ left: `${namingDialogPosition.x}px`, top: `${namingDialogPosition.y}px`, position: 'fixed' }"
        @pointermove="handlePointerMove"
        @pointerup="handlePointerUp"
        @pointercancel="handlePointerUp"
        @click.stop
    >
      <div
          class="settings-subtitle-dialog-head dialog-drag-handle"
          @pointerdown="handleDragStart($event)"
      >
        <div
            v-if="namingDialogKey === 'outerFolder' || namingDialogKey === 'subFolder' || namingDialogKey === 'fileName'"
            class="settings-naming-dialog-head-title"
        >
          <img :src="namingDialogPlatform === 'B站' ? bilibiliLogo : youtubeLogo" alt="" class="settings-naming-dialog-head-logo" />
          <p class="settings-subtitle-dialog-title">
            {{ namingDialogTitle }}
            <span
                v-if="currentNamingDialogSavedModeCount() > 0"
                class="settings-preset-saved-checks"
                aria-label="已保存命名配置"
            >
              <span
                  v-for="index in currentNamingDialogSavedModeCount()"
                  :key="`naming-dialog-saved-${namingDialogKey}-${index}`"
                  class="settings-preset-saved-check"
                  aria-hidden="true"
              >✓</span>
            </span>
          </p>
        </div>
        <div
            v-if="namingDialogKey === 'outerFolder' || namingDialogKey === 'subFolder' || namingDialogKey === 'fileName'"
            class="settings-segmented settings-naming-dialog-segmented"
            role="tablist"
            :aria-label="`${namingDialogPlatform}命名类型`"
        >
          <button
              v-for="option in biliNamingModeOptions"
              :key="option.value"
              class="settings-segmented-option"
              :class="{ active: biliNamingMode === option.value }"
              type="button"
              role="tab"
              :aria-selected="biliNamingMode === option.value"
              @click="biliNamingMode = option.value"
          >
            {{ option.label }}
          </button>
        </div>
        <p
            v-else
            class="settings-subtitle-dialog-title"
        >
          {{ namingDialogTitle }}
        </p>
        <button class="settings-subtitle-dialog-close" type="button" @click="closeNamingDialog">关闭</button>
      </div>
      <div class="settings-naming-dialog-body">
        <section
            v-for="section in namingDialogSections()"
            :key="section.title"
            class="settings-naming-dialog-section"
        >
          <div class="settings-naming-dialog-section-inner">
            <p class="settings-naming-dialog-section-title">{{ section.title }}</p>
            <div class="settings-naming-dialog-tag-list">
              <button
                  v-for="item in section.items"
                  :key="`${section.title}-${item}`"
                  class="settings-segmented-option settings-naming-dialog-tag"
                  :class="{ active: namingTagSelected(item) }"
                  type="button"
                  @click="toggleNamingTag(item)"
              >
                {{ item }}
              </button>
            </div>
          </div>
        </section>
        <div class="settings-naming-dialog-preview">
          <template v-if="namingDialogSelectedItems().length > 0">
            <template v-for="(item, index) in namingDialogSelectedItems()" :key="`${item}-${index}`">
              <span class="settings-naming-dialog-preview-token">{{ item }}</span>
              <span
                  v-if="index < namingDialogSelectedItems().length - 1"
                  class="settings-naming-dialog-preview-separator"
              >+</span>
            </template>
            <button
                class="settings-naming-dialog-preview-clear"
                type="button"
                title="清除已选项"
                aria-label="清除已选项"
                @click="clearNamingDialogSelections"
            >
              <svg viewBox="0 0 24 24" aria-hidden="true">
                <circle cx="12" cy="12" r="9" />
                <path d="M9.5 9.5l5 5" />
                <path d="M14.5 9.5l-5 5" />
              </svg>
            </button>
          </template>
        </div>
        <div class="settings-naming-dialog-actions">
          <button class="primary-btn" type="button" @click="saveNamingDialogSelections">保存</button>
          <button class="ghost-btn" type="button" @click="closeNamingDialog">取消</button>
          <button class="ghost-btn" type="button" @click="openNamingTruncateDialog">设置</button>
        </div>
      </div>
    </div>

    <div
        v-if="namingTruncateDialogOpen"
        class="settings-subtitle-dialog-mask settings-naming-truncate-mask"
        @click.stop="closeNamingTruncateDialog"
    >
      <div
          class="settings-subtitle-dialog settings-naming-truncate-dialog"
          @click.stop
      >
        <div class="settings-subtitle-dialog-head">
          <p class="settings-subtitle-dialog-title">
            命名长度设置 · {{ namingDialogPlatform }} · {{ namingSegmentLabel(namingDialogKey) }} · {{ namingModeLabel(biliNamingMode) }}
          </p>
          <button class="settings-subtitle-dialog-close" type="button" @click="closeNamingTruncateDialog">关闭</button>
        </div>
        <div class="settings-naming-truncate-body">
          <button
              class="settings-naming-truncate-option"
              :class="{ active: namingAutoTruncateDraft }"
              type="button"
              @click="namingAutoTruncateDraft = true"
          >
            <span class="settings-naming-truncate-option-head">
              <strong>✂️ 自动安全截断</strong>
              <span v-if="namingAutoTruncateDraft" class="settings-naming-truncate-check" aria-hidden="true">✓</span>
            </span>
            <small>
              {{ namingDialogKey === "fileName" ? "文件名最多保留 120 字符" : "文件夹最多保留 90 字符" }}，避免触发系统路径长度限制
            </small>
          </button>
          <button
              class="settings-naming-truncate-option"
              :class="{ active: !namingAutoTruncateDraft }"
              type="button"
              @click="namingAutoTruncateDraft = false"
          >
            <span class="settings-naming-truncate-option-head">
              <strong>♾️ 不自动截断</strong>
              <span v-if="!namingAutoTruncateDraft" class="settings-naming-truncate-check" aria-hidden="true">✓</span>
            </span>
            <small>
              完整保留拼接后的{{ namingDialogKey === "fileName" ? "文件名" : "文件夹名" }}（路径过长时可能受系统限制）
            </small>
          </button>
        </div>
        <div class="settings-naming-dialog-actions">
          <button class="primary-btn" type="button" @click="saveNamingTruncateDialog">确定</button>
          <button class="ghost-btn" type="button" @click="closeNamingTruncateDialog">取消</button>
        </div>
      </div>
    </div>
  </div>
</template>
