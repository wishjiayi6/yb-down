<script setup lang="ts">
import { computed, onBeforeUnmount, onMounted, ref, watch } from "vue";
import CenteredSelect from "../../download/components/CenteredSelect.vue";
import {
  ensureCurrentDailyLogPath,
  exportDiagnosticBundle,
  getCurrentDailyLogPath,
  openLogFile,
  openOutputDir
} from "../../../shared/tauri/filesystem";
import { MAX_LOG_LINES } from "../../downloader/constants";
import type { LogEntry } from "../../downloader/types";

type LogFilter = "all" | "operation" | "success" | "failure" | "bilibili" | "youtube";

const props = defineProps<{
  logs: LogEntry[];
  logPrintingEnabled: boolean;
  onClearLogs: () => void;
  onUpdateLogPrintingEnabled: (value: boolean) => void;
}>();

const selectedFilter = ref<LogFilter>("all");
const currentLogFilePath = ref("");
const logActionFeedback = ref("");
const exportingDiagnostics = ref(false);
let logActionFeedbackTimer: number | null = null;
const logFilterOptions = [
  { value: "all", label: "全部日志" },
  { value: "operation", label: "操作日志" },
  { value: "success", label: "成功日志" },
  { value: "failure", label: "失败日志" },
  { value: "bilibili", label: "B站日志" },
  { value: "youtube", label: "YouTube日志" }
] satisfies Array<{ value: LogFilter; label: string }>;

function showLogActionFeedback(message: string) {
  logActionFeedback.value = message;
  if (logActionFeedbackTimer !== null) {
    window.clearTimeout(logActionFeedbackTimer);
  }
  logActionFeedbackTimer = window.setTimeout(() => {
    logActionFeedback.value = "";
    logActionFeedbackTimer = null;
  }, 3000);
}

function matchesSelectedFilter(entry: LogEntry, filter: LogFilter) {
  const rawMessage = (entry.rawMessage || entry.message).trim();
  const lower = rawMessage.toLowerCase();

  switch (filter) {
    case "all":
      return true;
    case "operation":
      return entry.type === "operation";
    case "success":
      return rawMessage.includes("下载成功")
        || rawMessage.includes("已完成")
        || rawMessage.includes("已更新")
        || rawMessage.includes("成功")
        || (rawMessage.includes("[网络检测]") && rawMessage.includes("正常"));
    case "failure":
      return rawMessage.includes("失败")
        || rawMessage.includes("出错")
        || rawMessage.includes("错误")
        || rawMessage.includes("异常");
    case "bilibili":
      return rawMessage.includes("B站")
        || rawMessage.includes("B 站")
        || lower.includes("bilibili")
        || lower.includes("b23.tv");
    case "youtube":
      return lower.includes("youtube") || lower.includes("youtu.be");
    default:
      return true;
  }
}

const filteredLogs = computed(() => {
  return props.logs.filter((entry) => matchesSelectedFilter(entry, selectedFilter.value));
});

const logCountText = computed(() => {
  if (selectedFilter.value === "all") {
    return `共 ${props.logs.length} 条/${MAX_LOG_LINES}条`;
  }

  return `显示 ${filteredLogs.value.length} / ${props.logs.length} 条/${MAX_LOG_LINES}条`;
});

const currentLogDirPath = computed(() => (
  currentLogFilePath.value.replace(/[\\/][^\\/]*$/, "")
));

const currentLogFileDisplayPath = computed(() => (
  currentLogFilePath.value || "正在读取当天日志文件路径..."
));

/**
 * 处理logprintingchange。
 */
function handleLogPrintingChange(event: Event) {
  const target = event.target as HTMLInputElement | null;
  props.onUpdateLogPrintingEnabled(!target?.checked);
}

async function loadCurrentLogFilePath(ensureExists = props.logPrintingEnabled) {
  try {
    currentLogFilePath.value = ensureExists
      ? await ensureCurrentDailyLogPath()
      : await getCurrentDailyLogPath();
  } catch (error) {
    currentLogFilePath.value = "";
    console.error("读取当天日志文件路径失败", error);
  }
}

async function handleOpenLogDir() {
  await loadCurrentLogFilePath(props.logPrintingEnabled);
  if (!currentLogDirPath.value) {
    showLogActionFeedback("未能获取日志目录路径");
    return;
  }

  try {
    await openOutputDir(currentLogDirPath.value);
  } catch (error) {
    showLogActionFeedback(`打开日志目录失败: ${String(error)}`);
  }
}

