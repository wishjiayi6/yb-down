<script setup lang="ts">
import { nextTick, onUnmounted, ref } from "vue";
import youtubeLogo from "../../../assets/youtube-logo.svg";
import CenteredSelect from "../../download/components/CenteredSelect.vue";
import type {
  ConcurrentFragmentsSettingOption,
  YoutubeCollectionRequestPacingMode
} from "../../downloader/types";
import {
  fragmentOptions,
  normalizeFragmentSettingValue,
  youtubeCollectionPacingOptions
} from "../constants/progressPageOptions";
import { useProgressPageContext } from "../context/progressPageContext";

const props = useProgressPageContext();

const showYoutubeCollectionPacingDialog = ref(false);
const pendingYoutubeCollectionRequestPacingMode = ref<YoutubeCollectionRequestPacingMode>("steady");
const youtubeCollectionPacingDialogRef = ref<HTMLElement | null>(null);
const youtubeCollectionPacingPosition = ref<{ x: number; y: number } | null>(null);
let youtubeCollectionPacingPointerId: number | null = null;
let youtubeCollectionPacingDragOffsetX = 0;
let youtubeCollectionPacingDragOffsetY = 0;

const showFragmentSettingsDialog = ref(false);
const fragmentSettingsDialogRef = ref<HTMLElement | null>(null);
const fragmentSettingsPosition = ref<{ x: number; y: number } | null>(null);
let fragmentSettingsPointerId: number | null = null;
let fragmentSettingsDragOffsetX = 0;
let fragmentSettingsDragOffsetY = 0;

async function openYoutubeCollectionPacingDialog() {
  pendingYoutubeCollectionRequestPacingMode.value = props.youtubeCollectionRequestPacingMode;
  showYoutubeCollectionPacingDialog.value = true;
  await nextTick();
  const dialog = youtubeCollectionPacingDialogRef.value;
  const dialogWidth = dialog?.offsetWidth ?? Math.min(560, Math.max(320, window.innerWidth - 32));
  const dialogHeight = dialog?.offsetHeight ?? Math.min(360, Math.max(220, window.innerHeight - 32));
  youtubeCollectionPacingPosition.value = {
    x: Math.max(16, Math.round((window.innerWidth - dialogWidth) / 2)),
    y: Math.max(16, Math.round((window.innerHeight - dialogHeight) / 2))
  };
}

function closeYoutubeCollectionPacingDialog() {
  showYoutubeCollectionPacingDialog.value = false;
}

function updatePendingYoutubeCollectionPacingMode(value: YoutubeCollectionRequestPacingMode) {
  pendingYoutubeCollectionRequestPacingMode.value = value;
}

function applyYoutubeCollectionPacingMode(value: YoutubeCollectionRequestPacingMode) {
  props.onUpdateYoutubeCollectionRequestPacingMode(value);
}

function confirmYoutubeCollectionPacingDialog() {
  applyYoutubeCollectionPacingMode(pendingYoutubeCollectionRequestPacingMode.value);
  closeYoutubeCollectionPacingDialog();
}

function startYoutubeCollectionPacingDrag(event: PointerEvent) {
  if ((event.target as HTMLElement | null)?.closest("button, input, select, textarea, a")) {
    return;
  }
  const dialog = youtubeCollectionPacingDialogRef.value;
  if (!dialog) return;

  const rect = dialog.getBoundingClientRect();
  youtubeCollectionPacingPointerId = event.pointerId;
  youtubeCollectionPacingDragOffsetX = event.clientX - rect.left;
  youtubeCollectionPacingDragOffsetY = event.clientY - rect.top;
  window.addEventListener("pointermove", moveYoutubeCollectionPacingDrag);
  window.addEventListener("pointerup", endYoutubeCollectionPacingDrag);
  window.addEventListener("pointercancel", endYoutubeCollectionPacingDrag);
}

function moveYoutubeCollectionPacingDrag(event: PointerEvent) {
  if (youtubeCollectionPacingPointerId !== event.pointerId) {
    return;
  }

  const dialog = youtubeCollectionPacingDialogRef.value;
  if (!dialog) return;

  const maxX = Math.max(16, window.innerWidth - dialog.offsetWidth - 16);
  const maxY = Math.max(16, window.innerHeight - dialog.offsetHeight - 16);
  youtubeCollectionPacingPosition.value = {
    x: Math.min(maxX, Math.max(16, Math.round(event.clientX - youtubeCollectionPacingDragOffsetX))),
    y: Math.min(maxY, Math.max(16, Math.round(event.clientY - youtubeCollectionPacingDragOffsetY)))
  };
}

