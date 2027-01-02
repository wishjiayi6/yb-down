<script setup lang="ts">
import type { ParseTaskItem } from "../../downloader/types";

defineProps<{
  parseTasks: ParseTaskItem[];
  parseHeaderMessage: string;
  parseTaskPlatformLogo: (url: string) => { src: string; alt: string } | null;
  parseProgressPercent: (task: ParseTaskItem) => number;
  onParseTaskContextMenu: (event: MouseEvent, sessionId: string) => void;
  onRequestCancelTask: (task: ParseTaskItem) => void;
}>();
</script>

<template>
  <div v-if="parseTasks.length" class="parse-task-stack">
    <div class="parse-progress-head">
      <span class="loading-spinner" aria-hidden="true"></span>
      <span>{{ parseHeaderMessage }}</span>
    </div>

    <div class="parse-task-list">
      <article
        v-for="task in parseTasks"
        :key="task.sessionId"
        class="parse-task-card"
        @contextmenu="onParseTaskContextMenu($event, task.sessionId)"
      >
        <div class="parse-task-row">
          <div class="parse-task-url-wrap">
            <img
              v-if="parseTaskPlatformLogo(task.url)"
              :src="parseTaskPlatformLogo(task.url)?.src"
              :alt="parseTaskPlatformLogo(task.url)?.alt"
              class="parse-task-platform-logo"
            />
            <span class="parse-task-url">{{ task.url }}</span>
          </div>
          <div class="parse-task-actions">
            <span class="parse-task-percent">{{ parseProgressPercent(task) }}%</span>
            <button
              type="button"
              class="parse-task-close"
              title="取消解析"
              @click.stop="onRequestCancelTask(task)"
            >
              ×
            </button>
          </div>
        </div>
        <div class="parse-task-bar">
          <div class="parse-task-fill" :style="{ width: `${parseProgressPercent(task)}%` }"></div>
        </div>
        <p class="helper-text parse-task-message">{{ task.message || "正在解析链接" }}</p>
      </article>
    </div>
  </div>
  <div v-else class="progress-empty-state progress-empty-card">
    <div class="progress-empty-halo tone-info">
      <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.7" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
        <circle cx="11" cy="11" r="7.5" />
        <path d="m20 20-3.8-3.8" />
      </svg>
    </div>
    <p class="progress-empty-title">当前没有正在解析的任务</p>
    <p class="progress-empty-desc">在解析页粘贴视频或合集链接后，解析进度将实时显示在这里</p>
  </div>
</template>
