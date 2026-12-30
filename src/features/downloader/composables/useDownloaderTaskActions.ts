import type { ComputedRef, Ref } from "vue";
import type { DownloadTask, ProgressSection } from "../types";
import { computeDisplayedRunningElapsedSeconds } from "../utils/elapsedTiming";
import {
  cancelDownload as cancelDownloadCommand,
  cancelDownloadAndDelete as cancelDownloadAndDeleteCommand,
  clearHistory as clearHistoryCommand,
  deleteCompletedFilesAndHistory as deleteCompletedFilesAndHistoryCommand,
  deleteCompletedHistory as deleteCompletedHistoryCommand,
  deleteCompletedTask as deleteCompletedTaskCommand,
  deleteCompletedTaskAndFiles as deleteCompletedTaskAndFilesCommand,
  deleteFailedFilesAndHistory as deleteFailedFilesAndHistoryCommand,
  deleteHistoryTask as deleteHistoryTaskCommand,
  deleteHistoryTaskAndFiles as deleteHistoryTaskAndFilesCommand,
  pauseDownload as pauseDownloadCommand,
  resumeDownload as resumeDownloadCommand,
  startDownload as startDownloadCommand
} from "../../../shared/tauri/downloads";

interface ContextMenuState {
  visible: boolean;
  x: number;
  y: number;
  taskId: string | null;
}

interface UseDownloaderTaskActionsOptions {
  displayTasks: ComputedRef<DownloadTask[]>;
  completedTasks: ComputedRef<DownloadTask[]>;
  failedTasks: ComputedRef<DownloadTask[]>;
  activeTasks: Ref<DownloadTask[]>;
  history: Ref<DownloadTask[]>;
  completedHistory: Ref<DownloadTask[]>;
  progressSection: Ref<ProgressSection>;
  task: Ref<DownloadTask | null>;
  selectedTaskId: Ref<string | null>;
  contextMenu: Ref<ContextMenuState>;
  actionMessage: Ref<string>;
  appendLog: (line: string) => void;
  refreshHistory: () => Promise<void>;
  markDeletedTaskIds: (ids: string[]) => void;
  clearTaskTerminalState: (id: string) => void;
  removeCompletedTask: (id: string) => void;
  clearCompletedTasks: () => void;
  hideContextMenu: () => void;
  openOutputDir: (path?: string) => Promise<void>;
}

/**
 * 封装下载任务的取消、暂停、恢复和选择操作。
 */
