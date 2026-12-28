<script setup lang="ts">
import { useProgressPageContext } from "../context/progressPageContext";
import type { DownloadTask } from "../../downloader/types";

export interface DeleteProgressState {
  deleted: number;
  processed: number;
  total: number;
}

export interface HistoryContextMenuState {
  visible: boolean;
  x: number;
  y: number;
  task: DownloadTask | null;
}

defineProps<{
  showDeleteAllDownloadingDialog: boolean;
  deleteDownloadingSubmitting: boolean;
  deleteDownloadingProgress: DeleteProgressState | null;
  showClearCompletedDialog: boolean;
  clearCompletedSubmitting: boolean;
  clearCompletedProgress: DeleteProgressState | null;
  showDeleteFilesDialog: boolean;
  deleteDialogTitleEmoji: string;
  deleteDialogTitle: string;
  deleteDialogDescription: string;
  deleteFilesSubmitting: boolean;
  deleteFilesProgress: DeleteProgressState | null;
  deleteFilesFeedback: string;
  showHistoryCleanupDialog: boolean;
  historyCleanupTitleEmoji: string;
  historyCleanupDescription: string;
  historyCleanupFeedback: string;
  historyCleanupSubmitting: boolean;
  historyContextMenu: HistoryContextMenuState;
}>();

const emit = defineEmits<{
  (e: "close-delete-all-downloading"): void;
  (e: "confirm-delete-all-downloading"): void;
  (e: "close-clear-completed"): void;
  (e: "confirm-clear-completed"): void;
  (e: "close-delete-files"): void;
  (e: "confirm-delete-files"): void;
  (e: "close-history-cleanup"): void;
  (e: "confirm-history-cleanup"): void;
  (e: "close-history-context-menu"): void;
  (e: "trigger-history-redownload", task: DownloadTask): void;
  (e: "delete-history-record", id: string): void;
}>();

const { onOpenCompletedVideo, onOpenOutputDir } = useProgressPageContext();

function formatDeleteProgressPercent(progress: { processed: number; total: number } | null) {
  if (!progress || progress.total <= 0) return 0;
  return Math.min(100, Math.max(0, Math.round((progress.processed / progress.total) * 100)));
}
</script>

