import { computed, inject, provide, type ComputedRef, type InjectionKey } from "vue";
import type {
  CompletedPromptSoundMode,
  CompletedPromptSoundPreset,
  CompletedPromptWindowMode,
  ConcurrentFragmentsSettingOption,
  DownloadConcurrencyOption,
  DownloadSpeedLimitOption,
  DownloadTask,
  ParseTaskItem,
  PreviewWindowMode,
  ProgressSection,
  YoutubeCollectionRequestPacingMode
} from "../../downloader/types";

export interface ProgressPageContext {
  parseTasks: ParseTaskItem[];
  historyTasks: DownloadTask[];
  progressSection: ProgressSection;
  downloadingTasks: DownloadTask[];
  completedTasks: DownloadTask[];
  failedTasks: DownloadTask[];
  visibleTasks: DownloadTask[];
  selectedTaskId: string | null;
  statusLabel: (status: DownloadTask["status"]) => string;
  progressText: (task: DownloadTask) => string;
  isTaskParsing: (task: DownloadTask) => boolean;
  formatBytes: (value?: number) => string;
  formatDuration: (value?: number) => string;
  formatTime: (value?: string) => string;
  normalizeThumbnailUrl: (value?: string) => string;
  outputDir?: string;
  previewWindowMode: PreviewWindowMode;
  completedPromptWindowEnabled: boolean;
  completedPromptWindowMode: CompletedPromptWindowMode;
  completedPromptSoundEnabled: boolean;
  completedPromptSoundMode: CompletedPromptSoundMode;
  completedPromptSoundPreset: CompletedPromptSoundPreset;
  completedPromptSoundVolume: number;
  completedPromptSoundCustomPath: string;
  completedAutoShutdownEnabled: boolean;
  downloadSpeedLimit: DownloadSpeedLimitOption;
  downloadMaxConcurrency: DownloadConcurrencyOption;
  disableDownloadRecordWrite: boolean;
  biliDirectConcurrentFragments: ConcurrentFragmentsSettingOption;
  ytDlpConcurrentFragments: ConcurrentFragmentsSettingOption;
  youtubeCollectionRequestPacingMode: YoutubeCollectionRequestPacingMode;
  biliFailedRetryEnabled: boolean;
  biliFailedRetryErrorTypes: string[];
  biliFailedRetryCount: "1" | "3" | "5";
  youtubeFailedRetryEnabled: boolean;
  youtubeFailedRetryErrorTypes: string[];
  youtubeFailedRetryCount: "1" | "3" | "5";
  proxyMode: "none" | "system" | "http" | "https" | "socket";
  httpsProxyAddress: string;
  httpsProxyPort: string;
  httpsProxyUsername: string;
  httpsProxyPassword: string;
  socketProxyAddress: string;
  socketProxyPort: string;
  socketProxyUsername: string;
  socketProxyPassword: string;
  onAppendLog: (
    line: string,
    options?: {
      rawLine?: string;
      iconSrc?: string;
      iconAlt?: string;
    }
  ) => void;
  onSetSection: (section: ProgressSection) => void;
  onUpdatePreviewWindowMode: (value: PreviewWindowMode) => void;
  onUpdateCompletedPromptWindowEnabled: (value: boolean) => void;
  onUpdateCompletedPromptWindowMode: (value: CompletedPromptWindowMode) => void;
  onUpdateCompletedPromptSoundEnabled: (value: boolean) => void;
  onUpdateCompletedPromptSoundMode: (value: CompletedPromptSoundMode) => void;
  onUpdateCompletedPromptSoundPreset: (value: CompletedPromptSoundPreset) => void;
  onUpdateCompletedPromptSoundVolume: (value: number) => void;
  onUpdateCompletedPromptSoundCustomPath: (value: string) => void;
  onUpdateCompletedAutoShutdownEnabled: (value: boolean) => void;
  onTestCompletedSound?: (override?: {
    preset?: CompletedPromptSoundPreset;
    volume?: number;
    customPath?: string;
  }) => void;
  onUpdateDownloadSpeedLimit: (value: DownloadSpeedLimitOption) => void;
  onUpdateDownloadMaxConcurrency: (value: DownloadConcurrencyOption) => void;
  onUpdateDisableDownloadRecordWrite: (value: boolean) => void;
  onUpdateBiliDirectConcurrentFragments: (value: ConcurrentFragmentsSettingOption) => void;
  onUpdateYtDlpConcurrentFragments: (value: ConcurrentFragmentsSettingOption) => void;
  onUpdateYoutubeCollectionRequestPacingMode: (value: YoutubeCollectionRequestPacingMode) => void;
  onUpdateBiliFailedRetryEnabled: (value: boolean) => void;
  onUpdateBiliFailedRetryErrorTypes: (value: string[]) => void;
  onUpdateBiliFailedRetryCount: (value: "1" | "3" | "5") => void;
  onUpdateYoutubeFailedRetryEnabled: (value: boolean) => void;
  onUpdateYoutubeFailedRetryErrorTypes: (value: string[]) => void;
  onUpdateYoutubeFailedRetryCount: (value: "1" | "3" | "5") => void;
  onParseTaskContextMenu: (event: MouseEvent, sessionId: string) => void;
  onSelectTask: (id: string) => void;
  onTaskContextMenu: (event: MouseEvent, id: string) => void;
  onCancelParseTask: (sessionId: string) => void;
  onCancelTask: (id: string) => void | Promise<void>;
  onTogglePauseResume: (task: DownloadTask) => void;
  onRedownloadTask: (id: string, fallbackTask?: DownloadTask) => void | boolean | Promise<void | boolean>;
  onStartAllTasks: () => void | Promise<void>;
  onStartFailedTasks: () => void | Promise<void>;
  onPauseAllTasks: () => void | Promise<void>;
  onCancelAllTasks: () => void;
  onDeleteAllDownloadingTasks: (
    onProgress?: (progress: { deleted: number; processed: number; total: number }) => void
  ) => void | Promise<void>;
  onCancelAllParseTasks: () => void;
  onDeleteRecords: () => void | Promise<void>;
  onDeleteFilesAndRecords: () => Promise<{ ok: boolean; message: string }>;
  onDeleteFailedFilesAndRecords: () => Promise<{ ok: boolean; message: string }>;
  onDeleteTaskRecord: (id: string) => void | Promise<void>;
  onDeleteTaskFilesAndRecord: (id: string) => void | Promise<void>;
  onDeleteHistoryTaskRecord: (id: string) => void | Promise<void>;
  onDeleteHistoryTaskFilesAndRecord: (id: string) => void | Promise<void>;
  onClearAllHistory: () => void | Promise<void>;
  onRefreshHistory: () => void | Promise<void>;
  onMarkDeletedTaskIds?: (ids: string[]) => void;
  onClearCompletedTasks?: () => void;
  onOpenOutputDir: (path?: string) => void;
  onOpenCompletedVideo: (task: DownloadTask) => void;
  onNavigateToSearch?: () => void;
}

