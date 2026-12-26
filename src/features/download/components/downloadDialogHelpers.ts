import type { VideoPreviewEntry } from "../../downloader/types";

export interface CollectionEntryGroup {
  key: string;
  title: string;
  entries: VideoPreviewEntry[];
}

export interface CollectionEntryParentGroup {
  key: string;
  title: string;
  groups: CollectionEntryGroup[];
}

export interface BilibiliFavoriteFolderGroup {
  key: string;
  title: string;
  normalGroup: CollectionEntryGroup | null;
  allCollectionsGroup: CollectionEntryParentGroup | null;
  allSeriesGroup: CollectionEntryParentGroup | null;
}

export function collectionEntryKey(entry: VideoPreviewEntry) {
  return `${entry.favoriteFolderTitle?.trim() || ""}::${entry.collectionKind?.trim() || ""}::${entry.collectionTitle?.trim() || ""}::${entry.url}`;
}

export function collectionEntrySelectionKey(entry: VideoPreviewEntry) {
  return `${entry.favoriteFolderTitle?.trim() || ""}::${entry.collectionKind?.trim() || ""}::${entry.collectionTitle?.trim() || ""}::${entry.url}`;
}

export function normalizedCollectionTitle(entry: VideoPreviewEntry) {
  return entry.collectionTitle?.trim() || "";
}

export function normalizedFavoriteFolderTitle(entry: VideoPreviewEntry) {
  return entry.favoriteFolderTitle?.trim() || "";
}

export function isFavoriteCollectionEntry(entry: VideoPreviewEntry) {
  return Boolean(entry.collectionKind?.trim());
}

export function formatViewCount(value?: number) {
  if (value === undefined || value < 0) {
    return "-";
  }

  if (value >= 100_000_000) {
    return `${(value / 100_000_000).toFixed(1)}亿`;
  }

  if (value >= 10_000) {
    return `${(value / 10_000).toFixed(1)}万`;
  }

  return new Intl.NumberFormat("zh-CN").format(value);
}

export function collectionEntryAccessStatusLabel(entry: VideoPreviewEntry) {
  return entry.accessStatusLabel?.trim() || "";
}

export function resolveAccessStatusBadgeClass(label: string, isYoutubeSource: boolean) {
  if (label === "试看" || label === "免费视频") {
    return "task-access-badge-trial";
  }
  if (label === "充电专属") {
    return "task-access-badge-paid task-access-badge-charging";
  }
  if (label === "会员专享" && isYoutubeSource) {
    return "task-access-badge-youtube-member";
  }
  if (label === "付费" || label === "会员专享") {
    return "task-access-badge-paid";
  }
  return "";
}

export function resolveAccessStatusHintText(
  label: string,
  isYoutubeSource: boolean,
  unlocked = false
) {
  if (label === "免费视频" || label === "试看") {
    return "可免费下载";
  }
  if (unlocked && (label === "充电专属" || label === "会员专享" || label === "付费")) {
    return "已解锁，可下载";
  }
  if (label === "充电专属") {
    return "需要充电才能下载视频";
  }
  if (label === "会员专享") {
    return isYoutubeSource ? "需加入频道会员才能下载" : "需购买会员才能下载";
  }
  if (label === "付费") {
    return "需购买课堂才能下载";
  }
  return "";
}

export function resolveRestrictedAccessNoticeText(label: string, isYoutubeSource: boolean) {
  if (label === "充电专属") {
    return "当前账号未给该 UP 主充电或未登录，无法获取音视频流。请先在设置中登录已充电账号后点击重新解析。";
  }
  if (label === "会员专享") {
    return isYoutubeSource
      ? "当前账号未加入该频道会员或 Cookie 未生效，无法获取音视频流。请先同步/导入已加入会员的账号 Cookie 后点击重新解析。"
      : "当前账号未开通大会员或未登录，无法获取音视频流。请先在设置中登录大会员账号后点击重新解析。";
  }
  if (label === "付费") {
    return "当前账号未购买该课程或未登录，无法获取音视频流。请先在设置中登录已购账号后点击重新解析。";
  }
  return "当前账号暂无该视频的播放权限，无法获取音视频流。请确认登录状态后点击重新解析。";
}
