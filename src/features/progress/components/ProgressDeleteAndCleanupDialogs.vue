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
      <span class="context-menu-label">播放当前视频</span>
    </button>
    <button
        type="button"
        class="context-menu-item"
        @click="emit('trigger-history-redownload', historyContextMenu.task)"
    >
      <span class="context-menu-label">重新下载</span>
    </button>
    <button
        type="button"
        class="context-menu-item context-menu-folder"
        @click="onOpenOutputDir(historyContextMenu.task.outputDir); emit('close-history-context-menu')"
    >
      <span class="context-menu-label">打开下载位置</span>
    </button>
    <button
        type="button"
        class="context-menu-item context-menu-delete danger"
        @click="emit('delete-history-record', historyContextMenu.task.id); emit('close-history-context-menu')"
    >
      <span class="context-menu-label">删除当前记录</span>
    </button>
  </div>
</template>
