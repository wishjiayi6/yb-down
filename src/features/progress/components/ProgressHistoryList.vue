<script setup lang="ts">
import { computed, onBeforeUnmount, onMounted, ref, watch } from "vue";
import type { DownloadStatus, DownloadTask } from "../../downloader/types";
import { formatElapsedDuration } from "../../downloader/utils/formatters";
import {
  groupTasksByCollection,
  type CollectionGroupDisplayRow,
  type ProgressDisplayRow
} from "../utils/collectionGrouping";

export interface HistoryTaskGroup {
  key: string;
  label: string;
  items: DownloadTask[];
  summaryItems: DownloadTask[];
  summaryText?: string;
}

const props = defineProps<{
  historySearch: string;
  historyActiveFilterCount: number;
  disableDownloadRecordWrite: boolean;
  historyPageLoading: boolean;
  historyPageError: string;
  paginatedHistoryTasks: DownloadTask[];
  historyGroups: HistoryTaskGroup[];
  historyGroupBy: string;
  selectedTaskId: string | null;
  normalizeThumbnailUrl: (value?: string) => string;
  formatBytes: (value?: number) => string;
  formatDuration: (value?: number) => string;
  formatTime: (value?: string) => string;
  statusLabel: (status: DownloadStatus) => string;
  historyGroupSummaryText: (items: DownloadTask[]) => string;
  historyTaskPlatformLogo: (task: DownloadTask) => { src: string; alt: string } | null;
  historyTaskPlatformLabel: (task: DownloadTask) => string;
  historyTaskDateLabel: (task: DownloadTask) => string;
  taskDownloadElapsedSeconds: (task: DownloadTask) => number | undefined;
  taskDisplayedElapsedText: (task: DownloadTask) => string;
  taskCompletedAverageSpeedText: (task: DownloadTask) => string;
  taskMaxSpeedText: (task: DownloadTask) => string;
  onUpdateHistorySearch: (value: string) => void;
  onOpenHistoryFilterDialog: () => void;
  onUpdateDisableDownloadRecordWrite: (value: boolean) => void;
  onSelectTask: (id: string) => void;
  onOpenCompletedVideo: (task: DownloadTask) => void;
  onOpenHistoryContextMenu: (event: MouseEvent, task: DownloadTask) => void;
  onTriggerHistoryRedownload: (task: DownloadTask) => void;
  onOpenOutputDir: (dir: string) => void;
  onDeleteHistoryPageRecord: (id: string) => void;
}>();

const activeHistoryCollectionKey = ref<string | null>(null);

