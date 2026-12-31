<script setup lang="ts">
import { listen, type UnlistenFn } from "../../../shared/tauri/events";
import { computed, defineAsyncComponent, nextTick, onBeforeUnmount, onMounted, ref } from "vue";
const DownloadStatsDialog = defineAsyncComponent(
  () => import("../../stats/components/DownloadStatsDialog.vue")
);
import bilibiliLogo from "../../../assets/bilibili-logo.svg";
import youtubeLogo from "../../../assets/youtube-logo.svg";
import {
  extractSupportedClipboardUrl,
  isBilibiliBangumiSourceUrl,
  isBilibiliBangumiSpaceSourceUrl,
  isBilibiliFavoriteSourceUrl,
  isBilibiliFavoriteRootSourceUrl,
  isBilibiliPugvSpaceSourceUrl,
  isBilibiliSpaceSourceUrl,
  isLikelyYoutubeCollectionUrl,
  isYoutubeChannelSourceUrl,
  isYoutubePlaylistSourceUrl,
  isYoutubeSourceUrl
} from "../../downloader/utils/sourceUrls";
import { getClipboardText } from "../../../shared/tauri/preview";
import {
  clearAllClipboardHistory,
  listClipboardHistory,
  markInternalClipboardCopy,
  recordClipboardHistory,
  removeClipboardHistory,
  shouldRecordClipboardHistory
} from "../../../shared/clipboardHistory";

const AUTO_CLIPBOARD_TOGGLE_VISIBLE_STORAGE_KEY = "video_downloader.search_auto_toggle_visible";
const SEARCH_CONTEXT_MENU_WIDTH = 136;
const SEARCH_CONTEXT_MENU_HEIGHT = 40;
const autoClipboardToggleVisibleState = ref(readAutoClipboardToggleVisibleState());

function readAutoClipboardToggleVisibleState() {
  try {
    return window.localStorage.getItem(AUTO_CLIPBOARD_TOGGLE_VISIBLE_STORAGE_KEY) === "true";
  } catch {
    return false;
  }
}

const props = defineProps<{
  url: string;
  autoClipboardParsingEnabled: boolean;
  clipboardRecordMode: "all" | "bilibili" | "youtube" | "none";
  onUpdateUrl: (value: string) => void;
  onOpenDownloadDialog: () => void;
  onPasteAndParse: () => void | Promise<void>;
  onToggleAutoClipboardParsing: (value: boolean) => void;
  onUpdateClipboardRecordMode: (value: "all" | "bilibili" | "youtube" | "none") => void;
}>();

const searchInputRef = ref<HTMLInputElement | null>(null);
const clipboardPreviewDialogRef = ref<HTMLElement | null>(null);
const searchContextMenu = ref({
  visible: false,
  x: 0,
  y: 0,
});
const clipboardPreviewOpen = ref(false);
const statsDialogOpen = ref(false);
const clipboardPreviewLoading = ref(false);
const clipboardPreviewContent = ref("");
const clipboardPreviewError = ref("");
const clipboardPreviewHistory = ref(listClipboardHistory());
const copiedHistoryItemText = ref("");
let copiedHistoryItemTimer: number | null = null;
let clipboardPreviewOpenSeq = 0;
let clipboardChangedUnlisten: UnlistenFn | null = null;
const clipboardHistorySearchTerm = ref("");
const clipboardHistoryFilter = ref<"all" | "bilibili" | "youtube">("all");
const clipboardPreviewPosition = ref({ x: 0, y: 0 });
const clipboardPreviewDragging = ref(false);
const hasVideoUrl = computed(() => Boolean(extractSupportedClipboardUrl(props.url)));
const clipboardPreviewTitleEmoji = computed(() => {
  const text = clipboardPreviewContent.value.trim();
  if (!text) {
    return "📋";
  }
  if (text.includes("bilibili.com") || text.includes("b23.tv")) {
    return "📺";
  }
  if (text.includes("youtube.com") || text.includes("youtu.be")) {
    return "▶️";
  }
  if (/^https?:\/\//i.test(text)) {
    return "🔗";
  }
  return "📝";
});
const clipboardPreviewHistoryDisplay = computed(() => (
  clipboardPreviewHistory.value.map((item) => ({
    ...item,
    meta: resolveClipboardHistoryMeta(item.text)
  }))
));
const filteredClipboardPreviewHistoryDisplay = computed(() => {
  const keyword = clipboardHistorySearchTerm.value.trim().toLowerCase();
  return clipboardPreviewHistoryDisplay.value.filter((item) => {
    const normalized = item.text.toLowerCase();
    if (clipboardHistoryFilter.value === "bilibili" && !normalized.includes("bilibili.com") && !normalized.includes("b23.tv")) {
      return false;
    }
    if (clipboardHistoryFilter.value === "youtube" && !normalized.includes("youtube.com") && !normalized.includes("youtu.be")) {
      return false;
    }
    if (!keyword) {
      return true;
    }
    return normalized.includes(keyword) || item.meta?.label.toLowerCase().includes(keyword);
  });
});

