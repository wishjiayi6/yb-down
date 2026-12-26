<script setup lang="ts">
import type { ProgressSection } from "../../downloader/types";

defineProps<{
  visible: boolean;
  x: number;
  y: number;
  section: ProgressSection;
  showPlayVideo: boolean;
  showPauseCurrentTask: boolean;
  showResumeCurrentTask: boolean;
  onCancel: () => void;
  onCancelAll: () => void;
  onPauseCurrentTask: () => void;
  onResumeCurrentTask: () => void;
  onDelete: () => void;
  onDeleteAll: () => void;
  onPlayVideo: () => void;
  onOpenOutputDir: () => void;
}>();
</script>

<template>
  <div
    v-if="visible"
    class="context-menu task-context-menu"
    :style="{ left: `${x}px`, top: `${y}px` }"
    @click.stop
  >
    <template v-if="section === 'parsing'">
      <button type="button" class="context-menu-item context-menu-cancel danger" @click="onCancel">
        <span class="context-menu-icon" aria-hidden="true">
          <svg viewBox="0 0 20 20" fill="none">
            <circle cx="10" cy="10" r="7.5" fill="currentColor" fill-opacity="0.14" stroke="currentColor" stroke-width="1.6" />
            <path d="M7.5 7.5l5 5m0-5l-5 5" stroke="currentColor" stroke-width="1.7" stroke-linecap="round" />
          </svg>
        </span>
        <span class="context-menu-label">取消当前解析</span>
      </button>
      <button type="button" class="context-menu-item context-menu-cancel-all danger" @click="onCancelAll">
        <span class="context-menu-icon" aria-hidden="true">
          <svg viewBox="0 0 20 20" fill="none">
            <circle cx="10" cy="10" r="7.5" fill="currentColor" fill-opacity="0.14" stroke="currentColor" stroke-width="1.6" />
            <path d="M6.8 6.8l6.4 6.4" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" />
          </svg>
        </span>
        <span class="context-menu-label">取消全部解析</span>
      </button>
    </template>
    <template v-else-if="section === 'downloading'">
      <button
        v-if="showPauseCurrentTask"
        type="button"
        class="context-menu-item context-menu-pause"
        @click="onPauseCurrentTask"
      >
        <span class="context-menu-icon" aria-hidden="true">
          <svg viewBox="0 0 20 20" fill="none">
            <rect x="4.5" y="4" width="4" height="12" rx="1.6" fill="currentColor" />
            <rect x="11.5" y="4" width="4" height="12" rx="1.6" fill="currentColor" />
          </svg>
        </span>
        <span class="context-menu-label">暂停当前任务</span>
      </button>
      <button
        v-if="showResumeCurrentTask"
        type="button"
        class="context-menu-item context-menu-play"
        @click="onResumeCurrentTask"
      >
        <span class="context-menu-icon" aria-hidden="true">
          <svg viewBox="0 0 20 20" fill="none">
            <path
              d="M6.5 4.8c0-.9.98-1.45 1.75-.98l7.6 4.7a1.15 1.15 0 0 1 0 1.96l-7.6 4.7A1.15 1.15 0 0 1 6.5 14.2V4.8Z"
              fill="currentColor"
            />
          </svg>
        </span>
        <span class="context-menu-label">继续当前任务</span>
      </button>
      <button type="button" class="context-menu-item context-menu-open" @click="onOpenOutputDir">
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
        <span class="context-menu-label">打开当前位置</span>
      </button>
      <div class="context-menu-divider" role="separator" />
      <button type="button" class="context-menu-item context-menu-cancel danger" @click="onCancel">
        <span class="context-menu-icon" aria-hidden="true">
          <svg viewBox="0 0 20 20" fill="none">
            <circle cx="10" cy="10" r="7.5" fill="currentColor" fill-opacity="0.14" stroke="currentColor" stroke-width="1.6" />
            <path d="M7.5 7.5l5 5m0-5l-5 5" stroke="currentColor" stroke-width="1.7" stroke-linecap="round" />
          </svg>
        </span>
        <span class="context-menu-label">取消当前任务</span>
      </button>
      <button type="button" class="context-menu-item context-menu-cancel-all danger" @click="onCancelAll">
        <span class="context-menu-icon" aria-hidden="true">
          <svg viewBox="0 0 20 20" fill="none">
            <circle cx="10" cy="10" r="7.5" fill="currentColor" fill-opacity="0.14" stroke="currentColor" stroke-width="1.6" />
            <path d="M6.8 6.8l6.4 6.4" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" />
          </svg>
        </span>
        <span class="context-menu-label">取消全部任务</span>
      </button>
    </template>
    <template v-else-if="section === 'completed'">
      <button v-if="showPlayVideo" type="button" class="context-menu-item context-menu-play" @click="onPlayVideo">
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
      <button type="button" class="context-menu-item context-menu-open" @click="onOpenOutputDir">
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
        <span class="context-menu-label">打开下载目录</span>
      </button>
      <div class="context-menu-divider" role="separator" />
      <button type="button" class="context-menu-item context-menu-delete danger" @click="onDelete">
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
      <button type="button" class="context-menu-item context-menu-delete-all danger" @click="onDeleteAll">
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
        <span class="context-menu-label">删除全部记录</span>
      </button>
    </template>
    <template v-else-if="section === 'failed'">
      <button type="button" class="context-menu-item context-menu-open" @click="onOpenOutputDir">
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
        <span class="context-menu-label">打开下载目录</span>
      </button>
      <div class="context-menu-divider" role="separator" />
      <button type="button" class="context-menu-item context-menu-delete danger" @click="onDelete">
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
    </template>
  </div>
</template>
