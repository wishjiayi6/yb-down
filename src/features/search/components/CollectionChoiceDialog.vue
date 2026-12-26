<script setup lang="ts">
import { computed, nextTick, onBeforeUnmount, onMounted, ref, watch } from "vue";
import bilibiliLogo from "../../../assets/bilibili-logo.svg";
import youtubeLogo from "../../../assets/youtube-logo.svg";
import CollectionGroupIcon from "../../download/components/CollectionGroupIcon.vue";
import type {
  BilibiliFavoriteParseScope,
  BilibiliSpaceParseScope,
  YoutubeChannelParseScope
} from "../../downloader/types";

const props = defineProps<{
  open: boolean;
  url?: string;
  mode?: "collection" | "youtubeChannel" | "bilibiliSpace" | "bilibiliFavorite";
  title?: string;
  entryCount?: number;
  probing?: boolean;
  onClose: () => void;
  onConfirmSingle: () => void;
  onConfirmCollection: () => void;
  onConfirmYoutubeChannelScope?: (scope: YoutubeChannelParseScope) => void;
  onConfirmBilibiliSpaceScope?: (scope: BilibiliSpaceParseScope) => void;
  onConfirmBilibiliFavoriteScope?: (scope: BilibiliFavoriteParseScope) => void;
}>();

const selectedMode = ref<
  "single" | "collection" | YoutubeChannelParseScope | BilibiliSpaceParseScope | BilibiliFavoriteParseScope
>("single");
const panelRef = ref<HTMLElement | null>(null);
const panelPosition = ref({ x: 0, y: 0 });
const dragging = ref(false);
let dragPointerId: number | null = null;
let dragOffsetX = 0;
let dragOffsetY = 0;

watch(
  () => props.open,
  async (open) => {
    if (open) {
      selectedMode.value = props.mode === "youtubeChannel"
        ? "all"
        : props.mode === "bilibiliSpace"
          ? "all"
          : props.mode === "bilibiliFavorite"
            ? "created"
          : "single";
      await nextTick();
      centerPanel();
    }
  }
);

const isYoutubeChoice = computed(() => {
  const normalized = props.url?.trim().toLowerCase() || "";
  return normalized.includes("youtube.com") || normalized.includes("youtu.be");
});

const entryCountLabel = computed(() => {
  if (typeof props.entryCount === "number" && props.entryCount > 0) {
    return String(props.entryCount);
  }
  return isYoutubeChoice.value ? "集合" : "多";
});

const isYoutubeChannelChoice = computed(() => props.mode === "youtubeChannel");
const isBilibiliSpaceChoice = computed(() => props.mode === "bilibiliSpace");
const isBilibiliFavoriteChoice = computed(() => props.mode === "bilibiliFavorite");
const isCollectionChoice = computed(
  () => !isYoutubeChannelChoice.value && !isBilibiliSpaceChoice.value && !isBilibiliFavoriteChoice.value
);
const platformBrand = computed(() => (
  isBilibiliSpaceChoice.value
    || isBilibiliFavoriteChoice.value
    ? {
      name: "B站",
      logo: bilibiliLogo,
      logoAlt: "B站 logo",
    }
    : isYoutubeChannelChoice.value
      ? {
        name: "YouTube",
        logo: youtubeLogo,
        logoAlt: "YouTube logo",
      }
      : isYoutubeChoice.value
        ? {
          name: "YouTube",
          logo: youtubeLogo,
          logoAlt: "YouTube logo",
        }
        : {
          name: "B站",
          logo: bilibiliLogo,
          logoAlt: "B站 logo",
        }
));
const headlineLogoBrand = computed(() => (
  isCollectionChoice.value || isBilibiliSpaceChoice.value || isYoutubeChannelChoice.value
    || isBilibiliFavoriteChoice.value
    ? platformBrand.value
    : null
));
const showCompactCollectionLayout = computed(() => isCollectionChoice.value);
const choiceHeadline = computed(() => (
  isYoutubeChannelChoice.value ? "检测到 YouTube 频道"
    : isBilibiliSpaceChoice.value ? "检测到 B站 UP 空间"
      : isBilibiliFavoriteChoice.value ? "检测到 B站收藏夹根页"
      : "检测到合集链接"
));
const collectionEntryUnitLabel = computed(() => (
  isCollectionChoice.value && isYoutubeChoice.value ? "视频" : "条视频"
));
const panelStyle = computed(() => ({
  left: `${panelPosition.value.x}px`,
  top: `${panelPosition.value.y}px`,
}));

