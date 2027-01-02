<script setup lang="ts">
import { computed, ref } from "vue";
import bilibiliLogo from "../../../assets/bilibili-logo.svg";
import youtubeLogo from "../../../assets/youtube-logo.svg";
import { chooseSoundFile, openNotificationSettings } from "../../../shared/tauri/filesystem";
import { clearCustomSoundCache } from "../../../utils/soundPlayer";
import type {
  CompletedPromptSoundMode,
  CompletedPromptSoundPreset,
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
const draftCompletedPromptSoundPreset = ref<CompletedPromptSoundPreset>("chime");
const draftCompletedPromptSoundVolume = ref<number>(60);
const draftCompletedPromptSoundCustomPath = ref<string>("");
const pickingCustomSound = ref(false);

const SOUND_PRESET_ITEMS: Array<{ value: CompletedPromptSoundPreset; label: string }> = [
  { value: "chime", label: "🎐 清脆风铃" },
  { value: "marimba", label: "🪘 温润木琴" },
  { value: "bubble", label: "💧 轻盈水滴" },
  { value: "crystal", label: "✨ 极简光音" },
  { value: "custom", label: "🎧 自定义音频" },
  { value: "none", label: "🔇 静音" }
];

const draftCustomSoundFileName = computed(() => {
  const full = draftCompletedPromptSoundCustomPath.value.trim();
  if (!full) return "";
  const parts = full.split(/[\\/]/).filter(Boolean);
  return parts[parts.length - 1] || full;
});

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
  draftCompletedPromptSoundPreset.value = props.completedPromptSoundPreset;
  draftCompletedPromptSoundVolume.value = props.completedPromptSoundVolume;
  draftCompletedPromptSoundCustomPath.value = props.completedPromptSoundCustomPath;
  showCompletedSoundDialog.value = true;
}

function closeCompletedSoundDialog() {
  showCompletedSoundDialog.value = false;
}

function confirmCompletedSoundDialog() {
  props.onUpdateCompletedPromptSoundMode(draftCompletedPromptSoundMode.value);
  props.onUpdateCompletedPromptSoundPreset(draftCompletedPromptSoundPreset.value);
  props.onUpdateCompletedPromptSoundVolume(draftCompletedPromptSoundVolume.value);
  props.onUpdateCompletedPromptSoundCustomPath(draftCompletedPromptSoundCustomPath.value);
  props.onUpdateCompletedPromptSoundEnabled(true);
  showCompletedSoundDialog.value = false;
}

function updateCompletedPromptSoundMode(value: CompletedPromptSoundMode) {
  draftCompletedPromptSoundMode.value = value;
}

function selectDraftSoundPreset(preset: CompletedPromptSoundPreset) {
  draftCompletedPromptSoundPreset.value = preset;
  if (preset !== "none" && (preset !== "custom" || Boolean(draftCompletedPromptSoundCustomPath.value))) {
    props.onTestCompletedSound?.({
      preset,
      volume: draftCompletedPromptSoundVolume.value,
      customPath: draftCompletedPromptSoundCustomPath.value
    });
  }
}

function updateDraftSoundVolume(event: Event) {
  const val = Number((event.target as HTMLInputElement).value);
  if (Number.isFinite(val)) {
    draftCompletedPromptSoundVolume.value = Math.min(100, Math.max(0, Math.round(val)));
  }
}

async function handlePickDraftCustomSound() {
  if (pickingCustomSound.value) return;
  pickingCustomSound.value = true;
  try {
    const selected = await chooseSoundFile();
    if (!selected) return;
    clearCustomSoundCache();
    draftCompletedPromptSoundCustomPath.value = selected;
    draftCompletedPromptSoundPreset.value = "custom";
    props.onTestCompletedSound?.({
      preset: "custom",
      volume: draftCompletedPromptSoundVolume.value,
      customPath: selected
    });
  } finally {
    pickingCustomSound.value = false;
  }
}