function normalizeClipboardPreviewError(error: unknown) {
  const message = String(error).trim();
  if (!message) {
    return "读取剪贴板失败";
  }

  const normalized = message.toLowerCase();
  if (
    normalized.endsWith("empty")
    || normalized.includes("clipboard is empty")
    || normalized.includes("content is empty")
  ) {
    return "当前系统剪贴板为空";
  }

  return `读取剪贴板失败: ${message}`;
}

/**
 * 处理输入框。
 */
function handleInput(event: Event) {
  const target = event.target as HTMLInputElement | null;
  props.onUpdateUrl(target?.value ?? "");
}

/**
 * 处理auto剪贴板parsingchange。
 */
function handleAutoClipboardParsingChange(event: Event) {
  const target = event.target as HTMLInputElement | null;
  props.onToggleAutoClipboardParsing(Boolean(target?.checked));
}

/**
 * 聚焦到对应的输入或界面元素。
 */
function focusSearchInput() {
  searchInputRef.value?.focus();
}

/**
 * 隐藏对应的界面元素或菜单。
 */
function hideSearchContextMenu() {
  searchContextMenu.value.visible = false;
}

function handleWindowResize() {
  hideSearchContextMenu();
  if (!clipboardPreviewOpen.value) {
    return;
  }

  const { x, y } = clipboardPreviewPosition.value;
  clipboardPreviewPosition.value = clampClipboardPreviewPosition(x, y);
}

/**
 * 处理search右键菜单。
 */
function handleSearchContextMenu(event: MouseEvent) {
  event.preventDefault();
  event.stopPropagation();

  searchContextMenu.value = {
    visible: true,
    x: Math.max(8, Math.min(event.clientX, window.innerWidth - SEARCH_CONTEXT_MENU_WIDTH - 8)),
    y: Math.max(8, Math.min(event.clientY, window.innerHeight - SEARCH_CONTEXT_MENU_HEIGHT - 8)),
  };
}

async function pasteFromContextMenu() {
  hideSearchContextMenu();
  await props.onPasteAndParse();
}

/**
 * 清理搜索输入框。
 */
function clearSearchInput() {
  props.onUpdateUrl("");
  searchInputRef.value?.focus();
}

/**
 * 切换auto剪贴板visibility。
 */
function toggleAutoClipboardVisibility() {
  autoClipboardToggleVisibleState.value = !autoClipboardToggleVisibleState.value;
  try {
    window.localStorage.setItem(
      AUTO_CLIPBOARD_TOGGLE_VISIBLE_STORAGE_KEY,
      autoClipboardToggleVisibleState.value ? "true" : "false"
    );
  } catch {
    // Ignore storage failures and keep the in-memory state.
  }
}

let clipboardPreviewDragPointerId: number | null = null;
let clipboardPreviewDragOffsetX = 0;
let clipboardPreviewDragOffsetY = 0;