function clampPanelPosition(nextX: number, nextY: number) {
  const panel = panelRef.value;
  const panelWidth = panel?.offsetWidth ?? 720;
  const panelHeight = panel?.offsetHeight ?? 520;
  const minX = 16;
  const minY = 16;
  const maxX = Math.max(minX, window.innerWidth - panelWidth - 16);
  const maxY = Math.max(minY, window.innerHeight - panelHeight - 16);

  return {
    x: Math.min(Math.max(minX, nextX), maxX),
    y: Math.min(Math.max(minY, nextY), maxY),
  };
}

function centerPanel() {
  const panel = panelRef.value;
  if (!panel) return;

  panelPosition.value = clampPanelPosition(
    Math.round((window.innerWidth - panel.offsetWidth) / 2),
    Math.round((window.innerHeight - panel.offsetHeight) / 2),
  );
}

function handleWindowResize() {
  panelPosition.value = clampPanelPosition(panelPosition.value.x, panelPosition.value.y);
}

function stopDragging() {
  dragging.value = false;
  dragPointerId = null;
}

function handlePointerMove(event: PointerEvent) {
  if (!dragging.value || event.pointerId !== dragPointerId) return;
  panelPosition.value = clampPanelPosition(
    event.clientX - dragOffsetX,
    event.clientY - dragOffsetY,
  );
}

function handlePointerUp(event: PointerEvent) {
  if (event.pointerId !== dragPointerId) return;
  stopDragging();
}

function handleDragStart(event: PointerEvent) {
  const target = event.target as HTMLElement | null;
  if (!target || target.closest("button, input, label, small, strong")) {
    return;
  }

  const panel = panelRef.value;
  if (!panel) return;

  const rect = panel.getBoundingClientRect();
  dragging.value = true;
  dragPointerId = event.pointerId;
  dragOffsetX = event.clientX - rect.left;
  dragOffsetY = event.clientY - rect.top;
  panel.setPointerCapture?.(event.pointerId);
  event.preventDefault();
}

function confirmCurrentChoice() {
  if (isYoutubeChannelChoice.value) {
    props.onConfirmYoutubeChannelScope?.(selectedMode.value as YoutubeChannelParseScope);
    return;
  }
  if (isBilibiliSpaceChoice.value) {
    props.onConfirmBilibiliSpaceScope?.(selectedMode.value as BilibiliSpaceParseScope);
    return;
  }
  if (isBilibiliFavoriteChoice.value) {
    props.onConfirmBilibiliFavoriteScope?.(selectedMode.value as BilibiliFavoriteParseScope);
    return;
  }

  if (selectedMode.value === "single") {
    props.onConfirmSingle();
    return;
  }

  props.onConfirmCollection();
}

onMounted(() => {
  window.addEventListener("pointermove", handlePointerMove);
  window.addEventListener("pointerup", handlePointerUp);
  window.addEventListener("resize", handleWindowResize);
});

onBeforeUnmount(() => {
  window.removeEventListener("pointermove", handlePointerMove);
  window.removeEventListener("pointerup", handlePointerUp);
  window.removeEventListener("resize", handleWindowResize);
});
</script>