<template>
  <div
      v-if="showDeleteAllDownloadingDialog"
      class="confirm-backdrop"
      @click="emit('close-delete-all-downloading')"
  >
    <div class="confirm-panel" @click.stop>
      <p class="task-title completed-dialog-title">
        <span class="completed-dialog-title-emoji" aria-hidden="true">🗑️</span>
        删除全部下载任务？
      </p>
      <p class="helper-text">确定后会从“正在下载”列表中移除当前全部任务。</p>
      <div v-if="deleteDownloadingSubmitting && deleteDownloadingProgress" class="delete-progress-box">
        <div class="delete-progress-head">
          <span>正在删除视频...</span>
          <strong>已删 {{ deleteDownloadingProgress.deleted }} / 共 {{ deleteDownloadingProgress.total }} 个视频</strong>
        </div>
        <div class="delete-progress-track">
          <div
              class="delete-progress-fill"
              :style="{ width: `${formatDeleteProgressPercent(deleteDownloadingProgress)}%` }"
          ></div>
        </div>
      </div>
      <div class="inline-actions">
        <button type="button" class="ghost-btn" :disabled="deleteDownloadingSubmitting" @click="emit('close-delete-all-downloading')">取消</button>
        <button type="button" class="primary-btn danger-btn" :disabled="deleteDownloadingSubmitting" @click="emit('confirm-delete-all-downloading')">{{ deleteDownloadingSubmitting ? "删除中..." : "确定" }}</button>
      </div>
    </div>
  </div>

  <div
      v-if="showClearCompletedDialog"
      class="confirm-backdrop"
      @click="emit('close-clear-completed')"
  >
    <div class="confirm-panel" @click.stop>
      <p class="task-title completed-dialog-title">
        <span class="completed-dialog-title-emoji" aria-hidden="true">🧹</span>
        清空“已完成下载”列表？
      </p>
      <p class="helper-text">确定后会清空“已完成下载”列表记录，不会删除已下载的本地文件。</p>
      <div v-if="clearCompletedSubmitting && clearCompletedProgress" class="delete-progress-box">
        <div class="delete-progress-head">
          <span>正在清空列表...</span>
          <strong>已清 {{ clearCompletedProgress.deleted }} / 共 {{ clearCompletedProgress.total }} 个视频</strong>
        </div>
        <div class="delete-progress-track">
          <div
              class="delete-progress-fill"
              :style="{ width: `${formatDeleteProgressPercent(clearCompletedProgress)}%` }"
          ></div>
        </div>
      </div>
      <div class="inline-actions">
        <button type="button" class="ghost-btn" :disabled="clearCompletedSubmitting" @click="emit('close-clear-completed')">取消</button>
        <button type="button" class="primary-btn danger-btn" :disabled="clearCompletedSubmitting" @click="emit('confirm-clear-completed')">
          {{ clearCompletedSubmitting ? "清空中..." : "确定" }}
        </button>
      </div>
    </div>
  </div>

  <div
      v-if="showDeleteFilesDialog"
      class="confirm-backdrop"
      @click="emit('close-delete-files')"
  >
    <div class="confirm-panel" @click.stop>
      <p class="task-title completed-dialog-title">
        <span class="completed-dialog-title-emoji" aria-hidden="true">{{ deleteDialogTitleEmoji }}</span>
        {{ deleteDialogTitle }}
      </p>
      <p class="helper-text">{{ deleteDialogDescription }}</p>
      <div v-if="deleteFilesSubmitting && deleteFilesProgress" class="delete-progress-box">
        <div class="delete-progress-head">
          <span>正在删除视频...</span>
          <strong>已删 {{ deleteFilesProgress.deleted }} / 共 {{ deleteFilesProgress.total }} 个视频</strong>
        </div>
        <div class="delete-progress-track">
          <div
              class="delete-progress-fill"
              :style="{ width: `${formatDeleteProgressPercent(deleteFilesProgress)}%` }"
          ></div>
        </div>
      </div>
      <p v-if="deleteFilesFeedback" class="helper-text delete-feedback">{{ deleteFilesFeedback }}</p>
      <div class="inline-actions">
        <button type="button" class="ghost-btn" :disabled="deleteFilesSubmitting" @click="emit('close-delete-files')">取消</button>
        <button type="button" class="primary-btn danger-btn" :disabled="deleteFilesSubmitting" @click="emit('confirm-delete-files')">
          {{ deleteFilesSubmitting ? "删除中..." : "确定" }}
        </button>
      </div>
    </div>
  </div>

  <div
      v-if="showHistoryCleanupDialog"
      class="confirm-backdrop"
      @click="emit('close-history-cleanup')"
  >
    <div class="confirm-panel" @click.stop>
      <p class="task-title completed-dialog-title">
        <span class="completed-dialog-title-emoji" aria-hidden="true">{{ historyCleanupTitleEmoji }}</span>
        执行历史清理
      </p>
      <p class="helper-text">{{ historyCleanupDescription }}</p>
      <p v-if="historyCleanupFeedback" class="helper-text delete-feedback">{{ historyCleanupFeedback }}</p>
      <div class="inline-actions">
        <button type="button" class="ghost-btn" :disabled="historyCleanupSubmitting" @click="emit('close-history-cleanup')">取消</button>
        <button type="button" class="primary-btn danger-btn" :disabled="historyCleanupSubmitting" @click="emit('confirm-history-cleanup')">
          {{ historyCleanupSubmitting ? "清理中..." : "确定" }}
        </button>
      </div>
    </div>
  </div>

  <div
      v-if="historyContextMenu.visible && historyContextMenu.task"
      class="context-menu task-context-menu"
      :style="{ left: `${historyContextMenu.x}px`, top: `${historyContextMenu.y}px` }"
      @click.stop
  >
    <button
        v-if="historyContextMenu.task.status === 'finished'"
        type="button"
        class="context-menu-item context-menu-play"
        @click="onOpenCompletedVideo(historyContextMenu.task); emit('close-history-context-menu')"
    >
      <span class="context-menu-icon" aria-hidden="true">
        <svg viewBox="0 0 20 20" fill="none">
          <path
              d="M6.5 4.8c0-.9.98-1.45 1.75-.98l7.6 4.7a1.15 1.15 0 0 1 0 1.96l-7.6 4.7A1.15 1.15 0 0 1 6.5 14.2V4.8Z"
              fill="currentColor"
          />
        </svg>
      </span>
      <span class="context-menu-label">播放当前视频</span>
    </button>
    <button
        type="button"
        class="context-menu-item context-menu-redownload"
        @click="emit('trigger-history-redownload', historyContextMenu.task)"
    >
      <span class="context-menu-icon" aria-hidden="true">
        <svg viewBox="0 0 20 20" fill="none">
          <path d="M10 3.6v8.2" stroke="currentColor" stroke-width="1.65" stroke-linecap="round" />
          <path d="M6.8 8.8L10 12l3.2-3.2" stroke="currentColor" stroke-width="1.65" stroke-linecap="round" stroke-linejoin="round" />
          <path
              d="M4.2 12.8v1.9a1.5 1.5 0 0 0 1.5 1.5h8.6a1.5 1.5 0 0 0 1.5-1.5v-1.9"
              fill="currentColor"
              fill-opacity="0.14"
              stroke="currentColor"
              stroke-width="1.55"
              stroke-linecap="round"
              stroke-linejoin="round"
          />
        </svg>
      </span>
      <span class="context-menu-label">重新下载视频</span>
    </button>
    <button
        type="button"
        class="context-menu-item context-menu-open"
        @click="onOpenOutputDir(historyContextMenu.task.outputDir); emit('close-history-context-menu')"
    >
      <span class="context-menu-icon" aria-hidden="true">
        <svg viewBox="0 0 20 20" fill="none">
          <path
              d="M2.8 5.8A1.8 1.8 0 0 1 4.6 4h3.2c.54 0 1.05.24 1.39.66l.72.9c.23.28.57.44.93.44h4.56a1.8 1.8 0 0 1 1.8 1.8v6.4a1.8 1.8 0 0 1-1.8 1.8H4.6a1.8 1.8 0 0 1-1.8-1.8V5.8Z"
              fill="currentColor"
              fill-opacity="0.16"
              stroke="currentColor"
              stroke-width="1.55"
              stroke-linejoin="round"
          />
        </svg>
      </span>
      <span class="context-menu-label">打开下载位置</span>
    </button>
    <div class="context-menu-divider" role="separator" />
    <button
        type="button"
        class="context-menu-item context-menu-delete danger"
        @click="emit('delete-history-record', historyContextMenu.task.id); emit('close-history-context-menu')"
    >
      <span class="context-menu-icon" aria-hidden="true">
        <svg viewBox="0 0 20 20" fill="none">
          <path d="M4.2 6h11.6" stroke="currentColor" stroke-width="1.55" stroke-linecap="round" />
          <path d="M7.6 6V4.6a1.1 1.1 0 0 1 1.1-1.1h2.6a1.1 1.1 0 0 1 1.1 1.1V6" stroke="currentColor" stroke-width="1.55" stroke-linecap="round" />
          <path
              d="M5.6 6l.7 9.2a1.6 1.6 0 0 0 1.6 1.5h4.2a1.6 1.6 0 0 0 1.6-1.5L14.4 6"
              fill="currentColor"
              fill-opacity="0.14"
              stroke="currentColor"
              stroke-width="1.55"
              stroke-linejoin="round"
          />
          <path d="M8.5 9.3v4.4m3-4.4v4.4" stroke="currentColor" stroke-width="1.45" stroke-linecap="round" />
        </svg>
      </span>
      <span class="context-menu-label">删除当前记录</span>
    </button>
  </div>
</template>
