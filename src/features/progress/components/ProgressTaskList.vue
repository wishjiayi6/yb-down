<script setup lang="ts">
import type { DownloadStatus, DownloadTask, ProgressSection } from "../../downloader/types";
import { resolveFailedAccessBadge } from "../../downloader/utils/formatters";

defineProps<{
  progressSection: ProgressSection;
  visibleTasks: DownloadTask[];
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
</script>

<template>
  <div v-if="visibleTasks.length" class="task-list">
    <article
      v-for="item in renderedVisibleTasks"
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
                    v-if="progressSection !== 'completed' && progressSection !== 'failed'"
                    v-show="progressSection !== 'downloading'"
                    class="task-chip chip-max-speed"
                  >
                    📈 最大速度 {{ taskMaxSpeedText(item) }}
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
    <div v-if="remainingVisibleTaskCount > 0" class="task-list-load-more">
      <button type="button" class="task-list-load-more-btn" @click="onLoadMoreVisibleTasks">
        加载更多（剩余 {{ remainingVisibleTaskCount }} 条）
      </button>
    </div>
  </div>
  <p
    v-else
    class="placeholder"
    :class="{ 'progress-empty-state': progressSection === 'downloading' || progressSection === 'completed' || progressSection === 'failed' }"
  >
    {{
      progressSection === "downloading"
        ? "当前没有进行中的下载任务。"
        : progressSection === "completed"
          ? "当前没有已完成的记录。"
          : "当前没有下载失败的记录。"
    }}
  </p>
</template>