function endYoutubeCollectionPacingDrag(event: PointerEvent) {
  if (youtubeCollectionPacingPointerId !== event.pointerId) {
    return;
  }
  youtubeCollectionPacingPointerId = null;
  window.removeEventListener("pointermove", moveYoutubeCollectionPacingDrag);
  window.removeEventListener("pointerup", endYoutubeCollectionPacingDrag);
  window.removeEventListener("pointercancel", endYoutubeCollectionPacingDrag);
}

const draftBiliDirectConcurrentFragments = ref<ConcurrentFragmentsSettingOption>("auto");
const draftYtDlpConcurrentFragments = ref<ConcurrentFragmentsSettingOption>("auto");

/** 打开视频分片设置对话框。 */
async function openFragmentSettingsDialog() {
  draftBiliDirectConcurrentFragments.value = props.biliDirectConcurrentFragments;
  draftYtDlpConcurrentFragments.value = props.ytDlpConcurrentFragments;
  showFragmentSettingsDialog.value = true;
  await nextTick();
  const dialog = fragmentSettingsDialogRef.value;
  const dialogWidth = dialog?.offsetWidth ?? Math.min(520, Math.max(320, window.innerWidth - 32));
  const dialogHeight = dialog?.offsetHeight ?? Math.min(320, Math.max(220, window.innerHeight - 32));
  fragmentSettingsPosition.value = {
    x: Math.max(16, Math.round((window.innerWidth - dialogWidth) / 2)),
    y: Math.max(16, Math.round((window.innerHeight - dialogHeight) / 2))
  };
}

/** 确认并保存视频分片设置。 */
function confirmFragmentSettingsDialog() {
  props.onUpdateBiliDirectConcurrentFragments(draftBiliDirectConcurrentFragments.value);
  props.onUpdateYtDlpConcurrentFragments(draftYtDlpConcurrentFragments.value);
  showFragmentSettingsDialog.value = false;
}

/** 关闭视频分片设置对话框（放弃未确认草稿）。 */
function closeFragmentSettingsDialog() {
  showFragmentSettingsDialog.value = false;
}

function startFragmentSettingsDrag(event: PointerEvent) {
  if ((event.target as HTMLElement | null)?.closest("button, input, select, textarea, a")) {
    return;
  }
  const dialog = fragmentSettingsDialogRef.value;
  if (!dialog) return;

  const rect = dialog.getBoundingClientRect();
  fragmentSettingsPointerId = event.pointerId;
  fragmentSettingsDragOffsetX = event.clientX - rect.left;
  fragmentSettingsDragOffsetY = event.clientY - rect.top;
  window.addEventListener("pointermove", moveFragmentSettingsDrag);
  window.addEventListener("pointerup", endFragmentSettingsDrag);
  window.addEventListener("pointercancel", endFragmentSettingsDrag);
}

function moveFragmentSettingsDrag(event: PointerEvent) {
  if (fragmentSettingsPointerId !== event.pointerId) {
    return;
  }

  const dialog = fragmentSettingsDialogRef.value;
  if (!dialog) return;

  const maxX = Math.max(16, window.innerWidth - dialog.offsetWidth - 16);
  const maxY = Math.max(16, window.innerHeight - dialog.offsetHeight - 16);
  fragmentSettingsPosition.value = {
    x: Math.min(maxX, Math.max(16, Math.round(event.clientX - fragmentSettingsDragOffsetX))),
    y: Math.min(maxY, Math.max(16, Math.round(event.clientY - fragmentSettingsDragOffsetY)))
  };
}

function endFragmentSettingsDrag(event: PointerEvent) {
  if (fragmentSettingsPointerId !== event.pointerId) {
    return;
  }
  fragmentSettingsPointerId = null;
  window.removeEventListener("pointermove", moveFragmentSettingsDrag);
  window.removeEventListener("pointerup", endFragmentSettingsDrag);
  window.removeEventListener("pointercancel", endFragmentSettingsDrag);
}

onUnmounted(() => {
  window.removeEventListener("pointermove", moveYoutubeCollectionPacingDrag);
  window.removeEventListener("pointerup", endYoutubeCollectionPacingDrag);
  window.removeEventListener("pointercancel", endYoutubeCollectionPacingDrag);
  window.removeEventListener("pointermove", moveFragmentSettingsDrag);
  window.removeEventListener("pointerup", endFragmentSettingsDrag);
  window.removeEventListener("pointercancel", endFragmentSettingsDrag);
});

defineExpose({
  openYoutubeCollectionPacingDialog,
  closeYoutubeCollectionPacingDialog,
  openFragmentSettingsDialog,
  closeFragmentSettingsDialog
});
</script>

