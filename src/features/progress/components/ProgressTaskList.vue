<script setup lang="ts">
import { computed, onBeforeUnmount, onMounted, ref, watch } from "vue";
import type { DownloadStatus, DownloadTask, ProgressSection } from "../../downloader/types";
import { formatElapsedDuration, resolveFailedAccessBadge } from "../../downloader/utils/formatters";
import {
  groupTasksByCollection,
  sharedCollectionStopwatch,
  type CollectionGroupDisplayRow
} from "../utils/collectionGrouping";

const props = defineProps<{
  progressSection: ProgressSection;
  visibleTasks: DownloadTask[];
  allTasks?: DownloadTask[];
  renderedVisibleTasks: DownloadTask[];
  remainingVisibleTaskCount: number;
  selectedTaskId: string | null;
  normalizeThumbnailUrl: (value?: string) => string;
  formatBytes: (value?: number) => string;
  formatDuration: (value?: number) => string;
  formatTime: (value?: string) => string;
  statusLabel: (status: DownloadStatus) => string;
  progressText: (task: DownloadTask) => string;
  isTaskParsing: (task: DownloadTask) => boolean;
  historyTaskPlatformLogo: (task: DownloadTask) => { src: string; alt: string } | null;
  historyTaskPlatformLabel: (task: DownloadTask) => string;
  taskDownloadElapsedSeconds: (task: DownloadTask) => number | undefined;
  taskDisplayedElapsedText: (task: DownloadTask) => string;
  taskMaxSpeedText: (task: DownloadTask) => string;
  taskEtaText: (task: DownloadTask) => string;
  downloadingTaskStatusText: (task: DownloadTask) => string | null;
  taskAverageSpeedText: (task: DownloadTask) => string;
  formatDownloadedBytes: (task: DownloadTask) => string;
  normalizeSpeedUnitText: (speed?: string) => string;
  taskCompletedAverageSpeedText: (task: DownloadTask) => string;
  onSelectTask: (id: string) => void;
  onOpenCompletedVideo: (task: DownloadTask) => void;
  onTaskContextMenu: (event: MouseEvent, id: string) => void;
  onTogglePauseResume: (task: DownloadTask) => void;
  onOpenOutputDir: (dir: string) => void;
  onCancelTask: (id: string) => void;
  onDeleteTaskRecord: (id: string) => void;
  onDeleteHistoryTaskRecord: (id: string) => void;
  onDeleteTaskFilesAndRecord: (id: string) => void;
  onDeleteHistoryTaskFilesAndRecord: (id: string) => void;
  onLoadMoreVisibleTasks: () => void;
}>();

const activeCollectionGroupId = ref<string | null>(null);
const liveTickMs = ref(Date.now());
let liveTickTimer: number | null = null;

const collectionContextMenu = ref<{
  visible: boolean;
  x: number;
  y: number;
  group: CollectionGroupDisplayRow | null;
}>({
  visible: false,
  x: 0,
  y: 0,
  group: null
});

function closeCollectionContextMenu() {
  if (!collectionContextMenu.value.visible) return;
  collectionContextMenu.value = {
    visible: false,
    x: 0,
    y: 0,
    group: null
  };
}

function openCollectionContextMenu(event: MouseEvent, group: CollectionGroupDisplayRow) {
  const menuWidth = 176;
  const menuHeight = 230;
  const x = Math.max(8, Math.min(event.clientX, window.innerWidth - menuWidth - 8));
  const y = Math.max(8, Math.min(event.clientY, window.innerHeight - menuHeight - 8));
  collectionContextMenu.value = {
    visible: true,
    x,
    y,
    group
  };
}

function handleGlobalMenuDismiss(event: Event) {
  if (event instanceof KeyboardEvent && event.key !== "Escape") return;
  closeCollectionContextMenu();
}

onMounted(() => {
  window.addEventListener("click", handleGlobalMenuDismiss);
  window.addEventListener("keydown", handleGlobalMenuDismiss);
});

function syncLiveTickTimer() {
  const needsTick = props.progressSection === "downloading"
    && props.visibleTasks.some((item) => Boolean(item.collectionGroupId) && item.status === "running");
  if (needsTick && liveTickTimer === null) {
    liveTickMs.value = Date.now();
    // 250ms 采样一次，避免 1000ms setInterval 因事件循环轻微抖动跨过整秒边界导致画面跳 2 秒
    liveTickTimer = window.setInterval(() => {
      liveTickMs.value = Date.now();
    }, 250);
  } else if (!needsTick && liveTickTimer !== null) {
    window.clearInterval(liveTickTimer);
    liveTickTimer = null;
  }
}

watch(
  () => [props.progressSection, props.visibleTasks.map((t) => `${t.id}:${t.status}`).join(",")],
  () => {
    syncLiveTickTimer();
  },
  { immediate: true }
);

watch(
  () => props.progressSection,
  () => {
    activeCollectionGroupId.value = null;
    closeCollectionContextMenu();
  }
);

onBeforeUnmount(() => {
  window.removeEventListener("click", handleGlobalMenuDismiss);
  window.removeEventListener("keydown", handleGlobalMenuDismiss);
  if (liveTickTimer !== null) {
    window.clearInterval(liveTickTimer);
    liveTickTimer = null;
  }
});

// 使用完整 visibleTasks + 跨分组 allTasks + 共享墙钟秒表进行合集聚合，
// 精准处理全部暂停、全部开始、多并发与单视频完成切换
const allDisplayRows = computed(() => {
  const nowMs = Math.max(liveTickMs.value, Date.now());
  return groupTasksByCollection(props.visibleTasks, {
    nowMs,
    getTaskElapsed: props.taskDownloadElapsedSeconds,
    allTasks: props.allTasks,
    stopwatch: sharedCollectionStopwatch
  });
});

const activeCollectionGroup = computed<CollectionGroupDisplayRow | null>(() => {
  if (!activeCollectionGroupId.value) return null;
  for (const row of allDisplayRows.value) {
    if (row.kind === "collection" && row.groupId === activeCollectionGroupId.value) {
      return row;
    }
  }
  return null;
});

watch(activeCollectionGroup, (group) => {
  if (activeCollectionGroupId.value && !group) {
    activeCollectionGroupId.value = null;
  }
});

const sectionReturnLabel = computed(() => {
  if (props.progressSection === "downloading") return "正在下载";
  if (props.progressSection === "completed") return "已完成下载";
  if (props.progressSection === "failed") return "下载失败";
  return "任务列表";
});

function openCollectionDetail(groupId: string) {
  activeCollectionGroupId.value = groupId;
}