function clampClipboardPreviewPosition(x: number, y: number) {
  const dialog = clipboardPreviewDialogRef.value;
  if (!dialog) {
    return { x, y };
  }

  const width = dialog.offsetWidth;
  const height = dialog.offsetHeight;
  const minX = 16;
  const minY = 16;
  const maxX = Math.max(minX, window.innerWidth - width - 16);
  const maxY = Math.max(minY, window.innerHeight - height - 16);

  return {
    x: Math.min(Math.max(x, minX), maxX),
    y: Math.min(Math.max(y, minY), maxY)
  };
}

function centerClipboardPreviewDialog() {
  const dialog = clipboardPreviewDialogRef.value;
  if (!dialog) {
    return;
  }

  const x = (window.innerWidth - dialog.offsetWidth) / 2;
  const y = (window.innerHeight - dialog.offsetHeight) * 0.32;
  clipboardPreviewPosition.value = clampClipboardPreviewPosition(x, y);
}

function handleClipboardPreviewPointerMove(event: PointerEvent) {
  if (!clipboardPreviewDragging.value || clipboardPreviewDragPointerId !== event.pointerId) {
    return;
  }

  clipboardPreviewPosition.value = clampClipboardPreviewPosition(
    event.clientX - clipboardPreviewDragOffsetX,
    event.clientY - clipboardPreviewDragOffsetY
  );
}

function stopClipboardPreviewDragging() {
  clipboardPreviewDragging.value = false;
  clipboardPreviewDragPointerId = null;
}

function handleClipboardPreviewPointerUp(event: PointerEvent) {
  if (clipboardPreviewDragPointerId !== event.pointerId) {
    return;
  }

  stopClipboardPreviewDragging();
}

function startClipboardPreviewDrag(event: PointerEvent) {
  if (event.button !== 0) {
    return;
  }

  const dialog = clipboardPreviewDialogRef.value;
  if (!dialog) {
    return;
  }

  clipboardPreviewDragging.value = true;
  clipboardPreviewDragPointerId = event.pointerId;
  clipboardPreviewDragOffsetX = event.clientX - clipboardPreviewPosition.value.x;
  clipboardPreviewDragOffsetY = event.clientY - clipboardPreviewPosition.value.y;
}

async function openClipboardPreview() {
  const seq = ++clipboardPreviewOpenSeq;
  clipboardPreviewOpen.value = true;
  clipboardPreviewLoading.value = true;
  clipboardPreviewError.value = "";
  clipboardPreviewContent.value = "";
  await nextTick();
  if (!clipboardPreviewOpen.value || seq !== clipboardPreviewOpenSeq) {
    return;
  }
  centerClipboardPreviewDialog();
  try {
    const text = await getClipboardText();
    if (!clipboardPreviewOpen.value || seq !== clipboardPreviewOpenSeq) {
      return;
    }
    clipboardPreviewContent.value = text.trim();
    const supportedUrl = extractSupportedClipboardUrl(text);
    if (supportedUrl && shouldRecordClipboardHistory(supportedUrl, props.clipboardRecordMode)) {
      recordClipboardHistory(supportedUrl);
    }
    clipboardPreviewHistory.value = listClipboardHistory();
  } catch (error) {
    if (!clipboardPreviewOpen.value || seq !== clipboardPreviewOpenSeq) {
      return;
    }
    clipboardPreviewError.value = normalizeClipboardPreviewError(error);
    clipboardPreviewHistory.value = listClipboardHistory();
  } finally {
    if (seq === clipboardPreviewOpenSeq) {
      clipboardPreviewLoading.value = false;
    }
  }
}

function closeClipboardPreview() {
  clipboardPreviewOpenSeq += 1;
  stopClipboardPreviewDragging();
  clipboardPreviewOpen.value = false;
}

