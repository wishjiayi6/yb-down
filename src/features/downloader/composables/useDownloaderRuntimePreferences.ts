import type { Ref } from "vue";
import type {
  DownloadConcurrencyOption,
  DownloadSpeedLimitOption,
  RuntimeDownloadPreferences
} from "../types";
import {
  getRuntimeDownloadPreferences,
  setRuntimeDownloadPreferences as setRuntimeDownloadPreferencesCommand
} from "../../../shared/tauri/preview";

interface UseDownloaderRuntimePreferencesOptions {
  runtimeDownloadPreferences: RuntimeDownloadPreferences;
  actionMessage: Ref<string>;
  appendLog: (line: string) => void;
}

function normalizeSpeedLimitOption(speedLimit: string): DownloadSpeedLimitOption {
  const trimmed = speedLimit.trim();
  if (!trimmed || trimmed === "unlimited") {
    return "unlimited";
  }

  const normalizedKey = trimmed.toLowerCase();
  if (normalizedKey === "limit_1000mbps") return "limit_1000mbps";
  if (normalizedKey === "limit_500mbps") return "limit_500mbps";
  if (normalizedKey === "limit_200mbps") return "limit_200mbps";
  if (normalizedKey === "limit_100mbps") return "limit_100mbps";
  if (normalizedKey === "limit_50mbps") return "limit_50mbps";
  if (normalizedKey === "limit_20mbps") return "limit_20mbps";
  if (normalizedKey === "limit_10mbps") return "limit_10mbps";
  if (normalizedKey === "limit_5mbps") return "limit_5mbps";
  if (normalizedKey === "limit_1mbps") return "limit_1mbps";

  const normalizedMegabits = trimmed.match(/^(\d+(?:\.\d+)?)\s*Mbps$/i);
  if (normalizedMegabits) {
    const value = Number(normalizedMegabits[1]);
    if (value === 1000) return "limit_1000mbps";
    if (value === 500) return "limit_500mbps";
    if (value === 200) return "limit_200mbps";
    if (value === 100) return "limit_100mbps";
    if (value === 50) return "limit_50mbps";
    if (value === 20) return "limit_20mbps";
    if (value === 10) return "limit_10mbps";
    if (value === 5) return "limit_5mbps";
    if (value === 1) return "limit_1mbps";
  }

  const legacyMegabytes = trimmed.match(/^(\d+(?:\.\d+)?)\s*M$/i);
  if (legacyMegabytes) {
    const value = Number(legacyMegabytes[1]);
    if (value === 1000) return "limit_1000mbps";
    if (value === 500) return "limit_500mbps";
    if (value === 200) return "limit_200mbps";
    if (value === 100) return "limit_100mbps";
    if (value === 50) return "limit_50mbps";
    if (value === 20) return "limit_20mbps";
    if (value === 10) return "limit_10mbps";
    if (value === 5) return "limit_5mbps";
    if (value === 1) return "limit_1mbps";
  }

  return "unlimited";
}

/** 管理运行时下载参数的读取和保存。 */
export function useDownloaderRuntimePreferences(options: UseDownloaderRuntimePreferencesOptions) {
  const {
    runtimeDownloadPreferences,
    actionMessage,
    appendLog
  } = options;

  /** 从后端同步当前运行时下载参数。 */
  async function syncRuntimeDownloadPreferences() {
    const requestSeq = preferencesRequestSeq;
    try {
      const preferences = await getRuntimeDownloadPreferences();
      if (requestSeq !== preferencesRequestSeq) {
        return;
      }
      const speedLimit = normalizeSpeedLimitOption(preferences.speedLimit);
      runtimeDownloadPreferences.speedLimit = speedLimit;
      runtimeDownloadPreferences.maxConcurrentDownloads = preferences.maxConcurrentDownloads;
      runtimeDownloadPreferences.writeHistoryEnabled = preferences.writeHistoryEnabled;
      lastCommittedPreferences = {
        speedLimit,
        maxConcurrentDownloads: preferences.maxConcurrentDownloads,
        writeHistoryEnabled: preferences.writeHistoryEnabled
      };
    } catch (error) {
      if (requestSeq !== preferencesRequestSeq) {
        return;
      }
      appendLog(`读取下载运行参数失败: ${String(error)}`);
    }
  }

  let preferencesRequestSeq = 0;
  let lastCommittedPreferences: RuntimeDownloadPreferences = {
    speedLimit: runtimeDownloadPreferences.speedLimit,
    maxConcurrentDownloads: runtimeDownloadPreferences.maxConcurrentDownloads,
    writeHistoryEnabled: runtimeDownloadPreferences.writeHistoryEnabled
  };
  let pendingPreferences: {
    seq: number;
    payload: RuntimeDownloadPreferences;
  } | null = null;
  let flushPreferencesPromise: Promise<void> | null = null;
  let lastFlushSucceeded = true;

  async function flushPendingPreferences() {
    while (pendingPreferences) {
      const current = pendingPreferences;
      pendingPreferences = null;
      try {
        await setRuntimeDownloadPreferencesCommand(current.payload);
        lastCommittedPreferences = { ...current.payload };
        lastFlushSucceeded = true;
      } catch (error) {
        lastFlushSucceeded = false;
        if (current.seq === preferencesRequestSeq && !pendingPreferences) {
          runtimeDownloadPreferences.speedLimit = lastCommittedPreferences.speedLimit;
          runtimeDownloadPreferences.maxConcurrentDownloads =
            lastCommittedPreferences.maxConcurrentDownloads;
          runtimeDownloadPreferences.writeHistoryEnabled =
            lastCommittedPreferences.writeHistoryEnabled;
          actionMessage.value = `更新下载运行参数失败: ${String(error)}`;
          appendLog(`更新下载运行参数失败: ${String(error)}`);
        }
      }
    }
  }

  /** 更新并持久化运行时下载限速与并发设置（串行合并，避免快速连切乱序）。 */
  async function setRuntimeDownloadPreferences(
    speedLimit: DownloadSpeedLimitOption,
    maxConcurrentDownloads: DownloadConcurrencyOption,
    writeHistoryEnabled: boolean
  ): Promise<boolean> {
    const requestSeq = ++preferencesRequestSeq;
    runtimeDownloadPreferences.speedLimit = speedLimit;
    runtimeDownloadPreferences.maxConcurrentDownloads = maxConcurrentDownloads;
    runtimeDownloadPreferences.writeHistoryEnabled = writeHistoryEnabled;

    pendingPreferences = {
      seq: requestSeq,
      payload: {
        speedLimit,
        maxConcurrentDownloads,
        writeHistoryEnabled
      }
    };

    if (!flushPreferencesPromise) {
      flushPreferencesPromise = flushPendingPreferences().finally(() => {
        flushPreferencesPromise = null;
      });
    }

    await flushPreferencesPromise;
    return requestSeq === preferencesRequestSeq && lastFlushSucceeded;
  }

  return {
    syncRuntimeDownloadPreferences,
    setRuntimeDownloadPreferences
  };
}