function closeCollectionDetail() {
  activeCollectionGroupId.value = null;
}

function collectionCompletedCount(group: CollectionGroupDisplayRow): number {
  if (props.progressSection === "completed") {
    return group.inSectionCount;
  }
  return Math.max(group.finishedCount, Math.max(0, group.totalCount - group.inSectionCount));
}

function collectionStatusBadge(group: CollectionGroupDisplayRow): { status: DownloadStatus; label: string } {
  if (props.progressSection === "completed") {
    return { status: "finished", label: `已完成 ${group.inSectionCount}/${group.totalCount}` };
  }
  if (props.progressSection === "failed") {
    return { status: "failed", label: `失败 ${group.inSectionCount}/${group.totalCount}` };
  }
  const doneCount = collectionCompletedCount(group);
  if (group.runningCount > 0) {
    return { status: "running", label: `下载中 ${doneCount}/${group.totalCount}` };
  }
  if (group.pausedCount > 0) {
    return { status: "paused", label: `已暂停 ${doneCount}/${group.totalCount}` };
  }
  if (group.idleCount > 0) {
    return { status: "idle", label: `等待中 ${doneCount}/${group.totalCount}` };
  }
  return { status: "finished", label: `已完成 ${doneCount}/${group.totalCount}` };
}

function collectionSummaryText(group: CollectionGroupDisplayRow): string {
  if (props.progressSection === "completed") {
    return `合集已完成 ${group.inSectionCount} 个视频（共 ${group.totalCount} 集） · 点击查看明细`;
  }
  if (props.progressSection === "failed") {
    return `合集含 ${group.inSectionCount} 个失败视频 · 点击进入单独重试`;
  }
  const parts: string[] = [];
  if (group.runningCount > 0) parts.push(`${group.runningCount} 进行中`);
  if (group.idleCount > 0) parts.push(`${group.idleCount} 排队`);
  if (group.pausedCount > 0) parts.push(`${group.pausedCount} 已暂停`);
  return `${group.aggregateProgress.toFixed(1)}% · ${parts.join(" · ") || `共 ${group.inSectionCount} 个视频`}`;
}

function collectionTotalDurationSeconds(group: CollectionGroupDisplayRow): number | undefined {
  let sum = 0;
  let hasAny = false;
  for (const item of group.tasks) {
    if (typeof item.duration === "number" && Number.isFinite(item.duration) && item.duration > 0) {
      sum += item.duration;
      hasAny = true;
    }
  }
  return hasAny ? sum : undefined;
}

function collectionLatestFinishedAt(group: CollectionGroupDisplayRow): string | undefined {
  let latestValue: string | undefined;
  let latestMs = -1;
  for (const item of group.tasks) {
    const raw = item.finishedAt?.trim();
    if (!raw) continue;
    const parsed = Date.parse(raw.includes("T") ? raw : raw.replace(" ", "T"));
    if (Number.isFinite(parsed)) {
      if (parsed > latestMs) {
        latestMs = parsed;
        latestValue = raw;
      }
    } else if (!latestValue) {
      latestValue = raw;
    }
  }
  return latestValue;
}

function handleToggleCollectionPauseResume(group: CollectionGroupDisplayRow) {
  const hasActive = group.tasks.some((item) => item.status === "running" || item.status === "idle");
  if (hasActive) {
    for (const item of group.tasks) {
      if (item.status === "running" || item.status === "idle") {
        props.onTogglePauseResume(item);
      }
    }
  } else {
    for (const item of group.tasks) {
      if (item.status === "paused" || item.status === "failed" || item.status === "cancelled") {
        props.onTogglePauseResume(item);
      }
    }
  }
}

function handlePauseCollection(group: CollectionGroupDisplayRow) {
  for (const item of group.tasks) {
    if (item.status === "running" || item.status === "idle") {
      props.onTogglePauseResume(item);
    }
  }
  closeCollectionContextMenu();
}

function handleResumeCollection(group: CollectionGroupDisplayRow) {
  for (const item of group.tasks) {
    if (item.status === "paused" || item.status === "failed" || item.status === "cancelled") {
      props.onTogglePauseResume(item);
    }
  }
  closeCollectionContextMenu();
}

function handleCancelCollection(group: CollectionGroupDisplayRow) {
  for (const item of group.tasks) {
    if (item.status === "running" || item.status === "idle" || item.status === "paused") {
      props.onCancelTask(item.id);
    }
  }
  closeCollectionContextMenu();
}

function handlePlayCollectionVideo(group: CollectionGroupDisplayRow) {
  const firstFinished = group.tasks.find((item) => item.status === "finished");
  if (firstFinished) {
    props.onOpenCompletedVideo(firstFinished);
  }
  closeCollectionContextMenu();
}

function handleDeleteCollectionRecords(group: CollectionGroupDisplayRow) {
  for (const item of group.tasks) {
    if (props.progressSection === "completed") {
      props.onDeleteTaskRecord(item.id);
    } else {
      props.onDeleteHistoryTaskRecord(item.id);
    }
  }
  closeCollectionContextMenu();
}

function handleCancelAllVisibleTasks() {
  for (const item of props.visibleTasks) {
    if (item.status === "running" || item.status === "idle" || item.status === "paused") {
      props.onCancelTask(item.id);
    }
  }
  closeCollectionContextMenu();
}

function handleDeleteAllCompletedRecords() {
  for (const item of props.visibleTasks) {
    props.onDeleteTaskRecord(item.id);
  }
  closeCollectionContextMenu();
}
</script>

