import type {
  BiliSubtitlePreset,
  DefaultAudioCodecPreset,
  DefaultAudioQualityPreset,
  DefaultContainerPreset,
  DefaultResolutionPreset,
  DefaultSubtitlePreset,
  DefaultThumbnailPreset,
  DefaultVideoCodecPreset
} from "../types";
import { isBilibiliSourceUrl, isYoutubeSourceUrl } from "../utils/sourceUrls";

interface LabeledOption {
  label: string;
  value: string;
}

interface ValueOption {
  value: string;
}

export interface SubtitleSelectionSettings {
  isolatedParameterPresetEnabled: boolean;
  isolatedDefaultSubtitlePreset: DefaultSubtitlePreset;
  defaultParameterPresetEnabled: boolean;
  defaultDownloadSubtitle: boolean;
  defaultSubtitlePreset: BiliSubtitlePreset;
}

/** 在候选项中解析当前选中的值，不存在时回退首项。 */
export function resolveDialogOptionValue(selected: string, options: ValueOption[]) {
  if (selected && options.some((option) => option.value === selected)) {
    return selected;
  }
  return options[0]?.value ?? "";
}

/** 解析请求中的选项值，并按需保留空选择。 */
export function resolveRequestedDialogOptionValue(
  selected: string,
  options: ValueOption[],
  preserveEmptySelection = false
) {
  if (selected && options.some((option) => option.value === selected)) {
    return selected;
  }

  if (preserveEmptySelection) {
    return "";
  }

  return options[0]?.value ?? "";
}

function parseResolutionOptionHeight(option: LabeledOption): number {
  const haystack = `${option.label} ${option.value}`.toLowerCase();
  if (haystack.includes("8k")) return 4320;
  if (haystack.includes("4k")) return 2160;
  const matchedDimensions = haystack.match(/(\d{3,4})\s*[x×]\s*(\d{3,4})/);
  if (matchedDimensions) {
    return Math.min(Number(matchedDimensions[1]), Number(matchedDimensions[2]));
  }
  const matchedHeight = haystack.match(/(\d{3,4})\s*p\b/);
  if (matchedHeight) {
    return Number(matchedHeight[1]);
  }
  const matchedNumber = haystack.match(/(\d{3,4})/);
  return matchedNumber ? Number(matchedNumber[1]) : 0;
}

/** 根据分辨率预设匹配最合适的选项值（精确匹配不到时向下就近降级）。 */
export function resolveResolutionPresetValue(
  preset: DefaultResolutionPreset,
  options: LabeledOption[]
) {
  if (preset === "highest") {
    return resolveHighestResolutionValue(options);
  }

  const keywordsByPreset: Record<DefaultResolutionPreset, string[]> = {
    highest: [],
    "8k": ["8k", "4320"],
    "4k": ["4k", "2160"],
    "1080p": ["1080", "fhd"],
    "720p": ["720"],
    "480p": ["480"],
    "360p": ["360"]
  };

  const keywords = keywordsByPreset[preset];
  const exactMatch = options.find((option) => {
    const haystack = `${option.label} ${option.value}`.toLowerCase();
    if (keywords.some((keyword) => haystack.includes(keyword))) {
      return true;
    }
    if (preset === "720p") {
      return /\bhd\b/.test(haystack) && !haystack.includes("fhd") && !haystack.includes("uhd");
    }
    return false;
  });
  if (exactMatch) {
    return exactMatch.value;
  }

  const targetHeightByPreset: Record<Exclude<DefaultResolutionPreset, "highest">, number> = {
    "8k": 4320,
    "4k": 2160,
    "1080p": 1080,
    "720p": 720,
    "480p": 480,
    "360p": 360
  };
  const targetHeight = targetHeightByPreset[preset];
  const scored = options
    .map((option) => ({ option, height: parseResolutionOptionHeight(option) }))
    .filter((entry) => entry.height > 0);
  if (!scored.length) {
    return "";
  }

  const lowerOrEqual = scored
    .filter((entry) => entry.height <= targetHeight)
    .sort((left, right) => right.height - left.height);
  if (lowerOrEqual.length > 0) {
    return lowerOrEqual[0].option.value;
  }

  const lowestAvailable = [...scored].sort((left, right) => left.height - right.height);
  return lowestAvailable[0]?.option.value ?? "";
}