<template>
  <div
      v-if="showYoutubeCollectionPacingDialog"
      class="confirm-backdrop"
      @click="closeYoutubeCollectionPacingDialog"
  >
    <div
        ref="youtubeCollectionPacingDialogRef"
        class="confirm-panel youtube-collection-pacing-dialog"
        :style="youtubeCollectionPacingPosition ? {
          position: 'fixed',
          left: `${youtubeCollectionPacingPosition.x}px`,
          top: `${youtubeCollectionPacingPosition.y}px`,
          margin: '0'
        } : undefined"
        @click.stop
    >
      <div
          class="youtube-collection-pacing-head"
          @pointerdown="startYoutubeCollectionPacingDrag"
          @pointermove="moveYoutubeCollectionPacingDrag"
          @pointerup="endYoutubeCollectionPacingDrag"
          @pointercancel="endYoutubeCollectionPacingDrag"
      >
        <div class="youtube-collection-pacing-title-wrap">
          <img :src="youtubeLogo" alt="YouTube logo" class="youtube-collection-pacing-title-logo" />
          <p class="task-title">YouTube 播放列表请求流</p>
        </div>
      </div>
      <div class="youtube-collection-pacing-options">
        <label
            v-for="option in youtubeCollectionPacingOptions"
            :key="option.value"
            class="youtube-collection-pacing-option"
            :class="{ active: pendingYoutubeCollectionRequestPacingMode === option.value }"
        >
          <input
              type="radio"
              name="youtube-collection-pacing-mode"
              :checked="pendingYoutubeCollectionRequestPacingMode === option.value"
              @change="updatePendingYoutubeCollectionPacingMode(option.value)"
          />
          <div class="youtube-collection-pacing-copy">
            <strong>{{ option.label }}</strong>
            <span class="helper-text">{{ option.description }}</span>
          </div>
        </label>
      </div>
      <div class="inline-actions">
        <button
            type="button"
            class="primary-btn"
            @click="confirmYoutubeCollectionPacingDialog"
        >
          确定
        </button>
        <button type="button" class="ghost-btn" @click="closeYoutubeCollectionPacingDialog">关闭</button>
      </div>
    </div>
  </div>

  <div
      v-if="showFragmentSettingsDialog"
      class="confirm-backdrop"
      @click="closeFragmentSettingsDialog"
  >
    <div
        ref="fragmentSettingsDialogRef"
        class="confirm-panel fragment-settings-dialog"
        :style="fragmentSettingsPosition ? {
          position: 'fixed',
          left: `${fragmentSettingsPosition.x}px`,
          top: `${fragmentSettingsPosition.y}px`,
          margin: '0'
        } : undefined"
        @click.stop
    >
      <div
          class="fragment-settings-head"
          @pointerdown="startFragmentSettingsDrag"
          @pointermove="moveFragmentSettingsDrag"
          @pointerup="endFragmentSettingsDrag"
          @pointercancel="endFragmentSettingsDrag"
      >
        <p class="task-title completed-dialog-title">
          <span class="completed-dialog-title-emoji" aria-hidden="true">🧩</span>
          视频分片设置
        </p>
      </div>
      <div class="fragment-settings-grid">
        <label class="history-filter-field fragment-settings-field">
          <span class="fragment-settings-label">B站直连分片</span>
          <CenteredSelect
              class="progress-runtime-select"
              :model-value="normalizeFragmentSettingValue(draftBiliDirectConcurrentFragments)"
              :options="fragmentOptions"
              menu-placement="down"
              @update:model-value="draftBiliDirectConcurrentFragments = ($event === 'auto' ? 'auto' : Number($event)) as ConcurrentFragmentsSettingOption"
          />
        </label>
        <label class="history-filter-field fragment-settings-field">
          <span class="fragment-settings-label">yt-dlp分片</span>
          <CenteredSelect
              class="progress-runtime-select"
              :model-value="normalizeFragmentSettingValue(draftYtDlpConcurrentFragments)"
              :options="fragmentOptions"
              menu-placement="down"
              @update:model-value="draftYtDlpConcurrentFragments = ($event === 'auto' ? 'auto' : Number($event)) as ConcurrentFragmentsSettingOption"
          />
        </label>
      </div>
      <div class="inline-actions">
        <button type="button" class="ghost-btn" @click="closeFragmentSettingsDialog">取消</button>
        <button type="button" class="primary-btn" @click="confirmFragmentSettingsDialog">确定</button>
      </div>
    </div>
  </div>

</template>

