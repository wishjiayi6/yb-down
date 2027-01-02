<script setup lang="ts">
import EmptyState from "../../../shared/components/EmptyState.vue";
import type { ParseTaskItem } from "../../downloader/types";

defineProps<{
  parseTasks: ParseTaskItem[];
  parseHeaderMessage: string;
  parseTaskPlatformLogo: (url: string) => { src: string; alt: string } | null;
  parseProgressPercent: (task: ParseTaskItem) => number;
  onParseTaskContextMenu: (event: MouseEvent, sessionId: string) => void;
  onRequestCancelTask: (task: ParseTaskItem) => void;
  onNavigateToSearch?: () => void;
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
  <EmptyState
    v-else
    tone="blue"
    icon="parse"
    title="暂无解析任务"
    description="在解析页粘贴链接后，将在此展示解析进度"
  />
</template>