/** 从可选分辨率中解析最高分辨率对应的值。 */
export function resolveHighestResolutionValue(options: LabeledOption[]) {
  const ranked = [...options]
    .map((option) => ({ option, score: parseResolutionOptionHeight(option) }))
    .sort((left, right) => right.score - left.score);

  return ranked[0]?.option.value ?? options[0]?.value ?? "";
}

/** 根据音频质量预设匹配最合适的选项值。 */
export function resolveAudioQualityPresetValue(
  preset: DefaultAudioQualityPreset,
  options: LabeledOption[]
) {
  if (preset === "best") {
    return "";
  }

  const keywordsByPreset: Record<Exclude<DefaultAudioQualityPreset, "best">, string[]> = {
    "192k": ["192", "192k"],
    "132k": ["132", "132k"],
    "64k": ["64", "64k"]
  };

  const keywords = keywordsByPreset[preset];
  return options.find((option) => {
    const haystack = `${option.label} ${option.value}`.toLowerCase();
    return keywords.some((keyword) => haystack.includes(keyword));
  })?.value ?? "";
}

/** 根据视频编码预设匹配最合适的选项值。 */
export function resolveVideoCodecPresetValue(
  preset: DefaultVideoCodecPreset,
  options: LabeledOption[]
) {
  const keywordsByPreset: Record<DefaultVideoCodecPreset, string[]> = {
    h264: ["h.264", "h264", "avc"],
    vp9: ["vp9", "vp09"],
    av1: ["av1", "av01"]
  };

  const keywords = keywordsByPreset[preset];
  return options.find((option) => {
    const haystack = `${option.label} ${option.value}`.toLowerCase();
    return keywords.some((keyword) => haystack.includes(keyword));
  })?.value ?? "";
}

/** 根据音频编码预设匹配最合适的选项值。 */
export function resolveAudioCodecPresetValue(
  preset: DefaultAudioCodecPreset,
  options: LabeledOption[]
) {
  const keywordsByPreset: Record<DefaultAudioCodecPreset, string[]> = {
    aac: ["aac", "acc"]
  };

  const keywords = keywordsByPreset[preset];
  return options.find((option) => {
    const haystack = `${option.label} ${option.value}`.toLowerCase();
    return keywords.some((keyword) => haystack.includes(keyword));
  })?.value ?? "";
}

/** 根据封装格式预设匹配最合适的选项值。 */
export function resolveContainerPresetValue(
  preset: DefaultContainerPreset,
  options: LabeledOption[]
) {
  const normalizedPreset = preset.toLowerCase();
  if (["mp3", "m4a", "opus"].includes(normalizedPreset)) {
    return normalizedPreset;
  }
  return options.find((option) => {
    const haystack = `${option.label} ${option.value}`.toLowerCase();
    return haystack.includes(normalizedPreset);
  })?.value ?? "";
}

/** 根据缩略图预设匹配可用的缩略图格式。 */
export function resolveThumbnailPresetValue(
  preset: DefaultThumbnailPreset,
  options: LabeledOption[]
) {
  if (preset === "none") {
    return "";
  }

  return options.find((option) => {
    const haystack = `${option.label} ${option.value}`.toLowerCase();
    return haystack.includes("jpg") || haystack.includes("jpeg");
  })?.value ?? "";
}

/** 按关键词优先级在候选项中匹配最贴合的字幕项（优先精确值匹配，再子串匹配）。 */
function findSubtitleOptionByPriorityKeywords(
  options: LabeledOption[],
  keywords: string[]
) {
  for (const keyword of keywords) {
    const exactMatch = options.find((option) => option.value.toLowerCase() === keyword);
    if (exactMatch) {
      return exactMatch;
    }
    const partialMatch = options.find((option) => {
      const haystack = `${option.label} ${option.value}`.toLowerCase();
      return haystack.includes(keyword);
    });
    if (partialMatch) {
      return partialMatch;
    }
  }
  return undefined;
}

