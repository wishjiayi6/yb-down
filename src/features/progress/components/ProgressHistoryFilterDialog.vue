<script setup lang="ts">
import { nextTick, onUnmounted, ref } from "vue";
import CenteredSelect from "../../download/components/CenteredSelect.vue";
import {
  historyGroupOptions,
  historyPlatformOptions,
  historySortOptions,
  historyStatusOptions
} from "../constants/progressPageOptions";

defineProps<{
  visible: boolean;
  activeCount: number;
  dateFilter: string;
  statusFilter: string;
  platformFilter: string;
  groupBy: string;
  sortBy: string;
}>();

const emit = defineEmits<{
  (e: "close"): void;
  (e: "reset"): void;
  (e: "update:dateFilter", value: string): void;
  (e: "update:statusFilter", value: string): void;
  (e: "update:platformFilter", value: string): void;
  (e: "update:groupBy", value: string): void;
  (e: "update:sortBy", value: string): void;
}>();

const dialogRef = ref<HTMLElement | null>(null);
const dateInputRef = ref<HTMLInputElement | null>(null);
const dialogPosition = ref<{ x: number; y: number } | null>(null);
let dragPointerId: number | null = null;
let dragOffsetX = 0;
let dragOffsetY = 0;

function ensureInitialPosition() {
  if (!dialogPosition.value) {
    const dialogWidth = Math.min(560, Math.max(320, window.innerWidth - 32));
    const dialogHeight = Math.min(480, Math.max(320, window.innerHeight - 32));
    dialogPosition.value = {
      x: Math.max(16, Math.round((window.innerWidth - dialogWidth) / 2)),
      y: Math.max(16, Math.round((window.innerHeight - dialogHeight) / 2))
    };
  }
}

async function openDatePicker() {
  await nextTick();
  const input = dateInputRef.value;
  if (!input) return;
  if ("showPicker" in input && typeof input.showPicker === "function") {
    input.showPicker();
    return;
  }
  input.click();
}

function handleDateInput(event: Event) {
  emit("update:dateFilter", (event.target as HTMLInputElement | null)?.value ?? "");
}

function startDrag(event: PointerEvent) {
  if ((event.target as HTMLElement | null)?.closest("button, input, select, textarea, a")) {
    return;
  }
  const dialog = dialogRef.value;
  if (!dialog) return;

  const rect = dialog.getBoundingClientRect();
  dragPointerId = event.pointerId;
  dragOffsetX = event.clientX - rect.left;
  dragOffsetY = event.clientY - rect.top;
  window.addEventListener("pointermove", moveDrag);
  window.addEventListener("pointerup", endDrag);
  window.addEventListener("pointercancel", endDrag);
}

function moveDrag(event: PointerEvent) {
  if (dragPointerId !== event.pointerId) return;
  const dialog = dialogRef.value;
  if (!dialog) return;

  const maxX = Math.max(16, window.innerWidth - dialog.offsetWidth - 16);
  const maxY = Math.max(16, window.innerHeight - dialog.offsetHeight - 16);
  dialogPosition.value = {
    x: Math.min(maxX, Math.max(16, Math.round(event.clientX - dragOffsetX))),
    y: Math.min(maxY, Math.max(16, Math.round(event.clientY - dragOffsetY)))
  };
}

function endDrag(event: PointerEvent) {
  if (dragPointerId !== event.pointerId) return;
  dragPointerId = null;
  window.removeEventListener("pointermove", moveDrag);
  window.removeEventListener("pointerup", endDrag);
  window.removeEventListener("pointercancel", endDrag);
}

onUnmounted(() => {
  window.removeEventListener("pointermove", moveDrag);
  window.removeEventListener("pointerup", endDrag);
  window.removeEventListener("pointercancel", endDrag);
});

defineExpose({
  ensureInitialPosition
});
</script>

