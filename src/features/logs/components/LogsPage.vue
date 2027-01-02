<script setup lang="ts">
import { computed, onBeforeUnmount, onMounted, ref, watch } from "vue";
import CenteredSelect from "../../download/components/CenteredSelect.vue";
import {
  clearDailyLogFiles,
  ensureCurrentDailyLogPath,
  exportDiagnosticBundle,
  getCurrentDailyLogPath,
  openLogFile,
  openOutputDir
} from "../../../shared/tauri/filesystem";
import { MAX_LOG_LINES } from "../../downloader/constants";
import type { LogEntry } from "../../downloader/types";

type LogFilter = "all" | "operation" | "success" | "failure" | "bilibili" | "youtube";
type LogLevelTone = "info" | "success" | "warn" | "error" | "debug";

interface LogLevelBadge {
  code: "INFO" | "OK" | "WARN" | "ERROR" | "DEBUG";
  tone: LogLevelTone;
}

const props = defineProps<{
  logs: LogEntry[];
  logPrintingEnabled: boolean;
  onClearLogs: () => void;
  onUpdateLogPrintingEnabled: (value: boolean) => void;
}>();

const selectedFilter = ref<LogFilter>("all");
const searchQuery = ref("");
const currentLogFilePath = ref("");
const logActionFeedback = ref("");
const logActionFeedbackTone = ref<"info" | "error">("info");
const exportingDiagnostics = ref(false);
const showClearDialog = ref(false);
const clearingLogs = ref(false);
const copiedAll = ref(false);
const copiedPath = ref(false);
const copiedLineKey = ref<string | null>(null);

let logActionFeedbackTimer: number | null = null;
let copiedAllTimer: number | null = null;
let copiedPathTimer: number | null = null;
let copiedLineTimer: number | null = null;

const logFilterOptions = [
  { value: "all", label: "全部" },
  { value: "operation", label: "操作" },
  { value: "success", label: "成功" },
  { value: "failure", label: "失败" },
  { value: "bilibili", label: "B站" },
  { value: "youtube", label: "YouTube" }
] satisfies Array<{ value: LogFilter; label: string }>;