/** 根据字幕预设匹配对应的字幕选项值列表。 */
export function resolveSubtitlePresetValues(
  preset: DefaultSubtitlePreset,
  options: LabeledOption[]
) {
  if (preset === "none") {
    return [];
  }

  const presetMatchers: Record<Exclude<DefaultSubtitlePreset, "none">, string[]> = {
    "zh-json3": ["manual:zh-hans", "manual:zh-cn", "manual:zh", "zh (json3)"],
    "zh-auto-vtt": ["auto:zh-hans", "auto:zh-cn", "auto:zh", "zh 自动字幕 (vtt)"],
    "zh-Han-json3": ["manual:zh-han", "zh_han (json3)", "zh-han (json3)"],
    "zh-Hans-json3": ["manual:zh-hans", "zh_hans (json3)", "zh-hans (json3)"],
    "zh-Han-auto-vtt": ["auto:zh-han", "zh_han 自动字幕 (vtt)", "zh-han 自动字幕 (vtt)"],
    "zh-Hans-auto-vtt": ["auto:zh-hans", "zh_hans 自动字幕 (vtt)", "zh-hans 自动字幕 (vtt)"],
    "en-json3": ["manual:en", "manual:en-us", "en (json3)"],
    "en-auto-vtt": ["auto:en", "auto:en-us", "en 自动字幕 (vtt)"],
    "live_chat-json3": ["manual:live_chat", "live_chat (json3)", "live chat (json3)"]
  };
  const keywords = presetMatchers[preset];
  const matched = findSubtitleOptionByPriorityKeywords(options, keywords);
  return matched ? [matched.value] : [];
}

/** 判断字符串是否属于受支持的 YouTube 字幕预设值。 */
export function isYoutubeSubtitlePresetValue(value: string): value is Exclude<DefaultSubtitlePreset, "none"> {
  return [
    "zh-json3",
    "zh-auto-vtt",
    "zh-Han-json3",
    "zh-Hans-json3",
    "zh-Han-auto-vtt",
    "zh-Hans-auto-vtt",
    "en-json3",
    "en-auto-vtt",
    "live_chat-json3"
  ].includes(value);
}

/** 根据 B 站字幕预设匹配可用的字幕选项值列表。 */
export function resolveBiliSubtitlePresetValues(
  preset: BiliSubtitlePreset,
  options: LabeledOption[]
) {
  const keywords = preset === "ai_zh"
    ? [
        "manual:zh-cn",
        "manual:zh-hans",
        "manual:zh-hant",
        "manual:zh-tw",
        "manual:zh-hk",
        "manual:zh",
        "auto:zh-cn",
        "auto:zh-hans",
        "auto:zh-hant",
        "auto:zh-tw",
        "auto:zh-hk",
        "auto:zh",
        "zh-cn",
        "zh-hans",
        "zh-hant",
        "zh-tw",
        "zh-hk",
        "zh"
      ]
    : [];
  const matched = findSubtitleOptionByPriorityKeywords(options, keywords);
  return matched ? [matched.value] : [];
}

/** 按站点类型和设置解析默认字幕选择结果。 */
export function resolveConfiguredSubtitleSelection(
  sourceUrl: string,
  options: LabeledOption[],
  settings: SubtitleSelectionSettings
) {
  if (isYoutubeSourceUrl(sourceUrl) && settings.isolatedParameterPresetEnabled) {
    const preset = settings.isolatedDefaultSubtitlePreset;
    if (preset !== "none") {
      const values = resolveSubtitlePresetValues(preset, options);
      if (values.length > 0) {
        return values;
      }
    }
  }

  if (isBilibiliSourceUrl(sourceUrl) && settings.defaultParameterPresetEnabled && settings.defaultDownloadSubtitle) {
    const values = resolveBiliSubtitlePresetValues(settings.defaultSubtitlePreset, options);
    if (values.length > 0) {
      return values;
    }
  }

  return [];
}
