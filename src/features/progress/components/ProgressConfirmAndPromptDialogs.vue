<script setup lang="ts">
import { computed, ref } from "vue";
import bilibiliLogo from "../../../assets/bilibili-logo.svg";
import youtubeLogo from "../../../assets/youtube-logo.svg";
import { openNotificationSettings } from "../../../shared/tauri/filesystem";
import type {
  CompletedPromptSoundMode,
  CompletedPromptWindowMode,
  ParseTaskItem
} from "../../downloader/types";
import { isBilibiliSourceUrl, isYoutubeSourceUrl } from "../../downloader/utils/sourceUrls";
import { useProgressPageContext } from "../context/progressPageContext";

function parseTaskPlatformLogo(url: string) {
  if (isBilibiliSourceUrl(url)) {
    return { src: bilibiliLogo, alt: "B站" };
  }
  if (isYoutubeSourceUrl(url)) {
    return { src: youtubeLogo, alt: "YouTube" };
  }
  return null;
}

const props = useProgressPageContext();

const pendingCancelTask = ref<ParseTaskItem | null>(null);
const pendingCancelTaskPlatformLogo = computed(() => (
  pendingCancelTask.value ? parseTaskPlatformLogo(pendingCancelTask.value.url) : null
));
const showCancelAllParseDialog = ref(false);
const showCompletedWindowDialog = ref(false);
const showCompletedSoundDialog = ref(false);
const draftCompletedPromptWindowMode = ref<CompletedPromptWindowMode>("single");
const draftCompletedPromptSoundMode = ref<CompletedPromptSoundMode>("single");

function requestCancelTask(task: ParseTaskItem) {
  pendingCancelTask.value = task;
}

function closeCancelDialog() {
  pendingCancelTask.value = null;
}

function confirmCancelTask() {
  if (!pendingCancelTask.value) return;
  props.onCancelParseTask(pendingCancelTask.value.sessionId);
  pendingCancelTask.value = null;
}

function openCancelAllParseDialog() {
  showCancelAllParseDialog.value = true;
}

function closeCancelAllParseDialog() {
  showCancelAllParseDialog.value = false;
}

function confirmCancelAllParseTasks() {
  props.onCancelAllParseTasks();
  showCancelAllParseDialog.value = false;
}

function openCompletedWindowDialog() {
  draftCompletedPromptWindowMode.value = props.completedPromptWindowMode;
  showCompletedWindowDialog.value = true;
}

function closeCompletedWindowDialog() {
  showCompletedWindowDialog.value = false;
}

function confirmCompletedWindowDialog() {
  props.onUpdateCompletedPromptWindowMode(draftCompletedPromptWindowMode.value);
  props.onUpdateCompletedPromptWindowEnabled(true);
  showCompletedWindowDialog.value = false;
}

function updateCompletedPromptWindowMode(value: CompletedPromptWindowMode) {
  draftCompletedPromptWindowMode.value = value;
}

function handleOpenNotificationSettings() {
  void openNotificationSettings();
}

function openCompletedSoundDialog() {
  draftCompletedPromptSoundMode.value = props.completedPromptSoundMode;
  showCompletedSoundDialog.value = true;
}

function closeCompletedSoundDialog() {
  showCompletedSoundDialog.value = false;
}

function confirmCompletedSoundDialog() {
  props.onUpdateCompletedPromptSoundMode(draftCompletedPromptSoundMode.value);
  props.onUpdateCompletedPromptSoundEnabled(true);
  showCompletedSoundDialog.value = false;
}

function updateCompletedPromptSoundMode(value: CompletedPromptSoundMode) {
  draftCompletedPromptSoundMode.value = value;
}

function handleTestCompletedSound() {
  props.onTestCompletedSound?.();
}

defineExpose({
  requestCancelTask,
  openCancelAllParseDialog,
  openCompletedWindowDialog,
  openCompletedSoundDialog
});
</script>

