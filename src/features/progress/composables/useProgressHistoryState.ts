import { computed, onMounted, onUnmounted, ref, watch } from "vue";
import { cleanupHistoryRecords, getHistoryPage } from "../../../shared/tauri/downloads";
import { useProgressPageContext } from "../context/progressPageContext";
import {
  historyTaskMatchesKeyword,
  historyTaskPlatform,
  historyTaskPlatformLabel,
  historyTaskTimestamp
} from "../components/progressPageHelpers";
import type {
  DownloadTask,
  HistoryCleanupCounts,
  HistoryDaySummary,
  HistoryPageQuery,
  ProgressSection
} from "../../downloader/types";

export interface UseProgressHistoryStateOptions {
  onOpenFilterDialog?: () => void;
}

/**
 * 管理进度页历史模式的分页查询、条件筛选、分组统计、批量清理与右键菜单状态。
 */
export function useProgressHistoryState(options: UseProgressHistoryStateOptions = {}) {
  const ctx = useProgressPageContext();

  const historyMode = ref(false);
  const historySearch = ref("");
  const historyDateFilter = ref("");
  const historyStatusFilter = ref("all");
  const historyPlatformFilter = ref("all");
  const historyGroupBy = ref("day");
  const historySortBy = ref("newest");
  const historyPage = ref(1);
  const historyPageSize = ref("20");
  const historyCleanupStrategy = ref("filteredRecords");
  const historyCleanupFeedback = ref("");
  const historyCleanupSubmitting = ref(false);
  const showHistoryCleanupDialog = ref(false);
  const showHistoryFilterDialog = ref(false);
  const historyPageItems = ref<DownloadTask[]>([]);
  const historyPageTotal = ref(0);
  const historyDaySummaries = ref<Record<string, HistoryDaySummary>>({});
  const historyCleanupCounts = ref<HistoryCleanupCounts | null>(null);
  const historyPageLoading = ref(false);
  const historyPageError = ref("");
  let historyPageRequestToken = 0;
  let skipNextHistoryPageWatch = false;
  let historySearchDebounceTimer: number | null = null;

  const historyContextMenu = ref<{
    visible: boolean;
    x: number;
    y: number;
    task: DownloadTask | null;
  }>({
    visible: false,
    x: 0,
    y: 0,
    task: null
  });

  function closeHistoryContextMenu() {
    if (!historyContextMenu.value.visible) return;
    historyContextMenu.value = { visible: false, x: 0, y: 0, task: null };
  }

  function openHistoryContextMenu(event: MouseEvent, item: DownloadTask) {
    event.preventDefault();
    event.stopPropagation();
    ctx.onSelectTask(item.id);
    const menuWidth = 176;
    const menuHeight = item.status === "finished" ? 184 : 144;
    const x = Math.min(event.clientX, Math.max(12, window.innerWidth - menuWidth - 12));
    const y = Math.min(event.clientY, Math.max(12, window.innerHeight - menuHeight - 12));
    historyContextMenu.value = {
      visible: true,
      x,
      y,
      task: item
    };
  }

  function handleHistoryContextMenuGlobalKeydown(event: KeyboardEvent) {
    if (event.key === "Escape") {
      closeHistoryContextMenu();
    }
  }

  const historyPageSizeNumber = computed(() => {
    const value = Number(historyPageSize.value);
    return Number.isFinite(value) && value > 0 ? value : 20;
  });

  function buildHistoryPageQuery(): HistoryPageQuery {
    return {
      page: historyPage.value,
      pageSize: historyPageSizeNumber.value,
      keyword: historySearch.value.trim(),
      date: historyDateFilter.value.trim(),
      status: historyStatusFilter.value,
      platform: historyPlatformFilter.value as HistoryPageQuery["platform"],
      sortBy: historySortBy.value as HistoryPageQuery["sortBy"]
    };
  }

  function buildRuntimeTaskMap() {
    const map = new Map<string, DownloadTask>();
    for (const item of ctx.historyTasks) {
      map.set(item.id, item);
    }
    for (const item of ctx.completedTasks) {
      map.set(item.id, item);
    }
    for (const item of ctx.downloadingTasks) {
      map.set(item.id, item);
    }
    return map;
  }

  function mergeHistoryPageItemWithRuntimeSnapshot(
    snapshotTask: DownloadTask,
    runtimeMap: Map<string, DownloadTask>
  ) {
    const currentTask = runtimeMap.get(snapshotTask.id);

    if (!currentTask) {
      return snapshotTask;
    }

    return {
      ...snapshotTask,
      ...currentTask,
      progress: currentTask.progress ?? snapshotTask.progress ?? 0,
      totalBytes: currentTask.totalBytes ?? snapshotTask.totalBytes,
      mediaMode: currentTask.mediaMode ?? snapshotTask.mediaMode,
      speed: currentTask.speed ?? snapshotTask.speed,
      maxSpeed: currentTask.maxSpeed ?? snapshotTask.maxSpeed,
      averageSpeed: currentTask.averageSpeed ?? snapshotTask.averageSpeed,
      eta: currentTask.eta ?? snapshotTask.eta,
      lastMessage: currentTask.lastMessage ?? snapshotTask.lastMessage,
      lastErrorMessage: currentTask.lastErrorMessage ?? snapshotTask.lastErrorMessage,
      elapsedSeconds: currentTask.elapsedSeconds ?? snapshotTask.elapsedSeconds,
      downloadElapsedSeconds: currentTask.downloadElapsedSeconds ?? snapshotTask.downloadElapsedSeconds,
      videoDownloadElapsedSeconds: currentTask.videoDownloadElapsedSeconds ?? snapshotTask.videoDownloadElapsedSeconds,
      videoTotalBytes: currentTask.videoTotalBytes ?? snapshotTask.videoTotalBytes
    };
  }

  async function refreshHistoryPage() {
    const requestToken = ++historyPageRequestToken;
    historyPageLoading.value = true;
    historyPageError.value = "";

    try {
      const result = await getHistoryPage(buildHistoryPageQuery());
      if (requestToken !== historyPageRequestToken) return;

      const runtimeMap = buildRuntimeTaskMap();
      historyPageItems.value = result.items.map((item) => (
        mergeHistoryPageItemWithRuntimeSnapshot(item, runtimeMap)
      ));
      historyPageTotal.value = result.total;
      historyDaySummaries.value = result.daySummaries ?? {};
      historyCleanupCounts.value = result.cleanupCounts ?? null;
      if (historyPage.value !== result.page) {
        skipNextHistoryPageWatch = true;
        historyPage.value = result.page;
      }
    } catch (error) {
      if (requestToken !== historyPageRequestToken) return;
      historyPageError.value = `加载历史失败: ${String(error)}`;
    } finally {
      if (requestToken === historyPageRequestToken) {
        historyPageLoading.value = false;
      }
    }
  }

  function toggleHistoryMode() {
    historyMode.value = !historyMode.value;
    historyCleanupFeedback.value = "";
  }

  function openTaskSection(section: ProgressSection) {
    historyMode.value = false;
    historyCleanupFeedback.value = "";
    ctx.onSetSection(section);
  }

  function historyTaskDateLabel(task: DownloadTask) {
    const timestamp = historyTaskTimestamp(task);
    if (!timestamp) return "";
    const date = new Date(timestamp);
    const year = date.getFullYear();
    const month = String(date.getMonth() + 1).padStart(2, "0");
    const day = String(date.getDate()).padStart(2, "0");
    return `${year}-${month}-${day}`;
  }

  function historyTaskMatchesCurrentFilters(task: DownloadTask) {
    const matchesDate = !historyDateFilter.value || historyTaskDateLabel(task) === historyDateFilter.value;
    const matchesStatus = historyStatusFilter.value === "all" || task.status === historyStatusFilter.value;
    const matchesPlatform = historyPlatformFilter.value === "all" || historyTaskPlatform(task) === historyPlatformFilter.value;
    const matchesKeyword = historyTaskMatchesKeyword(task, historySearch.value);
    return matchesDate && matchesStatus && matchesPlatform && matchesKeyword;
  }

  function resetHistoryFilters() {
    historyDateFilter.value = "";
    historyStatusFilter.value = "all";
    historyPlatformFilter.value = "all";
    historyGroupBy.value = "day";
    historySortBy.value = "newest";
  }

  const historyActiveFilterCount = computed(() => {
    let count = 0;
    if (historyDateFilter.value) count += 1;
    if (historyStatusFilter.value !== "all") count += 1;
    if (historyPlatformFilter.value !== "all") count += 1;
    if (historyGroupBy.value !== "day") count += 1;
    if (historySortBy.value !== "newest") count += 1;
    return count;
  });

  function openHistoryFilterDialog() {
    showHistoryFilterDialog.value = true;
    options.onOpenFilterDialog?.();
  }

  function closeHistoryFilterDialog() {
    showHistoryFilterDialog.value = false;
  }

  const historyTotalPages = computed(() => (
    Math.max(1, Math.ceil(historyPageTotal.value / historyPageSizeNumber.value))
  ));

  const paginatedHistoryTasks = computed(() => historyPageItems.value);

  const historySummaryTasks = computed(() => {
    const uniqueTasks = new Map<string, DownloadTask>();
    ctx.completedTasks.forEach((task) => {
      if (!uniqueTasks.has(task.id)) {
        uniqueTasks.set(task.id, task);
      }
    });
    ctx.historyTasks.forEach((task) => {
      if (!uniqueTasks.has(task.id)) {
        uniqueTasks.set(task.id, task);
      }
    });
    return [...uniqueTasks.values()];
  });

  const filteredHistoryTasks = computed(() => (
    historySummaryTasks.value.filter((task) => historyTaskMatchesCurrentFilters(task))
  ));

  const filteredHistoryGroupMap = computed(() => {
    const groups = new Map<string, DownloadTask[]>();
    for (const task of filteredHistoryTasks.value) {
      const key = historyGroupBy.value === "status"
        ? task.status
        : historyGroupBy.value === "platform"
          ? historyTaskPlatform(task)
          : historyTaskDateLabel(task);
      const current = groups.get(key) ?? [];
      current.push(task);
      groups.set(key, current);
    }
    return groups;
  });

  const historyGroups = computed(() => {
    if (historyGroupBy.value === "none") {
      const totalCount = Math.max(historyPageTotal.value, paginatedHistoryTasks.value.length);
      return [{
        key: "all",
        label: `全部记录 (${totalCount})`,
        items: paginatedHistoryTasks.value,
        summaryItems: paginatedHistoryTasks.value
      }];
    }

    const groups = new Map<string, DownloadTask[]>();
    for (const task of paginatedHistoryTasks.value) {
      const key = historyGroupBy.value === "status"
        ? task.status
        : historyGroupBy.value === "platform"
          ? historyTaskPlatform(task)
          : historyTaskDateLabel(task);
      const current = groups.get(key) ?? [];
      current.push(task);
      groups.set(key, current);
    }

    return [...groups.entries()].map(([key, items]) => {
      const memoryGroupItems = filteredHistoryGroupMap.value.get(key);
      const summaryItems = memoryGroupItems && memoryGroupItems.length >= items.length
        ? memoryGroupItems
        : items;
      const daySummary = historyGroupBy.value === "day"
        ? historyDaySummaries.value[key]
        : undefined;
      const summaryText = daySummary
        ? `共 ${daySummary.total} 条，YouTube ${daySummary.youtube} 条，B站 ${daySummary.bilibili} 条`
        : undefined;
      return {
        key,
        label: historyGroupBy.value === "status"
          ? `${ctx.statusLabel(key as DownloadTask["status"])}`
          : historyGroupBy.value === "platform"
            ? `${historyTaskPlatformLabel(items[0])}`
            : `${key || "未知日期"}`,
        items,
        summaryItems,
        summaryText
      };
    });
  });

  const historyCleanupTargetCount = computed(() => {
    switch (historyCleanupStrategy.value) {
      case "filteredRecords":
        return historyPageItems.value.length;
      case "completedRecords":
        return historyCleanupCounts.value?.completed
          ?? historySummaryTasks.value.filter((task) => task.status === "finished").length;
      case "failedRecords":
        return historyCleanupCounts.value?.failed
          ?? historySummaryTasks.value.filter((task) => task.status === "failed" || task.status === "cancelled").length;
      case "allRecords":
        return historyCleanupCounts.value?.all ?? historySummaryTasks.value.length;
      default:
        return 0;
    }
  });

  const historyCleanupDescription = computed(() => {
    const count = historyCleanupTargetCount.value;
    switch (historyCleanupStrategy.value) {
      case "filteredRecords":
        return `将删除当前页筛选命中的 ${count} 条历史记录。`;
      case "completedRecords":
        return `将清理全部已完成记录，共 ${count} 条。`;
      case "failedRecords":
        return `将清理全部失败/已取消记录，共 ${count} 条。`;
      case "allRecords":
        return `将清空全部历史记录，共 ${count} 条。`;
      default:
        return "";
    }
  });

  watch(
    [historyDateFilter, historyStatusFilter, historyPlatformFilter, historySortBy, historyPageSize],
    () => {
      historyPage.value = 1;
      historyCleanupFeedback.value = "";
    }
  );

  watch(
    [historyMode, historyPage, historyPageSize, historyDateFilter, historyStatusFilter, historyPlatformFilter, historySortBy],
    ([open]) => {
      if (!open) {
        closeHistoryContextMenu();
        return;
      }
      if (skipNextHistoryPageWatch) {
        skipNextHistoryPageWatch = false;
        return;
      }
      if (historySearchDebounceTimer !== null) {
        window.clearTimeout(historySearchDebounceTimer);
        historySearchDebounceTimer = null;
      }
      void refreshHistoryPage();
    }
  );

  watch(historySearch, () => {
    historyCleanupFeedback.value = "";
    if (!historyMode.value) return;
    if (historySearchDebounceTimer !== null) {
      window.clearTimeout(historySearchDebounceTimer);
    }
    historySearchDebounceTimer = window.setTimeout(() => {
      historySearchDebounceTimer = null;
      if (!historyMode.value) return;
      if (historyPage.value !== 1) {
        skipNextHistoryPageWatch = true;
        historyPage.value = 1;
      }
      void refreshHistoryPage();
    }, 220);
  });

  watch(
    [
      () => (historyMode.value ? ctx.downloadingTasks : null),
      () => (historyMode.value ? ctx.historyTasks : null),
      () => (historyMode.value ? ctx.completedTasks : null)
    ],
    () => {
      if (!historyMode.value || !historyPageItems.value.length) {
        return;
      }
      const runtimeMap = buildRuntimeTaskMap();
      if (!historyPageItems.value.some((item) => runtimeMap.has(item.id))) {
        return;
      }
      historyPageItems.value = historyPageItems.value.map((item) => (
        mergeHistoryPageItemWithRuntimeSnapshot(item, runtimeMap)
      ));
    }
  );

  watch(historyTotalPages, (value) => {
    if (!historyPageError.value && historyPage.value > value) {
      historyPage.value = value;
    }
  });

  async function triggerHistoryRedownload(item: DownloadTask) {
    closeHistoryContextMenu();
    const created = await ctx.onRedownloadTask(item.id, item);
    if (created !== false) {
      historyMode.value = false;
    }
  }

  async function deleteHistoryPageRecord(taskId: string) {
    await ctx.onDeleteHistoryTaskRecord(taskId);
    if (historyMode.value) {
      await refreshHistoryPage();
    }
  }

  function openHistoryCleanupDialog() {
    historyCleanupFeedback.value = "";
    showHistoryCleanupDialog.value = true;
  }

  function closeHistoryCleanupDialog() {
    if (historyCleanupSubmitting.value) return;
    showHistoryCleanupDialog.value = false;
  }

  async function confirmHistoryCleanup() {
    if (historyCleanupSubmitting.value) return;

    historyCleanupSubmitting.value = true;
    historyCleanupFeedback.value = "";
    try {
      const strategy = historyCleanupStrategy.value;
      if (strategy === "filteredRecords" && !historyPageItems.value.length) {
        historyCleanupFeedback.value = "当前没有符合条件的历史记录";
        return;
      }

      const ids = strategy === "filteredRecords"
        ? historyPageItems.value.map((task) => task.id)
        : undefined;
      const removedCount = await cleanupHistoryRecords(strategy, ids);
      if (removedCount === 0) {
        historyCleanupFeedback.value = "当前没有符合条件的历史记录";
        return;
      }

      if (strategy === "filteredRecords" && ids?.length) {
        ctx.onMarkDeletedTaskIds?.(ids);
      } else if (strategy === "completedRecords") {
        ctx.onMarkDeletedTaskIds?.(ctx.completedTasks.map((task) => task.id));
        ctx.onClearCompletedTasks?.();
      } else if (strategy === "failedRecords") {
        ctx.onMarkDeletedTaskIds?.(ctx.failedTasks.map((task) => task.id));
      } else if (strategy === "allRecords") {
        const allTerminalIds = [
          ...ctx.completedTasks.map((task) => task.id),
          ...ctx.failedTasks.map((task) => task.id)
        ];
        ctx.onMarkDeletedTaskIds?.(allTerminalIds);
        ctx.onClearCompletedTasks?.();
      }

      await ctx.onRefreshHistory();
      if (historyMode.value) {
        await refreshHistoryPage();
      }
      showHistoryCleanupDialog.value = false;
    } catch (error) {
      historyCleanupFeedback.value = `清理历史失败: ${String(error)}`;
    } finally {
      historyCleanupSubmitting.value = false;
    }
  }

  function goToPreviousHistoryPage() {
    historyPage.value = Math.max(1, historyPage.value - 1);
  }

  function goToNextHistoryPage() {
    historyPage.value = Math.min(historyTotalPages.value, historyPage.value + 1);
  }

  onMounted(() => {
    window.addEventListener("click", closeHistoryContextMenu);
    window.addEventListener("keydown", handleHistoryContextMenuGlobalKeydown);
  });

  onUnmounted(() => {
    if (historySearchDebounceTimer !== null) {
      window.clearTimeout(historySearchDebounceTimer);
      historySearchDebounceTimer = null;
    }
    window.removeEventListener("click", closeHistoryContextMenu);
    window.removeEventListener("keydown", handleHistoryContextMenuGlobalKeydown);
  });

  return {
    historyMode,
    historySearch,
    historyDateFilter,
    historyStatusFilter,
    historyPlatformFilter,
    historyGroupBy,
    historySortBy,
    historyPage,
    historyPageSize,
    historyCleanupStrategy,
    historyCleanupFeedback,
    historyCleanupSubmitting,
    showHistoryCleanupDialog,
    showHistoryFilterDialog,
    historyPageItems,
    historyPageTotal,
    historyPageLoading,
    historyPageError,
    historyContextMenu,
    historyActiveFilterCount,
    historyTotalPages,
    paginatedHistoryTasks,
    historyGroups,
    historyCleanupDescription,
    historyTaskDateLabel,
    closeHistoryContextMenu,
    openHistoryContextMenu,
    toggleHistoryMode,
    openTaskSection,
    resetHistoryFilters,
    openHistoryFilterDialog,
    closeHistoryFilterDialog,
    triggerHistoryRedownload,
    deleteHistoryPageRecord,
    openHistoryCleanupDialog,
    closeHistoryCleanupDialog,
    confirmHistoryCleanup,
    goToPreviousHistoryPage,
    goToNextHistoryPage
  };
}