export const PROGRESS_PAGE_CONTEXT_KEY: InjectionKey<ProgressPageContext> = Symbol("ProgressPageContext");

export function provideProgressPageContext(context: ProgressPageContext) {
  provide(PROGRESS_PAGE_CONTEXT_KEY, context);
}

export function useProgressPageContext(): ProgressPageContext {
  const ctx = inject(PROGRESS_PAGE_CONTEXT_KEY);
  if (!ctx) {
    throw new Error("useProgressPageContext() must be called inside a provider (App.vue)");
  }
  return ctx;
}

export type ProgressContextBindings<K extends keyof ProgressPageContext> = {
  [P in K]: NonNullable<ProgressPageContext[P]> extends (...args: never[]) => unknown
    ? ProgressPageContext[P]
    : ComputedRef<ProgressPageContext[P]>;
};

export function pickProgressContextBindings<K extends keyof ProgressPageContext>(
  ctx: ProgressPageContext,
  keys: readonly K[]
): ProgressContextBindings<K> {
  const result = {} as Record<string, unknown>;
  for (const key of keys) {
    const val = ctx[key];
    if (typeof val === "function") {
      result[key as string] = val;
    } else {
      result[key as string] = computed(() => ctx[key]);
    }
  }
  return result as ProgressContextBindings<K>;
}