<template>
  <div v-if="open" class="confirm-backdrop" @click="onClose">
    <div
      ref="panelRef"
      class="confirm-panel collection-choice-panel"
      :class="{ dragging, 'is-compact': showCompactCollectionLayout, 'is-favorite-choice': isBilibiliFavoriteChoice }"
      :style="panelStyle"
      @click.stop
    >
      <div
        v-if="platformBrand && !isCollectionChoice && !isBilibiliSpaceChoice && !isYoutubeChannelChoice && !isBilibiliFavoriteChoice"
        class="dialog-platform-badge dialog-platform-badge-top"
      >
        <img :src="platformBrand.logo" :alt="platformBrand.logoAlt" class="dialog-platform-badge-logo" />
      </div>
      <div class="collection-choice-head dialog-drag-region" :class="{ 'is-compact': showCompactCollectionLayout }" @pointerdown="handleDragStart">
        <div class="collection-choice-headline">
          <div v-if="headlineLogoBrand" class="dialog-platform-badge">
            <img :src="headlineLogoBrand.logo" :alt="headlineLogoBrand.logoAlt" class="dialog-platform-badge-logo" />
          </div>
          <p class="section-label" :class="{ 'is-strong': isBilibiliSpaceChoice }">{{ choiceHeadline }}</p>
        </div>
        <p v-if="!isBilibiliFavoriteChoice && !isYoutubeChannelChoice && !isBilibiliSpaceChoice" class="helper-text">
          该链接当前识别到
          <strong>{{ entryCountLabel }}</strong>
          {{ collectionEntryUnitLabel }}，请选择下载当前单个视频还是整个合集。
        </p>
      </div>

      <div
        class="radio-grid collection-choice-grid"
        :class="{ 'is-compact': showCompactCollectionLayout, 'is-favorite-choice': isBilibiliFavoriteChoice }"
      >
        <template v-if="isYoutubeChannelChoice">
          <label class="radio-card">
            <input v-model="selectedMode" type="radio" value="all" />
            <span>
              <strong class="choice-option-title">
                <CollectionGroupIcon kind="yt-home" />
                解析全部所有视频
              </strong>
              <small>普通视频、Shorts 和播放列表视频一起解析。</small>
            </span>
          </label>
          <label class="radio-card">
            <input v-model="selectedMode" type="radio" value="videos" />
            <span>
              <strong class="choice-option-title">
                <CollectionGroupIcon kind="yt-video" />
                解析全部单条视频
              </strong>
              <small>只解析频道视频页里的普通视频。</small>
            </span>
          </label>
          <label class="radio-card">
            <input v-model="selectedMode" type="radio" value="shorts" />
            <span>
              <strong class="choice-option-title">
                <CollectionGroupIcon kind="shorts" />
                解析全部 Shorts 视频
              </strong>
              <small>只解析频道 Shorts 页里的视频。</small>
            </span>
          </label>
          <label class="radio-card">
            <input v-model="selectedMode" type="radio" value="playlists" />
            <span>
              <strong class="choice-option-title">
                <CollectionGroupIcon kind="yt-playlist" />
                解析全部播放列表
              </strong>
              <small>只解析频道播放列表里的视频内容。</small>
            </span>
          </label>
        </template>
        <template v-else-if="isBilibiliSpaceChoice">
          <label class="radio-card">
            <input v-model="selectedMode" type="radio" value="all" />
            <span>
              <strong class="choice-option-title">
                <CollectionGroupIcon kind="home" />
                解析全部所有视频
              </strong>
              <small>投稿视频、合集视频和系列视频一起解析。</small>
            </span>
          </label>
          <label class="radio-card">
            <input v-model="selectedMode" type="radio" value="videos" />
            <span>
              <strong class="choice-option-title">
                <CollectionGroupIcon kind="video" />
                解析全部投稿视频
              </strong>
              <small>只解析 UP 空间里的投稿视频。</small>
            </span>
          </label>
          <label class="radio-card">
            <input v-model="selectedMode" type="radio" value="collections" />
            <span>
              <strong class="choice-option-title">
                <CollectionGroupIcon kind="collection" />
                解析全部集合视频
              </strong>
              <small>只解析合集展开后的视频内容。</small>
            </span>
          </label>
          <label class="radio-card">
            <input v-model="selectedMode" type="radio" value="series" />
            <span>
              <strong class="choice-option-title">
                <CollectionGroupIcon kind="collection" />
                解析全部系列视频
              </strong>
              <small>只解析系列/season 下的视频内容。</small>
            </span>
          </label>
        </template>
        <template v-else-if="isBilibiliFavoriteChoice">
          <label class="radio-card">
            <input v-model="selectedMode" type="radio" value="created" />
            <span>
              <strong class="choice-option-title">
                <CollectionGroupIcon kind="favorite" />
                解析 TA创建的收藏夹
              </strong>
              <small>只解析这个 UP 自己创建的收藏夹内容。</small>
            </span>
          </label>
          <label class="radio-card">
            <input v-model="selectedMode" type="radio" value="followed" />
            <span>
              <strong class="choice-option-title">
                <CollectionGroupIcon kind="collection" />
                解析 TA追的合集/收藏夹
              </strong>
              <small>只解析这个 UP 追的合集和收藏夹内容。</small>
            </span>
          </label>
        </template>
        <template v-else>
        <label class="radio-card" :class="{ 'is-compact': showCompactCollectionLayout }">
          <input v-model="selectedMode" type="radio" value="single" />
          <span>
            <strong class="choice-option-title">
              <CollectionGroupIcon :kind="isYoutubeChoice ? 'yt-video' : 'video'" />
              下载单个视频
            </strong>
            <small>沿用当前下载流程，只处理当前视频。</small>
          </span>
        </label>
        <label class="radio-card" :class="{ 'is-compact': showCompactCollectionLayout }">
          <input v-model="selectedMode" type="radio" value="collection" />
          <span>
            <strong class="choice-option-title">
              <CollectionGroupIcon :kind="isYoutubeChoice ? 'yt-playlist' : 'collection'" />
              下载整个合集
            </strong>
            <small>继续解析合集列表，并在下载窗口展示已解析的视频列表。</small>
          </span>
        </label>
        </template>
      </div>

      <div class="inline-actions">
        <button type="button" class="ghost-btn" @click="onClose">取消</button>
        <button type="button" class="primary-btn" @click="confirmCurrentChoice">
          {{ isYoutubeChannelChoice || isBilibiliSpaceChoice || isBilibiliFavoriteChoice ? "开始解析" : selectedMode === "single" ? "继续下载单个视频" : "继续下载整个合集" }}
        </button>
      </div>
    </div>
  </div>
