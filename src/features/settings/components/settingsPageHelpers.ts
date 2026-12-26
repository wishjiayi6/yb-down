import type {
  BiliNamingMode,
  DefaultAudioCodecPreset,
  NamingSegment
} from "../../downloader/types";

export type NamingSegmentKey = NamingSegment;
export type NamingModeValue = BiliNamingMode;

/** 仅用于卡片紧凑展示，保留第一个连字符前的版本号主体。 */
export function formatCompactVersion(version?: string) {
  const value = version?.trim();
  if (!value) {
    return "";
  }
  const hyphenIndex = value.indexOf("-");
  return hyphenIndex > 0 ? value.slice(0, hyphenIndex) : value;
}

export function formatToolUpdatePercent(value: number | undefined): string {
  const normalized = Math.max(0, Math.min(100, value ?? 0));
  if (normalized > 0 && normalized < 1) {
    return normalized.toFixed(2).replace(/0$/, "");
  }
  if (normalized < 10) {
    return normalized.toFixed(1).replace(/\.0$/, "");
  }
  return String(Math.round(normalized));
}

export const audioCodecPresetOptions = [
  { value: "aac", label: "AAC" }
] satisfies Array<{ value: DefaultAudioCodecPreset; label: string }>;

export function normalizeBiliNamingToken(value: string): string | null {
  if (value === "视频分类" || value === "资源分类" || value === "任务名称") {
    return null;
  }
  if (value === "分P/单集标题") {
    return "单集标题";
  }
  if (value === "集合ID/系列ID") {
    return "集合ID";
  }
  return value;
}

export function normalizeYoutubeNamingToken(value: string): string | null {
  if (value === "任务名称") {
    return null;
  }
  return value;
}

export function normalizeYoutubeNamingTokens(values: string[]): string[] {
  return values
    .map(normalizeYoutubeNamingToken)
    .filter((value): value is string => Boolean(value));
}

export function normalizeBiliNamingTokens(
  values: string[],
  key?: NamingSegmentKey,
  mode?: NamingModeValue
): string[] {
  let normalized = values
    .map(normalizeBiliNamingToken)
    .filter((value): value is string => Boolean(value));
  if (mode === "single" && (key === "subFolder" || key === "fileName")) {
    normalized = normalized.filter((value) => value !== "单集标题");
  }
  if (mode === "collection" && key === "outerFolder") {
    normalized = normalized.filter((value) => value !== "发布时间");
  }
  return normalized;
}
