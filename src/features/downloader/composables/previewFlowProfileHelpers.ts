import { isYoutubeChannelSourceUrl } from "../utils/sourceUrls";
import { resolveRequestedDialogOptionValue } from "./downloadDialogOptionResolvers";
import type { MediaMode, VideoPreview, VideoPreviewEntry } from "../types";

export const AUDIO_CONTAINER_FALLBACK = "m4a";
export const AUDIO_CONTAINER_FORMATS = new Set(["m4a", "mp3"]);

export function collectionEntrySelectionKey(entry: VideoPreviewEntry) {
  return `${entry.favoriteFolderTitle?.trim() || ""}::${entry.collectionKind?.trim() || ""}::${entry.collectionTitle?.trim() || ""}::${entry.url}`;
}

export function normalizeAudioContainerValue(value?: string) {
  const normalized = value?.trim().toLowerCase();
  if (!normalized) {
    return "";
  }
  if (AUDIO_CONTAINER_FORMATS.has(normalized)) {
    return normalized;
  }
  if (normalized === "mp4" || normalized === "mov") {
    return "m4a";
  }
  return "";
}

export function resolveContainerValueForMediaMode(
  mediaMode: MediaMode,
  selected: string,
  options: Array<{ value: string }>,
  preserveEmptySelection = false
) {
  if (mediaMode !== "audio") {
    return resolveRequestedDialogOptionValue(selected, options, preserveEmptySelection);
  }

  const normalizedSelected = normalizeAudioContainerValue(selected);
  if (normalizedSelected) {
    return normalizedSelected;
  }

  const normalizedFallback = options
    .map((option) => normalizeAudioContainerValue(option.value))
    .find(Boolean);
  if (normalizedFallback) {
    return normalizedFallback;
  }

  if (preserveEmptySelection) {
    return "";
  }

  return AUDIO_CONTAINER_FALLBACK;
}

export function hasYoutubeBotGuardText(value?: string) {
  if (!value) return false;
  const normalized = value
    .toLowerCase()
    .replace(/[\u2018\u2019]/g, "'")
    .replace(/\s+/g, " ")
    .trim();
  return normalized.includes("sign in to confirm you're not a bot");
}

export function normalizePreviewUrl(url: string) {
  const trimmed = url.trim();
  if (!trimmed) return "";

  try {
    const parsed = new URL(trimmed);
    parsed.hash = "";
    return parsed.toString();
  } catch {
    return trimmed;
  }
}

export function isMeaningfulProfileValue(value?: string | null) {
  const trimmed = value?.trim();
  return Boolean(trimmed && trimmed !== "-");
}

export function countMeaningfulHeroMetrics(metrics?: VideoPreview["heroMetrics"] | null) {
  return metrics?.filter((metric) => isMeaningfulProfileValue(metric.value)).length ?? 0;
}

export function mergeHeroMetrics(
  incoming?: VideoPreview["heroMetrics"] | null,
  current?: VideoPreview["heroMetrics"] | null
) {
  if (!incoming?.length) {
    return current ?? incoming;
  }
  if (!current?.length) {
    return incoming;
  }

  const labels: string[] = [];
  const byLabel = new Map<
    string,
    { incoming?: { label: string; value: string }; current?: { label: string; value: string } }
  >();

  const collect = (
    source: VideoPreview["heroMetrics"],
    key: "incoming" | "current"
  ) => {
    for (const metric of source ?? []) {
      const label = metric.label?.trim();
      if (!label) continue;
      if (!byLabel.has(label)) {
        byLabel.set(label, {});
        labels.push(label);
      }
      byLabel.get(label)![key] = metric;
    }
  };

  collect(current, "current");
  collect(incoming, "incoming");

  return labels.map((label) => {
    const pair = byLabel.get(label);
    const incomingMetric = pair?.incoming;
    const currentMetric = pair?.current;
    if (isMeaningfulProfileValue(incomingMetric?.value) || !isMeaningfulProfileValue(currentMetric?.value)) {
      return incomingMetric ?? currentMetric!;
    }
    return currentMetric!;
  });
}

export function shouldPreserveExistingChannelProfile(
  currentPreview?: VideoPreview | null,
  incomingPreview?: VideoPreview | null
) {
  const currentMetricScore = countMeaningfulHeroMetrics(currentPreview?.heroMetrics);
  const incomingMetricScore = countMeaningfulHeroMetrics(incomingPreview?.heroMetrics);
  if (currentMetricScore !== incomingMetricScore) {
    return currentMetricScore > incomingMetricScore;
  }

  return (
    isMeaningfulProfileValue(currentPreview?.publishedAt)
    && !isMeaningfulProfileValue(incomingPreview?.publishedAt)
  );
}

export function mergeChannelPreviewProfile(
  currentPreview: VideoPreview | null | undefined,
  incomingPreview: VideoPreview
) {
  const preserveExisting = shouldPreserveExistingChannelProfile(currentPreview, incomingPreview);
  const mergedHeroMetrics = mergeHeroMetrics(incomingPreview.heroMetrics, currentPreview?.heroMetrics);
  return {
    preserveExisting,
    mergedHeroMetrics,
    mergedPublishedAt: isMeaningfulProfileValue(incomingPreview.publishedAt)
      ? incomingPreview.publishedAt
      : currentPreview?.publishedAt,
    mergedTitle: preserveExisting
      ? (currentPreview?.title ?? incomingPreview.title)
      : (incomingPreview.title ?? currentPreview?.title),
    mergedThumbnail: preserveExisting
      ? (currentPreview?.thumbnail ?? incomingPreview.thumbnail)
      : (incomingPreview.thumbnail ?? currentPreview?.thumbnail)
  };
}

export function shouldPreserveYoutubeChannelIdentity(
  sourceUrl: string,
  downloadCollection: boolean,
  currentPreview?: VideoPreview | null
) {
  return Boolean(
    downloadCollection
    && isYoutubeChannelSourceUrl(sourceUrl)
    && (currentPreview?.title || currentPreview?.thumbnail)
  );
}
