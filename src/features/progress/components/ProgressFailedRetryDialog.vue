<script setup lang="ts">
import { computed, onUnmounted, ref } from "vue";
import bilibiliLogo from "../../../assets/bilibili-logo.svg";
import youtubeLogo from "../../../assets/youtube-logo.svg";
import {
  biliFailedRetryCountOptions,
  biliFailedRetryErrorTypeOptions,
  youtubeFailedRetryErrorTypeOptions
} from "../constants/progressPageOptions";
import { useProgressPageContext } from "../context/progressPageContext";

const props = useProgressPageContext();

const showFailedRetryDialog = ref(false);
const failedRetryDialogPlatform = ref<"bilibili" | "youtube">("bilibili");
const draftFailedRetryErrorTypes = ref<string[]>([]);
const draftFailedRetryCount = ref<"1" | "3" | "5">("3");
const failedRetryDialogRef = ref<HTMLElement | null>(null);
const failedRetryDialogPosition = ref<{ x: number; y: number } | null>(null);
let failedRetryDialogPointerId: number | null = null;
let failedRetryDialogDragOffsetX = 0;
let failedRetryDialogDragOffsetY = 0;

const failedRetryDialogMeta = computed(() => (
  failedRetryDialogPlatform.value === "bilibili"
    ? {
        label: "B站失败重试配置",
        logo: bilibiliLogo,
        logoAlt: "B站 logo"
      }
    : {
        label: "YouTube 失败重试配置",
        logo: youtubeLogo,
        logoAlt: "YouTube logo"
      }
));

function openFailedRetryDialog(platform: "bilibili" | "youtube") {
  failedRetryDialogPlatform.value = platform;
  draftFailedRetryErrorTypes.value = platform === "bilibili"
    ? [...props.biliFailedRetryErrorTypes]
    : [...props.youtubeFailedRetryErrorTypes];
  draftFailedRetryCount.value = platform === "bilibili"
    ? props.biliFailedRetryCount
    : props.youtubeFailedRetryCount;
  showFailedRetryDialog.value = true;
  if (!failedRetryDialogPosition.value) {
    const dialogWidth = Math.min(560, Math.max(320, window.innerWidth - 32));
    const dialogHeight = Math.min(420, Math.max(240, window.innerHeight - 32));
    failedRetryDialogPosition.value = {
      x: Math.max(16, Math.round((window.innerWidth - dialogWidth) / 2)),
      y: Math.max(16, Math.round((window.innerHeight - dialogHeight) / 2))
    };
  }
}

function closeFailedRetryDialog() {
  showFailedRetryDialog.value = false;
}

function confirmFailedRetryDialog() {
  if (!draftFailedRetryErrorTypes.value.length) {
    return;
  }
  if (failedRetryDialogPlatform.value === "bilibili") {
    props.onUpdateBiliFailedRetryErrorTypes([...draftFailedRetryErrorTypes.value]);
    props.onUpdateBiliFailedRetryCount(draftFailedRetryCount.value);
    props.onUpdateBiliFailedRetryEnabled(true);
  } else {
    props.onUpdateYoutubeFailedRetryErrorTypes([...draftFailedRetryErrorTypes.value]);
    props.onUpdateYoutubeFailedRetryCount(draftFailedRetryCount.value);
    props.onUpdateYoutubeFailedRetryEnabled(true);
  }
  showFailedRetryDialog.value = false;
}

function handleFailedRetryToggle(platform: "bilibili" | "youtube") {
  const isCurrentlyEnabled = platform === "bilibili"
    ? props.biliFailedRetryEnabled
    : props.youtubeFailedRetryEnabled;
  if (isCurrentlyEnabled) {
    if (platform === "bilibili") {
      props.onUpdateBiliFailedRetryEnabled(false);
    } else {
      props.onUpdateYoutubeFailedRetryEnabled(false);
    }
    return;
  }
  openFailedRetryDialog(platform);
}

function toggleDraftFailedRetryErrorType(value: string) {
  const next = new Set(draftFailedRetryErrorTypes.value);
  if (next.has(value)) {
    next.delete(value);
  } else {
    next.add(value);
  }
  draftFailedRetryErrorTypes.value = [...next];
}

function updateDraftFailedRetryCount(value: "1" | "3" | "5") {
  draftFailedRetryCount.value = value;
}

function startFailedRetryDialogDrag(event: PointerEvent) {
  if ((event.target as HTMLElement | null)?.closest("button, input, select, textarea, a, label")) {
    return;
  }
  const dialog = failedRetryDialogRef.value;
  if (!dialog) return;

  const rect = dialog.getBoundingClientRect();
  failedRetryDialogPointerId = event.pointerId;
  failedRetryDialogDragOffsetX = event.clientX - rect.left;
  failedRetryDialogDragOffsetY = event.clientY - rect.top;
  window.addEventListener("pointermove", moveFailedRetryDialogDrag);
  window.addEventListener("pointerup", endFailedRetryDialogDrag);
  window.addEventListener("pointercancel", endFailedRetryDialogDrag);
}

function moveFailedRetryDialogDrag(event: PointerEvent) {
  if (failedRetryDialogPointerId !== event.pointerId) {
    return;
  }

  const dialog = failedRetryDialogRef.value;
  if (!dialog) return;

  const maxX = Math.max(16, window.innerWidth - dialog.offsetWidth - 16);
  const maxY = Math.max(16, window.innerHeight - dialog.offsetHeight - 16);
  failedRetryDialogPosition.value = {
    x: Math.min(maxX, Math.max(16, Math.round(event.clientX - failedRetryDialogDragOffsetX))),
    y: Math.min(maxY, Math.max(16, Math.round(event.clientY - failedRetryDialogDragOffsetY)))
  };
}

