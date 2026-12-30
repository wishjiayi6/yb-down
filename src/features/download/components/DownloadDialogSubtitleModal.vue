<script setup lang="ts">
import type { EmbedSubtitlesMode } from "../../downloader/types";

const props = defineProps<{
  open: boolean;
  subtitleModalOpen: boolean;
  isLightTheme: boolean;
  isCustomLightTheme: boolean;
  isCustomDarkTheme: boolean;
  isBilibiliSource: boolean;
  isPreviewOptionsLoading: boolean;
  showEmbedSubtitlesOption: boolean;
  subtitleFormat: string;
  subtitleFormatOptions: Array<{ value: string; label: string }>;
  embedSubtitlesMode: EmbedSubtitlesMode;
  subtitleModalOptions: Array<{ value: string; label: string }>;
  selectedSubtitles: string[];
  onClose: () => void;
  onSubtitleFormatChange: (value: string) => void;
  onEmbedSubtitlesModeChange: (value: EmbedSubtitlesMode) => void;
  onSubtitleSelection: (value: string) => void;
}>();

const embedSubtitlesOptions: Array<{ value: EmbedSubtitlesMode; label: string }> = [
  { value: "off", label: "🚫 不合并" },
  { value: "keep", label: "🎬 合并并保留外挂字幕" },
  { value: "delete", label: "🧹 合并后清理外挂字幕" }
];

function isSubtitleOptionSelected(value: string) {
  return props.selectedSubtitles.includes(value);
}

function formatSubtitleOptionLabel(option: { value: string; label: string }) {
  switch (option.value) {
    case "srt":
      return `📝 ${option.label}`;
    case "vtt":
      return `🌐 ${option.label}`;
    case "original":
      return `📦 ${option.label}`;
    default:
      return option.label;
  }
}
</script>

<template>
  <Teleport to="body">
    <div
      v-if="open && subtitleModalOpen"
      class="subtitle-modal-mask"
      :class="{
        'theme-light': isLightTheme,
        'theme-custom-light': isCustomLightTheme,
        'theme-custom-dark': isCustomDarkTheme
      }"
      @click="onClose"
    >
      <div class="subtitle-modal-panel" @click.stop @pointerdown.stop>
        <div class="subtitle-modal-head">
          <p class="subtitle-modal-title">字幕设置</p>
          <button class="subtitle-modal-close" type="button" @click="onClose">关闭</button>
        </div>
        <div class="subtitle-modal-grid">
          <section class="subtitle-modal-section">
            <p class="subtitle-modal-section-title">字幕格式</p>
            <button
              v-for="option in subtitleFormatOptions"
              :key="`subtitle-format-${option.value}`"
              class="subtitle-modal-option"
              :class="{ active: subtitleFormat === option.value }"
              type="button"
              @click="onSubtitleFormatChange(option.value)"
            >
              <span class="subtitle-modal-radio" aria-hidden="true"></span>
              <span>{{ formatSubtitleOptionLabel(option) }}</span>
            </button>
            <template v-if="showEmbedSubtitlesOption">
              <p class="subtitle-modal-section-title" style="margin-top: 12px;">合并到视频</p>
              <button
                v-for="option in embedSubtitlesOptions"
                :key="`embed-subtitle-${option.value}`"
                class="subtitle-modal-option"
                :class="{ active: embedSubtitlesMode === option.value }"
                type="button"
                @click="onEmbedSubtitlesModeChange(option.value)"
              >
                <span class="subtitle-modal-radio" aria-hidden="true"></span>
                <span>{{ option.label }}</span>
              </button>
            </template>
          </section>
          <section class="subtitle-modal-section">
            <p class="subtitle-modal-section-title">
              解析字幕<span v-if="subtitleModalOptions.length" class="subtitle-modal-section-hint">（可多选，已选 {{ selectedSubtitles.length }} 项）</span>
            </p>
            <div v-if="isPreviewOptionsLoading" class="subtitle-modal-empty">加载中...</div>
            <div
              v-else-if="subtitleModalOptions.length"
              class="subtitle-modal-options"
              :class="{ 'subtitle-modal-options-bilibili': isBilibiliSource }"
            >
              <button
                v-for="option in subtitleModalOptions"
                :key="`subtitle-option-${option.value}`"
                class="subtitle-modal-option"
                :class="{
                  active: isSubtitleOptionSelected(option.value),
                  'subtitle-modal-option-bilibili': isBilibiliSource
                }"
                type="button"
                @click="onSubtitleSelection(option.value)"
              >
                <span class="subtitle-modal-radio subtitle-modal-check" aria-hidden="true"></span>
                <span class="subtitle-modal-option-label">{{ option.label }}</span>
              </button>
            </div>
            <div v-else class="subtitle-modal-empty">未解析到字幕</div>
          </section>
        </div>
      </div>
    </div>
  </Teleport>
</template>

<style scoped src="./DownloadDialog.css"></style>