<template>
  <div
      v-if="pendingCancelTask"
      class="confirm-backdrop"
      @click="closeCancelDialog"
  >
    <div class="confirm-panel" @click.stop>
      <p class="task-title">取消当前解析任务？</p>
      <p class="helper-text">确定后会终止该链接的后台解析。</p>
      <div
          class="cancel-parse-url-card"
          :class="{
            'is-bilibili': isBilibiliSourceUrl(pendingCancelTask.url),
            'is-youtube': isYoutubeSourceUrl(pendingCancelTask.url)
          }"
          :title="pendingCancelTask.url"
      >
        <span class="cancel-parse-url-badge" aria-hidden="true">
          <img
              v-if="pendingCancelTaskPlatformLogo"
              :src="pendingCancelTaskPlatformLogo.src"
              :alt="pendingCancelTaskPlatformLogo.alt"
              class="cancel-parse-url-logo"
          />
          <svg v-else viewBox="0 0 20 20" fill="none" class="cancel-parse-url-fallback-icon">
            <path
                d="M8.5 11.5l3-3m-5.2 1.2L4.8 11.2a2.8 2.8 0 0 0 4 4l1.5-1.5m-.6-7.4L11.2 4.8a2.8 2.8 0 0 1 4 4l-1.5 1.5"
                stroke="currentColor"
                stroke-width="1.6"
                stroke-linecap="round"
                stroke-linejoin="round"
            />
          </svg>
        </span>
        <div class="cancel-parse-url-body">
          <span class="cancel-parse-url-label">
            {{ isBilibiliSourceUrl(pendingCancelTask.url) ? "B站链接" : isYoutubeSourceUrl(pendingCancelTask.url) ? "YouTube 链接" : "视频链接" }}
          </span>
          <p class="cancel-parse-url-text">{{ pendingCancelTask.url }}</p>
        </div>
      </div>
      <div class="inline-actions">
        <button type="button" class="ghost-btn" @click="closeCancelDialog">取消</button>
        <button type="button" class="primary-btn danger-btn" @click="confirmCancelTask">确定</button>
      </div>
    </div>
  </div>

  <div
      v-if="showCancelAllParseDialog"
      class="confirm-backdrop"
      @click="closeCancelAllParseDialog"
  >
    <div class="confirm-panel" @click.stop>
      <p class="task-title completed-dialog-title">
        <span class="completed-dialog-title-emoji" aria-hidden="true">🛑</span>
        取消全部解析任务？
      </p>
      <p class="helper-text">确定后会终止当前所有正在解析的链接。</p>
      <div class="inline-actions">
        <button type="button" class="ghost-btn" @click="closeCancelAllParseDialog">取消</button>
        <button type="button" class="primary-btn danger-btn" @click="confirmCancelAllParseTasks">确定</button>
      </div>
    </div>
  </div>

  <div
      v-if="showCompletedWindowDialog"
      class="confirm-backdrop"
      @click="closeCompletedWindowDialog"
  >
    <div class="confirm-panel" @click.stop>
      <p class="task-title completed-dialog-title">
        <span class="completed-dialog-title-emoji" aria-hidden="true">🪟</span>
        <span>提示窗口设置</span>
      </p>
      <div class="progress-sound-mode-list">
        <label class="progress-sound-mode-item">
          <input
              :checked="draftCompletedPromptWindowMode === 'single'"
              type="radio"
              name="completed-prompt-window-mode"
              @change="updateCompletedPromptWindowMode('single')"
          />
          <span>每下载完一个视频显示提示窗口</span>
        </label>
        <label class="progress-sound-mode-item">
          <input
              :checked="draftCompletedPromptWindowMode === 'all'"
              type="radio"
              name="completed-prompt-window-mode"
              @change="updateCompletedPromptWindowMode('all')"
          />
          <span>下载完所有的视频显示提示窗口</span>
        </label>
      </div>
      <div class="inline-actions">
        <button type="button" class="ghost-btn" @click="handleOpenNotificationSettings">打开通知设置</button>
        <button type="button" class="ghost-btn" @click="closeCompletedWindowDialog">取消</button>
        <button type="button" class="primary-btn" @click="confirmCompletedWindowDialog">确定</button>
      </div>
    </div>
  </div>

  <div
      v-if="showCompletedSoundDialog"
      class="confirm-backdrop"
      @click="closeCompletedSoundDialog"
  >
    <div class="confirm-panel" @click.stop>
      <p class="task-title completed-dialog-title">
        <span class="completed-dialog-title-emoji" aria-hidden="true">🔔</span>
        <span>提示音设置</span>
      </p>
      <div class="progress-sound-mode-list">
        <label class="progress-sound-mode-item">
          <input
              :checked="draftCompletedPromptSoundMode === 'single'"
              type="radio"
              name="completed-prompt-sound-mode"
              @change="updateCompletedPromptSoundMode('single')"
          />
          <span>每下载完一个视频提示</span>
        </label>
        <label class="progress-sound-mode-item">
          <input
              :checked="draftCompletedPromptSoundMode === 'all'"
              type="radio"
              name="completed-prompt-sound-mode"
              @change="updateCompletedPromptSoundMode('all')"
          />
          <span>下载完所有的视频提示</span>
        </label>
      </div>
      <div class="inline-actions">
        <button v-if="props.onTestCompletedSound" type="button" class="ghost-btn" @click="handleTestCompletedSound">试听提示音</button>
        <button type="button" class="ghost-btn" @click="closeCompletedSoundDialog">取消</button>
        <button type="button" class="primary-btn" @click="confirmCompletedSoundDialog">确定</button>
      </div>
    </div>
  </div>
</template>
