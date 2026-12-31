import { invoke } from "@tauri-apps/api/core";

export type DownloadStatsRange = "today" | "7d" | "30d" | "all";
export type DownloadStatsPlatform = "bilibili" | "youtube" | "other";

export interface DownloadStatsSummary {
  finishedCount: number;
  failedCount: number;
  cancelledCount: number;
  totalTrafficBytes: number;
  totalDurationSeconds: number;
  totalElapsedSeconds: number;
  averageSpeedBytesPerSec: number;
  maxSpeedBytesPerSec: number;
  successRate: number;
}

export interface DownloadStatsTrendPoint {
  key: string;
  label: string;
  videoCount: number | null;
  trafficBytes: number | null;
  bilibiliCount: number | null;
  youtubeCount: number | null;
}

export interface DownloadStatsBreakdownItem {
  key: string;
  label: string;
  count: number;
  trafficBytes: number;
}

export interface DownloadStatsPlatformSummaries {
  bilibili: DownloadStatsSummary;
  youtube: DownloadStatsSummary;
}

export interface DownloadStatsResponse {
  range: DownloadStatsRange;
  platformFilter: DownloadStatsPlatform | null;
  recordingEnabled: boolean;
  summary: DownloadStatsSummary;
  previousSummary: DownloadStatsSummary | null;
  platformSummaries: DownloadStatsPlatformSummaries;
  trend: DownloadStatsTrendPoint[];
  platforms: DownloadStatsBreakdownItem[];
  contentTypes: DownloadStatsBreakdownItem[];
  resolutions: DownloadStatsBreakdownItem[];
  mediaModes: DownloadStatsBreakdownItem[];
}

export function getDownloadStats(
  range: DownloadStatsRange = "today",
  platform: DownloadStatsPlatform | null = null,
) {
  return invoke<DownloadStatsResponse>("get_download_stats", {
    request: {
      range,
      ...(platform ? { platform } : {}),
    },
  });
}

export function setDownloadStatsRecordingEnabled(enabled: boolean) {
  return invoke<boolean>("set_download_stats_recording_enabled", { enabled });
}

export function resetDownloadStats() {
  return invoke<number>("reset_download_stats");
}