function endFailedRetryDialogDrag(event: PointerEvent) {
  if (failedRetryDialogPointerId !== event.pointerId) {
    return;
  }
  failedRetryDialogPointerId = null;
  window.removeEventListener("pointermove", moveFailedRetryDialogDrag);
  window.removeEventListener("pointerup", endFailedRetryDialogDrag);
  window.removeEventListener("pointercancel", endFailedRetryDialogDrag);
}

onUnmounted(() => {
  window.removeEventListener("pointermove", moveFailedRetryDialogDrag);
  window.removeEventListener("pointerup", endFailedRetryDialogDrag);
  window.removeEventListener("pointercancel", endFailedRetryDialogDrag);
});

defineExpose({
  open: openFailedRetryDialog,
  close: closeFailedRetryDialog
});
</script>

<template>
  <div
      v-if="showFailedRetryDialog"
      class="confirm-backdrop"
      @click="closeFailedRetryDialog"
  >
    <div
        ref="failedRetryDialogRef"
        class="confirm-panel failed-retry-dialog"
        :style="failedRetryDialogPosition ? {
          position: 'fixed',
          left: `${failedRetryDialogPosition.x}px`,
          top: `${failedRetryDialogPosition.y}px`,
          margin: '0'
        } : undefined"
        @click.stop
    >
      <div
          class="failed-retry-dialog-head"
          @pointerdown="startFailedRetryDialogDrag"
          @pointermove="moveFailedRetryDialogDrag"
          @pointerup="endFailedRetryDialogDrag"
          @pointercancel="endFailedRetryDialogDrag"
      >
        <p class="task-title failed-retry-dialog-title">
          <img :src="failedRetryDialogMeta.logo" :alt="failedRetryDialogMeta.logoAlt" class="failed-retry-dialog-logo" />
          <span>{{ failedRetryDialogMeta.label }}</span>
        </p>
        <button
            type="button"
            class="failed-retry-dialog-close"
            title="关闭"
            aria-label="关闭"
            @click="closeFailedRetryDialog"
        >
          ×
        </button>
      </div>
      <template v-if="failedRetryDialogPlatform === 'bilibili'">
        <section class="failed-retry-dialog-section">
          <h4 class="failed-retry-dialog-section-title">错误类型</h4>
          <div class="failed-retry-option-scrollbox">
            <div class="failed-retry-option-list">
              <label
                  v-for="option in biliFailedRetryErrorTypeOptions"
                  :key="option.value"
                  class="failed-retry-option-card failed-retry-option-card-checkbox"
              >
                <input
                    :checked="draftFailedRetryErrorTypes.includes(option.value)"
                    type="checkbox"
                    @change="toggleDraftFailedRetryErrorType(option.value)"
                />
                <span class="failed-retry-option-copy">
                  <strong>{{ option.label }}</strong>
                  <small>{{ option.description }}</small>
                </span>
              </label>
            </div>
          </div>
        </section>

        <section class="failed-retry-dialog-section">
          <h4 class="failed-retry-dialog-section-title">重试次数</h4>
          <div class="failed-retry-option-list failed-retry-option-list-radio">
            <label
                v-for="option in biliFailedRetryCountOptions"
                :key="option.value"
                class="failed-retry-option-card failed-retry-option-card-radio"
                :class="{ active: draftFailedRetryCount === option.value }"
            >
              <input
                  :checked="draftFailedRetryCount === option.value"
                  type="radio"
                  name="bili-failed-retry-count"
                  @change="updateDraftFailedRetryCount(option.value)"
              />
              <span class="failed-retry-option-copy">
                <strong>{{ option.label }}</strong>
              </span>
            </label>
          </div>
        </section>
      </template>

      <template v-else>
        <section class="failed-retry-dialog-section">
          <h4 class="failed-retry-dialog-section-title">错误类型</h4>
          <div class="failed-retry-option-list">
            <label
                v-for="option in youtubeFailedRetryErrorTypeOptions"
                :key="option.value"
                class="failed-retry-option-card failed-retry-option-card-checkbox"
            >
              <input
                  :checked="draftFailedRetryErrorTypes.includes(option.value)"
                  type="checkbox"
                  @change="toggleDraftFailedRetryErrorType(option.value)"
              />
              <span class="failed-retry-option-copy">
                <strong>{{ option.label }}</strong>
                <small>{{ option.description }}</small>
              </span>
            </label>
          </div>
        </section>

        <section class="failed-retry-dialog-section">
          <h4 class="failed-retry-dialog-section-title">重试次数</h4>
          <div class="failed-retry-option-list failed-retry-option-list-radio">
            <label
                v-for="option in biliFailedRetryCountOptions"
                :key="option.value"
                class="failed-retry-option-card failed-retry-option-card-radio"
                :class="{ active: draftFailedRetryCount === option.value }"
            >
              <input
                  :checked="draftFailedRetryCount === option.value"
                  type="radio"
                  name="youtube-failed-retry-count"
                  @change="updateDraftFailedRetryCount(option.value)"
              />
              <span class="failed-retry-option-copy">
                <strong>{{ option.label }}</strong>
              </span>
            </label>
          </div>
        </section>
      </template>

      <p v-if="!draftFailedRetryErrorTypes.length" class="content-tip" style="color: #dc2626; margin: 0;">请至少选择一项错误类型</p>

      <div class="inline-actions">
        <button type="button" class="ghost-btn" @click="closeFailedRetryDialog">取消</button>
        <button type="button" class="primary-btn" :disabled="!draftFailedRetryErrorTypes.length" @click="confirmFailedRetryDialog">确定</button>
      </div>
    </div>
  </div>

</template>