function handleClipboardHistorySearchInput(event: Event) {
  const target = event.target as HTMLInputElement | null;
  clipboardHistorySearchTerm.value = target?.value ?? "";
}

function handleClipboardRecordModeChange(event: Event) {
  const target = event.target as HTMLSelectElement | null;
  const value = target?.value;
  if (value === "all" || value === "bilibili" || value === "youtube" || value === "none") {
    props.onUpdateClipboardRecordMode(value);
  }
}

async function copyClipboardHistoryItem(text: string) {
  try {
    markInternalClipboardCopy(text);
    await navigator.clipboard.writeText(text);
    copiedHistoryItemText.value = text;
    if (copiedHistoryItemTimer !== null) {
      window.clearTimeout(copiedHistoryItemTimer);
    }
    copiedHistoryItemTimer = window.setTimeout(() => {
      copiedHistoryItemText.value = "";
      copiedHistoryItemTimer = null;
    }, 1800);
  } catch (error) {
    clipboardPreviewError.value = `复制失败: ${String(error)}`;
  }
}

function applyClipboardHistoryItem(text: string) {
  props.onUpdateUrl(text);
  closeClipboardPreview();
  void nextTick(() => {
    searchInputRef.value?.focus();
  });
}

async function applyAndParseClipboardHistoryItem(text: string) {
  props.onUpdateUrl(text);
  closeClipboardPreview();
  await nextTick();
  props.onOpenDownloadDialog();
}

function clearClipboardHistoryItem(text: string) {
  removeClipboardHistory(text);
  clipboardPreviewHistory.value = listClipboardHistory();
}

function clearAllClipboardHistoryItems() {
  clearAllClipboardHistory();
  clipboardPreviewHistory.value = [];
}

function resolveClipboardHistoryMeta(url: string) {
  if (isBilibiliPugvSpaceSourceUrl(url)) {
    return { logo: bilibiliLogo, logoAlt: "B站 logo", label: "个人课题链接" };
  }
  if (isBilibiliBangumiSpaceSourceUrl(url)) {
    return { logo: bilibiliLogo, logoAlt: "B站 logo", label: "个人追番追剧链接" };
  }
  if (isBilibiliFavoriteRootSourceUrl(url)) {
    return { logo: bilibiliLogo, logoAlt: "B站 logo", label: "收藏夹根页链接" };
  }
  if (isBilibiliFavoriteSourceUrl(url)) {
    if (url.toLowerCase().includes("space.bilibili.com/") && url.toLowerCase().includes("/favlist")) {
      return { logo: bilibiliLogo, logoAlt: "B站 logo", label: "UP空间个人收藏链接" };
    }
    return { logo: bilibiliLogo, logoAlt: "B站 logo", label: "个人收藏链接" };
  }
  if (isBilibiliSpaceSourceUrl(url) && url.toLowerCase().includes("/lists")) {
    return { logo: bilibiliLogo, logoAlt: "B站 logo", label: "UP空间合集和系列链接" };
  }
  if (isBilibiliSpaceSourceUrl(url)) {
    return { logo: bilibiliLogo, logoAlt: "B站 logo", label: "UP空间链接" };
  }
  if (isBilibiliBangumiSourceUrl(url)) {
    if (url.toLowerCase().includes("/cheese/")) {
      return { logo: bilibiliLogo, logoAlt: "B站 logo", label: "课堂课程链接" };
    }
    return { logo: bilibiliLogo, logoAlt: "B站 logo", label: "番剧链接" };
  }
  if (url.includes("bilibili.com") || url.includes("b23.tv")) {
    return { logo: bilibiliLogo, logoAlt: "B站 logo", label: "单条视频链接" };
  }
  if (isYoutubeChannelSourceUrl(url)) {
    if (url.toLowerCase().includes("/shorts")) {
      return { logo: youtubeLogo, logoAlt: "YouTube logo", label: "频道 Shorts 链接" };
    }
    if (url.toLowerCase().includes("/playlists")) {
      return { logo: youtubeLogo, logoAlt: "YouTube logo", label: "频道播放列表链接" };
    }
    if (url.toLowerCase().includes("/videos")) {
      return { logo: youtubeLogo, logoAlt: "YouTube logo", label: "频道视频链接" };
    }
    return { logo: youtubeLogo, logoAlt: "YouTube logo", label: "频道链接" };
  }
  if (isYoutubePlaylistSourceUrl(url) || isLikelyYoutubeCollectionUrl(url)) {
    return { logo: youtubeLogo, logoAlt: "YouTube logo", label: "播放列表链接" };
  }
  if (isYoutubeSourceUrl(url) && url.toLowerCase().includes("/shorts/")) {
    return { logo: youtubeLogo, logoAlt: "YouTube logo", label: "单条 Shorts 链接" };
  }
  if (isYoutubeSourceUrl(url)) {
    return { logo: youtubeLogo, logoAlt: "YouTube logo", label: "单条视频链接" };
  }
  return null;
}