const historyCollectionContextMenu = ref<{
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

function closeHistoryCollectionContextMenu() {
  if (!historyCollectionContextMenu.value.visible) return;
  historyCollectionContextMenu.value = {
    visible: false,
    x: 0,
    y: 0,
    group: null
  };
}

function openHistoryCollectionContextMenu(event: MouseEvent, group: CollectionGroupDisplayRow) {
  const menuWidth = 176;
  const menuHeight = 200;
  const x = Math.max(8, Math.min(event.clientX, window.innerWidth - menuWidth - 8));
  const y = Math.max(8, Math.min(event.clientY, window.innerHeight - menuHeight - 8));
  historyCollectionContextMenu.value = {
    visible: true,
    x,
    y,
    group
  };
}

function handleHistoryMenuDismiss(event: Event) {
  if (event instanceof KeyboardEvent && event.key !== "Escape") return;
  closeHistoryCollectionContextMenu();
}

onMounted(() => {
  window.addEventListener("click", handleHistoryMenuDismiss);
  window.addEventListener("keydown", handleHistoryMenuDismiss);
});

onBeforeUnmount(() => {
  window.removeEventListener("click", handleHistoryMenuDismiss);
  window.removeEventListener("keydown", handleHistoryMenuDismiss);
});

function handlePlayHistoryCollection(group: CollectionGroupDisplayRow) {
  const firstFinished = group.tasks.find((item) => item.status === "finished");
  if (firstFinished) {
    props.onOpenCompletedVideo(firstFinished);
  }
  closeHistoryCollectionContextMenu();
}

function handleRedownloadHistoryCollection(group: CollectionGroupDisplayRow) {
  for (const item of group.tasks) {
    props.onTriggerHistoryRedownload(item);
  }
  closeHistoryCollectionContextMenu();
}

function handleDeleteHistoryCollection(group: CollectionGroupDisplayRow) {
  for (const item of group.tasks) {
    props.onDeleteHistoryPageRecord(item.id);
  }
  closeHistoryCollectionContextMenu();
}

interface GroupedHistorySection {
  key: string;
  label: string;
  summaryItems: DownloadTask[];
  summaryText?: string;
  rows: ProgressDisplayRow[];
}

const groupedHistorySections = computed<GroupedHistorySection[]>(() => (
  props.historyGroups.map((group) => ({
    key: group.key,
    label: group.label,
    summaryItems: group.summaryItems,
    summaryText: group.summaryText,
    rows: groupTasksByCollection(group.items, {
      getTaskElapsed: props.taskDownloadElapsedSeconds
    })
  }))
));

const activeHistoryCollection = computed<CollectionGroupDisplayRow | null>(() => {
  if (!activeHistoryCollectionKey.value) return null;
  for (const section of groupedHistorySections.value) {
    for (const row of section.rows) {
      if (row.kind === "collection" && `${section.key}::${row.groupId}` === activeHistoryCollectionKey.value) {
        return row;
      }
    }
  }
  return null;
});

watch(activeHistoryCollection, (group) => {
  if (activeHistoryCollectionKey.value && !group) {
    activeHistoryCollectionKey.value = null;
  }
});

function openHistoryCollection(sectionKey: string, groupId: string) {
  activeHistoryCollectionKey.value = `${sectionKey}::${groupId}`;
}

function closeHistoryCollection() {
  activeHistoryCollectionKey.value = null;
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

function historyCollectionBadge(group: CollectionGroupDisplayRow): { status: DownloadStatus; label: string } {
  if (group.failedCount > 0 && group.finishedCount === 0) {
    return { status: "failed", label: `失败 ${group.failedCount} 项` };
  }
  if (group.failedCount > 0) {
    return { status: "paused", label: `完成 ${group.finishedCount} · 失败 ${group.failedCount}` };
  }
  return { status: "finished", label: `共 ${group.inSectionCount} 集` };
}
</script>

<template>
  <div class="history-toolbar">
    <div class="history-search-box">
      <svg class="history-search-icon" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
        <circle cx="11" cy="11" r="7.5" />
        <path d="m20 20-3.8-3.8" />
      </svg>
      <input
        :value="historySearch"
        class="history-search-input"
        type="text"
        placeholder="按标题、链接、目录搜索..."
        aria-label="按标题、链接、目录搜索"
        @input="onUpdateHistorySearch(($event.target as HTMLInputElement).value)"
      />
      <button
        v-if="historySearch"
        type="button"
        class="history-search-clear"
        title="清除搜索"
        aria-label="清除搜索"
        @click="onUpdateHistorySearch('')"
      >
        <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.2" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
          <path d="M18 6 6 18" />
          <path d="m6 6 12 12" />
        </svg>
      </button>
    </div>

    <button type="button" class="history-filter-dialog-btn history-toolbar-filter-btn" @click="onOpenHistoryFilterDialog">
      <svg viewBox="0 0 24 24" aria-hidden="true">
        <path d="M4 6h16"></path>
        <path d="M7 12h10"></path>
        <path d="M10 18h4"></path>
      </svg>
      <span>条件筛选</span>
      <strong v-if="historyActiveFilterCount > 0">{{ historyActiveFilterCount }}</strong>
    </button>

    <label
      :class="['history-toggle-switch', { 'is-active': disableDownloadRecordWrite }]"
      title="开启后将暂停写入新的下载历史记录"
    >
      <input
        class="history-toggle-input"
        :checked="disableDownloadRecordWrite"
        type="checkbox"
        @change="onUpdateDisableDownloadRecordWrite(($event.target as HTMLInputElement).checked)"
      />
      <span class="history-toggle-track" aria-hidden="true">
        <span class="history-toggle-thumb"></span>
      </span>
      <span class="history-toggle-label">停止记录下载</span>
    </label>
  </div>

  <div class="history-viewer-shell">
    <div class="history-viewer-scroll">
      <div v-if="historyPageLoading" class="history-loading-state">
        <span class="loading-spinner" aria-hidden="true"></span>
        <span class="helper-text">正在加载历史...</span>
      </div>
      <div v-else-if="historyPageError" class="progress-empty-state progress-empty-card is-history-empty">
        <div class="progress-empty-halo tone-failed">
          <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.7" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
            <circle cx="12" cy="12" r="9" />
            <line x1="12" y1="8" x2="12" y2="12.5" />
            <line x1="12" y1="16" x2="12.01" y2="16" />
          </svg>
        </div>
        <p class="progress-empty-title">历史记录加载失败</p>
        <p class="progress-empty-desc">{{ historyPageError }}</p>
      </div>

      <!-- 历史合集详情子视图 -->
      <div v-else-if="activeHistoryCollection" class="collection-detail-view">
        <header class="collection-detail-header">
          <div class="collection-detail-header-left">
            <button type="button" class="collection-back-btn" @click="closeHistoryCollection">
              <svg viewBox="0 0 24 24" aria-hidden="true">
                <path d="M15 18l-6-6 6-6" />
              </svg>
              <span>返回历史</span>
            </button>
            <div class="collection-detail-title-group">
              <span class="collection-detail-folder-tag">📁 合集</span>
              <strong class="collection-detail-title" :title="activeHistoryCollection.title">
                {{ activeHistoryCollection.title }}
              </strong>
              <span class="collection-detail-count-pill">
                {{ activeHistoryCollection.inSectionCount }} / {{ activeHistoryCollection.totalCount }} 集
              </span>
              <span
                v-if="activeHistoryCollection.totalElapsedSeconds !== undefined"
                class="collection-detail-elapsed-pill"
              >
                ⏱ 合集总耗时 {{ formatElapsedDuration(activeHistoryCollection.totalElapsedSeconds) }}
              </span>
            </div>
          </div>

          <div class="collection-detail-header-actions">
            <button
              v-if="activeHistoryCollection.outputDir"
              type="button"
              class="collection-detail-action-btn"
              @click="onOpenOutputDir(activeHistoryCollection.outputDir)"
            >
              打开目录
            </button>
          </div>
        </header>

        <div class="task-list">
          <article
            v-for="item in activeHistoryCollection.tasks"
            :key="item.id"
            class="task-list-item history-task-item"
            :class="{ selected: selectedTaskId === item.id }"
            @click="onSelectTask(item.id)"
            @dblclick="item.status === 'finished' && onOpenCompletedVideo(item)"
            @contextmenu="onOpenHistoryContextMenu($event, item)"
          >
            <div class="task-main">
              <div class="task-main-head">
                <div class="task-main-info">
                  <img
                    v-if="item.thumbnail"
                    :src="normalizeThumbnailUrl(item.thumbnail)"
                    :alt="item.title || '视频封面'"
                    class="task-thumb"
                    referrerpolicy="no-referrer"
                  />
                  <div v-else class="task-thumb task-thumb-placeholder">封面</div>

                  <div>
                    <p class="task-title">{{ item.title || item.url }}</p>
                    <div class="task-meta">
                      <div class="task-meta-chips">
                        <span class="task-chip chip-duration history-platform-chip">
                          <template v-if="historyTaskPlatformLogo(item)">
                            <img
                              :src="historyTaskPlatformLogo(item)!.src"
                              :alt="historyTaskPlatformLogo(item)!.alt"
                              class="history-platform-logo"
                            />
                          </template>
                          <template v-else>
                            来源 {{ historyTaskPlatformLabel(item) }}
                          </template>
                        </span>
                        <span class="task-chip chip-size">大小 {{ formatBytes(item.totalBytes) }}</span>
                        <span class="task-chip chip-duration">时长 {{ formatDuration(item.duration) }}</span>
                        <span class="task-chip chip-resolution">分辨率 {{ item.resolution || "-" }}</span>
                        <span class="task-chip chip-container">格式 {{ item.container?.toUpperCase() || "-" }}</span>
                        <span class="task-chip chip-audio">音质 {{ item.audioQuality || "-" }}</span>
                        <span class="task-chip chip-codec">视频编码 {{ item.codec || "-" }}</span>
                        <span class="task-chip chip-audio-codec">音频编码 {{ item.audioCodec || "-" }}</span>
                        <span
                          class="task-chip chip-elapsed"
                          v-if="taskDownloadElapsedSeconds(item) !== undefined || item.elapsedSeconds !== undefined"
                        >
                          耗时 {{ taskDisplayedElapsedText(item) }}
                        </span>
                      </div>
                    </div>
                  </div>
                </div>
                <span class="badge" :data-status="item.status">{{ statusLabel(item.status) }}</span>
              </div>

              <div class="task-progress-group">
                <div class="progress-track">
                  <div class="progress-bar" :style="{ width: `${Math.min(100, item.progress || 0)}%` }"></div>
                </div>

                <div class="task-bottom task-bottom-completed history-task-bottom">
                  <span class="task-downloaded-bytes task-elapsed-centered">
                    🕒 {{ formatTime(item.finishedAt) || historyTaskDateLabel(item) }}
                  </span>
                  <span class="task-downloaded-bytes task-completed-average-centered">
                    📊 平均速度 {{ taskCompletedAverageSpeedText(item) }}
                  </span>
                  <span class="task-downloaded-bytes task-completed-max-centered">
                    📈 最大速度 {{ taskMaxSpeedText(item) }}
                  </span>
                  <div class="task-trailing task-trailing-completed history-task-trailing">
                    <button
                      class="task-icon-btn history-redownload-btn"
                      title="重新下载"
                      @click.stop="onTriggerHistoryRedownload(item)"
                    >
                      <svg viewBox="0 0 24 24" aria-hidden="true">
                        <circle cx="12" cy="12" r="9" class="icon-duotone-fill"></circle>
                        <path d="M12 7v8"></path>
                        <path d="M8.5 12.2L12 15.8l3.5-3.6"></path>
                        <path d="M8.5 17.5h7"></path>
                      </svg>
                    </button>
                    <button
                      v-if="item.status === 'finished'"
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
                      class="task-icon-btn task-clear-btn"
                      title="删除当前记录"
                      @click.stop="onDeleteHistoryPageRecord(item.id)"
                    >
                      <svg viewBox="0 0 24 24" aria-hidden="true">
                        <rect x="4" y="5" width="16" height="14" rx="3" class="icon-duotone-fill"></rect>
                        <path d="M4 8a3 3 0 0 1 3-3h10a3 3 0 0 1 3 3v8a3 3 0 0 1-3 3H7a3 3 0 0 1-3-3V8z"></path>
                        <path d="M9.5 9.5l5 5"></path>
                        <path d="M14.5 9.5l-5 5"></path>
                      </svg>
                    </button>
                  </div>
                </div>
              </div>
            </div>
          </article>
        </div>
      </div>

      <!-- 历史分组顶层列表（合集折叠为目录卡片 + 单视频卡片） -->
      <div v-else-if="paginatedHistoryTasks.length" class="history-group-stack">
        <section
          v-for="group in groupedHistorySections"
          :key="group.key"
          class="history-group"
        >
          <header class="history-group-head">
            <h3>{{ group.label }}</h3>
            <span
              v-if="historyGroupBy === 'day'"
              class="history-group-summary"
            >
              {{ group.summaryText || historyGroupSummaryText(group.summaryItems) }}
            </span>
          </header>

          <div class="task-list">
            <template v-for="row in group.rows" :key="row.key">
              <!-- 合集目录卡片 -->
              <article
                v-if="row.kind === 'collection'"
                class="task-list-item history-task-item collection-folder-card"
                @click="openHistoryCollection(group.key, row.groupId)"
                @contextmenu.prevent.stop="openHistoryCollectionContextMenu($event, row)"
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
                            <span class="task-chip chip-duration history-platform-chip">
                              <template v-if="historyTaskPlatformLogo(row.leadTask)">
                                <img
                                  :src="historyTaskPlatformLogo(row.leadTask)!.src"
                                  :alt="historyTaskPlatformLogo(row.leadTask)!.alt"
                                  class="history-platform-logo"
                                />
                              </template>
                              <template v-else>
                                来源 {{ historyTaskPlatformLabel(row.leadTask) }}
                              </template>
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
                              class="task-chip chip-elapsed"
                            >
                              总耗时 {{ formatElapsedDuration(row.totalElapsedSeconds) }}
                            </span>
                          </div>
                        </div>
                      </div>
                    </div>
                    <span class="badge" :data-status="historyCollectionBadge(row).status">
                      {{ historyCollectionBadge(row).label }}
                    </span>
                  </div>

                  <div class="task-progress-group">
                    <div class="progress-track">
                      <div class="progress-bar" :style="{ width: `${row.aggregateProgress}%` }"></div>
                    </div>

                    <div class="task-bottom collection-card-bottom">
                      <div class="task-progress-meta">
                        <strong class="task-progress-summary">
                          合集共 {{ row.inSectionCount }} 个视频
                        </strong>
                      </div>
                      <div class="collection-center-meta">
                        <span class="task-downloaded-bytes">
                          🕒 {{ formatTime(collectionLatestFinishedAt(row)) || historyTaskDateLabel(row.leadTask) }}
                        </span>
                        <span class="collection-enter-hint" aria-hidden="true">
                          查看详细
                        </span>
                      </div>
                      <div class="task-trailing">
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
                      </div>
                    </div>
                  </div>
                </div>
              </article>

              <!-- 独立单视频历史卡片 -->
              <article
                v-else
                class="task-list-item history-task-item"
                :class="{ selected: selectedTaskId === row.task.id }"
                @click="onSelectTask(row.task.id)"
                @dblclick="row.task.status === 'finished' && onOpenCompletedVideo(row.task)"
                @contextmenu="onOpenHistoryContextMenu($event, row.task)"
              >
                <div class="task-main">
                  <div class="task-main-head">
                    <div class="task-main-info">
                      <img
                        v-if="row.task.thumbnail"
                        :src="normalizeThumbnailUrl(row.task.thumbnail)"
                        :alt="row.task.title || '视频封面'"
                        class="task-thumb"
                        referrerpolicy="no-referrer"
                      />
                      <div v-else class="task-thumb task-thumb-placeholder">封面</div>

                      <div>
                        <p class="task-title">{{ row.task.title || row.task.url }}</p>
                        <div class="task-meta">
                          <div class="task-meta-chips">
                            <span class="task-chip chip-duration history-platform-chip">
                              <template v-if="historyTaskPlatformLogo(row.task)">
                                <img
                                  :src="historyTaskPlatformLogo(row.task)!.src"
                                  :alt="historyTaskPlatformLogo(row.task)!.alt"
                                  class="history-platform-logo"
                                />
                              </template>
                              <template v-else>
                                来源 {{ historyTaskPlatformLabel(row.task) }}
                              </template>
                            </span>
                            <span class="task-chip chip-size">大小 {{ formatBytes(row.task.totalBytes) }}</span>
                            <span class="task-chip chip-duration">时长 {{ formatDuration(row.task.duration) }}</span>
                            <span class="task-chip chip-resolution">分辨率 {{ row.task.resolution || "-" }}</span>
                            <span class="task-chip chip-container">格式 {{ row.task.container?.toUpperCase() || "-" }}</span>
                            <span class="task-chip chip-audio">音质 {{ row.task.audioQuality || "-" }}</span>
                            <span class="task-chip chip-codec">视频编码 {{ row.task.codec || "-" }}</span>
                            <span class="task-chip chip-audio-codec">音频编码 {{ row.task.audioCodec || "-" }}</span>
                            <span
                              class="task-chip chip-elapsed"
                              v-if="taskDownloadElapsedSeconds(row.task) !== undefined || row.task.elapsedSeconds !== undefined"
                            >
                              耗时 {{ taskDisplayedElapsedText(row.task) }}
                            </span>
                          </div>
                        </div>
                      </div>
                    </div>
                    <span class="badge" :data-status="row.task.status">{{ statusLabel(row.task.status) }}</span>
                  </div>

                  <div class="task-progress-group">
                    <div class="progress-track">
                      <div class="progress-bar" :style="{ width: `${Math.min(100, row.task.progress || 0)}%` }"></div>
                    </div>

                    <div class="task-bottom task-bottom-completed history-task-bottom">
                      <span class="task-downloaded-bytes task-elapsed-centered">
                        🕒 {{ formatTime(row.task.finishedAt) || historyTaskDateLabel(row.task) }}
                      </span>
                      <span class="task-downloaded-bytes task-completed-average-centered">
                        📊 平均速度 {{ taskCompletedAverageSpeedText(row.task) }}
                      </span>
                      <span class="task-downloaded-bytes task-completed-max-centered">
                        📈 最大速度 {{ taskMaxSpeedText(row.task) }}
                      </span>
                      <div class="task-trailing task-trailing-completed history-task-trailing">
                        <button
                          class="task-icon-btn history-redownload-btn"
                          title="重新下载"
                          @click.stop="onTriggerHistoryRedownload(row.task)"
                        >
                          <svg viewBox="0 0 24 24" aria-hidden="true">
                            <circle cx="12" cy="12" r="9" class="icon-duotone-fill"></circle>
                            <path d="M12 7v8"></path>
                            <path d="M8.5 12.2L12 15.8l3.5-3.6"></path>
                            <path d="M8.5 17.5h7"></path>
                          </svg>
                        </button>
                        <button
                          v-if="row.task.status === 'finished'"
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
                          class="task-icon-btn task-clear-btn"
                          title="删除当前记录"
                          @click.stop="onDeleteHistoryPageRecord(row.task.id)"
                        >
                          <svg viewBox="0 0 24 24" aria-hidden="true">
                            <rect x="4" y="5" width="16" height="14" rx="3" class="icon-duotone-fill"></rect>
                            <path d="M4 8a3 3 0 0 1 3-3h10a3 3 0 0 1 3 3v8a3 3 0 0 1-3 3H7a3 3 0 0 1-3-3V8z"></path>
                            <path d="M9.5 9.5l5 5"></path>
                            <path d="M14.5 9.5l-5 5"></path>
                          </svg>
                        </button>
                      </div>
                    </div>
                  </div>
                </div>
              </article>
            </template>
          </div>
        </section>
      </div>

      <div v-else class="progress-empty-state progress-empty-card is-history-empty">
        <div class="progress-empty-halo tone-info">
          <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.7" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
            <circle cx="12" cy="12" r="9" />
            <polyline points="12 7 12 12 15.5 14" />
          </svg>
        </div>
        <p class="progress-empty-title">当前没有符合条件的历史记录</p>
        <p class="progress-empty-desc">完成下载任务或调整上方筛选条件后，历史记录将显示在这里</p>
      </div>
    </div>
  </div>

  <!-- 历史合集目录右键菜单 -->
  <Teleport to="body">
    <div
      v-if="historyCollectionContextMenu.visible && historyCollectionContextMenu.group"
      class="context-menu task-context-menu"
      :style="{ left: `${historyCollectionContextMenu.x}px`, top: `${historyCollectionContextMenu.y}px` }"
      @click.stop
    >
      <button
        v-if="historyCollectionContextMenu.group.tasks.some((item) => item.status === 'finished')"
        type="button"
        class="context-menu-item context-menu-play"
        @click="handlePlayHistoryCollection(historyCollectionContextMenu.group)"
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
        class="context-menu-item context-menu-redownload"
        @click="handleRedownloadHistoryCollection(historyCollectionContextMenu.group)"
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
        <span class="context-menu-label">重新下载合集</span>
      </button>
      <button
        type="button"
        class="context-menu-item context-menu-open"
        @click="onOpenOutputDir(historyCollectionContextMenu.group.outputDir); closeHistoryCollectionContextMenu()"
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
        @click="handleDeleteHistoryCollection(historyCollectionContextMenu.group)"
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
    </div>
  </Teleport>
</template>