function showLogActionFeedback(message: string, tone: "info" | "error" = "error") {
  logActionFeedback.value = message;
  logActionFeedbackTone.value = tone;
  if (logActionFeedbackTimer !== null) {
    window.clearTimeout(logActionFeedbackTimer);
  }
  logActionFeedbackTimer = window.setTimeout(() => {
    logActionFeedback.value = "";
    logActionFeedbackTimer = null;
  }, 3200);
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

function getLogLevel(entry: LogEntry): LogLevelBadge {
  const rawMessage = (entry.rawMessage || entry.message).trim();
  const lower = rawMessage.toLowerCase();

  if (
    rawMessage.includes("失败")
    || rawMessage.includes("出错")
    || rawMessage.includes("错误")
    || rawMessage.includes("异常")
  ) {
    return { code: "ERROR", tone: "error" };
  }

  if (
    rawMessage.includes("重试")
    || rawMessage.includes("回退")
    || rawMessage.includes("警告")
    || rawMessage.includes("超时")
    || rawMessage.includes("取消")
    || rawMessage.includes("暂停")
    || rawMessage.includes("未获得")
    || rawMessage.includes("跳过")
  ) {
    return { code: "WARN", tone: "warn" };
  }

  if (
    rawMessage.includes("下载成功")
    || rawMessage.includes("已完成")
    || rawMessage.includes("已更新")
    || rawMessage.includes("成功")
    || (rawMessage.includes("[网络检测]") && rawMessage.includes("正常"))
  ) {
    return { code: "OK", tone: "success" };
  }

  if (lower.includes("[debug]") || lower.startsWith("debug")) {
    return { code: "DEBUG", tone: "debug" };
  }

  return { code: "INFO", tone: "info" };
}

const normalizedSearchQuery = computed(() => searchQuery.value.trim().toLowerCase());

const filteredLogs = computed(() => {
  const keyword = normalizedSearchQuery.value;
  return props.logs.filter((entry) => {
    if (!matchesSelectedFilter(entry, selectedFilter.value)) {
      return false;
    }
    if (!keyword) {
      return true;
    }
    const text = `${entry.timestamp || ""} ${entry.message} ${entry.rawMessage || ""}`.toLowerCase();
    return text.includes(keyword);
  });
});

const hasActiveFilter = computed(() => (
  selectedFilter.value !== "all" || normalizedSearchQuery.value.length > 0
));

const capacityText = computed(() => {
  if (!hasActiveFilter.value) {
    return `${props.logs.length} / ${MAX_LOG_LINES}`;
  }
  return `${filteredLogs.value.length} · ${props.logs.length} / ${MAX_LOG_LINES}`;
});

const capacityTooltip = computed(() => {
  if (!hasActiveFilter.value) {
    return `当前已记录 ${props.logs.length} 条日志，上限 ${MAX_LOG_LINES} 条`;
  }
  return `当前筛选显示 ${filteredLogs.value.length} 条，共记录 ${props.logs.length} / ${MAX_LOG_LINES} 条`;
});

const capacityPercent = computed(() => (
  Math.min(100, Math.round((props.logs.length / MAX_LOG_LINES) * 100))
));

const capacityTone = computed(() => {
  if (capacityPercent.value >= 90) return "danger";
  if (capacityPercent.value >= 70) return "warn";
  return "normal";
});

const emptyStateContent = computed(() => {
  if (props.logs.length === 0 && !props.logPrintingEnabled) {
    return {
      title: "已暂停日志记录",
      desc: "关闭上方「禁用日志」开关即可恢复实时记录",
      kind: "paused" as const
    };
  }
  if (props.logs.length > 0 && filteredLogs.value.length === 0) {
    return {
      title: "未找到匹配的日志",
      desc: "尝试切换日志类型或清空关键词搜索条件",
      kind: "search" as const
    };
  }
  return {
    title: "暂无运行日志",
    desc: "开始解析或下载任务后，系统运行记录将实时显示在这里",
    kind: "idle" as const
  };
});

const currentLogDirPath = computed(() => (
  currentLogFilePath.value.replace(/[\\/][^\\/]*$/, "")
));

const currentLogFileDisplayPath = computed(() => (
  currentLogFilePath.value || "正在读取当天日志文件路径..."
));

function getLogRowKey(entry: LogEntry, index: number) {
  return `${entry.type}-${index}-${entry.timestamp || ""}-${entry.message}`;
}

function formatEntryForCopy(entry: LogEntry) {
  const level = getLogLevel(entry).code;
  const timePart = entry.timestamp ? `[${entry.timestamp}] ` : "";
  return `${timePart}[${level}] ${entry.message}`;
}

async function copyTextToClipboard(text: string): Promise<boolean> {
  if (!text) return false;
  try {
    if (navigator.clipboard && typeof navigator.clipboard.writeText === "function") {
      await navigator.clipboard.writeText(text);
      return true;
    }
  } catch {
    // Fall back to execCommand below
  }

  try {
    const textarea = document.createElement("textarea");
    textarea.value = text;
    textarea.style.position = "fixed";
    textarea.style.opacity = "0";
    textarea.style.pointerEvents = "none";
    document.body.appendChild(textarea);
    textarea.select();
    const ok = document.execCommand("copy");
    document.body.removeChild(textarea);
    return ok;
  } catch {
    return false;
  }
}

async function handleCopySingleLog(entry: LogEntry, rowKey: string) {
  const ok = await copyTextToClipboard(formatEntryForCopy(entry));
  if (!ok) {
    showLogActionFeedback("复制日志失败");
    return;
  }
  copiedLineKey.value = rowKey;
  if (copiedLineTimer !== null) {
    window.clearTimeout(copiedLineTimer);
  }
  copiedLineTimer = window.setTimeout(() => {
    copiedLineKey.value = null;
    copiedLineTimer = null;
  }, 1600);
}

async function handleCopyAllLogs() {
  if (filteredLogs.value.length === 0) return;
  const content = filteredLogs.value.map((entry) => formatEntryForCopy(entry)).join("\n");
  const ok = await copyTextToClipboard(content);
  if (!ok) {
    showLogActionFeedback("复制全部日志失败");
    return;
  }
  copiedAll.value = true;
  if (copiedAllTimer !== null) {
    window.clearTimeout(copiedAllTimer);
  }
  copiedAllTimer = window.setTimeout(() => {
    copiedAll.value = false;
    copiedAllTimer = null;
  }, 1800);
}

async function handleCopyLogPath() {
  if (!currentLogFilePath.value) return;
  const ok = await copyTextToClipboard(currentLogFilePath.value);
  if (!ok) {
    showLogActionFeedback("复制路径失败");
    return;
  }
  copiedPath.value = true;
  if (copiedPathTimer !== null) {
    window.clearTimeout(copiedPathTimer);
  }
  copiedPathTimer = window.setTimeout(() => {
    copiedPath.value = false;
    copiedPathTimer = null;
  }, 1800);
}

/**
 * 处理禁用日志打印开关变化。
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
    showLogActionFeedback(`已导出诊断包：${fileName}（崩溃报告 ${result.crashLogCount} 份）`, "info");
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

function openClearLogsDialog() {
  showClearDialog.value = true;
}

function closeClearLogsDialog() {
  if (clearingLogs.value) return;
  showClearDialog.value = false;
}

function handleClearPanelLogs() {
  if (clearingLogs.value) return;
  props.onClearLogs();
  showClearDialog.value = false;
  showLogActionFeedback("已清空面板日志", "info");
}

async function handleClearFileLogs() {
  if (clearingLogs.value) return;
  clearingLogs.value = true;
  try {
    await clearDailyLogFiles();
    showClearDialog.value = false;
    showLogActionFeedback("已清空文件日志", "info");
  } catch (error) {
    showLogActionFeedback(`清空文件日志失败: ${String(error)}`);
  } finally {
    clearingLogs.value = false;
  }
}

async function handleClearPanelAndFileLogs() {
  if (clearingLogs.value) return;
  clearingLogs.value = true;
  try {
    props.onClearLogs();
    await clearDailyLogFiles();
    showClearDialog.value = false;
    showLogActionFeedback("已清空面板与文件日志", "info");
  } catch (error) {
    showLogActionFeedback(`清空文件日志失败: ${String(error)}`);
  } finally {
    clearingLogs.value = false;
  }
}

function handleClearDialogKeydown(event: KeyboardEvent) {
  if (event.key === "Escape" && showClearDialog.value) {
    closeClearLogsDialog();
  }
}

onMounted(() => {
  void loadCurrentLogFilePath();
  window.addEventListener("keydown", handleClearDialogKeydown);
});

onBeforeUnmount(() => {
  window.removeEventListener("keydown", handleClearDialogKeydown);
  if (logActionFeedbackTimer !== null) {
    window.clearTimeout(logActionFeedbackTimer);
    logActionFeedbackTimer = null;
  }
  if (copiedAllTimer !== null) {
    window.clearTimeout(copiedAllTimer);
    copiedAllTimer = null;
  }
  if (copiedPathTimer !== null) {
    window.clearTimeout(copiedPathTimer);
    copiedPathTimer = null;
  }
  if (copiedLineTimer !== null) {
    window.clearTimeout(copiedLineTimer);
    copiedLineTimer = null;
  }
});

watch(() => props.logPrintingEnabled, (enabled) => {
  void loadCurrentLogFilePath(enabled);
});
</script>

<template>
  <section class="page-grid logs-page">
    <article class="panel logs-card">
      <!-- 顶部控制栏 -->
      <header class="logs-toolbar">
        <!-- 左侧：日志类型下拉筛选 + 日志数量 -->
        <div class="logs-toolbar-left">
          <CenteredSelect
            class="settings-centered-select logs-type-select"
            aria-label="日志类型筛选"
            :model-value="selectedFilter"
            :options="logFilterOptions"
            @update:model-value="selectedFilter = $event as LogFilter"
          />

          <div class="logs-capacity-pill" :title="capacityTooltip">
            <span class="logs-capacity-text">{{ capacityText }}</span>
            <span class="logs-capacity-track" aria-hidden="true">
              <span
                :class="['logs-capacity-fill', `tone-${capacityTone}`]"
                :style="{ width: `${capacityPercent}%` }"
              ></span>
            </span>
          </div>
        </div>

        <!-- 中间：搜索框 -->
        <div class="logs-search-box">
          <svg class="logs-search-icon" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
            <circle cx="11" cy="11" r="7.5" />
            <path d="m20 20-3.8-3.8" />
          </svg>
          <input
            v-model="searchQuery"
            class="logs-search-input"
            type="text"
            placeholder="搜索日志关键词..."
            aria-label="搜索日志关键词"
          />
          <button
            v-if="searchQuery"
            type="button"
            class="logs-search-clear"
            title="清除搜索"
            aria-label="清除搜索"
            @click="searchQuery = ''"
          >
            <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.2" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
              <path d="M18 6 6 18" />
              <path d="m6 6 12 12" />
            </svg>
          </button>
        </div>

        <!-- 右侧：导出诊断包 + 开关 -->
        <div class="logs-toolbar-right">
          <button
            type="button"
            class="logs-btn logs-toolbar-export-btn"
            :disabled="exportingDiagnostics"
            @click="handleExportDiagnostics"
          >
            <svg v-if="!exportingDiagnostics" class="logs-btn-icon" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.9" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
              <path d="M21 8a2 2 0 0 0-1-1.73l-7-4a2 2 0 0 0-2 0l-7 4A2 2 0 0 0 3 8v8a2 2 0 0 0 1 1.73l7 4a2 2 0 0 0 2 0l7-4A2 2 0 0 0 21 16Z" />
              <path d="m3.3 7 8.7 5 8.7-5" />
              <path d="M12 22V12" />
            </svg>
            <span v-else class="logs-btn-spinner" aria-hidden="true"></span>
            <span>{{ exportingDiagnostics ? "导出中..." : "导出诊断包" }}</span>
          </button>

          <label
            :class="['logs-toggle-switch', { 'is-disabled-printing': !logPrintingEnabled }]"
            title="开启后将暂停新日志的记录与写入"
          >
            <input
              class="logs-toggle-input"
              type="checkbox"
              :checked="!logPrintingEnabled"
              @change="handleLogPrintingChange"
            />
            <span class="logs-toggle-track" aria-hidden="true">
              <span class="logs-toggle-thumb"></span>
            </span>
            <span class="logs-toggle-label">禁用日志</span>
          </label>
        </div>
      </header>

      <!-- 核心日志展示区（随应用主题变化） -->
      <div class="logs-viewer-shell">
        <!-- 悬浮迷你工具栏 -->
        <div class="logs-viewer-floating-bar">
          <button
            type="button"
            :class="['logs-mini-btn', { 'is-copied': copiedAll }]"
            :disabled="filteredLogs.length === 0"
            :title="copiedAll ? '已复制全部日志' : '复制当前列表中的全部日志'"
            @click="handleCopyAllLogs"
          >
            <svg v-if="!copiedAll" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.9" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
              <rect x="9" y="9" width="13" height="13" rx="2" ry="2" />
              <path d="M5 15H4a2 2 0 0 1-2-2V4a2 2 0 0 1 2-2h9a2 2 0 0 1 2 2v1" />
            </svg>
            <svg v-else viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.2" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
              <path d="M20 6 9 17l-5-5" />
            </svg>
            <span>{{ copiedAll ? "已复制" : "复制全部" }}</span>
          </button>
        </div>

        <div class="logs-viewer-scroll">
          <!-- 精致空状态 -->
          <div v-if="filteredLogs.length === 0" class="logs-empty-state">
            <div :class="['logs-empty-halo', `kind-${emptyStateContent.kind}`]">
              <svg v-if="emptyStateContent.kind === 'paused'" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.7" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
                <circle cx="12" cy="12" r="9" />
                <line x1="10" y1="9" x2="10" y2="15" />
                <line x1="14" y1="9" x2="14" y2="15" />
              </svg>
              <svg v-else-if="emptyStateContent.kind === 'search'" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.7" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
                <circle cx="11" cy="11" r="7.5" />
                <path d="m20 20-3.8-3.8" />
                <path d="M8.5 11h5" />
              </svg>
              <svg v-else viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.7" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
                <path d="M14 2H6a2 2 0 0 0-2 2v16a2 2 0 0 0 2 2h12a2 2 0 0 0 2-2V8z" />
                <polyline points="14 2 14 8 20 8" />
                <line x1="8.5" y1="13" x2="15.5" y2="13" />
                <line x1="8.5" y1="17" x2="13" y2="17" />
              </svg>
            </div>
            <p class="logs-empty-title">{{ emptyStateContent.title }}</p>
            <p class="logs-empty-desc">{{ emptyStateContent.desc }}</p>
          </div>

          <!-- 结构化日志条目列表 -->
          <div v-else class="logs-list" role="log" aria-live="polite">
            <div
              v-for="(entry, index) in filteredLogs"
              :key="getLogRowKey(entry, index)"
              class="log-row"
            >
              <span v-if="entry.timestamp" class="log-row-time">{{ entry.timestamp }}</span>
              <span :class="['log-level-pill', `level-${getLogLevel(entry).tone}`]">
                {{ getLogLevel(entry).code }}
              </span>
              <img
                v-if="entry.iconSrc"
                :src="entry.iconSrc"
                :alt="entry.iconAlt || ''"
                :class="['log-row-icon', { 'log-row-icon-youtube': entry.iconAlt === 'YouTube logo' }]"
              />
              <span class="log-row-message">{{ entry.message }}</span>
              <button
                type="button"
                :class="['log-row-copy-btn', { copied: copiedLineKey === getLogRowKey(entry, index) }]"
                :title="copiedLineKey === getLogRowKey(entry, index) ? '已复制该条日志' : '复制该条日志'"
                :aria-label="copiedLineKey === getLogRowKey(entry, index) ? '已复制该条日志' : '复制该条日志'"
                @click="handleCopySingleLog(entry, getLogRowKey(entry, index))"
              >
                <svg v-if="copiedLineKey !== getLogRowKey(entry, index)" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.9" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
                  <rect x="9" y="9" width="13" height="13" rx="2" ry="2" />
                  <path d="M5 15H4a2 2 0 0 1-2-2V4a2 2 0 0 1 2-2h9a2 2 0 0 1 2 2v1" />
                </svg>
                <svg v-else viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.4" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
                  <path d="M20 6 9 17l-5-5" />
                </svg>
              </button>
            </div>
          </div>
        </div>
      </div>
    </article>

    <!-- 底部文件路径与操作栏（与正在下载/已完成下载底部栏样式一致） -->
    <footer class="logs-footer">
        <div class="logs-footer-left">
          <button
            type="button"
            class="logs-path-pill"
            :disabled="!currentLogFilePath"
            :title="currentLogFilePath ? `点击复制路径：${currentLogFilePath}` : '正在读取当天日志文件路径...'"
            @click="handleCopyLogPath"
          >
            <svg class="logs-path-icon" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.9" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
              <path d="M14 2H6a2 2 0 0 0-2 2v16a2 2 0 0 0 2 2h12a2 2 0 0 0 2-2V8z" />
              <polyline points="14 2 14 8 20 8" />
            </svg>
            <span class="logs-path-text">{{ currentLogFileDisplayPath }}</span>
            <span v-if="copiedPath" class="logs-path-copied-tag">已复制</span>
            <svg v-else-if="currentLogFilePath" class="logs-path-copy-hint" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.9" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
              <rect x="9" y="9" width="13" height="13" rx="2" ry="2" />
              <path d="M5 15H4a2 2 0 0 1-2-2V4a2 2 0 0 1 2-2h9a2 2 0 0 1 2 2v1" />
            </svg>
          </button>

          <span
            v-if="logActionFeedback"
            :class="['logs-action-feedback', `tone-${logActionFeedbackTone}`]"
            :title="logActionFeedback"
          >
            {{ logActionFeedback }}
          </span>
        </div>

        <div class="logs-footer-actions">
          <button
            type="button"
            class="logs-btn logs-btn-secondary"
            @click="handleOpenLogDir"
          >
            <svg class="logs-btn-icon" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.9" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
              <path d="M3 7a2 2 0 0 1 2-2h4l2 2h8a2 2 0 0 1 2 2v8a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2z" />
            </svg>
            <span>打开目录</span>
          </button>

          <button
            type="button"
            class="logs-btn logs-btn-secondary"
            @click="handleOpenLogFile"
          >
            <svg class="logs-btn-icon" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.9" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
              <path d="M14 2H6a2 2 0 0 0-2 2v16a2 2 0 0 0 2 2h12a2 2 0 0 0 2-2V8z" />
              <polyline points="14 2 14 8 20 8" />
              <line x1="9" y1="13" x2="15" y2="13" />
              <line x1="9" y1="17" x2="13" y2="17" />
            </svg>
            <span>打开日志</span>
          </button>

          <button
            type="button"
            class="logs-btn logs-clear-btn"
            :disabled="clearingLogs"
            title="选择清空面板或文件日志"
            @click="openClearLogsDialog"
          >
            <svg class="logs-btn-icon" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.9" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
              <path d="M3 6h18" />
              <path d="M8 6V4.5A1.5 1.5 0 0 1 9.5 3h5A1.5 1.5 0 0 1 16 4.5V6" />
              <path d="M19 6l-1 14a2 2 0 0 1-2 2H8a2 2 0 0 1-2-2L5 6" />
              <path d="M10 11v6" />
              <path d="M14 11v6" />
            </svg>
            <span>清空日志</span>
          </button>
        </div>
      </footer>

    <!-- 清空日志选项弹窗 -->
    <Teleport to="body">
      <div
        v-if="showClearDialog"
        class="confirm-backdrop logs-clear-backdrop"
        @click="closeClearLogsDialog"
      >
        <div
          class="confirm-panel logs-clear-dialog"
          role="dialog"
          aria-modal="true"
          aria-labelledby="logs-clear-dialog-title"
          @click.stop
        >
          <div class="logs-clear-dialog-head">
            <h3 id="logs-clear-dialog-title" class="logs-clear-dialog-title">清空日志</h3>
            <p class="logs-clear-dialog-subtitle">请选择需要清空的日志范围</p>
          </div>

          <div class="logs-clear-options">
            <button
              type="button"
              class="logs-clear-option"
              :disabled="clearingLogs"
              @click="handleClearPanelLogs"
            >
              <span class="logs-clear-option-icon">
                <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.9" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
                  <rect x="3" y="4" width="18" height="14" rx="2" />
                  <path d="M8 20h8" />
                  <path d="M12 18v2" />
                </svg>
              </span>
              <span class="logs-clear-option-body">
                <strong>清空面板日志</strong>
                <span>仅清空当前界面显示的日志（当前 {{ logs.length }} 条），保留本地日志文件</span>
              </span>
            </button>

            <button
              type="button"
              class="logs-clear-option"
              :disabled="clearingLogs"
              @click="handleClearFileLogs"
            >
              <span class="logs-clear-option-icon">
                <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.9" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
                  <path d="M14 2H6a2 2 0 0 0-2 2v16a2 2 0 0 0 2 2h12a2 2 0 0 0 2-2V8z" />
                  <polyline points="14 2 14 8 20 8" />
                  <line x1="9" y1="14" x2="15" y2="14" />
                </svg>
              </span>
              <span class="logs-clear-option-body">
                <strong>清空文件日志</strong>
                <span>清空本地日志目录中的 .log 文件，保留当前界面显示</span>
              </span>
            </button>

            <button
              type="button"
              class="logs-clear-option is-danger"
              :disabled="clearingLogs"
              @click="handleClearPanelAndFileLogs"
            >
              <span class="logs-clear-option-icon">
                <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.9" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
                  <path d="M3 6h18" />
                  <path d="M8 6V4.5A1.5 1.5 0 0 1 9.5 3h5A1.5 1.5 0 0 1 16 4.5V6" />
                  <path d="M19 6l-1 14a2 2 0 0 1-2 2H8a2 2 0 0 1-2-2L5 6" />
                  <path d="M10 11v6" />
                  <path d="M14 11v6" />
                </svg>
              </span>
              <span class="logs-clear-option-body">
                <strong>清空面板+文件日志</strong>
                <span>同时清空当前界面日志与本地所有 .log 文件</span>
              </span>
            </button>
          </div>

          <div class="logs-clear-dialog-footer">
            <button
              type="button"
              class="ghost-btn logs-clear-cancel-btn"
              :disabled="clearingLogs"
              @click="closeClearLogsDialog"
            >
              {{ clearingLogs ? "清空中..." : "取消" }}
            </button>
          </div>
        </div>
      </div>
    </Teleport>
  </section>
</template>

<style scoped>
/* =========================================================
   1. 外层页面网格与全高自适应布局（与进度页底部栏结构对齐）
   ========================================================= */
.page-grid.logs-page {
  grid-template-rows: minmax(0, 1fr) auto;
  gap: 16px;
  padding-bottom: 12px;
}

.logs-card {
  display: flex;
  flex-direction: column;
  gap: 14px;
  height: 100%;
  min-height: 0;
  padding: 18px 20px 18px;
  border-radius: 22px;
  overflow: hidden;
  box-sizing: border-box;
}

/* =========================================================
   2. 顶部控制栏（Toolbar）：左筛选导出 / 中搜索 / 右容量开关
   ========================================================= */
.logs-toolbar {
  display: grid;
  grid-template-columns: 1fr auto 1fr;
  align-items: center;
  gap: 12px;
  flex: 0 0 auto;
}

/* 左侧：下拉选择器 + 导出诊断包（统一随主题样式） */
.logs-toolbar-left {
  display: inline-flex;
  align-items: center;
  gap: 10px;
  justify-self: start;
  min-width: 0;
}

.logs-toolbar-export-btn {
  height: 36px;
  min-height: 36px;
  padding: 0 13px;
  border-radius: 10px;
  border: 1px solid var(--panel-border-soft);
  background: var(--parse-panel-bg);
  color: var(--heading-text);
  font-size: 13px;
  font-weight: 600;
  box-shadow: none;
}

.logs-toolbar-export-btn:hover:not(:disabled) {
  border-color: var(--panel-border);
  background: var(--field-bg);
  color: var(--heading-text);
}

.logs-toolbar-left :deep(.centered-select.logs-type-select) {
  width: auto;
  min-width: 112px;
  --select-trigger-border: var(--panel-border-soft);
  --select-trigger-bg: var(--parse-panel-bg);
  --select-trigger-color: var(--heading-text);
  --select-trigger-radius: 10px;
  --select-trigger-hover-bg: var(--field-bg);
  --select-trigger-hover-border: var(--panel-border);
  --select-trigger-focus-border: var(--panel-border);
  --select-trigger-focus-bg: var(--field-bg);
  --select-trigger-focus-ring: rgba(62, 124, 255, 0.16);
  --select-menu-border: var(--panel-border);
  --select-menu-bg: var(--panel-surface);
  --select-menu-shadow: 0 12px 28px rgba(15, 23, 42, 0.14);
  --select-menu-radius: 12px;
  --select-option-radius: 8px;
  --select-option-color: var(--heading-text);
  --select-option-hover-bg: var(--parse-panel-bg);
  --select-option-active-bg: var(--task-card-selected-bg);
}

.logs-toolbar-left :deep(.centered-select.logs-type-select .centered-select-trigger) {
  min-height: 36px;
  height: 36px;
  padding: 0 28px;
  border-radius: 10px;
  border: 1px solid var(--panel-border-soft);
  background: var(--parse-panel-bg);
  color: var(--heading-text);
  box-shadow: none;
}

.logs-toolbar-left :deep(.centered-select.logs-type-select .centered-select-trigger:hover) {
  border-color: var(--panel-border);
  background: var(--field-bg);
  box-shadow: none;
}

.logs-toolbar-left :deep(.centered-select.logs-type-select .centered-select-value) {
  padding: 0;
  font-size: 13px;
  font-weight: 600;
  color: var(--heading-text);
  text-align: center;
}

.logs-toolbar-left :deep(.centered-select.logs-type-select .centered-select-caret) {
  display: block;
  right: 11px;
  width: 7px;
  height: 7px;
  border-right: 1.8px solid var(--muted-text);
  border-bottom: 1.8px solid var(--muted-text);
  opacity: 0.85;
  transition: transform 0.18s ease, border-color 0.16s ease, opacity 0.16s ease;
}

.logs-toolbar-left :deep(.centered-select.logs-type-select .centered-select-trigger:hover .centered-select-caret) {
  border-right-color: var(--heading-text);
  border-bottom-color: var(--heading-text);
  opacity: 1;
}

/* 右侧控制区 */
.logs-toolbar-right {
  display: inline-flex;
  align-items: center;
  gap: 10px;
  justify-self: end;
}

/* 中间搜索输入框 */
.logs-search-box {
  position: relative;
  display: flex;
  align-items: center;
  justify-self: center;
  width: clamp(220px, 24vw, 300px);
  min-width: 180px;
}

.logs-search-icon {
  position: absolute;
  left: 10px;
  width: 14px;
  height: 14px;
  color: var(--muted-text);
  pointer-events: none;
}

.logs-search-input {
  width: 100%;
  height: 36px;
  padding: 0 28px 0 31px;
  border: 1px solid var(--panel-border-soft);
  border-radius: 10px;
  background: var(--parse-panel-bg);
  color: var(--field-text);
  font-size: 12.5px;
  line-height: 1;
  transition: border-color 0.16s ease, background 0.16s ease, box-shadow 0.16s ease;
}

.logs-search-input:focus {
  border-color: var(--panel-border);
  background: var(--field-bg);
  box-shadow: var(--shadow-focus);
}

.logs-search-clear {
  position: absolute;
  right: 6px;
  display: inline-flex;
  align-items: center;
  justify-content: center;
  width: 20px;
  height: 20px;
  padding: 0;
  border: none;
  border-radius: 999px;
  background: transparent;
  color: var(--muted-text);
  cursor: pointer;
  transition: background 0.15s ease, color 0.15s ease, transform 0.15s ease;
}

.logs-search-clear svg {
  width: 13px;
  height: 13px;
}

.logs-search-clear:hover {
  background: rgba(148, 163, 184, 0.22);
  color: var(--heading-text);
}

.logs-search-clear:active {
  transform: scale(0.94);
}

/* 容量微胶囊 */
.logs-capacity-pill {
  display: inline-flex;
  flex-direction: column;
  justify-content: center;
  gap: 5px;
  height: 36px;
  min-width: 84px;
  padding: 5px 12px;
  border-radius: 999px;
  border: 1px solid var(--panel-border-soft);
  background: var(--parse-panel-bg);
  box-sizing: border-box;
  cursor: default;
  transition: background 0.2s ease, border-color 0.2s ease;
}

.logs-capacity-text {
  font-size: 11.5px;
  font-weight: 600;
  line-height: 1;
  text-align: center;
  color: var(--soft-text);
  font-variant-numeric: tabular-nums;
  white-space: nowrap;
}

.logs-capacity-track {
  width: 100%;
  height: 3px;
  border-radius: 999px;
  background: var(--parse-bar-bg);
  overflow: hidden;
}

.logs-capacity-fill {
  display: block;
  height: 100%;
  border-radius: 999px;
  transition: width 0.25s ease, background 0.25s ease;
}

.logs-capacity-fill.tone-normal {
  background: var(--parse-progress-fill-bg);
}

.logs-capacity-fill.tone-warn {
  background: #f59e0b;
}

.logs-capacity-fill.tone-danger {
  background: #ef4444;
}

/* 禁用日志滑动开关 */
.logs-toggle-switch {
  display: inline-flex;
  align-items: center;
  gap: 8px;
  height: 36px;
  padding: 0 11px;
  margin-bottom: 0;
  border-radius: 10px;
  border: 1px solid var(--panel-border-soft);
  background: var(--parse-panel-bg);
  color: var(--soft-text);
  font-size: 12.5px;
  font-weight: 500;
  white-space: nowrap;
  cursor: pointer;
  user-select: none;
  transition: background 0.18s ease, border-color 0.18s ease, color 0.18s ease;
}

.logs-toggle-switch.is-disabled-printing {
  background: color-mix(in srgb, #f59e0b 14%, var(--parse-panel-bg));
  border-color: color-mix(in srgb, #f59e0b 38%, var(--panel-border-soft));
  color: color-mix(in srgb, #f59e0b 78%, var(--heading-text));
}

.logs-toggle-input {
  position: absolute;
  opacity: 0;
  width: 0;
  height: 0;
  pointer-events: none;
}

.logs-toggle-track {
  position: relative;
  display: inline-flex;
  align-items: center;
  width: 32px;
  height: 18px;
  border-radius: 999px;
  background: rgba(148, 163, 184, 0.38);
  transition: background 0.18s ease;
  flex-shrink: 0;
}

:root[data-theme-background="light"] .logs-toggle-track {
  background: #cbd5e1;
}

.logs-toggle-switch.is-disabled-printing .logs-toggle-track {
  background: #f59e0b;
}

.logs-toggle-thumb {
  width: 14px;
  height: 14px;
  border-radius: 999px;
  background: #ffffff;
  box-shadow: 0 1px 3px rgba(15, 23, 42, 0.25);
  transform: translateX(2px);
  transition: transform 0.18s cubic-bezier(0.22, 1, 0.36, 1);
}

.logs-toggle-switch.is-disabled-printing .logs-toggle-thumb {
  transform: translateX(16px);
}

.logs-toggle-label {
  line-height: 1;
}

/* 清空日志按钮（位于底部栏，尺寸继承 .logs-btn） */
.logs-clear-btn {
  border: 1px solid var(--ghost-btn-border);
  background: var(--ghost-btn-bg);
  color: var(--soft-text);
}

:root[data-theme-background="light"] .logs-clear-btn {
  background: #ffffff;
  border-color: rgba(15, 23, 42, 0.1);
  color: #4f5f75;
}

.logs-clear-btn:hover:not(:disabled) {
  background: rgba(239, 68, 68, 0.14);
  border-color: rgba(248, 113, 113, 0.42);
  color: #fca5a5;
}

:root[data-theme-background="light"] .logs-clear-btn:hover:not(:disabled) {
  background: #fef2f2;
  border-color: #fecaca;
  color: #dc2626;
}

.logs-clear-btn:disabled {
  opacity: 0.48;
  cursor: not-allowed;
}

/* =========================================================
   3. 核心日志展示区（Log Viewer）
      使用应用全局主题变量，随浅色 / 深色 / 全部自定义主题自动变化
   ========================================================= */
.logs-viewer-shell {
  position: relative;
  flex: 1 1 0;
  min-height: 0;
  display: flex;
  flex-direction: column;
  border-radius: 14px;
  background: var(--parse-panel-bg);
  border: 1px solid var(--panel-border-soft);
  box-shadow: inset 0 1px 3px rgba(0, 0, 0, 0.04);
  color: var(--field-text);
  overflow: hidden;
  transition: background 0.2s ease, border-color 0.2s ease, color 0.2s ease;
}

/* 日志区右上角迷你控制条 */
.logs-viewer-floating-bar {
  position: absolute;
  top: 8px;
  right: 10px;
  z-index: 6;
  display: inline-flex;
  align-items: center;
  gap: 4px;
  padding: 3px;
  border-radius: 10px;
  background: color-mix(in srgb, var(--ghost-btn-bg) 95%, transparent);
  border: 1px solid var(--panel-border-soft);
  box-shadow: 0 2px 8px rgba(0, 0, 0, 0.06);
  backdrop-filter: blur(8px);
  transition: background 0.2s ease, border-color 0.2s ease, box-shadow 0.2s ease;
}

.logs-mini-btn {
  display: inline-flex;
  align-items: center;
  gap: 5px;
  height: 26px;
  padding: 0 9px;
  border: none;
  border-radius: 7px;
  background: transparent;
  color: var(--soft-text);
  font-size: 11.5px;
  font-weight: 500;
  line-height: 1;
  white-space: nowrap;
  cursor: pointer;
  transition: background 0.15s ease, color 0.15s ease, transform 0.15s ease, opacity 0.15s ease;
}

.logs-mini-btn svg {
  width: 13px;
  height: 13px;
  flex-shrink: 0;
}

.logs-mini-btn:hover:not(:disabled) {
  background: color-mix(in srgb, var(--heading-text) 8%, transparent);
  color: var(--heading-text);
}

.logs-mini-btn:active:not(:disabled) {
  transform: scale(0.96);
}

.logs-mini-btn:disabled {
  color: var(--muted-text);
  opacity: 0.52;
  cursor: not-allowed;
}

.logs-mini-btn.is-copied {
  background: color-mix(in srgb, #10b981 18%, transparent);
  color: color-mix(in srgb, #10b981 78%, var(--heading-text));
}

/* 内部滚动容器 + macOS 风格 6px 细滚动条 */
.logs-viewer-scroll {
  flex: 1 1 0;
  min-height: 0;
  overflow-y: auto;
  overflow-x: hidden;
  padding: 12px 12px 16px 6px;
  scrollbar-width: thin;
  scrollbar-color: color-mix(in srgb, var(--muted-text) 35%, transparent) transparent;
}

.logs-viewer-scroll::-webkit-scrollbar {
  width: 6px;
  height: 6px;
}

.logs-viewer-scroll::-webkit-scrollbar-track {
  background: transparent;
}

.logs-viewer-scroll::-webkit-scrollbar-thumb {
  border-radius: 999px;
  background: color-mix(in srgb, var(--muted-text) 30%, transparent);
}

.logs-viewer-scroll::-webkit-scrollbar-thumb:hover {
  background: color-mix(in srgb, var(--muted-text) 52%, transparent);
}

/* 精致空状态 */
.logs-empty-state {
  min-height: 100%;
  display: flex;
  flex-direction: column;
  align-items: center;
  justify-content: center;
  gap: 8px;
  padding: 32px 20px;
  text-align: center;
  box-sizing: border-box;
}

.logs-empty-halo {
  width: 56px;
  height: 56px;
  margin-bottom: 6px;
  border-radius: 16px;
  display: grid;
  place-items: center;
  background: color-mix(in srgb, #3b82f6 13%, var(--panel-surface));
  border: 1px solid color-mix(in srgb, #3b82f6 24%, var(--panel-border-soft));
  color: color-mix(in srgb, #3b82f6 80%, var(--heading-text));
  box-shadow: 0 4px 14px rgba(59, 130, 246, 0.1);
  transition: background 0.2s ease, border-color 0.2s ease, color 0.2s ease;
}

.logs-empty-halo.kind-paused {
  background: color-mix(in srgb, #f59e0b 14%, var(--panel-surface));
  border-color: color-mix(in srgb, #f59e0b 30%, var(--panel-border-soft));
  color: color-mix(in srgb, #f59e0b 80%, var(--heading-text));
  box-shadow: 0 4px 14px rgba(245, 158, 11, 0.1);
}

.logs-empty-halo svg {
  width: 26px;
  height: 26px;
}

.logs-empty-title {
  margin: 0;
  font-size: 15px;
  font-weight: 600;
  line-height: 1.4;
  color: var(--heading-text);
}

.logs-empty-desc {
  margin: 0;
  max-width: 340px;
  font-size: 13px;
  line-height: 1.55;
  color: var(--muted-text);
}

/* 日志列表条目 */
.logs-list {
  display: flex;
  flex-direction: column;
  gap: 2px;
  padding-top: 0;
  font-family: "JetBrains Mono", "Cascadia Code", Consolas, "PingFang SC", "Microsoft YaHei", monospace;
  font-size: 12.5px;
  line-height: 1.6;
}

.log-row {
  position: relative;
  display: flex;
  align-items: flex-start;
  gap: 8px;
  padding: 5px 34px 5px 6px;
  border-radius: 8px;
  color: var(--field-text);
  transition: background 0.14s ease;
}

.log-row:hover {
  background: color-mix(in srgb, var(--heading-text) 6%, transparent);
}

.log-row-time {
  flex: 0 0 auto;
  font-size: 11.5px;
  line-height: 1.75;
  font-variant-numeric: tabular-nums;
  color: var(--muted-text);
  user-select: none;
}

/* 级别彩色微胶囊（自适应任意浅色/深色主题对比度） */
.log-level-pill {
  flex: 0 0 auto;
  display: inline-flex;
  align-items: center;
  justify-content: center;
  min-width: 46px;
  height: 19px;
  margin-top: 1px;
  padding: 0 6px;
  border-radius: 999px;
  font-size: 10.5px;
  font-weight: 700;
  letter-spacing: 0.04em;
  line-height: 1;
  user-select: none;
}

.log-level-pill.level-info {
  background: color-mix(in srgb, #3b82f6 16%, transparent);
  color: color-mix(in srgb, #3b82f6 76%, var(--heading-text));
}

.log-level-pill.level-success {
  background: color-mix(in srgb, #10b981 16%, transparent);
  color: color-mix(in srgb, #10b981 76%, var(--heading-text));
}

.log-level-pill.level-warn {
  background: color-mix(in srgb, #f59e0b 18%, transparent);
  color: color-mix(in srgb, #f59e0b 76%, var(--heading-text));
}

.log-level-pill.level-error {
  background: color-mix(in srgb, #ef4444 18%, transparent);
  color: color-mix(in srgb, #ef4444 76%, var(--heading-text));
}

.log-level-pill.level-debug {
  background: color-mix(in srgb, #8b5cf6 18%, transparent);
  color: color-mix(in srgb, #8b5cf6 76%, var(--heading-text));
}

.log-row-icon {
  width: 15px;
  height: 15px;
  flex: 0 0 15px;
  margin-top: 3px;
  object-fit: contain;
}

.log-row-icon-youtube {
  width: 17px;
  height: 17px;
  flex-basis: 17px;
  margin-top: 2px;
}

.log-row-message {
  flex: 1 1 auto;
  min-width: 0;
  word-break: break-word;
  white-space: pre-wrap;
}

/* 行末 Hover 复制按钮 */
.log-row-copy-btn {
  position: absolute;
  top: 4px;
  right: 6px;
  display: inline-flex;
  align-items: center;
  justify-content: center;
  width: 24px;
  height: 24px;
  padding: 0;
  border: 1px solid transparent;
  border-radius: 6px;
  background: transparent;
  color: var(--muted-text);
  opacity: 0;
  pointer-events: none;
  cursor: pointer;
  transition: opacity 0.14s ease, background 0.14s ease, color 0.14s ease, transform 0.14s ease;
}

.log-row-copy-btn svg {
  width: 13px;
  height: 13px;
}

.log-row:hover .log-row-copy-btn,
.log-row-copy-btn:focus-visible,
.log-row-copy-btn.copied {
  opacity: 1;
  pointer-events: auto;
}

.log-row-copy-btn:hover {
  background: color-mix(in srgb, var(--heading-text) 10%, transparent);
  color: var(--heading-text);
}

.log-row-copy-btn.copied {
  background: color-mix(in srgb, #10b981 18%, transparent);
  color: color-mix(in srgb, #10b981 78%, var(--heading-text));
}

.log-row-copy-btn:active {
  transform: scale(0.94);
}

/* =========================================================
   4. 底部文件路径与操作栏（与正在下载/已完成下载底部栏一致）
   ========================================================= */
.logs-footer {
  display: grid;
  grid-template-columns: minmax(0, 1fr) auto;
  flex: 0 0 auto;
  align-items: center;
  min-height: 70px;
  gap: 16px;
  padding: 14px 18px;
  border: 1px solid var(--panel-border);
  border-radius: 22px;
  background: var(--panel-surface);
  box-sizing: border-box;
  box-shadow: 0 -12px 34px rgba(8, 16, 34, 0.08);
  transition: background 0.2s ease, border-color 0.2s ease;
}

:root[data-theme-background="light"] .logs-footer {
  border-color: #cfe2f7;
  background: #eaf4ff;
  box-shadow: none;
  backdrop-filter: none;
}

:root[data-theme-background-image="custom"] .logs-footer {
  background: rgba(255, 255, 255, 0.62);
  backdrop-filter: blur(8px);
}

.logs-footer-left {
  display: flex;
  align-items: center;
  gap: 10px;
  min-width: 0;
  flex: 1 1 auto;
}

.logs-path-pill {
  display: inline-flex;
  align-items: center;
  gap: 8px;
  max-width: 100%;
  min-width: 0;
  height: 40px;
  padding: 0 14px;
  border-radius: 12px;
  border: 1px solid var(--panel-border-soft);
  background: var(--field-bg);
  color: var(--soft-text);
  cursor: pointer;
  transition: background 0.16s ease, border-color 0.16s ease, color 0.16s ease, transform 0.15s ease;
}

.logs-path-pill:hover:not(:disabled) {
  border-color: var(--panel-border);
  color: var(--heading-text);
}

.logs-path-pill:active:not(:disabled) {
  transform: scale(0.99);
}

.logs-path-pill:disabled {
  cursor: default;
  opacity: 0.72;
}

.logs-path-icon {
  width: 14px;
  height: 14px;
  flex-shrink: 0;
  color: #60a5fa;
}

:root[data-theme-background="light"] .logs-path-icon {
  color: #3b82f6;
}

.logs-path-text {
  min-width: 0;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
  font-family: "JetBrains Mono", "Cascadia Code", Consolas, monospace;
  font-size: 12px;
}

.logs-path-copy-hint {
  width: 13px;
  height: 13px;
  flex-shrink: 0;
  opacity: 0.55;
  transition: opacity 0.15s ease;
}

.logs-path-pill:hover .logs-path-copy-hint {
  opacity: 1;
}

.logs-path-copied-tag {
  flex-shrink: 0;
  padding: 2px 7px;
  border-radius: 999px;
  background: rgba(16, 185, 129, 0.18);
  color: #10b981;
  font-size: 11px;
  font-weight: 600;
  line-height: 1.2;
}

.logs-action-feedback {
  flex: 0 1 auto;
  min-width: 0;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
  font-size: 12px;
  font-weight: 500;
}

.logs-action-feedback.tone-info {
  color: #10b981;
}

.logs-action-feedback.tone-error {
  color: #ef4444;
}

/* 右侧三按钮：尺寸与正在下载/已完成下载底部栏按钮保持一致 */
.logs-footer-actions {
  display: inline-flex;
  align-items: center;
  gap: 10px;
  flex: 0 0 auto;
  justify-self: end;
}

.logs-btn {
  display: inline-flex;
  align-items: center;
  justify-content: center;
  gap: 6px;
  height: 40px;
  min-height: 40px;
  padding: 8px 14px;
  border-radius: 12px;
  box-sizing: border-box;
  font-size: 13.5px;
  font-weight: 700;
  line-height: 1;
  white-space: nowrap;
  cursor: pointer;
  transition: background 0.16s ease, border-color 0.16s ease, color 0.16s ease,
    box-shadow 0.16s ease, transform 0.15s ease;
}

.logs-btn:active:not(:disabled) {
  transform: scale(0.98);
}

.logs-btn:disabled {
  opacity: 0.58;
  cursor: not-allowed;
}

.logs-btn-icon {
  width: 15px;
  height: 15px;
  flex-shrink: 0;
}

/* 次按钮 Secondary：打开目录 & 打开日志 */
.logs-btn-secondary {
  border: 1px solid var(--ghost-btn-border);
  background: var(--ghost-btn-bg);
  color: var(--ghost-btn-text);
}

.logs-btn-secondary:hover:not(:disabled) {
  border-color: rgba(59, 130, 246, 0.45);
  color: var(--heading-text);
}

:root[data-theme-background="light"] .logs-btn-secondary {
  background: #ffffff;
  border-color: #d3e1f2;
  color: #365278;
}

:root[data-theme-background="light"] .logs-btn-secondary:hover:not(:disabled) {
  background: #f3f8ff;
  border-color: #9ec0f0;
  color: #1d4ed8;
}

.logs-btn-spinner {
  width: 14px;
  height: 14px;
  border-radius: 999px;
  border: 2px solid color-mix(in srgb, var(--muted-text) 35%, transparent);
  border-top-color: var(--heading-text);
  animation: logs-spin 0.75s linear infinite;
}

@keyframes logs-spin {
  to {
    transform: rotate(360deg);
  }
}

/* 窄屏适配：防止按钮挤压或路径撑破 */
@media (max-width: 960px) {
  .logs-toolbar {
    display: flex;
    flex-wrap: wrap;
    justify-content: space-between;
  }

  .logs-search-box {
    order: 3;
    width: 100%;
  }

  .logs-footer {
    grid-template-columns: 1fr;
    justify-items: stretch;
    gap: 10px;
  }

  .logs-footer-actions {
    justify-content: flex-end;
    flex-wrap: wrap;
  }
}
</style>

<style>
/* Teleport 到 body 的日志类型下拉菜单样式（随应用主题变化） */
.centered-select-menu.logs-type-select {
  padding: 6px;
  gap: 3px;
  border: 1px solid var(--panel-border);
  border-radius: 12px;
  background: var(--panel-surface);
  box-shadow: 0 12px 28px rgba(15, 23, 42, 0.14);
  max-height: 280px !important;
}

.centered-select-menu.logs-type-select .centered-select-option {
  min-height: 34px;
  padding: 6px 12px;
  border-radius: 8px;
  font-size: 13px;
  font-weight: 500;
  color: var(--heading-text);
}

.centered-select-menu.logs-type-select .centered-select-option:hover {
  background: var(--parse-panel-bg);
}

.centered-select-menu.logs-type-select .centered-select-option.active {
  background: var(--task-card-selected-bg);
  color: var(--heading-text);
  font-weight: 600;
}

/* 清空日志弹窗样式（Teleport 到 body，随应用主题变化） */
.logs-clear-backdrop {
  z-index: 120;
}

.logs-clear-dialog {
  width: min(420px, calc(100vw - 32px));
  padding: 22px 22px 18px;
  border-radius: 20px;
  border: 1px solid var(--panel-border);
  background: var(--panel-card-bg);
  box-shadow: 0 24px 60px rgba(15, 23, 42, 0.24);
  display: flex;
  flex-direction: column;
  gap: 16px;
}

.logs-clear-dialog-head {
  display: flex;
  flex-direction: column;
  gap: 4px;
}

.logs-clear-dialog-title {
  margin: 0;
  font-size: 16px;
  font-weight: 700;
  color: var(--heading-text);
}

.logs-clear-dialog-subtitle {
  margin: 0;
  font-size: 12.5px;
  color: var(--muted-text);
}

.logs-clear-options {
  display: flex;
  flex-direction: column;
  gap: 10px;
}

.logs-clear-option {
  display: flex;
  align-items: center;
  gap: 12px;
  width: 100%;
  padding: 12px 14px;
  border-radius: 14px;
  border: 1px solid var(--panel-border-soft);
  background: var(--parse-panel-bg);
  color: var(--heading-text);
  text-align: left;
  cursor: pointer;
  transition: background 0.16s ease, border-color 0.16s ease, transform 0.15s ease;
}

.logs-clear-option:hover:not(:disabled) {
  border-color: var(--panel-border);
  background: var(--task-card-selected-bg);
}

.logs-clear-option:active:not(:disabled) {
  transform: scale(0.985);
}

.logs-clear-option:disabled {
  opacity: 0.55;
  cursor: not-allowed;
}

.logs-clear-option-icon {
  width: 36px;
  height: 36px;
  flex: 0 0 36px;
  border-radius: 10px;
  display: grid;
  place-items: center;
  background: var(--panel-surface);
  border: 1px solid var(--panel-border-soft);
  color: var(--soft-text);
}

.logs-clear-option-icon svg {
  width: 17px;
  height: 17px;
}

.logs-clear-option-body {
  display: flex;
  flex-direction: column;
  gap: 2px;
  min-width: 0;
}

.logs-clear-option-body strong {
  font-size: 13.5px;
  font-weight: 600;
  color: var(--heading-text);
  line-height: 1.3;
}

.logs-clear-option-body span {
  font-size: 12px;
  color: var(--muted-text);
  line-height: 1.4;
}

.logs-clear-option.is-danger .logs-clear-option-icon {
  background: color-mix(in srgb, #ef4444 12%, var(--panel-surface));
  border-color: color-mix(in srgb, #ef4444 26%, var(--panel-border-soft));
  color: color-mix(in srgb, #ef4444 82%, var(--heading-text));
}

.logs-clear-option.is-danger:hover:not(:disabled) {
  border-color: color-mix(in srgb, #ef4444 42%, var(--panel-border));
  background: color-mix(in srgb, #ef4444 10%, var(--parse-panel-bg));
}

.logs-clear-option.is-danger:hover:not(:disabled) .logs-clear-option-body strong {
  color: color-mix(in srgb, #ef4444 84%, var(--heading-text));
}

.logs-clear-dialog-footer {
  display: flex;
  justify-content: flex-end;
}

.logs-clear-cancel-btn {
  height: 36px;
  padding: 0 16px;
  border-radius: 10px;
  font-size: 13px;
  font-weight: 600;
}
</style>