onMounted(() => {
  window.addEventListener("click", hideSearchContextMenu);
  window.addEventListener("contextmenu", hideSearchContextMenu);
  window.addEventListener("scroll", hideSearchContextMenu, true);
  window.addEventListener("resize", handleWindowResize);
  window.addEventListener("pointermove", handleClipboardPreviewPointerMove);
  window.addEventListener("pointerup", handleClipboardPreviewPointerUp);
  window.addEventListener("pointercancel", handleClipboardPreviewPointerUp);
  void listen<string>("clipboard://changed", (event) => {
    if (!clipboardPreviewOpen.value) {
      return;
    }
    const text = (event.payload ?? "").trim();
    clipboardPreviewContent.value = text;
    clipboardPreviewError.value = "";
    const supportedUrl = extractSupportedClipboardUrl(text);
    if (supportedUrl && shouldRecordClipboardHistory(supportedUrl, props.clipboardRecordMode)) {
      recordClipboardHistory(supportedUrl);
    }
    clipboardPreviewHistory.value = listClipboardHistory();
  }).then((unlisten) => {
    if (searchPageUnmounted) {
      unlisten();
      return;
    }
    clipboardChangedUnlisten = unlisten;
  }).catch(() => {});
});

let searchPageUnmounted = false;

onBeforeUnmount(() => {
  searchPageUnmounted = true;
  window.removeEventListener("click", hideSearchContextMenu);
  window.removeEventListener("contextmenu", hideSearchContextMenu);
  window.removeEventListener("scroll", hideSearchContextMenu, true);
  window.removeEventListener("resize", handleWindowResize);
  window.removeEventListener("pointermove", handleClipboardPreviewPointerMove);
  window.removeEventListener("pointerup", handleClipboardPreviewPointerUp);
  window.removeEventListener("pointercancel", handleClipboardPreviewPointerUp);
  clipboardChangedUnlisten?.();
  clipboardChangedUnlisten = null;
  if (copiedHistoryItemTimer !== null) {
    window.clearTimeout(copiedHistoryItemTimer);
    copiedHistoryItemTimer = null;
  }
});
</script>