function handleTestCompletedSound() {
  props.onTestCompletedSound?.({
    preset: draftCompletedPromptSoundPreset.value,
    volume: draftCompletedPromptSoundVolume.value,
    customPath: draftCompletedPromptSoundCustomPath.value
  });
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
          <span>🎬 每下载完一个视频显示提示窗口</span>
        </label>
        <label class="progress-sound-mode-item">
          <input
              :checked="draftCompletedPromptWindowMode === 'all'"
              type="radio"
              name="completed-prompt-window-mode"
              @change="updateCompletedPromptWindowMode('all')"
          />
          <span>📦 下载完所有的视频显示提示窗口</span>
        </label>
      </div>
      <div class="inline-actions">
        <button type="button" class="ghost-btn" @click="handleOpenNotificationSettings">⚙️ 打开通知设置</button>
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
          <span>🎬 每下载完一个视频提示</span>
        </label>
        <label class="progress-sound-mode-item">
          <input
              :checked="draftCompletedPromptSoundMode === 'all'"
              type="radio"
              name="completed-prompt-sound-mode"
              @change="updateCompletedPromptSoundMode('all')"
          />
          <span>📦 下载完所有的视频提示</span>
        </label>
      </div>

      <div class="progress-sound-preset-section">
        <span class="progress-sound-sub-label">🎵 音效风格</span>
        <div class="progress-sound-preset-chips">
          <button
              v-for="item in SOUND_PRESET_ITEMS"
              :key="item.value"
              type="button"
              class="progress-sound-preset-btn"
              :class="{ active: draftCompletedPromptSoundPreset === item.value }"
              @click="selectDraftSoundPreset(item.value)"
          >
            {{ item.label }}
          </button>
        </div>
        <div v-if="draftCompletedPromptSoundPreset === 'custom'" class="progress-sound-custom-bar">
          <span class="progress-sound-custom-name" :title="draftCompletedPromptSoundCustomPath || undefined">
            {{ draftCustomSoundFileName || "未选择音频文件" }}
          </span>
          <button
              type="button"
              class="ghost-btn progress-sound-pick-btn"
              :disabled="pickingCustomSound"
              @click="handlePickDraftCustomSound"
          >
            {{ pickingCustomSound ? "⏳ 选择中..." : "📁 选择音频" }}
          </button>
        </div>
      </div>

      <div class="progress-sound-volume-bar">
        <span class="progress-sound-sub-label">🔊 提示音量</span>
        <input
            type="range"
            min="0"
            max="100"
            step="1"
            class="progress-sound-volume-range"
            :value="draftCompletedPromptSoundVolume"
            :disabled="draftCompletedPromptSoundPreset === 'none'"
            @input="updateDraftSoundVolume"
        />
        <span class="progress-sound-volume-num">{{ draftCompletedPromptSoundVolume }}%</span>
      </div>

      <div class="inline-actions">
        <button
            v-if="props.onTestCompletedSound"
            type="button"
            class="ghost-btn"
            :disabled="draftCompletedPromptSoundPreset === 'none'"
            @click="handleTestCompletedSound"
        >
          🔊 试听
        </button>
        <button type="button" class="ghost-btn" @click="closeCompletedSoundDialog">取消</button>
        <button type="button" class="primary-btn" @click="confirmCompletedSoundDialog">确定</button>
      </div>
    </div>
  </div>
</template>

<style scoped>
.progress-sound-preset-section {
  display: flex;
  flex-direction: column;
  gap: 8px;
  margin-top: 12px;
}

.progress-sound-sub-label {
  font-size: 0.82rem;
  font-weight: 600;
  color: var(--soft-text, #64748b);
}

.progress-sound-preset-chips {
  display: grid;
  grid-template-columns: repeat(3, minmax(0, 1fr));
  gap: 6px;
}

.progress-sound-preset-btn {
  height: 32px;
  padding: 0 8px;
  border-radius: 9px;
  border: 1px solid var(--panel-border-soft, rgba(148, 163, 184, 0.28));
  background: var(--field-bg, rgba(255, 255, 255, 0.7));
  color: var(--field-text, #1e293b);
  font-size: 0.8rem;
  font-weight: 500;
  cursor: pointer;
  transition: border-color 0.15s ease, background 0.15s ease, color 0.15s ease;
}

.progress-sound-preset-btn.active {
  border-color: #2563eb;
  background: rgba(37, 99, 235, 0.1);
  color: #2563eb;
  font-weight: 600;
}

.progress-sound-custom-bar {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 8px;
  padding: 6px 9px;
  border-radius: 9px;
  border: 1px dashed var(--panel-border, rgba(148, 163, 184, 0.35));
}

.progress-sound-custom-name {
  font-size: 0.78rem;
  color: var(--soft-text, #64748b);
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.progress-sound-pick-btn {
  height: 28px;
  padding: 0 10px;
  font-size: 0.76rem;
  flex: none;
}

.progress-sound-volume-bar {
  display: flex;
  align-items: center;
  gap: 10px;
  margin-top: 12px;
}

.progress-sound-volume-range {
  flex: 1 1 auto;
  accent-color: #2563eb;
  cursor: pointer;
}

.progress-sound-volume-num {
  min-width: 38px;
  text-align: right;
  font-size: 0.8rem;
  font-weight: 600;
  color: var(--heading-text);
  font-variant-numeric: tabular-nums;
}
</style>