async function handleOpenLogFile() {
  await loadCurrentLogFilePath(props.logPrintingEnabled);
  if (!currentLogFilePath.value) {
    showLogActionFeedback("未能获取当天日志文件路径");
    return;
  }

  try {
    await openLogFile(currentLogFilePath.value);
  } catch (error) {
    const text = String(error);
    showLogActionFeedback(
      text.includes("不存在")
        ? "当天日志文件尚未生成（可能已禁用日志打印或暂无日志）"
        : `打开日志文件失败: ${text}`
    );
  }
}

async function handleExportDiagnostics() {
  if (exportingDiagnostics.value) return;
  exportingDiagnostics.value = true;
  try {
    const result = await exportDiagnosticBundle();
    const fileName = result.path.split(/[\\/]/).pop() || result.path;
    showLogActionFeedback(`已导出诊断包：${fileName}（崩溃报告 ${result.crashLogCount} 份）`);
    const folder = result.path.replace(/[\\/][^\\/]*$/, "");
    if (folder) {
      await openOutputDir(folder).catch(() => {});
    }
  } catch (error) {
    showLogActionFeedback(`导出诊断包失败: ${String(error)}`);
  } finally {
    exportingDiagnostics.value = false;
  }
}

onMounted(() => {
  void loadCurrentLogFilePath();
});

onBeforeUnmount(() => {
  if (logActionFeedbackTimer !== null) {
    window.clearTimeout(logActionFeedbackTimer);
    logActionFeedbackTimer = null;
  }
});

watch(() => props.logPrintingEnabled, (enabled) => {
  void loadCurrentLogFilePath(enabled);
});
</script>

<template>
  <section class="page-grid logs-page">
    <article class="panel full-panel">
      <div class="panel-head">
        <div class="logs-head-left">
          <label class="logs-filter">
            <span>日志类型</span>
            <CenteredSelect
              class="settings-centered-select settings-defaults-select logs-filter-select"
              :model-value="selectedFilter"
              :options="logFilterOptions"
              @update:model-value="selectedFilter = $event as LogFilter"
            />
          </label>
        </div>
        <div class="log-count logs-head-center">{{ logCountText }}</div>
        <div class="inline-actions logs-actions">
          <label class="search-auto-toggle">
            <span class="search-auto-toggle-control">
              <input
                :checked="!logPrintingEnabled"
                type="checkbox"
                @change="handleLogPrintingChange"
              />
            </span>
            <span class="search-auto-toggle-text">禁用日志打印</span>
          </label>
          <button class="ghost-btn danger-btn" @click="onClearLogs">清空日志</button>
        </div>
      </div>

      <div class="log-box large">
        <p v-if="filteredLogs.length === 0" class="placeholder progress-empty-state">当前没有日志。</p>
        <p
          v-for="(entry, index) in filteredLogs"
          :key="`${entry.type}-${index}-${entry.message}`"
          class="log-line"
        >
          <span v-if="entry.timestamp" class="log-line-time">{{ entry.timestamp }}</span>
          <img
            v-if="entry.iconSrc"
            :src="entry.iconSrc"
            :alt="entry.iconAlt || ''"
            :class="['log-line-icon', { 'log-line-icon-youtube': entry.iconAlt === 'YouTube logo' }]"
          />
          <span>{{ entry.message }}</span>
        </p>
      </div>

      <div class="logs-bottom-bar">
        <div class="logs-bottom-path">
          <strong>日志文件路径:</strong>
          <span class="helper-text" :title="currentLogFilePath || undefined">
            {{ currentLogFileDisplayPath }}
          </span>
          <span v-if="logActionFeedback" class="log-action-feedback">{{ logActionFeedback }}</span>
        </div>

        <div class="logs-bottom-actions">
          <button
            class="ghost-btn"
            type="button"
            :disabled="exportingDiagnostics"
            @click="handleExportDiagnostics"
          >
            {{ exportingDiagnostics ? "导出中..." : "导出诊断包" }}
          </button>
          <button class="ghost-btn" type="button" @click="handleOpenLogDir">打开目录</button>
          <button class="ghost-btn" type="button" @click="handleOpenLogFile">打开日志</button>
        </div>
      </div>
    </article>
  </section>
</template>

<style scoped>
.log-line {
  display: flex;
  align-items: center;
  gap: 8px;
}

.log-line-icon {
  width: 16px;
  height: 16px;
  flex: 0 0 16px;
  object-fit: contain;
}

.log-line-time {
  flex: 0 0 auto;
  font-size: 12px;
  font-variant-numeric: tabular-nums;
  opacity: 0.6;
}

.log-action-feedback {
  margin-left: 10px;
  font-size: 12px;
  color: #dc2626;
}

.log-line-icon-youtube {
  width: 18px;
  height: 18px;
  flex-basis: 18px;
}
</style>