<template>
  <section class="page-grid search-page">
    <div class="search-auto-toggle-corner">
      <button
        class="search-auto-toggle-arrow"
        type="button"
        :aria-expanded="autoClipboardToggleVisibleState"
        :title="autoClipboardToggleVisibleState ? '隐藏剪贴板开关' : '显示剪贴板开关'"
        @click="toggleAutoClipboardVisibility"
      >
        <span :class="{ collapsed: !autoClipboardToggleVisibleState }"></span>
      </button>

      <label v-show="autoClipboardToggleVisibleState" class="search-auto-toggle">
        <input
          :checked="autoClipboardParsingEnabled"
          type="checkbox"
          @change="handleAutoClipboardParsingChange"
        />
        <span class="search-auto-toggle-text">自动读取剪贴板链接</span>
      </label>

      <button
        v-show="autoClipboardToggleVisibleState"
        class="search-clipboard-preview-btn"
        type="button"
        @click="openClipboardPreview"
      >
        查看剪贴板内容
      </button>
    </div>

    <div class="search-page-center">
      <div class="search-center-stack">
          <p class="search-title" aria-label="优哔Down">
            <span class="search-title-you">优</span><span class="search-title-bi">哔</span><span class="search-title-down">Down</span>
          </p>

        <div class="search-box-shell" @click="focusSearchInput" @contextmenu="handleSearchContextMenu">
          <button class="search-paste-inline-btn" type="button" @click="onPasteAndParse">
            粘贴链接
          </button>
          <input
            ref="searchInputRef"
            :value="url"
            class="search-main-input"
            placeholder=""
            @input="handleInput"
            @keydown.enter.prevent="onOpenDownloadDialog"
          />
          <div class="search-box-actions">
            <button
              v-if="hasVideoUrl"
              class="search-clear-btn"
              type="button"
              title="清空链接"
              aria-label="清空链接"
              @click.stop="clearSearchInput"
            >
              <svg class="search-clear-x-icon" viewBox="0 0 24 24" aria-hidden="true">
                <circle class="clear-ring" cx="12" cy="12" r="8"></circle>
                <path class="clear-x" d="M9 9l6 6M15 9l-6 6"></path>
              </svg>
            </button>
            <button
              class="search-icon-btn"
              type="button"
              :disabled="!url"
              title="开始解析"
              @click.stop="onOpenDownloadDialog"
            >
              <svg viewBox="0 0 24 24" aria-hidden="true">
                <circle cx="11" cy="11" r="6"></circle>
                <path d="M20 20l-4.2-4.2"></path>
              </svg>
            </button>
          </div>
        </div>
      </div>
    </div>

    <div class="search-stats-entry-wrap">
      <button
        class="search-stats-entry-btn"
        type="button"
        title="查看下载统计与流量图表"
        @click="statsDialogOpen = true"
      >
        <span class="search-stats-entry-icon" aria-hidden="true">📊</span>
        <span class="search-stats-entry-label">下载统计</span>
      </button>
    </div>

    <DownloadStatsDialog
      v-if="statsDialogOpen"
      :on-close="() => { statsDialogOpen = false; }"
    />

    <Teleport to="body">
      <div
        v-if="searchContextMenu.visible"
        class="context-menu search-context-menu"
        :style="{ left: `${searchContextMenu.x}px`, top: `${searchContextMenu.y}px` }"
        @click.stop
        @contextmenu.prevent.stop
      >
        <button class="context-menu-item context-menu-paste" type="button" @click="pasteFromContextMenu">
          粘贴链接
        </button>
      </div>

      <div
        v-if="clipboardPreviewOpen"
        class="search-clipboard-preview-backdrop"
        @click="closeClipboardPreview"
      >
        <div
          ref="clipboardPreviewDialogRef"
          class="search-clipboard-preview-dialog"
          :style="{ left: `${clipboardPreviewPosition.x}px`, top: `${clipboardPreviewPosition.y}px` }"
          @click.stop
        >
          <div class="search-clipboard-preview-head" @pointerdown="startClipboardPreviewDrag">
            <strong>{{ clipboardPreviewTitleEmoji }} 剪贴板内容</strong>
            <button
              class="search-clipboard-preview-close"
              type="button"
              aria-label="关闭剪贴板内容弹窗"
              @pointerdown.stop
              @click="closeClipboardPreview"
            >
              关闭
            </button>
          </div>
          <div class="search-clipboard-preview-body">
            <p v-if="clipboardPreviewLoading" class="search-clipboard-preview-status">正在读取剪贴板...</p>
            <p v-else-if="clipboardPreviewError" class="search-clipboard-preview-status is-error">
              {{ clipboardPreviewError }}
            </p>
            <template v-else>
              <p v-if="!clipboardPreviewContent" class="search-clipboard-preview-status">
                剪贴板为空
              </p>
              <pre v-else class="search-clipboard-preview-content">{{ clipboardPreviewContent }}</pre>

                <div class="search-clipboard-history">
                  <div class="search-clipboard-history-head">
                    <span class="search-clipboard-history-head-note">
                      只记录B站和Youtube复制的链接，数据是放到内存，重启将消失，数据上限200条
                    </span>
                    <span class="search-clipboard-history-head-actions">
                      <span class="search-clipboard-history-head-count">{{ filteredClipboardPreviewHistoryDisplay.length }} 条</span>
                      <span class="search-clipboard-history-head-divider">|</span>
                      <button
                        class="search-clipboard-history-head-clear"
                        type="button"
                        @click="clearAllClipboardHistoryItems"
                      >
                        清空全部
                      </button>
                    </span>
                  </div>
                  <div class="search-clipboard-history-toolbar">
                    <input
                      :value="clipboardHistorySearchTerm"
                      class="search-clipboard-history-search"
                      type="text"
                      placeholder="搜索相关链接"
                      @input="handleClipboardHistorySearchInput"
                    />
                    <select v-model="clipboardHistoryFilter" class="search-clipboard-history-filter">
                      <option value="all">全部链接</option>
                      <option value="bilibili">B站链接</option>
                      <option value="youtube">Youtube链接</option>
                    </select>
                    <select
                      :value="clipboardRecordMode"
                      class="search-clipboard-history-filter search-clipboard-history-record-mode"
                      @change="handleClipboardRecordModeChange"
                    >
                      <option value="all">全部记录</option>
                      <option value="bilibili">只记录B站</option>
                      <option value="youtube">只记录YouTube</option>
                      <option value="none">全部不记录</option>
                    </select>
                  </div>
                  <div v-if="filteredClipboardPreviewHistoryDisplay.length > 0" class="search-clipboard-history-list">
                    <button
                    v-for="item in filteredClipboardPreviewHistoryDisplay"
                    :key="`${item.recordedAt}-${item.text}`"
                    class="search-clipboard-history-item"
                    type="button"
                    @click="clipboardPreviewContent = item.text"
                  >
                    <span class="search-clipboard-history-meta">
                      <span class="search-clipboard-history-meta-main">
                        <span class="search-clipboard-history-time">{{ new Date(item.recordedAt).toLocaleTimeString() }}</span>
                        <span v-if="item.meta" class="search-clipboard-history-kind">
                          <img
                            :src="item.meta.logo"
                            :alt="item.meta.logoAlt"
                            class="search-clipboard-history-kind-logo"
                          />
                          <span>{{ item.meta.label }}</span>
                        </span>
                      </span>
                      <span class="search-clipboard-history-actions">
                        <button
                          class="search-clipboard-history-action"
                          type="button"
                          @click.stop="copyClipboardHistoryItem(item.text)"
                        >
                          {{ copiedHistoryItemText === item.text ? "已复制" : "复制" }}
                        </button>
                        <button
                          class="search-clipboard-history-action"
                          type="button"
                          @click.stop="applyClipboardHistoryItem(item.text)"
                        >
                          应用
                        </button>
                        <button
                          class="search-clipboard-history-action"
                          type="button"
                          @click.stop="applyAndParseClipboardHistoryItem(item.text)"
                        >
                          应用并解析
                        </button>
                        <button
                          class="search-clipboard-history-action"
                          type="button"
                          @click.stop="clearClipboardHistoryItem(item.text)"
                        >
                          清除
                        </button>
                      </span>
                    </span>
                    <span class="search-clipboard-history-text">{{ item.text }}</span>
                  </button>
                </div>
                  <p v-else class="search-clipboard-history-empty">暂无匹配记录</p>
              </div>
            </template>
          </div>
        </div>
      </div>
    </Teleport>
  </section>
</template>

<style scoped src="./SearchPageRealtimeClean.css"></style>
