<script setup lang="ts">
import type { VideoPreviewEntry } from "../../downloader/types";
import {
  collectionEntryAccessStatusLabel,
  collectionEntryKey,
  collectionEntrySelectionKey,
  resolveAccessStatusBadgeClass,
  resolveAccessStatusHintText
} from "./downloadDialogHelpers";

const props = defineProps<{
  entries: VideoPreviewEntry[];
  selectedCollectionUrlSet: Set<string>;
  isYoutubeSource: boolean;
  formatDuration: (value?: number) => string;
  onCollectionEntryChange: (event: Event, url: string) => void;
}>();

function collectionEntrySubtitle(entry: VideoPreviewEntry) {
  const duration = typeof entry.duration === "number" && entry.duration > 0 ? entry.duration : undefined;
  return `时长 ${props.formatDuration(duration)}`;
}

function collectionEntryAccessStatusClass(entry: VideoPreviewEntry) {
  return resolveAccessStatusBadgeClass(collectionEntryAccessStatusLabel(entry), props.isYoutubeSource);
}

function collectionEntryAccessStatusHint(entry: VideoPreviewEntry) {
  return resolveAccessStatusHintText(collectionEntryAccessStatusLabel(entry), props.isYoutubeSource);
}
</script>

<template>
  <div class="collection-list collection-list-panel">
    <article
      v-for="entry in entries"
      :key="collectionEntryKey(entry)"
      class="collection-item"
    >
      <label class="collection-check">
        <input
          :checked="selectedCollectionUrlSet.has(collectionEntrySelectionKey(entry))"
          type="checkbox"
          @change="onCollectionEntryChange($event, collectionEntrySelectionKey(entry))"
        />
      </label>
      <div class="collection-main">
        <p class="task-title">{{ entry.title || entry.entryTitle || "标题解析中" }}</p>
        <p class="task-subtitle">
          <span>{{ collectionEntrySubtitle(entry) }}</span>
          <span
            v-if="collectionEntryAccessStatusLabel(entry)"
            :class="['task-access-badge', collectionEntryAccessStatusClass(entry)]"
          >
            {{ collectionEntryAccessStatusLabel(entry) }}
          </span>
          <span v-if="collectionEntryAccessStatusHint(entry)" class="task-access-hint">
            {{ collectionEntryAccessStatusHint(entry) }}
          </span>
        </p>
      </div>
    </article>
  </div>
</template>

<style scoped src="./DownloadDialog.css"></style>
