import type { Ref } from "vue";
import type { DownloadTask } from "../types";
import {
  chooseOutputDir as chooseOutputDirCommand,
  getDefaultOutputDir,
  openCompletedVideoFile as openCompletedVideoFileCommand,
  openOutputDir as openOutputDirCommand
} from "../../../shared/tauri/filesystem";

interface SearchFormState {
  outputDir: string;
}

interface UseDownloaderFileActionsOptions {
  searchForm: SearchFormState;
  task: Ref<DownloadTask | null>;
  actionMessage: Ref<string>;
}

/** 封装下载目录选择和已完成文件打开操作。 */
export function useDownloaderFileActions(options: UseDownloaderFileActionsOptions) {
  const {
    searchForm,
    task,
    actionMessage
  } = options;

  /** 读取系统默认下载目录并回填到搜索表单。 */
  async function useDefaultOutputDir() {
    try {
      searchForm.outputDir = await getDefaultOutputDir();
      actionMessage.value = "已填入系统下载目录";
    } catch (error) {
      actionMessage.value = `读取默认目录失败: ${String(error)}`;
    }
  }

  /** 打开目录选择器并更新当前输出目录。 */
  async function pickOutputDir() {
    try {
      const selected = await chooseOutputDirCommand();
      if (!selected) {
        return;
      }
      searchForm.outputDir = selected;
      actionMessage.value = "已选择下载目录";
    } catch (error) {
      actionMessage.value = `选择目录失败: ${String(error)}`;
    }
  }

  /** 打开指定目录，未传入时优先打开主下载目录，再按当前任务或默认目录回退。 */
  async function openOutputDir(path?: string) {
    let target = path || searchForm.outputDir || task.value?.outputDir;

    if (!target) {
      try {
        target = await getDefaultOutputDir();
      } catch (error) {
        actionMessage.value = `读取默认目录失败: ${String(error)}`;
        return;
      }
    }

    try {
      await openOutputDirCommand(target);
    } catch (error) {
      actionMessage.value = `打开目录失败: ${String(error)}`;
    }
  }

  /** 打开已完成任务对应的视频文件。 */
  async function openCompletedVideoFile(taskItem: DownloadTask) {
    if (taskItem.status !== "finished") {
      return;
    }

    try {
      await openCompletedVideoFileCommand(taskItem);
    } catch (error) {
      actionMessage.value = `打开视频失败: ${String(error)}`;
    }
  }

  return {
    useDefaultOutputDir,
    pickOutputDir,
    openOutputDir,
    openCompletedVideoFile
  };
}