</template>

<style scoped>
.confirm-backdrop {
  position: fixed;
  inset: 0;
  z-index: 1200;
  background: rgba(3, 7, 14, 0.68);
}

.collection-choice-panel {
  position: fixed;
  width: min(740px, calc(100vw - 28px));
  max-height: calc(100vh - 32px);
  overflow: auto;
  padding: 20px;
  border: 1px solid var(--panel-border);
  border-radius: 0;
  background: var(--app-bg);
  box-shadow: var(--shadow-soft);
  cursor: default;
}

.collection-choice-panel.is-compact {
  width: min(500px, calc(100vw - 24px));
  padding: 16px;
  border-radius: 0;
}

.collection-choice-panel.is-favorite-choice {
  width: min(460px, calc(100vw - 28px));
}

.dialog-platform-badge {
  display: inline-flex;
  align-items: center;
  justify-content: center;
  flex: 0 0 auto;
  padding: 6px 8px;
  border-radius: 999px;
  background: var(--ghost-btn-bg);
  box-shadow: inset 0 0 0 1px var(--ghost-btn-border);
}

.dialog-platform-badge-top {
  align-self: flex-start;
  margin-bottom: 14px;
}

.dialog-platform-badge-logo {
  width: 17px;
  height: 17px;
  object-fit: contain;
}

.collection-choice-headline {
  display: flex;
  align-items: center;
  gap: 10px;
}

.section-label {
  margin: 0;
  color: var(--soft-text);
  font-size: 13px;
  line-height: 1.2;
}

.section-label.is-strong {
  color: var(--heading-text);
  font-weight: 800;
}

.helper-text {
  margin: 0;
  color: var(--soft-text);
  font-size: 14px;
  line-height: 1.6;
}

.collection-choice-grid {
  display: grid;
  grid-template-columns: repeat(2, minmax(0, 1fr));
  gap: 14px;
}

.collection-choice-grid.is-compact {
  grid-template-columns: 1fr;
}

.collection-choice-grid.is-favorite-choice {
  grid-template-columns: 1fr;
}

.collection-choice-panel.dragging,
.dialog-drag-region {
  cursor: move;
}

.collection-choice-head {
  display: flex;
  flex-direction: column;
  gap: 8px;
  margin-bottom: 18px;
}

.collection-choice-head.is-compact {
  gap: 4px;
  margin-bottom: 12px;
}

.radio-card {
  display: flex;
  gap: 14px;
  align-items: flex-start;
  padding: 16px 18px;
  border: 1px solid var(--ghost-btn-border);
  border-radius: 18px;
  background: var(--ghost-btn-bg);
  transition: border-color 140ms ease, transform 140ms ease, box-shadow 140ms ease;
}

.radio-card.is-compact {
  min-height: 72px;
  padding: 12px 14px;
}

.collection-choice-panel.is-compact .inline-actions {
  margin-top: 14px;
}

.radio-card:hover {
  border-color: #3e7cff;
  transform: translateY(-1px);
  box-shadow: 0 12px 28px rgba(15, 23, 42, 0.18);
}

.radio-card input {
  margin-top: 2px;
}

.radio-card span {
  display: flex;
  flex-direction: column;
  gap: 5px;
}

.radio-card strong {
  color: var(--heading-text);
  font-size: 15px;
  line-height: 1.35;
}

.choice-option-title {
  display: inline-flex;
  align-items: center;
  gap: 7px;
}

.radio-card small {
  color: var(--soft-text);
  font-size: 13px;
  line-height: 1.55;
}

.inline-actions {
  display: flex;
  justify-content: center;
  gap: 12px;
  margin-top: 24px;
}

.ghost-btn,
.primary-btn {
  min-width: 136px;
  height: 44px;
  padding: 0 18px;
  border-radius: 14px;
  font-size: 14px;
  font-weight: 700;
  cursor: pointer;
}

.ghost-btn {
  border: 1px solid var(--ghost-btn-border);
  background: var(--ghost-btn-bg);
  color: var(--ghost-btn-text);
}

.primary-btn {
  border: none;
  background: linear-gradient(135deg, #4b9dff, #2d74f0);
  color: #fff;
  box-shadow: 0 12px 24px rgba(45, 116, 240, 0.28);
}

@media (max-width: 680px) {
  .collection-choice-panel {
    width: calc(100vw - 20px);
    max-height: calc(100vh - 20px);
    padding: 20px;
  }

  .collection-choice-grid {
    grid-template-columns: 1fr;
  }

  .inline-actions {
    flex-direction: column-reverse;
  }

  .ghost-btn,
  .primary-btn {
    width: 100%;
  }
}
</style>