<template>
  <!-- 合集详情子视图 -->
  <div v-if="activeCollectionGroup" class="collection-detail-view">
    <header class="collection-detail-header">
      <div class="collection-detail-header-left">
        <button type="button" class="collection-back-btn" @click="closeCollectionDetail">
          <svg viewBox="0 0 24 24" aria-hidden="true">
            <path d="M15 18l-6-6 6-6" />
          </svg>
          <span>返回{{ sectionReturnLabel }}</span>
        </button>
        <div class="collection-detail-title-group">
          <span class="collection-detail-folder-tag">📁 合集</span>
          <strong class="collection-detail-title" :title="activeCollectionGroup.title">
            {{ activeCollectionGroup.title }}
          </strong>
          <span class="collection-detail-count-pill">
            {{ activeCollectionGroup.inSectionCount }} / {{ activeCollectionGroup.totalCount }} 集
          </span>
          <span
            v-if="activeCollectionGroup.totalElapsedSeconds !== undefined"
            class="collection-detail-elapsed-pill"
          >
            ⏱ 合集总耗时 {{ formatElapsedDuration(activeCollectionGroup.totalElapsedSeconds) }}
          </span>
        </div>
      </div>

      <div class="collection-detail-header-actions">
        <button
          v-if="progressSection === 'downloading'"
          type="button"
          class="collection-detail-action-btn"
          @click="handleToggleCollectionPauseResume(activeCollectionGroup)"
        >
          {{ activeCollectionGroup.runningCount > 0 || activeCollectionGroup.idleCount > 0 ? "全部暂停" : "全部继续" }}
        </button>
        <button
          v-if="activeCollectionGroup.outputDir"
          type="button"
          class="collection-detail-action-btn"
          @click="onOpenOutputDir(activeCollectionGroup.outputDir)"
        >
          打开目录
        </button>
      </div>
    </header>

    <div class="task-list">
      <article
        v-for="item in activeCollectionGroup.tasks"
        :key="item.id"
        class="task-list-item"
        :class="{ selected: selectedTaskId === item.id }"
        @click="onSelectTask(item.id)"
        @dblclick="progressSection === 'completed' && item.status === 'finished' && onOpenCompletedVideo(item)"
        @contextmenu="onTaskContextMenu($event, item.id)"
      >
        <div class="task-main">
          <div class="task-main-head">
            <div class="task-main-info">
              <img
                v-if="item.thumbnail"
                :src="normalizeThumbnailUrl(item.thumbnail)"
                :alt="item.title || '视频封面'"
                class="task-thumb"
                loading="lazy"
                decoding="async"
                referrerpolicy="no-referrer"
              />
              <div v-else class="task-thumb task-thumb-placeholder">封面</div>

              <div>
                <p class="task-title">{{ item.title || "等待解析标题" }}</p>
                <div class="task-meta">
                  <div class="task-meta-chips">
                    <span
                      v-if="progressSection === 'completed' && historyTaskPlatformLogo(item)"
                      class="task-chip completed-platform-chip"
                      :title="historyTaskPlatformLabel(item)"
                    >
                      <img
                        :src="historyTaskPlatformLogo(item)!.src"
                        :alt="historyTaskPlatformLogo(item)!.alt"
                        class="completed-platform-logo"
                      />
                    </span>
                    <span class="task-chip chip-size">大小 {{ formatBytes(item.totalBytes) }}</span>
                    <span class="task-chip chip-duration">时长 {{ formatDuration(item.duration) }}</span>
                    <span class="task-chip chip-resolution">分辨率 {{ item.resolution || "-" }}</span>
                    <span class="task-chip chip-container">格式 {{ item.container?.toUpperCase() || "-" }}</span>
                    <span class="task-chip chip-audio">音质 {{ item.audioQuality || "-" }}</span>
                    <span class="task-chip chip-codec">视频编码 {{ item.codec || "-" }}</span>
                    <span class="task-chip chip-audio-codec">音频编码 {{ item.audioCodec || "-" }}</span>
                    <span
                      v-if="(progressSection === 'completed' || progressSection === 'failed') && (taskDownloadElapsedSeconds(item) !== undefined || item.elapsedSeconds !== undefined)"
                      class="task-chip chip-elapsed"
                    >
                      耗时 {{ taskDisplayedElapsedText(item) }}
                    </span>
                    <span
                      v-if="progressSection === 'downloading'"
                      class="task-pill task-time"
                    >
                      耗时 {{ taskDisplayedElapsedText(item) }}
                    </span>
                    <span
                      v-if="progressSection === 'downloading'"
                      class="task-pill task-eta"
                    >
                      剩余 {{ taskEtaText(item) }}
                    </span>
                  </div>
                </div>
              </div>
            </div>
            <span class="badge" :data-status="item.status">{{ statusLabel(item.status) }}</span>
          </div>

          <div class="task-progress-group">
            <div class="progress-track">
              <div class="progress-bar" :style="{ width: `${item.progress}%` }"></div>
            </div>

            <div
              class="task-bottom"
              :class="{
                'task-bottom-completed': progressSection === 'completed' || progressSection === 'failed',
                'task-bottom-failed': progressSection === 'failed',
                'task-bottom-downloading': progressSection === 'downloading'
              }"
            >
              <div class="task-progress-meta">
                <strong class="task-progress-summary">
                  <span v-if="downloadingTaskStatusText(item)" class="task-status-inline">
                    <span class="loading-spinner" aria-hidden="true"></span>
                    <span>{{ downloadingTaskStatusText(item) }}</span>
                  </span>
                  <span v-else-if="isTaskParsing(item)" class="task-status-inline">
                    <span class="loading-spinner" aria-hidden="true"></span>
                    <span>解析中</span>
                  </span>
                  <span
                    v-else-if="item.status === 'failed' && resolveFailedAccessBadge(item)"
                    class="task-failed-access-summary"
                    :title="item.lastMessage || undefined"
                  >
                    <span :class="['task-failed-access-badge', resolveFailedAccessBadge(item)!.badgeClass]">
                      {{ resolveFailedAccessBadge(item)!.label }}
                    </span>
                    <span class="task-failed-access-hint">{{ resolveFailedAccessBadge(item)!.hint }}</span>
                  </span>
                  <span v-else :title="item.status === 'failed' ? (item.lastMessage || undefined) : undefined">{{ progressText(item) }}</span>
                </strong>
              </div>
              <span
                v-if="progressSection === 'downloading'"
                class="task-downloaded-bytes task-average-centered"
              >
                📊 平均速度 {{ taskAverageSpeedText(item) }}
              </span>
              <span v-if="progressSection === 'downloading' && formatDownloadedBytes(item)" class="task-downloaded-bytes task-downloaded-centered">
                <span>{{ formatDownloadedBytes(item) }}</span>
                <span class="task-downloaded-speed">⚡ {{ normalizeSpeedUnitText(item.speed) }}</span>
              </span>
              <span
                v-if="progressSection === 'downloading'"
                class="task-downloaded-bytes task-max-centered"
              >
                📈 最大速度 {{ taskMaxSpeedText(item) }}
              </span>
              <span
                v-if="(progressSection === 'completed' || progressSection === 'failed') && item.elapsedSeconds !== undefined"
                class="task-downloaded-bytes task-elapsed-centered"
              >
                🕒 {{ formatTime(item.finishedAt) }}
              </span>
              <span
                v-if="progressSection === 'completed' || progressSection === 'failed'"
                class="task-downloaded-bytes task-completed-average-centered"
              >
                📊 平均速度 {{ taskCompletedAverageSpeedText(item) }}
              </span>
              <span
                v-if="progressSection === 'completed' || progressSection === 'failed'"
                class="task-downloaded-bytes task-completed-max-centered"
              >
                📈 最大速度 {{ taskMaxSpeedText(item) }}
              </span>
              <div
                class="task-trailing"
                :class="{ 'task-trailing-completed': progressSection === 'completed' || progressSection === 'failed' }"
              >
                <button
                  v-if="item.status === 'running' || item.status === 'idle' || item.status === 'paused' || item.status === 'failed' || item.status === 'cancelled'"
                  class="task-action-btn"
                  :class="item.status === 'running' || item.status === 'idle' ? 'is-pause' : 'is-resume'"
                  :title="item.status === 'running' || item.status === 'idle' ? '暂停下载' : '断点续传'"
                  @click.stop="onTogglePauseResume(item)"
                >
                  <svg v-if="item.status === 'running' || item.status === 'idle'" viewBox="0 0 24 24" aria-hidden="true">
                    <rect x="7" y="5.5" width="3.6" height="13" rx="1.6"></rect>
                    <rect x="13.4" y="5.5" width="3.6" height="13" rx="1.6"></rect>
                  </svg>
                  <svg v-else viewBox="0 0 24 24" aria-hidden="true">
                    <path d="M8.5 6.4c0-1.1 1.2-1.8 2.15-1.22l8.5 5.6c.84.55.84 1.89 0 2.44l-8.5 5.6C9.7 19.4 8.5 18.7 8.5 17.6V6.4z"></path>
                  </svg>
                </button>
                <button
                  v-if="progressSection === 'completed' && item.status === 'finished'"
                  type="button"
                  class="task-icon-btn task-play-btn"
                  title="播放当前视频"
                  aria-label="播放当前视频"
                  @click.stop="onOpenCompletedVideo(item)"
                >
                  <svg viewBox="0 0 24 24" aria-hidden="true">
                    <circle cx="12" cy="12" r="9" class="icon-duotone-fill"></circle>
                    <circle cx="12" cy="12" r="9"></circle>
                    <path d="M10.2 8.7c0-.72.8-1.15 1.42-.76l5.15 3.3c.56.36.56 1.16 0 1.52l-5.15 3.3c-.62.39-1.42-.04-1.42-.76V8.7z" fill="currentColor" stroke="none"></path>
                  </svg>
                </button>
                <button class="file-logo-btn" title="打开下载位置" @click.stop="onOpenOutputDir(item.outputDir)">
                  <svg viewBox="0 0 24 24" aria-hidden="true">
                    <path class="icon-duotone-fill" d="M3.5 7.5A2.5 2.5 0 0 1 6 5h3.4c.7 0 1.35.34 1.75.92l.75 1.08H18a2.5 2.5 0 0 1 2.5 2.5v7A2.5 2.5 0 0 1 18 19H6a2.5 2.5 0 0 1-2.5-2.5v-9z" />
                    <path d="M3.5 7.5A2.5 2.5 0 0 1 6 5h3.4c.7 0 1.35.34 1.75.92l.75 1.08H18a2.5 2.5 0 0 1 2.5 2.5v7A2.5 2.5 0 0 1 18 19H6a2.5 2.5 0 0 1-2.5-2.5v-9z" />
                    <path d="M3.5 10h17" />
                  </svg>
                </button>
                <button
                  v-if="progressSection === 'downloading' && (item.status === 'running' || item.status === 'idle' || item.status === 'paused')"
                  type="button"
                  class="task-icon-btn task-delete-btn"
                  title="取消当前下载任务"
                  aria-label="取消当前下载任务"
                  @click.stop="onCancelTask(item.id)"
                >
                  <svg viewBox="0 0 24 24" aria-hidden="true">
                    <circle cx="12" cy="12" r="9" class="icon-duotone-fill"></circle>
                    <circle cx="12" cy="12" r="9"></circle>
                    <path d="M9.5 9.5l5 5"></path>
                    <path d="M14.5 9.5l-5 5"></path>
                  </svg>
                </button>
                <button
                  v-if="progressSection === 'completed' || progressSection === 'failed'"
                  class="task-icon-btn task-clear-btn"
                  title="从列表清理当前记录"
                  @click.stop="progressSection === 'completed' ? onDeleteTaskRecord(item.id) : onDeleteHistoryTaskRecord(item.id)"
                >
                  <svg viewBox="0 0 24 24" aria-hidden="true">
                    <rect x="4" y="5" width="16" height="14" rx="3" class="icon-duotone-fill"></rect>
                    <path d="M4 8a3 3 0 0 1 3-3h10a3 3 0 0 1 3 3v8a3 3 0 0 1-3 3H7a3 3 0 0 1-3-3V8z"></path>
                    <path d="M9.5 9.5l5 5"></path>
                    <path d="M14.5 9.5l-5 5"></path>
                  </svg>
                </button>
                <button
                  v-if="progressSection === 'completed' || progressSection === 'failed'"
                  class="task-icon-btn task-delete-btn"
                  title="删除当前记录和本地文件"
                  @click.stop="progressSection === 'completed' ? onDeleteTaskFilesAndRecord(item.id) : onDeleteHistoryTaskFilesAndRecord(item.id)"
                >
                  <svg viewBox="0 0 24 24" aria-hidden="true">
                    <path class="icon-duotone-fill" d="M7.2 7h9.6l-.75 10.6a2 2 0 0 1-2 1.9H9.95a2 2 0 0 1-2-1.9L7.2 7z"></path>
                    <path d="M5.5 7h13"></path>
                    <path d="M9.5 7V5.2a1 1 0 0 1 1-1h3a1 1 0 0 1 1 1V7"></path>
                    <path d="M10 10.5v5.5"></path>
                    <path d="M14 10.5v5.5"></path>
                    <path d="M7.2 7l.75 10.6a2 2 0 0 0 2 1.9h4.1a2 2 0 0 0 2-1.9L16.8 7"></path>
                  </svg>
                </button>
              </div>
            </div>
          </div>
        </div>
      </article>
    </div>
  </div>

  <!-- 顶层列表（合集折叠为目录卡片 + 单视频卡片） -->
  <div v-else-if="visibleTasks.length" class="task-list">
    <template v-for="row in allDisplayRows" :key="row.key">
      <!-- 合集目录卡片 -->
      <article
        v-if="row.kind === 'collection'"
        class="task-list-item collection-folder-card"
        @click="openCollectionDetail(row.groupId)"
        @contextmenu.prevent.stop="openCollectionContextMenu($event, row)"
      >
        <div class="task-main">
          <div class="task-main-head">
            <div class="task-main-info">
              <div class="collection-thumb-stack">
                <img
                  v-if="row.leadTask.thumbnail"
                  :src="normalizeThumbnailUrl(row.leadTask.thumbnail)"
                  :alt="row.title"
                  class="task-thumb collection-thumb-img"
                  loading="lazy"
                  decoding="async"
                  referrerpolicy="no-referrer"
                />
                <div v-else class="task-thumb task-thumb-placeholder">📁 合集</div>
                <span class="collection-thumb-count">📁 {{ row.inSectionCount }}/{{ row.totalCount }}</span>
              </div>

              <div>
                <p class="task-title collection-card-title">
                  <span class="collection-title-badge">合集</span>
                  <span class="collection-title-text" :title="row.title">{{ row.title }}</span>
                </p>
                <div class="task-meta">
                  <div class="task-meta-chips">
                    <span
                      v-if="progressSection === 'completed' && historyTaskPlatformLogo(row.leadTask)"
                      class="task-chip completed-platform-chip"
                      :title="historyTaskPlatformLabel(row.leadTask)"
                    >
                      <img
                        :src="historyTaskPlatformLogo(row.leadTask)!.src"
                        :alt="historyTaskPlatformLogo(row.leadTask)!.alt"
                        class="completed-platform-logo"
                      />
                    </span>
                    <span class="task-chip chip-size">总大小 {{ formatBytes(row.totalBytes || row.leadTask.totalBytes) }}</span>
                    <span class="task-chip chip-duration">总时长 {{ formatDuration(collectionTotalDurationSeconds(row) ?? row.leadTask.duration) }}</span>
                    <span class="task-chip chip-resolution">分辨率 {{ row.leadTask.resolution || "-" }}</span>
                    <span class="task-chip chip-container">格式 {{ row.leadTask.container?.toUpperCase() || "-" }}</span>
                    <span class="task-chip chip-audio">音质 {{ row.leadTask.audioQuality || "-" }}</span>
                    <span class="task-chip chip-codec">视频编码 {{ row.leadTask.codec || "-" }}</span>
                    <span class="task-chip chip-audio-codec">音频编码 {{ row.leadTask.audioCodec || "-" }}</span>
                    <span
                      v-if="row.totalElapsedSeconds !== undefined"
                      :class="progressSection === 'downloading' ? 'task-pill task-time' : 'task-chip chip-elapsed'"
                    >
                      总耗时 {{ formatElapsedDuration(row.totalElapsedSeconds) }}
                    </span>
                  </div>
                </div>
              </div>
            </div>
            <span class="badge" :data-status="collectionStatusBadge(row).status">
              {{ collectionStatusBadge(row).label }}
            </span>
          </div>

          <div class="task-progress-group">
            <div class="progress-track">
              <div class="progress-bar" :style="{ width: `${row.aggregateProgress}%` }"></div>
            </div>

            <div class="task-bottom collection-card-bottom">
              <div class="task-progress-meta">
                <strong class="task-progress-summary">{{ collectionSummaryText(row) }}</strong>
              </div>

              <div class="collection-center-meta">
                <span v-if="progressSection === 'downloading' && row.totalSpeedText" class="task-downloaded-bytes collection-speed-pill">
                  ⚡ {{ row.totalSpeedText }}
                </span>
                <span
                  v-if="(progressSection === 'completed' || progressSection === 'failed') && collectionLatestFinishedAt(row)"
                  class="task-downloaded-bytes"
                >
                  🕒 {{ formatTime(collectionLatestFinishedAt(row)) }}
                </span>
                <span class="collection-enter-hint" aria-hidden="true">
                  查看详细
                </span>
              </div>

              <div class="task-trailing">
                <button
                  v-if="progressSection === 'downloading'"
                  type="button"
                  class="task-action-btn"
                  :class="row.runningCount > 0 || row.idleCount > 0 ? 'is-pause' : 'is-resume'"
                  :title="row.runningCount > 0 || row.idleCount > 0 ? '暂停合集内所有任务' : '继续合集内所有任务'"
                  @click.stop="handleToggleCollectionPauseResume(row)"
                >
                  <svg v-if="row.runningCount > 0 || row.idleCount > 0" viewBox="0 0 24 24" aria-hidden="true">
                    <rect x="7" y="5.5" width="3.6" height="13" rx="1.6"></rect>
                    <rect x="13.4" y="5.5" width="3.6" height="13" rx="1.6"></rect>
                  </svg>
                  <svg v-else viewBox="0 0 24 24" aria-hidden="true">
                    <path d="M8.5 6.4c0-1.1 1.2-1.8 2.15-1.22l8.5 5.6c.84.55.84 1.89 0 2.44l-8.5 5.6C9.7 19.4 8.5 18.7 8.5 17.6V6.4z"></path>
                  </svg>
                </button>
                <button
                  v-if="row.outputDir"
                  type="button"
                  class="file-logo-btn"
                  title="打开合集目录"
                  @click.stop="onOpenOutputDir(row.outputDir)"
                >
                  <svg viewBox="0 0 24 24" aria-hidden="true">
                    <path class="icon-duotone-fill" d="M3.5 7.5A2.5 2.5 0 0 1 6 5h3.4c.7 0 1.35.34 1.75.92l.75 1.08H18a2.5 2.5 0 0 1 2.5 2.5v7A2.5 2.5 0 0 1 18 19H6a2.5 2.5 0 0 1-2.5-2.5v-9z" />
                    <path d="M3.5 7.5A2.5 2.5 0 0 1 6 5h3.4c.7 0 1.35.34 1.75.92l.75 1.08H18a2.5 2.5 0 0 1 2.5 2.5v7A2.5 2.5 0 0 1 18 19H6a2.5 2.5 0 0 1-2.5-2.5v-9z" />
                    <path d="M3.5 10h17" />
                  </svg>
                </button>
                <button
                  v-if="progressSection === 'downloading'"
                  type="button"
                  class="task-icon-btn task-delete-btn"
                  title="取消整个合集下载"
                  @click.stop="handleCancelCollection(row)"
                >
                  <svg viewBox="0 0 24 24" aria-hidden="true">
                    <circle cx="12" cy="12" r="9" class="icon-duotone-fill"></circle>
                    <circle cx="12" cy="12" r="9"></circle>
                    <path d="M9.5 9.5l5 5"></path>
                    <path d="M14.5 9.5l-5 5"></path>
                  </svg>
                </button>
              </div>
            </div>
          </div>
        </div>
      </article>

      <!-- 独立单视频卡片 -->
      <article
        v-else
        class="task-list-item"
        :class="{ selected: selectedTaskId === row.task.id }"
        @click="onSelectTask(row.task.id)"
        @dblclick="progressSection === 'completed' && row.task.status === 'finished' && onOpenCompletedVideo(row.task)"
        @contextmenu="onTaskContextMenu($event, row.task.id)"
      >
        <div class="task-main">
          <div class="task-main-head">
            <div class="task-main-info">
              <img
                v-if="row.task.thumbnail"
                :src="normalizeThumbnailUrl(row.task.thumbnail)"
                :alt="row.task.title || '视频封面'"
                class="task-thumb"
                loading="lazy"
                decoding="async"
                referrerpolicy="no-referrer"
              />
              <div v-else class="task-thumb task-thumb-placeholder">封面</div>

              <div>
                <p class="task-title">{{ row.task.title || "等待解析标题" }}</p>
                <div class="task-meta">
                  <div class="task-meta-chips">
                    <span
                      v-if="progressSection === 'completed' && historyTaskPlatformLogo(row.task)"
                      class="task-chip completed-platform-chip"
                      :title="historyTaskPlatformLabel(row.task)"
                    >
                      <img
                        :src="historyTaskPlatformLogo(row.task)!.src"
                        :alt="historyTaskPlatformLogo(row.task)!.alt"
                        class="completed-platform-logo"
                      />
                    </span>
                    <span class="task-chip chip-size">大小 {{ formatBytes(row.task.totalBytes) }}</span>
                    <span class="task-chip chip-duration">时长 {{ formatDuration(row.task.duration) }}</span>
                    <span class="task-chip chip-resolution">分辨率 {{ row.task.resolution || "-" }}</span>
                    <span class="task-chip chip-container">格式 {{ row.task.container?.toUpperCase() || "-" }}</span>
                    <span class="task-chip chip-audio">音质 {{ row.task.audioQuality || "-" }}</span>
                    <span class="task-chip chip-codec">视频编码 {{ row.task.codec || "-" }}</span>
                    <span class="task-chip chip-audio-codec">音频编码 {{ row.task.audioCodec || "-" }}</span>
                    <span
                      v-if="(progressSection === 'completed' || progressSection === 'failed') && (taskDownloadElapsedSeconds(row.task) !== undefined || row.task.elapsedSeconds !== undefined)"
                      class="task-chip chip-elapsed"
                    >
                      耗时 {{ taskDisplayedElapsedText(row.task) }}
                    </span>
                    <span
                      v-if="progressSection !== 'completed' && progressSection !== 'failed'"
                      v-show="progressSection !== 'downloading'"
                      class="task-chip chip-max-speed"
                    >
                      📈 最大速度 {{ taskMaxSpeedText(row.task) }}
                    </span>
                    <span
                      v-if="progressSection === 'downloading'"
                      class="task-pill task-time"
                    >
                      耗时 {{ taskDisplayedElapsedText(row.task) }}
                    </span>
                    <span
                      v-if="progressSection === 'downloading'"
                      class="task-pill task-eta"
                    >
                      剩余 {{ taskEtaText(row.task) }}
                    </span>
                  </div>
                </div>
              </div>
            </div>
            <span class="badge" :data-status="row.task.status">{{ statusLabel(row.task.status) }}</span>
          </div>

          <div class="task-progress-group">
            <div class="progress-track">
              <div class="progress-bar" :style="{ width: `${row.task.progress}%` }"></div>
            </div>

            <div
              class="task-bottom"
              :class="{
                'task-bottom-completed': progressSection === 'completed' || progressSection === 'failed',
                'task-bottom-failed': progressSection === 'failed',
                'task-bottom-downloading': progressSection === 'downloading'
              }"
            >
              <div class="task-progress-meta">
                <strong class="task-progress-summary">
                  <span v-if="downloadingTaskStatusText(row.task)" class="task-status-inline">
                    <span class="loading-spinner" aria-hidden="true"></span>
                    <span>{{ downloadingTaskStatusText(row.task) }}</span>
                  </span>
                  <span v-else-if="isTaskParsing(row.task)" class="task-status-inline">
                    <span class="loading-spinner" aria-hidden="true"></span>
                    <span>解析中</span>
                  </span>
                  <span
                    v-else-if="row.task.status === 'failed' && resolveFailedAccessBadge(row.task)"
                    class="task-failed-access-summary"
                    :title="row.task.lastMessage || undefined"
                  >
                    <span :class="['task-failed-access-badge', resolveFailedAccessBadge(row.task)!.badgeClass]">
                      {{ resolveFailedAccessBadge(row.task)!.label }}
                    </span>
                    <span class="task-failed-access-hint">{{ resolveFailedAccessBadge(row.task)!.hint }}</span>
                  </span>
                  <span v-else :title="row.task.status === 'failed' ? (row.task.lastMessage || undefined) : undefined">{{ progressText(row.task) }}</span>
                </strong>
              </div>
              <span
                v-if="progressSection === 'downloading'"
                class="task-downloaded-bytes task-average-centered"
              >
                📊 平均速度 {{ taskAverageSpeedText(row.task) }}
              </span>
              <span v-if="progressSection === 'downloading' && formatDownloadedBytes(row.task)" class="task-downloaded-bytes task-downloaded-centered">
                <span>{{ formatDownloadedBytes(row.task) }}</span>
                <span class="task-downloaded-speed">⚡ {{ normalizeSpeedUnitText(row.task.speed) }}</span>
              </span>
              <span
                v-if="progressSection === 'downloading'"
                class="task-downloaded-bytes task-max-centered"
              >
                📈 最大速度 {{ taskMaxSpeedText(row.task) }}
              </span>
              <span
                v-if="(progressSection === 'completed' || progressSection === 'failed') && row.task.elapsedSeconds !== undefined"
                class="task-downloaded-bytes task-elapsed-centered"
              >
                🕒 {{ formatTime(row.task.finishedAt) }}
              </span>
              <span
                v-if="progressSection === 'completed' || progressSection === 'failed'"
                class="task-downloaded-bytes task-completed-average-centered"
              >
                📊 平均速度 {{ taskCompletedAverageSpeedText(row.task) }}
              </span>
              <span
                v-if="progressSection === 'completed' || progressSection === 'failed'"
                class="task-downloaded-bytes task-completed-max-centered"
              >
                📈 最大速度 {{ taskMaxSpeedText(row.task) }}
              </span>
              <div
                class="task-trailing"
                :class="{ 'task-trailing-completed': progressSection === 'completed' || progressSection === 'failed' }"
              >
                <button
                  v-if="row.task.status === 'running' || row.task.status === 'idle' || row.task.status === 'paused' || row.task.status === 'failed' || row.task.status === 'cancelled'"
                  class="task-action-btn"
                  :class="row.task.status === 'running' || row.task.status === 'idle' ? 'is-pause' : 'is-resume'"
                  :title="row.task.status === 'running' || row.task.status === 'idle' ? '暂停下载' : '断点续传'"
                  @click.stop="onTogglePauseResume(row.task)"
                >
                  <svg v-if="row.task.status === 'running' || row.task.status === 'idle'" viewBox="0 0 24 24" aria-hidden="true">
                    <rect x="7" y="5.5" width="3.6" height="13" rx="1.6"></rect>
                    <rect x="13.4" y="5.5" width="3.6" height="13" rx="1.6"></rect>
                  </svg>
                  <svg v-else viewBox="0 0 24 24" aria-hidden="true">
                    <path d="M8.5 6.4c0-1.1 1.2-1.8 2.15-1.22l8.5 5.6c.84.55.84 1.89 0 2.44l-8.5 5.6C9.7 19.4 8.5 18.7 8.5 17.6V6.4z"></path>
                  </svg>
                </button>
                <button
                  v-if="progressSection === 'completed' && row.task.status === 'finished'"
                  type="button"
                  class="task-icon-btn task-play-btn"
                  title="播放当前视频"
                  aria-label="播放当前视频"
                  @click.stop="onOpenCompletedVideo(row.task)"
                >
                  <svg viewBox="0 0 24 24" aria-hidden="true">
                    <circle cx="12" cy="12" r="9" class="icon-duotone-fill"></circle>
                    <circle cx="12" cy="12" r="9"></circle>
                    <path d="M10.2 8.7c0-.72.8-1.15 1.42-.76l5.15 3.3c.56.36.56 1.16 0 1.52l-5.15 3.3c-.62.39-1.42-.04-1.42-.76V8.7z" fill="currentColor" stroke="none"></path>
                  </svg>
                </button>
                <button class="file-logo-btn" title="打开下载位置" @click.stop="onOpenOutputDir(row.task.outputDir)">
                  <svg viewBox="0 0 24 24" aria-hidden="true">
                    <path class="icon-duotone-fill" d="M3.5 7.5A2.5 2.5 0 0 1 6 5h3.4c.7 0 1.35.34 1.75.92l.75 1.08H18a2.5 2.5 0 0 1 2.5 2.5v7A2.5 2.5 0 0 1 18 19H6a2.5 2.5 0 0 1-2.5-2.5v-9z" />
                    <path d="M3.5 7.5A2.5 2.5 0 0 1 6 5h3.4c.7 0 1.35.34 1.75.92l.75 1.08H18a2.5 2.5 0 0 1 2.5 2.5v7A2.5 2.5 0 0 1 18 19H6a2.5 2.5 0 0 1-2.5-2.5v-9z" />
                    <path d="M3.5 10h17" />
                  </svg>
                </button>
                <button
                  v-if="progressSection === 'downloading' && (row.task.status === 'running' || row.task.status === 'idle' || row.task.status === 'paused')"
                  type="button"
                  class="task-icon-btn task-delete-btn"
                  title="取消当前下载任务"
                  aria-label="取消当前下载任务"
                  @click.stop="onCancelTask(row.task.id)"
                >
                  <svg viewBox="0 0 24 24" aria-hidden="true">
                    <circle cx="12" cy="12" r="9" class="icon-duotone-fill"></circle>
                    <circle cx="12" cy="12" r="9"></circle>
                    <path d="M9.5 9.5l5 5"></path>
                    <path d="M14.5 9.5l-5 5"></path>
                  </svg>
                </button>
                <button
                  v-if="progressSection === 'completed' || progressSection === 'failed'"
                  class="task-icon-btn task-clear-btn"
                  title="从列表清理当前记录"
                  @click.stop="progressSection === 'completed' ? onDeleteTaskRecord(row.task.id) : onDeleteHistoryTaskRecord(row.task.id)"
                >
                  <svg viewBox="0 0 24 24" aria-hidden="true">
                    <rect x="4" y="5" width="16" height="14" rx="3" class="icon-duotone-fill"></rect>
                    <path d="M4 8a3 3 0 0 1 3-3h10a3 3 0 0 1 3 3v8a3 3 0 0 1-3 3H7a3 3 0 0 1-3-3V8z"></path>
                    <path d="M9.5 9.5l5 5"></path>
                    <path d="M14.5 9.5l-5 5"></path>
                  </svg>
                </button>
                <button
                  v-if="progressSection === 'completed' || progressSection === 'failed'"
                  class="task-icon-btn task-delete-btn"
                  title="删除当前记录和本地文件"
                  @click.stop="progressSection === 'completed' ? onDeleteTaskFilesAndRecord(row.task.id) : onDeleteHistoryTaskFilesAndRecord(row.task.id)"
                >
                  <svg viewBox="0 0 24 24" aria-hidden="true">
                    <path class="icon-duotone-fill" d="M7.2 7h9.6l-.75 10.6a2 2 0 0 1-2 1.9H9.95a2 2 0 0 1-2-1.9L7.2 7z"></path>
                    <path d="M5.5 7h13"></path>
                    <path d="M9.5 7V5.2a1 1 0 0 1 1-1h3a1 1 0 0 1 1 1V7"></path>
                    <path d="M10 10.5v5.5"></path>
                    <path d="M14 10.5v5.5"></path>
                    <path d="M7.2 7l.75 10.6a2 2 0 0 0 2 1.9h4.1a2 2 0 0 0 2-1.9L16.8 7"></path>
                  </svg>
                </button>
              </div>
            </div>
          </div>
        </div>
      </article>
    </template>
  </div>

  <div
    v-else
    class="progress-empty-card"
    :class="{ 'progress-empty-state': progressSection === 'downloading' || progressSection === 'completed' || progressSection === 'failed' }"
  >
    <div
      :class="[
        'progress-empty-halo',
        progressSection === 'completed'
          ? 'tone-success'
          : progressSection === 'failed'
            ? 'tone-failed'
            : 'tone-info'
      ]"
    >
      <svg v-if="progressSection === 'downloading'" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.7" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
        <path d="M21 15v4a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2v-4" />
        <polyline points="7 10 12 15 17 10" />
        <line x1="12" y1="15" x2="12" y2="3" />
      </svg>
      <svg v-else-if="progressSection === 'completed'" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.7" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
        <circle cx="12" cy="12" r="9" />
        <path d="m8.5 12.2 2.4 2.4 4.8-5.1" />
      </svg>
      <svg v-else viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.7" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
        <circle cx="12" cy="12" r="9" />
        <line x1="12" y1="8" x2="12" y2="12.5" />
        <line x1="12" y1="16" x2="12.01" y2="16" />
      </svg>
    </div>
    <p class="progress-empty-title">
      {{
        progressSection === "downloading"
          ? "当前没有进行中的下载任务"
          : progressSection === "completed"
            ? "当前没有已完成的记录"
            : "当前没有下载失败的记录"
      }}
    </p>
    <p class="progress-empty-desc">
      {{
        progressSection === "downloading"
          ? "选择画质并开始下载后，实时速度与下载进度将显示在这里"
          : progressSection === "completed"
            ? "下载完成的视频与音频任务会集中展示在这里，方便随时打开"
            : "当前任务运行顺利，若出现下载异常可在这里一键重试或排查"
      }}
    </p>
  </div>

  <!-- 合集目录右键菜单 -->
  <Teleport to="body">
    <div
      v-if="collectionContextMenu.visible && collectionContextMenu.group"
      class="context-menu task-context-menu"
      :style="{ left: `${collectionContextMenu.x}px`, top: `${collectionContextMenu.y}px` }"
      @click.stop
    >
      <template v-if="progressSection === 'downloading'">
        <button
          v-if="collectionContextMenu.group.runningCount > 0 || collectionContextMenu.group.idleCount > 0"
          type="button"
          class="context-menu-item context-menu-pause"
          @click="handlePauseCollection(collectionContextMenu.group)"
        >
          <span class="context-menu-icon" aria-hidden="true">
            <svg viewBox="0 0 20 20" fill="none">
              <rect x="4.5" y="4" width="4" height="12" rx="1.6" fill="currentColor" />
              <rect x="11.5" y="4" width="4" height="12" rx="1.6" fill="currentColor" />
            </svg>
          </span>
          <span class="context-menu-label">暂停合集任务</span>
        </button>
        <button
          v-if="collectionContextMenu.group.pausedCount > 0 || collectionContextMenu.group.failedCount > 0"
          type="button"
          class="context-menu-item context-menu-play"
          @click="handleResumeCollection(collectionContextMenu.group)"
        >
          <span class="context-menu-icon" aria-hidden="true">
            <svg viewBox="0 0 20 20" fill="none">
              <path
                d="M6.5 4.8c0-.9.98-1.45 1.75-.98l7.6 4.7a1.15 1.15 0 0 1 0 1.96l-7.6 4.7A1.15 1.15 0 0 1 6.5 14.2V4.8Z"
                fill="currentColor"
              />
            </svg>
          </span>
          <span class="context-menu-label">继续合集任务</span>
        </button>
        <button
          type="button"
          class="context-menu-item context-menu-open"
          @click="onOpenOutputDir(collectionContextMenu.group.outputDir); closeCollectionContextMenu()"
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
          <span class="context-menu-label">打开合集位置</span>
        </button>
        <div class="context-menu-divider" role="separator" />
        <button
          type="button"
          class="context-menu-item context-menu-cancel danger"
          @click="handleCancelCollection(collectionContextMenu.group)"
        >
          <span class="context-menu-icon" aria-hidden="true">
            <svg viewBox="0 0 20 20" fill="none">
              <circle cx="10" cy="10" r="7.5" fill="currentColor" fill-opacity="0.14" stroke="currentColor" stroke-width="1.6" />
              <path d="M7.5 7.5l5 5m0-5l-5 5" stroke="currentColor" stroke-width="1.7" stroke-linecap="round" />
            </svg>
          </span>
          <span class="context-menu-label">取消合集任务</span>
        </button>
        <button
          type="button"
          class="context-menu-item context-menu-cancel-all danger"
          @click="handleCancelAllVisibleTasks"
        >
          <span class="context-menu-icon" aria-hidden="true">
            <svg viewBox="0 0 20 20" fill="none">
              <circle cx="10" cy="10" r="7.5" fill="currentColor" fill-opacity="0.14" stroke="currentColor" stroke-width="1.6" />
              <path d="M6.8 6.8l6.4 6.4" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" />
            </svg>
          </span>
          <span class="context-menu-label">取消全部任务</span>
        </button>
      </template>

      <template v-else-if="progressSection === 'completed'">
        <button
          v-if="collectionContextMenu.group.tasks.some((item) => item.status === 'finished')"
          type="button"
          class="context-menu-item context-menu-play"
          @click="handlePlayCollectionVideo(collectionContextMenu.group)"
        >
          <span class="context-menu-icon" aria-hidden="true">
            <svg viewBox="0 0 20 20" fill="none">
              <path
                d="M6.5 4.8c0-.9.98-1.45 1.75-.98l7.6 4.7a1.15 1.15 0 0 1 0 1.96l-7.6 4.7A1.15 1.15 0 0 1 6.5 14.2V4.8Z"
                fill="currentColor"
              />
            </svg>
          </span>
          <span class="context-menu-label">播放合集视频</span>
        </button>
        <button
          type="button"
          class="context-menu-item context-menu-open"
          @click="onOpenOutputDir(collectionContextMenu.group.outputDir); closeCollectionContextMenu()"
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
          <span class="context-menu-label">打开下载目录</span>
        </button>
        <div class="context-menu-divider" role="separator" />
        <button
          type="button"
          class="context-menu-item context-menu-delete danger"
          @click="handleDeleteCollectionRecords(collectionContextMenu.group)"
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
          <span class="context-menu-label">删除合集记录</span>
        </button>
        <button
          type="button"
          class="context-menu-item context-menu-delete-all danger"
          @click="handleDeleteAllCompletedRecords"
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
          <span class="context-menu-label">删除全部记录</span>
        </button>
      </template>

      <template v-else-if="progressSection === 'failed'">
        <button
          type="button"
          class="context-menu-item context-menu-open"
          @click="onOpenOutputDir(collectionContextMenu.group.outputDir); closeCollectionContextMenu()"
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
          <span class="context-menu-label">打开下载目录</span>
        </button>
        <div class="context-menu-divider" role="separator" />
        <button
          type="button"
          class="context-menu-item context-menu-delete danger"
          @click="handleDeleteCollectionRecords(collectionContextMenu.group)"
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
          <span class="context-menu-label">删除合集记录</span>
        </button>
      </template>
    </div>
  </Teleport>
</template>
