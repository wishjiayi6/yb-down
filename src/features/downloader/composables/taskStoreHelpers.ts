import type { DownloadTask } from "../types";
import bilibiliLogo from "../../../assets/settings/name/bilibili.png";
import youtubeLogo from "../../../assets/settings/name/youtube.png";
import { isBilibiliSourceUrl, isYoutubeSourceUrl } from "../utils/sourceUrls";
import { downloadTaskPlatformLabel } from "./taskStoreMetrics";

export * from "./taskStoreMetrics";

export function downloadTaskPlatformIcon(task: Pick<DownloadTask, "url">) {
  if (isYoutubeSourceUrl(task.url)) {
    return {
      src: youtubeLogo,
      alt: "YouTube logo"
    };
  }
  if (isBilibiliSourceUrl(task.url)) {
    return {
      src: bilibiliLogo,
      alt: "B站 logo"
    };
  }
  return null;
}

export function buildDownloadResultLog(task: DownloadTask, status: "finished" | "failed") {
  const platform = downloadTaskPlatformLabel(task);
  const platformIcon = downloadTaskPlatformIcon(task);
  const title = task.title?.trim() || task.url?.trim() || task.id;
  const rawPrefix = `${platform}-${title}`;

  if (status === "finished") {
    return {
      display: `${platform} ${title} ✅ 下载成功`,
      raw: `${rawPrefix}下载成功`,
      iconSrc: platformIcon?.src,
      iconAlt: platformIcon?.alt
    };
  }

  const detail = task.lastErrorMessage?.trim() || task.lastMessage?.trim();
  return {
    display: detail
      ? `${platform} ${title} ❌ 下载失败 - ${detail}`
      : `${platform} ${title} ❌ 下载失败`,
    raw: detail
      ? `${rawPrefix}下载失败-${detail}`
      : `${rawPrefix}下载失败`,
    iconSrc: platformIcon?.src,
    iconAlt: platformIcon?.alt
  };
}

export function buildRetryProgressLog(task: DownloadTask, message: string) {
  const platform = downloadTaskPlatformLabel(task);
  const platformIcon = downloadTaskPlatformIcon(task);
  const title = task.title?.trim() || task.url?.trim() || task.id;

  return {
    display: `${platform} ${title} ${message}`,
    raw: `${platform}-${title}${message}`,
    iconSrc: platformIcon?.src,
    iconAlt: platformIcon?.alt
  };
}