<template>
  <div
      v-if="visible"
      class="confirm-backdrop"
      @click="emit('close')"
  >
    <div
        ref="dialogRef"
        class="confirm-panel history-filter-dialog"
        :style="dialogPosition ? {
          position: 'fixed',
          left: `${dialogPosition.x}px`,
          top: `${dialogPosition.y}px`,
          margin: '0'
        } : undefined"
        @click.stop
    >
      <div
          class="history-filter-dialog-head"
          @pointerdown="startDrag"
          @pointermove="moveDrag"
          @pointerup="endDrag"
          @pointercancel="endDrag"
      >
        <div class="history-filter-dialog-heading">
          <div class="history-filter-dialog-title-row">
            <p class="task-title history-filter-dialog-title">
              <span class="history-filter-dialog-title-emoji" aria-hidden="true">🎛️</span>
              <span>条件筛选</span>
            </p>
            <span v-if="activeCount > 0" class="history-filter-active-badge">
              已启用 {{ activeCount }} 项
            </span>
          </div>
          <p class="helper-text history-filter-dialog-subtitle">调整日期、状态、来源、分组与排序方式。</p>
        </div>
        <button
            type="button"
            class="history-filter-dialog-close"
            title="关闭"
            aria-label="关闭"
            @click="emit('close')"
        >
          ×
        </button>
      </div>

      <section class="history-filter-dialog-section">
        <h4 class="history-filter-section-title">时间</h4>
        <div class="history-filter-dialog-grid history-filter-dialog-grid-date">
          <div class="history-date-filter-trigger-wrap">
            <button type="button" class="history-date-filter-btn" title="选择日期" aria-label="选择日期" @click="openDatePicker">
              <svg viewBox="0 0 24 24" aria-hidden="true">
                <path d="M7 3v3M17 3v3M4 9h16" />
                <rect x="4" y="5" width="16" height="15" rx="3" ry="3" />
              </svg>
              <span>日期</span>
            </button>
            <input
                ref="dateInputRef"
                :value="dateFilter"
                class="history-date-filter-input"
                type="date"
                tabindex="-1"
                aria-hidden="true"
                @input="handleDateInput"
            />
          </div>
          <div class="history-date-filter-display-wrap">
            <input
                type="text"
                class="history-date-filter-display"
                :value="dateFilter"
                placeholder="未选择日期"
                readonly
                @click="openDatePicker"
            />
            <button
                v-if="dateFilter"
                type="button"
                class="history-date-filter-clear"
                title="清除日期筛选"
                aria-label="清除日期筛选"
                @click="emit('update:dateFilter', '')"
            >
              ×
            </button>
          </div>
        </div>
      </section>

      <section class="history-filter-dialog-section">
        <h4 class="history-filter-section-title">分类与排序</h4>
        <div class="history-filter-dialog-grid">
          <div class="history-filter-field">
            <span>状态</span>
            <CenteredSelect
                :model-value="statusFilter"
                :options="historyStatusOptions"
                menu-placement="down"
                value-align="center"
                @update:model-value="emit('update:statusFilter', String($event))"
            />
          </div>

          <div class="history-filter-field">
            <span>来源</span>
            <CenteredSelect
                :model-value="platformFilter"
                :options="historyPlatformOptions"
                menu-placement="down"
                value-align="center"
                @update:model-value="emit('update:platformFilter', String($event))"
            />
          </div>

          <div class="history-filter-field">
            <span>分组</span>
            <CenteredSelect
                :model-value="groupBy"
                :options="historyGroupOptions"
                menu-placement="down"
                value-align="center"
                @update:model-value="emit('update:groupBy', String($event))"
            />
          </div>

          <div class="history-filter-field">
            <span>排序</span>
            <CenteredSelect
                :model-value="sortBy"
                :options="historySortOptions"
                menu-placement="down"
                value-align="center"
                @update:model-value="emit('update:sortBy', String($event))"
            />
          </div>
        </div>
      </section>

      <footer class="history-filter-dialog-foot">
        <button
            type="button"
            class="ghost-btn history-filter-reset-btn"
            :disabled="activeCount === 0"
            @click="emit('reset')"
        >
          重置筛选
        </button>
        <button
            type="button"
            class="primary-btn history-filter-apply-btn"
            @click="emit('close')"
        >
          应用
        </button>
      </footer>
    </div>
  </div>
</template>
