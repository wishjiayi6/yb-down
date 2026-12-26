<script setup lang="ts">
import type { DownloadStatus, DownloadTask } from "../../downloader/types";

export interface HistoryTaskGroup {
  key: string;
  label: string;
  items: DownloadTask[];
  summaryItems: DownloadTask[];
  summaryText?: string;
}

defineProps<{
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
</script>

<template>
  <div class="history-toolbar">
    <label class="history-search-field">
      <span>搜索</span>
      <input
        :value="historySearch"
        type="text"
        placeholder="按标题、链接、目录搜索"
        @input="onUpdateHistorySearch(($event.target as HTMLInputElement).value)"
      />
    </label>

    <button type="button" class="history-filter-dialog-btn" @click="onOpenHistoryFilterDialog">
      <svg viewBox="0 0 24 24" aria-hidden="true">
        <path d="M4 6h16"></path>
        <path d="M7 12h10"></path>
        <path d="M10 18h4"></path>
      </svg>
      <span>条件筛选</span>
      <strong v-if="historyActiveFilterCount > 0">{{ historyActiveFilterCount }}</strong>
    </button>

    <label class="search-auto-toggle history-record-write-toggle">
      <span class="search-auto-toggle-control">
        <input
          :checked="disableDownloadRecordWrite"
          type="checkbox"
          @change="onUpdateDisableDownloadRecordWrite(($event.target as HTMLInputElement).checked)"
        />
      </span>
      <span class="search-auto-toggle-text">停止记录下载</span>
    </label>
  </div>

  <div v-if="historyPageLoading" class="history-loading-state">
    <span class="loading-spinner" aria-hidden="true"></span>
    <span class="helper-text">正在加载历史...</span>
  </div>
  <p v-else-if="historyPageError" class="placeholder progress-empty-state">{{ historyPageError }}</p>
  <div v-else-if="paginatedHistoryTasks.length" class="history-group-stack">
    <section
      v-for="group in historyGroups"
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
        <article
          v-for="item in group.items"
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
    </section>
  </div>
  <p v-else class="placeholder progress-empty-state">当前没有符合条件的历史记录。</p>
</template>