export function useDownloaderTaskActions(options: UseDownloaderTaskActionsOptions) {
  const {
    displayTasks,
    completedTasks,
    failedTasks,
    activeTasks,
    history,
    completedHistory,
    progressSection,
    task,
    selectedTaskId,
    contextMenu,
    actionMessage,
    appendLog,
    refreshHistory,
    markDeletedTaskIds,
    clearTaskTerminalState,
    removeCompletedTask,
    clearCompletedTasks,
    hideContextMenu,
    openOutputDir
  } = options;

  /**
   * 移除对应的数据、状态或占用记录。
   */
  function removeTaskFromLocalState(id: string) {
    activeTasks.value = activeTasks.value.filter((item) => item.id !== id);
    history.value = history.value.filter((item) => item.id !== id);
    if (selectedTaskId.value === id) {
      selectedTaskId.value = null;
    }
    if (task.value?.id === id && task.value.status !== "running") {
      task.value = null;
    }
  }

  /**
   * 构建下载requestfrom任务。
   */
  function buildDownloadRequestFromTask(task: DownloadTask) {
    return {
      url: task.url,
      outputDir: task.outputDir,
      extraArgs: task.extraArgs,
      cookiesFromBrowser: task.cookiesFromBrowser,
      cookiesFile: task.cookiesFile,
      proxyMode: task.proxyMode,
      proxyAddress: task.proxyAddress,
      proxyPort: task.proxyPort,
      proxyUsername: task.proxyUsername,
      proxyPassword: task.proxyPassword,
      biliParseMode: task.biliParseMode,
      biliCdnHost: task.biliCdnHost,
      biliCollectionParseMode: task.biliCollectionParseMode,
      hardwareAccel: task.hardwareAccel,
      speedLimit: task.speedLimit,
      concurrentFragments: task.concurrentFragments,
      maxConcurrentDownloads: task.maxConcurrentDownloads,
      youtubeCollectionRequestPacingMode: task.youtubeCollectionRequestPacingMode,
      mediaMode: task.mediaMode || "av",
      selectedResolution: task.selectedResolution,
      selectedContainer: task.selectedContainer,
      selectedThumbnailFormat: task.selectedThumbnailFormat,
      selectedSubtitles: task.selectedSubtitles,
      subtitleFormat: task.subtitleFormat,
      embedSubtitlesMode: task.embedSubtitlesMode,
      audioQuality: task.audioQuality,
      codec: task.codec,
      audioCodec: task.audioCodec,
      selectedAudioTrack: task.selectedAudioTrack,
      downloadCollection: false,
      preview: {
        title: task.title,
        thumbnail: task.thumbnail,
        resolution: task.resolution,
        container: task.container,
        audioQuality: task.audioQuality,
        codec: task.codec,
        audioCodec: task.audioCodec,
        duration: task.duration,
        totalBytes: task.totalBytes
      },
      downloadDanmaku: Boolean(task.downloadDanmaku),
      downloadThumbnail: Boolean(task.downloadThumbnail),
      downloadSubtitles: Boolean(task.downloadSubtitles)
    };
  }

  async function cancelTask(id: string) {
    const targetTask = displayTasks.value.find((item) => item.id === id);
    if (!targetTask || !["running", "idle", "paused"].includes(targetTask.status)) return;

    try {
      await cancelDownloadCommand(id);
      actionMessage.value = "已发送取消请求";
    } catch (error) {
      actionMessage.value = `取消失败: ${String(error)}`;
      appendLog(`取消失败: ${String(error)}`);
    }
  }

  async function pauseTask(id: string) {
    const targetTask = displayTasks.value.find((item) => item.id === id);
    if (!targetTask || (targetTask.status !== "running" && targetTask.status !== "idle")) return;

    const frozenElapsedSeconds = computeDisplayedRunningElapsedSeconds(targetTask);

    const previousActiveTasks = activeTasks.value;
    const previousTask = task.value;
    const freezeTaskLocally = (item: DownloadTask): DownloadTask => (
      item.id === id
        ? {
            ...item,
            status: "paused",
            lastMessage: "任务已暂停",
            elapsedSeconds: frozenElapsedSeconds,
            startedAt: undefined,
            elapsedSecondsUpdatedAt: undefined,
            speed: undefined,
            eta: undefined
          }
        : item
    );

    try {
      activeTasks.value = activeTasks.value.map(freezeTaskLocally);
      if (task.value?.id === id) {
        task.value = freezeTaskLocally(task.value);
      }
      actionMessage.value = "正在暂停任务...";
      await pauseDownloadCommand(id);
      await refreshHistory();
      actionMessage.value = "任务已暂停";
    } catch (error) {
      activeTasks.value = previousActiveTasks;
      if (previousTask && task.value?.id === id) {
        task.value = previousTask;
      }
      void refreshHistory();
      actionMessage.value = `暂停失败: ${String(error)}`;
      appendLog(`暂停失败: ${String(error)}`);
    }
  }

  async function resumeTask(id: string) {
    const targetTask = displayTasks.value.find((item) => item.id === id);
    if (!targetTask || !["paused", "failed", "cancelled"].includes(targetTask.status)) return;

    try {
      clearTaskTerminalState(id);
      history.value = history.value.filter((item) => item.id !== id);
      activeTasks.value = activeTasks.value.some((item) => item.id === id)
        ? activeTasks.value.map((item) => (
            item.id === id
              ? {
                  ...item,
                  status: "running",
                  lastMessage: "正在断点续传",
                  startedAt: undefined,
                  elapsedSecondsUpdatedAt: undefined,
                  downloadElapsedSeconds: undefined,
                  videoDownloadElapsedSeconds: undefined,
                  speed: undefined,
                  eta: undefined,
                  finishedAt: undefined
                }
              : item
          ))
        : [
            {
              ...targetTask,
              status: "running",
              lastMessage: "正在断点续传",
              startedAt: undefined,
              elapsedSecondsUpdatedAt: undefined,
              downloadElapsedSeconds: undefined,
              videoDownloadElapsedSeconds: undefined,
              speed: undefined,
              eta: undefined,
              finishedAt: undefined
            },
            ...activeTasks.value.filter((item) => item.id !== id)
          ];
      if (task.value?.id === id) {
        task.value = {
          ...task.value,
          status: "running",
          lastMessage: "正在断点续传",
          startedAt: undefined,
          elapsedSecondsUpdatedAt: undefined,
          downloadElapsedSeconds: undefined,
          videoDownloadElapsedSeconds: undefined,
          speed: undefined,
          eta: undefined,
          finishedAt: undefined
        };
      }
      progressSection.value = "downloading";
      await resumeDownloadCommand(id);
      await refreshHistory();
      actionMessage.value = "已发送断点续传请求";
    } catch (error) {
      void refreshHistory();
      actionMessage.value = `断点续传失败: ${String(error)}`;
      appendLog(`断点续传失败: ${String(error)}`);
    }
  }

  const redownloadingTaskIds = new Set<string>();

  async function redownloadTask(id: string, fallbackTask?: DownloadTask): Promise<boolean> {
    if (redownloadingTaskIds.has(id)) return false;
    const targetTask = history.value.find((item) => item.id === id)
      ?? completedHistory.value.find((item) => item.id === id)
      ?? activeTasks.value.find((item) => item.id === id)
      ?? fallbackTask;
    if (!targetTask) {
      actionMessage.value = "未找到对应的历史任务记录";
      return false;
    }
    const shouldRemoveFailedRecord = targetTask.status === "failed" || targetTask.status === "cancelled";

    redownloadingTaskIds.add(id);
    try {
      actionMessage.value = "正在重新创建下载任务...";
      const request = buildDownloadRequestFromTask(targetTask);
      const createdTasks = [await startDownloadCommand(request)];
      const createdTask = createdTasks[0];
      if (!createdTask) {
        throw new Error("未能重新创建下载任务");
      }
      if (shouldRemoveFailedRecord) {
        markDeletedTaskIds([targetTask.id]);
        removeTaskFromLocalState(targetTask.id);
        await deleteHistoryTaskCommand(targetTask.id).catch(() => {});
      }
      task.value = createdTask;
      selectedTaskId.value = createdTask.id;
      progressSection.value = "downloading";
      activeTasks.value = [
        ...createdTasks,
        ...activeTasks.value.filter((item) => !createdTasks.some((created) => created.id === item.id))
      ];
      await refreshHistory();
      const message = "已重新创建下载任务";
      actionMessage.value = message;
      appendLog(`${message}: ${createdTasks.map((item) => item.id).join(", ")}`);
      return true;
    } catch (error) {
      const message = `重新下载失败: ${String(error)}`;
      actionMessage.value = message;
      appendLog(message);
      return false;
    } finally {
      redownloadingTaskIds.delete(id);
    }
  }

  async function togglePauseResume(item: DownloadTask) {
    if (item.status === "running" || item.status === "idle") {
      await pauseTask(item.id);
      return;
    }
    if (item.status === "paused" || item.status === "failed" || item.status === "cancelled") {
      await resumeTask(item.id);
    }
  }

  /**
   * 判断是否可以执行resume任务。
   */
  function canResumeTask(id: string | null) {
    if (!id) return false;
    const targetTask = displayTasks.value.find((item) => item.id === id);
    return Boolean(targetTask && ["paused", "failed", "cancelled"].includes(targetTask.status));
  }

  function collectBatchDownloadTasks() {
    const tasksById = new Map<string, DownloadTask>();
    for (const item of [...activeTasks.value, ...history.value]) {
      if (tasksById.has(item.id)) {
        continue;
      }
      if (!["running", "paused", "idle"].includes(item.status)) {
        continue;
      }
      tasksById.set(item.id, item);
    }
    return [...tasksById.values()];
  }

  async function cancelAllTasks() {
    if (batchDownloadControlInFlight) return;
    const cancellableTasks = collectBatchDownloadTasks();
    if (!cancellableTasks.length) {
      actionMessage.value = "当前没有进行中的任务";
      return;
    }

    batchDownloadControlInFlight = true;
    try {
      const queuedTasks = cancellableTasks.filter((item) => item.status === "idle");
      const activeItems = cancellableTasks.filter((item) => item.status !== "idle");
      actionMessage.value = `正在发送 ${cancellableTasks.length} 个任务的取消请求...`;
      // 先移出并取消排队中的 idle 任务，再取消正在运行的任务，防止释放槽位后排队任务被瞬间拉起
      if (queuedTasks.length) {
        await Promise.allSettled(queuedTasks.map((item) => cancelDownloadCommand(item.id)));
      }
      if (activeItems.length) {
        await Promise.allSettled(activeItems.map((item) => cancelDownloadCommand(item.id)));
      }
      await refreshHistory();
      actionMessage.value = `已发送 ${cancellableTasks.length} 个任务的取消请求`;
    } finally {
      batchDownloadControlInFlight = false;
    }
  }

  const BATCH_RESUME_CONCURRENCY = 6;
  let batchDownloadControlInFlight = false;
  let batchClearCompletedInFlight = false;
  let batchDeleteCompletedInFlight = false;
  let batchDeleteFailedInFlight = false;

  async function runSettledWithConcurrency<T>(
    items: T[],
    concurrency: number,
    worker: (item: T) => Promise<unknown>
  ): Promise<PromiseSettledResult<unknown>[]> {
    const results = new Array<PromiseSettledResult<unknown>>(items.length);
    const limit = Math.max(1, Math.min(concurrency, items.length));
    let nextIndex = 0;

    async function consume() {
      while (nextIndex < items.length) {
        const currentIndex = nextIndex;
        nextIndex += 1;
        try {
          const value = await worker(items[currentIndex]);
          results[currentIndex] = { status: "fulfilled", value };
        } catch (reason) {
          results[currentIndex] = { status: "rejected", reason };
        }
      }
    }

    await Promise.all(Array.from({ length: limit }, () => consume()));
    return results;
  }

  async function deleteAllDownloadingTasks(
    onProgress?: (progress: { deleted: number; processed: number; total: number }) => void
  ) {
    if (batchDownloadControlInFlight) return;
    const downloadingItems = collectBatchDownloadTasks();
    if (!downloadingItems.length) {
      actionMessage.value = "当前没有可删除的下载任务";
      return;
    }

    batchDownloadControlInFlight = true;
    try {
      const total = downloadingItems.length;
      let deletedCount = 0;
      let processedCount = 0;
      onProgress?.({ deleted: 0, processed: 0, total });

      const queuedItems = downloadingItems.filter((item) => item.status === "idle");
      const otherItems = downloadingItems.filter((item) => item.status !== "idle");
      actionMessage.value = `正在删除 ${total} 个下载任务...`;
      const queuedResults = queuedItems.length
        ? await Promise.allSettled(
            queuedItems.map(async (item) => {
              try {
                const value = await cancelDownloadAndDeleteCommand(item.id);
                deletedCount += 1;
                return value;
              } finally {
                processedCount += 1;
                onProgress?.({ deleted: deletedCount, processed: processedCount, total });
              }
            })
          )
        : [];
      const otherResults = otherItems.length
        ? await Promise.allSettled(
            otherItems.map(async (item) => {
              try {
                // 统一走 cancelDownloadAndDeleteCommand：即便刚点过「全部暂停」底层仍在收尾，也会等待完全停止后再删除，避免竞态报错。
                const value = await cancelDownloadAndDeleteCommand(item.id);
                deletedCount += 1;
                return value;
              } finally {
                processedCount += 1;
                onProgress?.({ deleted: deletedCount, processed: processedCount, total });
              }
            })
          )
        : [];
      const orderedItems = [...queuedItems, ...otherItems];
      const results = [...queuedResults, ...otherResults];

      const deletedTaskIds = orderedItems
        .filter((_, index) => results[index]?.status === "fulfilled")
        .map((item) => item.id);
      if (deletedTaskIds.length) {
        markDeletedTaskIds(deletedTaskIds);
      }
      await refreshHistory();

      if (
        selectedTaskId.value
        && !activeTasks.value.some((item) => item.id === selectedTaskId.value)
        && !history.value.some((item) => item.id === selectedTaskId.value)
        && !completedHistory.value.some((item) => item.id === selectedTaskId.value)
      ) {
        selectedTaskId.value = null;
      }
      const currentTask = task.value;
      if (
        currentTask?.id
        && (
          deletedTaskIds.includes(currentTask.id)
          || (
            !activeTasks.value.some((item) => item.id === currentTask.id)
            && !history.value.some((item) => item.id === currentTask.id)
            && !completedHistory.value.some((item) => item.id === currentTask.id)
          )
        )
      ) {
        task.value = null;
      }

      const successCount = results.filter((item) => item.status === "fulfilled").length;
      actionMessage.value = successCount === downloadingItems.length
        ? `已删除 ${successCount} 个下载任务`
        : `已删除 ${successCount} 个下载任务，${downloadingItems.length - successCount} 个任务删除失败`;
    } finally {
      batchDownloadControlInFlight = false;
    }
  }

  async function startAllTasks() {
    if (batchDownloadControlInFlight) return;
    const resumableTasks = collectBatchDownloadTasks().filter((item) => item.status === "paused");
    if (!resumableTasks.length) {
      actionMessage.value = "当前没有可开始的任务";
      return;
    }

    batchDownloadControlInFlight = true;
    try {
      actionMessage.value = `正在开始 ${resumableTasks.length} 个任务...`;
      const results = await runSettledWithConcurrency(
        resumableTasks,
        BATCH_RESUME_CONCURRENCY,
        async (item) => {
          clearTaskTerminalState(item.id);
          try {
            await resumeDownloadCommand(item.id);
          } catch (error) {
            appendLog(`继续下载失败 (${item.id}): ${String(error)}`);
            throw error;
          }
        }
      );
      const successCount = results.filter((item) => item.status === "fulfilled").length;
      await refreshHistory();

      actionMessage.value = successCount === resumableTasks.length
        ? `已开始 ${successCount} 个任务`
        : `已开始 ${successCount} 个任务，${resumableTasks.length - successCount} 个任务失败`;
    } finally {
      batchDownloadControlInFlight = false;
    }
  }

  async function resumeFailedTasks() {
    if (batchDownloadControlInFlight) return;
    const resumableTasks = failedTasks.value.filter((item) => (
      item.status === "failed" || item.status === "cancelled"
    ));
    if (!resumableTasks.length) {
      actionMessage.value = "当前没有可继续下载的失败任务";
      return;
    }

    batchDownloadControlInFlight = true;
    try {
      actionMessage.value = `正在继续下载 ${resumableTasks.length} 个失败任务...`;
      const results = await runSettledWithConcurrency(
        resumableTasks,
        BATCH_RESUME_CONCURRENCY,
        async (item) => {
          clearTaskTerminalState(item.id);
          try {
            await resumeDownloadCommand(item.id);
          } catch (error) {
            appendLog(`重试失败任务出错 (${item.id}): ${String(error)}`);
            throw error;
          }
        }
      );
      const successCount = results.filter((item) => item.status === "fulfilled").length;
      if (successCount > 0) {
        progressSection.value = "downloading";
      }
      await refreshHistory();

      actionMessage.value = successCount === resumableTasks.length
        ? `已继续下载 ${successCount} 个失败任务`
        : `已继续下载 ${successCount} 个失败任务，${resumableTasks.length - successCount} 个任务失败`;
    } finally {
      batchDownloadControlInFlight = false;
    }
  }

  async function pauseAllTasks() {
    if (batchDownloadControlInFlight) return;
    const pausableTasks = collectBatchDownloadTasks();
    const queuedTasks = pausableTasks.filter((item) => item.status === "idle");
    const runningTasks = pausableTasks.filter((item) => item.status === "running");
    const totalCount = queuedTasks.length + runningTasks.length;
    if (!totalCount) {
      actionMessage.value = "当前没有可暂停的任务";
      return;
    }

    batchDownloadControlInFlight = true;
    try {
      actionMessage.value = `正在发送 ${totalCount} 个任务的暂停请求...`;
      // 先移出并暂停所有排队中的 idle 任务，再停止正在下载的 running 任务，
      // 防止 running 释放并发槽位后排队任务被调度器瞬间顶替启动。
      const queuedResults = queuedTasks.length
        ? await Promise.allSettled(queuedTasks.map((item) => pauseDownloadCommand(item.id)))
        : [];
      const runningResults = runningTasks.length
        ? await Promise.allSettled(runningTasks.map((item) => pauseDownloadCommand(item.id)))
        : [];
      const results = [...queuedResults, ...runningResults];
      await refreshHistory();

      const successCount = results.filter((item) => item.status === "fulfilled").length;
      actionMessage.value = successCount === totalCount
        ? `已暂停 ${successCount} 个任务`
        : `已暂停 ${successCount} 个任务，${totalCount - successCount} 个任务失败`;
    } finally {
      batchDownloadControlInFlight = false;
    }
  }

  async function deleteCompletedRecords() {
    if (batchClearCompletedInFlight || batchDeleteCompletedInFlight) return;
    if (!completedTasks.value.length) {
      const message = "当前没有可删除的记录";
      actionMessage.value = message;
      appendLog(message);
      return;
    }

    batchClearCompletedInFlight = true;
    try {
      const removedIds = completedTasks.value.map((item) => item.id);
      const removedCount = await deleteCompletedHistoryCommand();
      markDeletedTaskIds(removedIds);
      await refreshHistory();
      const message = removedCount > 0 ? `已删除 ${removedCount} 条记录` : "当前没有可删除的记录";
      actionMessage.value = message;
      appendLog(message);
    } catch (error) {
      const message = `删除记录失败: ${String(error)}`;
      actionMessage.value = message;
      appendLog(message);
    } finally {
      batchClearCompletedInFlight = false;
    }
  }

  async function deleteCompletedFilesAndRecords(): Promise<{ ok: boolean; message: string }> {
    if (batchDeleteCompletedInFlight || batchClearCompletedInFlight) {
      return { ok: false, message: "正在清理已完成记录，请稍候" };
    }
    if (!completedTasks.value.length) {
      const message = "当前没有可删除的记录";
      actionMessage.value = message;
      appendLog(message);
      return { ok: false, message };
    }

    batchDeleteCompletedInFlight = true;
    try {
      const removedIds = completedTasks.value.map((item) => item.id);
      const deletedFilesCount = await deleteCompletedFilesAndHistoryCommand();
      markDeletedTaskIds(removedIds);
      await refreshHistory();

      const message = deletedFilesCount > 0
        ? `已删除 ${deletedFilesCount} 个本地文件并清空记录`
        : "已清空记录，未找到可删除的本地文件";
      actionMessage.value = message;
      appendLog(message);
      return { ok: true, message };
    } catch (error) {
      await refreshHistory();
      const message = `删除本地文件失败: ${String(error)}`;
      actionMessage.value = message;
      appendLog(message);
      return { ok: false, message };
    } finally {
      batchDeleteCompletedInFlight = false;
    }
  }

  async function deleteFailedFilesAndRecords(): Promise<{ ok: boolean; message: string }> {
    if (batchDeleteFailedInFlight) {
      return { ok: false, message: "正在清理失败记录，请稍候" };
    }
    if (!failedTasks.value.length) {
      const message = "当前没有可删除的失败记录";
      actionMessage.value = message;
      return { ok: false, message };
    }

    batchDeleteFailedInFlight = true;
    const deletedTaskIds = failedTasks.value.map((item) => item.id);
    try {
      const deletedFilesCount = await deleteFailedFilesAndHistoryCommand();
      markDeletedTaskIds(deletedTaskIds);
      await refreshHistory();

      if (
        selectedTaskId.value
        && !activeTasks.value.some((item) => item.id === selectedTaskId.value)
        && !history.value.some((item) => item.id === selectedTaskId.value)
        && !completedHistory.value.some((item) => item.id === selectedTaskId.value)
      ) {
        selectedTaskId.value = null;
      }
      const currentTask = task.value;
      if (
        currentTask?.id
        && !activeTasks.value.some((item) => item.id === currentTask.id)
        && !history.value.some((item) => item.id === currentTask.id)
        && !completedHistory.value.some((item) => item.id === currentTask.id)
        && currentTask.status !== "running"
      ) {
        task.value = null;
      }

      const message = deletedFilesCount > 0
        ? `已删除 ${deletedFilesCount} 个本地文件并清空失败记录`
        : "已清空失败记录，未找到可删除的本地文件";
      actionMessage.value = message;
      appendLog(message);
      return { ok: true, message };
    } catch (error) {
      await refreshHistory();
      const rawMessage = String(error);
      const message = rawMessage.includes("delete_failed_files_and_history")
        ? "当前运行中的应用还没有加载这个删除命令，请重启应用后再试。"
        : `删除失败视频本地文件失败: ${rawMessage}`;
      actionMessage.value = message;
      return { ok: false, message };
    } finally {
      batchDeleteFailedInFlight = false;
    }
  }

  async function deleteTaskRecord(id: string) {
    try {
      await deleteCompletedTaskCommand(id);
      markDeletedTaskIds([id]);
      removeCompletedTask(id);
      hideContextMenu();
    } catch (error) {
      actionMessage.value = `删除记录失败: ${String(error)}`;
    }
  }

  async function deleteTaskFilesAndRecord(id: string) {
    try {
      const deletedFilesCount = await deleteCompletedTaskAndFilesCommand(id);
      markDeletedTaskIds([id]);
      removeCompletedTask(id);
      hideContextMenu();
      actionMessage.value = deletedFilesCount > 0
        ? `已删除 ${deletedFilesCount} 个本地文件并移除记录`
        : "已移除记录，未找到可删除的本地文件";
    } catch (error) {
      actionMessage.value = `删除本地文件失败: ${String(error)}`;
    }
  }

  async function clearAllRecords() {
    try {
      await clearHistoryCommand();
      const isActiveStatus = (status: string) =>
        status === "running" || status === "paused" || status === "idle";
      const removedIds = [
        ...activeTasks.value.filter((item) => !isActiveStatus(item.status)).map((item) => item.id),
        ...history.value.filter((item) => !isActiveStatus(item.status)).map((item) => item.id),
        ...completedHistory.value.map((item) => item.id)
      ];
      markDeletedTaskIds(removedIds);
      activeTasks.value = activeTasks.value.filter((item) => isActiveStatus(item.status));
      history.value = history.value.filter((item) => isActiveStatus(item.status));
      clearCompletedTasks();
      if (
        selectedTaskId.value
        && !activeTasks.value.some((item) => item.id === selectedTaskId.value)
        && !history.value.some((item) => item.id === selectedTaskId.value)
      ) {
        selectedTaskId.value = null;
      }
      if (task.value && !isActiveStatus(task.value.status)) {
        task.value = null;
      }
      hideContextMenu();
      actionMessage.value = "已删除全部记录";
    } catch (error) {
      actionMessage.value = `删除全部记录失败: ${String(error)}`;
    }
  }

  async function deleteHistoryTaskRecord(id: string) {
    try {
      await deleteHistoryTaskCommand(id);
      markDeletedTaskIds([id]);
      removeTaskFromLocalState(id);
      removeCompletedTask(id);
      hideContextMenu();
    } catch (error) {
      actionMessage.value = `删除记录失败: ${String(error)}`;
    }
  }

  async function deleteHistoryTaskFilesAndRecord(id: string) {
    try {
      const deletedFilesCount = await deleteHistoryTaskAndFilesCommand(id);
      markDeletedTaskIds([id]);
      removeTaskFromLocalState(id);
      removeCompletedTask(id);
      hideContextMenu();
      actionMessage.value = deletedFilesCount > 0
        ? `已删除 ${deletedFilesCount} 个本地文件并移除记录`
        : "已移除记录，未找到可删除的本地文件";
    } catch (error) {
      actionMessage.value = `删除本地文件失败: ${String(error)}`;
    }
  }

  /**
   * 选中选择任务。
   */
  function selectTask(id: string) {
    selectedTaskId.value = id;
  }

  /**
   * 处理任务右键菜单。
   */
  function handleTaskContextMenu(event: MouseEvent, id: string) {
    event.preventDefault();
    selectedTaskId.value = id;
    contextMenu.value = {
      visible: true,
      x: event.clientX,
      y: event.clientY,
      taskId: id
    };
  }

  async function handleContextCancel() {
    if (!contextMenu.value.taskId) return;
    const id = contextMenu.value.taskId;
    const targetTask = displayTasks.value.find((item) => item.id === id);
    if (!targetTask || !["running", "idle", "paused"].includes(targetTask.status)) {
      hideContextMenu();
      return;
    }

    try {
      const deletedFilesCount = await cancelDownloadAndDeleteCommand(id);
      markDeletedTaskIds([id]);
      removeTaskFromLocalState(id);
      hideContextMenu();
      actionMessage.value = deletedFilesCount > 0
        ? `已取消当前任务，并删除 ${deletedFilesCount} 个本地文件`
        : "已取消当前任务，并移除记录";
    } catch (error) {
      actionMessage.value = `取消任务失败: ${String(error)}`;
      appendLog(`取消任务失败: ${String(error)}`);
    }
  }

  async function handleContextDelete() {
    if (!contextMenu.value.taskId) return;
    await deleteTaskRecord(contextMenu.value.taskId);
  }

  async function handleContextOpenOutputDir() {
    if (!contextMenu.value.taskId) return;
    const targetTask = displayTasks.value.find((item) => item.id === contextMenu.value.taskId);
    await openOutputDir(targetTask?.outputDir);
    hideContextMenu();
  }

  async function handleContextResume() {
    if (!contextMenu.value.taskId) return;
    await resumeTask(contextMenu.value.taskId);
    hideContextMenu();
  }

  async function handleContextPause() {
    if (!contextMenu.value.taskId) return;
    await pauseTask(contextMenu.value.taskId);
    hideContextMenu();
  }

  return {
    cancelTask,
    pauseTask,
    resumeTask,
    redownloadTask,
    togglePauseResume,
    canResumeTask,
    cancelAllTasks,
    deleteAllDownloadingTasks,
    startAllTasks,
    resumeFailedTasks,
    pauseAllTasks,
    deleteCompletedRecords,
    deleteCompletedFilesAndRecords,
    deleteFailedFilesAndRecords,
    deleteTaskRecord,
    deleteTaskFilesAndRecord,
    deleteHistoryTaskRecord,
    deleteHistoryTaskFilesAndRecord,
    clearAllRecords,
    selectTask,
    handleTaskContextMenu,
    handleContextCancel,
    handleContextPause,
    handleContextDelete,
    handleContextOpenOutputDir,
    handleContextResume
  };
}
