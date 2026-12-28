import type { CSSProperties } from "vue";
import chromeBrowserLogo from "../../../assets/browser/chrome.ico";
import edgeBrowserLogo from "../../../assets/browser/edge.ico";
import firefoxBrowserLogo from "../../../assets/browser/Firefox.ico";
import cloudflareRouteLogo from "../../../assets/route/Cloudflare .ico";
import githubRouteLogo from "../../../assets/route/github.ico";
import type {
  BiliParseMode,
  BiliSubtitlePreset,
  CustomThemePreset,
  DefaultAudioQualityPreset,
  DefaultContainerPreset,
  DefaultResolutionPreset,
  DefaultSubtitlePreset,
  DefaultThumbnailPreset,
  DefaultVideoCodecPreset,
  MediaMode,
  SubtitleFormat,
  ThemeBackgroundImageFit,
  ThemeBackgroundImagePositionX,
  ThemeBackgroundImagePositionY,
  ThemeBackgroundImageSource,
  ThemeBackgroundMode,
  ToolUpdateMirror,
  YtDlpUpdateChannel
} from "../../downloader/types";
export {
  audioCodecPresetOptions,
  formatCompactVersion,
  formatToolUpdatePercent,
  normalizeBiliNamingToken,
  normalizeBiliNamingTokens,
  normalizeYoutubeNamingToken,
  normalizeYoutubeNamingTokens
} from "./settingsPageHelpers";
export type { NamingModeValue, NamingSegmentKey } from "./settingsPageHelpers";

export const mediaModeOptions = [
  { value: "av", label: "音频 + 视频" },
  { value: "video", label: "仅视频" },
  { value: "audio", label: "仅音频" }
] satisfies Array<{ value: MediaMode; label: string }>;

export const resolutionPresetOptions = [
  { value: "highest", label: "最高分辨率" },
  { value: "8k", label: "8K" },
  { value: "4k", label: "4K" },
  { value: "1080p", label: "1080P" },
  { value: "720p", label: "720P" },
  { value: "480p", label: "480P" },
  { value: "360p", label: "360P" }
] satisfies Array<{ value: DefaultResolutionPreset; label: string }>;

export const audioQualityPresetOptions = [
  { value: "best", label: "使用最优的" },
  { value: "192k", label: "192K" },
  { value: "132k", label: "132K" },
  { value: "64k", label: "64K" }
] satisfies Array<{ value: DefaultAudioQualityPreset; label: string }>;

export const videoContainerPresetOptions = [
  { value: "mp4", label: "MP4" },
  { value: "mkv", label: "MKV" },
  { value: "webm", label: "WEBM" }
] satisfies Array<{ value: DefaultContainerPreset; label: string }>;

export const audioContainerPresetOptions = [
  { value: "m4a", label: "M4A" },
  { value: "mp3", label: "MP3" }
] satisfies Array<{ value: DefaultContainerPreset; label: string }>;

export type BiliCommercialCdnProvider = "tencent" | "aliyun" | "huawei" | "baidu" | "bilibili" | "akamai";

export const biliCommercialCdnOptions: Array<{
  value: string;
  label: string;
  description: string;
  provider: BiliCommercialCdnProvider;
}> = [
  {
    value: "upos-sz-mirrorcos.bilivideo.com",
    label: "腾讯云 CDN（mirrorcos）",
    description: "综合首选：国内电信/联通/移动三网表现最稳，多线程下载极易跑满宽带",
    provider: "tencent"
  },
  {
    value: "upos-sz-mirrorcosb.bilivideo.com",
    label: "腾讯云 CDN 备用（mirrorcosb）",
    description: "腾讯云备用分支：三网表现稳健，主节点拥堵时可切换",
    provider: "tencent"
  },
  {
    value: "upos-sz-mirrorali.bilivideo.com",
    label: "阿里云 CDN（mirrorali）",
    description: "一线主力：节点覆盖最密，长三角、珠三角及国内主流运营商响应极快",
    provider: "aliyun"
  },
  {
    value: "upos-sz-mirrorhw.bilivideo.com",
    label: "华为云 CDN（mirrorhw）",
    description: "稳定备选：负载通常比阿里/腾讯略轻，晚高峰时段表现更丝滑",
    provider: "huawei"
  },
  {
    value: "upos-sz-mirrorhwb.bilivideo.com",
    label: "华为云 CDN 备用（mirrorhwb）",
    description: "华为云备用分支：负载较轻，适合晚高峰切换",
    provider: "huawei"
  },
  {
    value: "upos-sz-mirrorbd.bilivideo.com",
    label: "百度智能云 CDN（mirrorbd）",
    description: "区域黑马：北方联通和部分移动宽带直连体验不错",
    provider: "baidu"
  },
  {
    value: "upos-sz-mirrorbos.bilivideo.com",
    label: "百度智能云 CDN 备用（mirrorbos）",
    description: "百度智能云备用节点：适合作为常规大厂节点拥堵时的切流备选",
    provider: "baidu"
  },
  {
    value: "upos-sz-mirror08c.bilivideo.com",
    label: "B站高频优化融合节点（mirror08c）",
    description: "近年热门：常用于下载器默认推荐的稳态节点之一，抗卡顿能力强",
    provider: "bilibili"
  },
  {
    value: "upos-sz-mirroraliov.bilivideo.com",
    label: "阿里云海外加速 OV（mirroraliov）",
    description: "港澳台及海外首选：专门面向中国大陆以外地区做跨境与海外边缘分发",
    provider: "aliyun"
  },
  {
    value: "upos-sz-mirrorcosov.bilivideo.com",
    label: "腾讯云海外加速 OV（mirrorcosov）",
    description: "港澳台及海外首选：海外边缘分发节点，大幅避开国际出口拥堵",
    provider: "tencent"
  },
  {
    value: "upos-hz-mirrorakam.akamaized.net",
    label: "Akamai 全球 CDN（mirrorakam）",
    description: "欧美与全球海外强力节点：依托 Akamai 全球网络，海外访问稳定",
    provider: "akamai"
  }
];

export const thumbnailPresetOptions = [
  { value: "none", label: "不下载" },
  { value: "jpg", label: "JPG" }
] satisfies Array<{ value: DefaultThumbnailPreset; label: string }>;

export const subtitlePresetOptions = [
  { value: "zh-json3", label: "zh(JSON3)" },
  { value: "zh-auto-vtt", label: "zh自动字幕(VTT)" },
  { value: "zh-Han-json3", label: "zh-Han(JSON3)" },
  { value: "zh-Hans-json3", label: "zh-Hans(JSON3)" },
  { value: "zh-Han-auto-vtt", label: "zh-Han自动字幕(VTT)" },
  { value: "zh-Hans-auto-vtt", label: "zh-Hans自动字幕(VTT)" },
  { value: "en-json3", label: "en(JSON3)" },
  { value: "en-auto-vtt", label: "en自动字幕(VTT)" },
  { value: "live_chat-json3", label: "live_chat(JSON3)" }
] satisfies Array<{ value: DefaultSubtitlePreset; label: string }>;

export const biliSubtitlePresetOptions = [
  { value: "ai_zh", label: "ai_zh (JSON)" }
] satisfies Array<{ value: BiliSubtitlePreset; label: string }>;

export const subtitleFormatOptions = [
  { value: "srt", label: "SRT" },
  { value: "vtt", label: "VTT" },
  { value: "original", label: "原始格式" }
] satisfies Array<{ value: SubtitleFormat; label: string }>;

export const videoCodecPresetOptions = [
  { value: "h264", label: "H.264" },
  { value: "vp9", label: "VP9" },
  { value: "av1", label: "AV1" }
] satisfies Array<{ value: DefaultVideoCodecPreset; label: string }>;

export const oneClickSelectStyle: CSSProperties = {
  "--select-trigger-border": "var(--ghost-btn-border)",
  "--select-trigger-bg": "var(--ghost-btn-bg)",
  "--select-trigger-color": "var(--ghost-btn-text)",
  "--select-trigger-radius": "12px",
  "--select-trigger-hover-bg": "var(--ghost-btn-bg)",
  "--select-trigger-hover-border": "#3e7cff",
  "--select-trigger-focus-border": "rgba(59, 130, 246, 0.55)",
  "--select-trigger-focus-bg": "var(--ghost-btn-bg)",
  "--select-trigger-focus-ring": "rgba(59, 130, 246, 0.14)"
};

export const biliParseModeOptions = [
  { value: "official", label: "调用接口" },
  { value: "yt-dlp", label: "yt-dlp" }
] satisfies Array<{ value: BiliParseMode; label: string }>;

export const themeBackgroundOptions = [
  { value: "system", label: "系统" },
  { value: "light", label: "浅色" },
  { value: "dark", label: "深色" },
  { value: "custom", label: "自定义" }
] satisfies Array<{ value: ThemeBackgroundMode; label: string }>;

export const customThemePresetOptions = [
  {
    value: "aurora",
    label: "极光蓝",
    description: "深色 · 冷调蓝绿，偏科技感",
    preview: "linear-gradient(135deg, #123b5d 0%, #1f6fa3 52%, #3fd0c7 100%)"
  },
  {
    value: "sunset",
    label: "落日橙",
    description: "深色 · 暖橙和酒红，层次更强",
    preview: "linear-gradient(135deg, #5f2516 0%, #b84f29 48%, #f0a15e 100%)"
  },
  {
    value: "forest",
    label: "森屿绿",
    description: "深色 · 墨绿和青绿，偏沉稳",
    preview: "linear-gradient(135deg, #0d312b 0%, #186b54 48%, #53c19e 100%)"
  },
  {
    value: "ocean",
    label: "深海青",
    description: "深色 · 海蓝和电青，更锐利",
    preview: "linear-gradient(135deg, #0f2947 0%, #185d8d 50%, #4cc9f0 100%)"
  },
  {
    value: "rose",
    label: "玫瑰雾",
    description: "深色 · 莓果和雾粉，偏柔和",
    preview: "linear-gradient(135deg, #44213f 0%, #8a4d7d 50%, #e0a4c3 100%)"
  },
  {
    value: "amber",
    label: "琥珀金",
    description: "深色 · 棕金和暖黄，更明亮",
    preview: "linear-gradient(135deg, #46311a 0%, #9f6a1f 48%, #f4c35e 100%)"
  },
  {
    value: "graphite",
    label: "石墨夜",
    description: "深色 · 炭灰和冷银，更克制",
    preview: "linear-gradient(135deg, #1a1f28 0%, #394251 50%, #8892a0 100%)"
  },
  {
    value: "violet",
    label: "夜紫晶",
    description: "深色 · 靛紫和冷蓝，偏霓虹",
    preview: "linear-gradient(135deg, #24173c 0%, #5636a8 52%, #8f7cff 100%)"
  },
  {
    value: "crimson",
    label: "绯夜红",
    description: "深色 · 酒红和深莓，视觉更强",
    preview: "linear-gradient(135deg, #34111d 0%, #7d2743 48%, #d6658a 100%)"
  },
  {
    value: "pine",
    label: "松针夜",
    description: "深色 · 墨松绿和青灰，偏安静",
    preview: "linear-gradient(135deg, #10211e 0%, #1f5147 50%, #6ea89f 100%)"
  },
  {
    value: "obsidian",
    label: "曜石黑",
    description: "深色 · 纯黑和冷蓝，高对比",
    preview: "linear-gradient(135deg, #05070c 0%, #121826 52%, #31425d 100%)"
  },
  {
    value: "neon",
    label: "霓虹青",
    description: "深色 · 高对比蓝青，更张扬",
    preview: "linear-gradient(135deg, #061521 0%, #0a4f73 48%, #11d4c5 100%)"
  },
  {
    value: "copper",
    label: "铜火棕",
    description: "深色 · 炭棕和铜橙，更硬朗",
    preview: "linear-gradient(135deg, #1a120d 0%, #5b3421 50%, #d18a54 100%)"
  },
  {
    value: "midnight",
    label: "午夜蓝",
    description: "深色 · 墨蓝和深靛，商务感强",
    preview: "linear-gradient(135deg, #0a1020 0%, #1b2f59 50%, #4f78c7 100%)"
  },
  {
    value: "emerald",
    label: "翡翠夜",
    description: "深色 · 祖母绿与深青黑，通透高级",
    preview: "linear-gradient(135deg, #061c17 0%, #0d4a3a 50%, #2dd4bf 100%)"
  },
  {
    value: "indigo",
    label: "星河靛",
    description: "深色 · 星空靛蓝与冷紫，静谧深邃",
    preview: "linear-gradient(135deg, #0e1029 0%, #29307a 52%, #6366f1 100%)"
  },
  {
    value: "espresso",
    label: "醇咖夜",
    description: "深色 · 烘焙深咖与暖焦糖，温润耐看",
    preview: "linear-gradient(135deg, #17100c 0%, #442b1d 50%, #c68b59 100%)"
  },
  {
    value: "plum",
    label: "暗梅紫",
    description: "深色 · 暗梅紫与雾粉紫，复古优雅",
    preview: "linear-gradient(135deg, #1d0e22 0%, #52245e 50%, #c084fc 100%)"
  },
  {
    value: "steel",
    label: "钛银灰",
    description: "深色 · 钛金属灰与冰青，极简工业",
    preview: "linear-gradient(135deg, #12161c 0%, #2c3745 50%, #7dd3fc 100%)"
  },
  {
    value: "volcano",
    label: "熔岩赤",
    description: "深色 · 黑曜灰与炽热赤红，张力十足",
    preview: "linear-gradient(135deg, #1b0d0d 0%, #661d1d 50%, #f87171 100%)"
  },
  {
    value: "sky",
    label: "云空蓝",
    description: "浅色 · 天空蓝和白雾，清爽干净",
    preview: "linear-gradient(135deg, #eef8ff 0%, #d8ebff 52%, #badcff 100%)"
  },
  {
    value: "mint",
    label: "薄荷霜",
    description: "浅色 · 薄荷绿和冰白，轻盈柔和",
    preview: "linear-gradient(135deg, #f0fffb 0%, #d9f7ee 50%, #b4e9d8 100%)"
  },
  {
    value: "pearl",
    label: "珍珠雾",
    description: "浅色 · 米白和淡灰蓝，偏极简",
    preview: "linear-gradient(135deg, #fcfdff 0%, #edf2f8 50%, #d8e1ed 100%)"
  },
  {
    value: "dawn",
    label: "晨曦粉",
    description: "浅色 · 早霞粉和杏白，更温和",
    preview: "linear-gradient(135deg, #fff8fb 0%, #ffeaf1 50%, #ffd8e3 100%)"
  },
  {
    value: "cream",
    label: "奶油黄",
    description: "浅色 · 奶油白和柔黄，偏温暖",
    preview: "linear-gradient(135deg, #fffdf4 0%, #fff6d9 50%, #f8e7ad 100%)"
  },
  {
    value: "lavender",
    label: "雾紫",
    description: "浅色 · 淡紫和雾灰，比较安静",
    preview: "linear-gradient(135deg, #fbf9ff 0%, #efe8ff 50%, #ddd0ff 100%)"
  },
  {
    value: "glacier",
    label: "冰川灰",
    description: "浅色 · 冰蓝灰和冷白，偏冷静",
    preview: "linear-gradient(135deg, #f8fbfd 0%, #e8f0f5 50%, #cfdee8 100%)"
  },
  {
    value: "sand",
    label: "晴雾蓝",
    description: "浅色 · 清透浅蓝和淡紫雾，柔和明净",
    preview: "linear-gradient(135deg, #f5f9ff 0%, #e4effe 52%, #d3d9ff 100%)"
  },
  {
    value: "sage",
    label: "鼠尾草",
    description: "浅色 · 灰绿和米白，偏莫兰迪",
    preview: "linear-gradient(135deg, #f8fbf7 0%, #e4ece2 50%, #c7d5c4 100%)"
  },
  {
    value: "linen",
    label: "亚麻白",
    description: "浅色 · 亚麻和暖白，偏商务",
    preview: "linear-gradient(135deg, #fffdfa 0%, #f4eee5 50%, #e5dacd 100%)"
  },
  {
    value: "slate",
    label: "岩板灰",
    description: "浅色 · 灰蓝和雾白，更理性",
    preview: "linear-gradient(135deg, #fafbfd 0%, #e7ebf0 50%, #cfd7e1 100%)"
  },
  {
    value: "blush",
    label: "豆沙雾",
    description: "浅色 · 豆沙粉和灰白，更柔和",
    preview: "linear-gradient(135deg, #fffafb 0%, #f2e6e8 50%, #ddc7cc 100%)"
  },
  {
    value: "coral",
    label: "珊瑚红",
    description: "浅色 · 珊瑚红和暖白，更鲜活",
    preview: "linear-gradient(135deg, #fff8f6 0%, #ffe2dc 50%, #ffc2b5 100%)"
  },
  {
    value: "apricot",
    label: "杏橙光",
    description: "浅色 · 杏橙和奶白，更明快",
    preview: "linear-gradient(135deg, #fffaf2 0%, #ffe9cc 50%, #ffd09a 100%)"
  },
  {
    value: "matcha",
    label: "抹茶奶",
    description: "浅色 · 抹茶绿和奶白，清新治愈",
    preview: "linear-gradient(135deg, #f8fcf5 0%, #e4f2db 50%, #c0dea8 100%)"
  },
  {
    value: "peach",
    label: "蜜桃气泡",
    description: "浅色 · 蜜桃粉和乳白，甜润轻快",
    preview: "linear-gradient(135deg, #fff9f7 0%, #ffe6df 50%, #ffc4b8 100%)"
  },
  {
    value: "lemon",
    label: "柠檬苏打",
    description: "浅色 · 淡柠檬黄和清白，明朗透亮",
    preview: "linear-gradient(135deg, #fefef4 0%, #fbf7d2 50%, #f1e699 100%)"
  },
  {
    value: "lilac",
    label: "丁香云",
    description: "浅色 · 丁香粉紫和云白，轻柔浪漫",
    preview: "linear-gradient(135deg, #fcf9ff 0%, #f2e5ff 50%, #dec4fb 100%)"
  },
  {
    value: "aqua",
    label: "碧波浅青",
    description: "浅色 · 浅湖青和雪白，清凉通透",
    preview: "linear-gradient(135deg, #f3fdfe 0%, #daf5f8 50%, #aee6ee 100%)"
  },
  {
    value: "oat",
    label: "燕麦奶咖",
    description: "浅色 · 燕麦奶和浅卡其，柔和护眼",
    preview: "linear-gradient(135deg, #fcfaf6 0%, #efe7da 50%, #dccbb3 100%)"
  }
] satisfies Array<{
  value: CustomThemePreset;
  label: string;
  description: string;
  preview: string;
}>;

export const darkCustomThemePresetOptions = customThemePresetOptions.filter((option) => option.description.startsWith("深色"));
export const lightCustomThemePresetOptions = customThemePresetOptions.filter((option) => option.description.startsWith("浅色"));
export const themeColorFilterOptions = [
  { value: "all", label: "全部" },
  { value: "dark", label: "深色" },
  { value: "light", label: "浅色" }
] as const;

export function matchesThemeColorSearch(
    option: typeof customThemePresetOptions[number],
    keyword: string
) {
  const normalized = keyword.trim().toLowerCase();
  if (!normalized) return true;
  return `${option.label} ${option.description}`.toLowerCase().includes(normalized);
}

export const themeImageSourceOptions = [
  { value: "local", label: "本地图片" },
  { value: "remote", label: "网络图片" }
] satisfies Array<{ value: ThemeBackgroundImageSource; label: string }>;

export const themeImageFitOptions = [
  { value: "cover", label: "铺满显示" },
  { value: "contain", label: "完整显示" }
] satisfies Array<{ value: ThemeBackgroundImageFit; label: string }>;

export const themeImagePositionXOptions = [
  { value: "left", label: "左对齐" },
  { value: "center", label: "居中" },
  { value: "right", label: "右对齐" },
  { value: "custom", label: "自定义" }
] satisfies Array<{ value: ThemeBackgroundImagePositionX; label: string }>;

export const themeImagePositionYOptions = [
  { value: "top", label: "顶部" },
  { value: "center", label: "居中" },
  { value: "bottom", label: "底部" },
  { value: "custom", label: "自定义" }
] satisfies Array<{ value: ThemeBackgroundImagePositionY; label: string }>;

export const youtubeCookieBrowserOptions = [
  { value: "chrome", label: "chrome", icon: chromeBrowserLogo },
  { value: "edge", label: "edge", icon: edgeBrowserLogo },
  { value: "firefox", label: "firefox", icon: firefoxBrowserLogo }
] satisfies Array<{ value: string; label: string; icon: string }>;

export const ytDlpChannelOptions = [
  { value: "stable", label: "yt-dlp stable" },
  { value: "nightly", label: "yt-dlp nightly" }
] satisfies Array<{ value: YtDlpUpdateChannel; label: string }>;

export const toolUpdateMirrorOptions = [
  { value: "cloudflare", label: "Cloudflare", icon: cloudflareRouteLogo },
  { value: "github", label: "GitHub 官方", icon: githubRouteLogo },
  { value: "cloudflare_v4", label: "Cloudflare (v4)", icon: cloudflareRouteLogo },
  { value: "cloudflare_v6", label: "Cloudflare (v6)", icon: cloudflareRouteLogo }
] satisfies Array<{ value: ToolUpdateMirror; label: string; icon: string }>;

export const namingSegmentOptions = [
  { key: "outerFolder", label: "最外层文件夹" },
  { key: "subFolder", label: "子文件夹" },
  { key: "fileName", label: "文件名" }
] as const;

export const biliNamingModeOptions = [
  { value: "single", label: "单条视频" },
  { value: "collection", label: "集合视频" }
] as const;

export const biliNamingOuterFolderDialogSections = {
  single: [
    { title: "通用", items: ["视频标题"] },
    { title: "下载", items: ["发布时间", "下载时间", "UP主昵称", "UP主 UID"] },
    { title: "编号", items: ["AV号", "CID", "BV号"] }
  ],
  collection: [
    { title: "通用", items: ["合集标题"] },
    { title: "下载", items: ["下载时间", "UP主昵称", "UP主 UID"] },
    { title: "编号", items: ["集合ID"] }
  ]
} satisfies Record<typeof biliNamingModeOptions[number]["value"], Array<{ title: string; items: string[] }>>;

export const biliNamingSubFolderDialogSections = {
  single: [
    { title: "通用", items: ["视频标题", "媒体类型"] },
    { title: "下载", items: ["下载编号", "发布时间", "下载时间", "UP主昵称", "UP主 UID"] },
    { title: "编号", items: ["AV号", "CID", "BV号"] }
  ],
  collection: [
    { title: "通用", items: ["合集标题", "单集标题", "媒体类型"] },
    { title: "下载", items: ["下载编号", "发布时间", "下载时间", "UP主昵称", "UP主 UID"] },
    { title: "编号", items: ["集合ID", "AV号", "CID", "BV号"] }
  ]
} satisfies Record<typeof biliNamingModeOptions[number]["value"], Array<{ title: string; items: string[] }>>;

export const biliNamingFileNameDialogSections = {
  single: [
    { title: "通用", items: ["视频标题", "媒体类型"] },
    { title: "下载", items: ["下载编号", "发布时间", "下载时间", "UP主昵称", "UP主 UID"] },
    { title: "编号", items: ["AV号", "CID", "BV号"] },
    { title: "媒体", items: ["分辨率", "比特率", "编码格式", "流媒体格式"] }
  ],
  collection: [
    { title: "通用", items: ["合集标题", "单集标题", "媒体类型"] },
    { title: "下载", items: ["下载编号", "发布时间", "下载时间", "UP主昵称", "UP主 UID"] },
    { title: "编号", items: ["集合ID", "AV号", "CID", "BV号"] },
    { title: "媒体", items: ["分辨率", "比特率", "编码格式", "流媒体格式"] }
  ]
} satisfies Record<typeof biliNamingModeOptions[number]["value"], Array<{ title: string; items: string[] }>>;

export const youtubeNamingDialogSections = {
  outerFolder: {
    single: [
      { title: "通用", items: ["视频标题", "视频 ID", "频道名称", "频道 ID"] },
      { title: "时间", items: ["上传日期", "下载时间"] }
    ],
    collection: [
      { title: "通用", items: ["播放列表标题", "播放列表 ID", "频道名称", "频道 ID"] }
    ]
  },
  subFolder: {
    single: [
      { title: "通用", items: ["视频标题", "媒体类型"] },
      { title: "下载", items: ["下载编号", "上传日期", "下载时间", "频道名称", "频道 ID"] },
      { title: "编号", items: ["视频 ID"] }
    ],
    collection: [
      { title: "通用", items: ["播放列表标题", "单集标题", "媒体类型"] },
      { title: "下载", items: ["下载编号", "上传日期", "下载时间", "频道名称", "频道 ID"] },
      { title: "编号", items: ["播放列表 ID", "视频 ID"] }
    ]
  },
  fileName: {
    single: [
      { title: "通用", items: ["视频标题", "媒体类型"] },
      { title: "下载", items: ["下载编号", "上传日期", "下载时间", "频道名称", "频道 ID"] },
      { title: "编号", items: ["视频 ID"] },
      { title: "媒体", items: ["分辨率", "比特率", "编码格式", "流媒体格式"] }
    ],
    collection: [
      { title: "通用", items: ["播放列表标题", "单集标题", "媒体类型"] },
      { title: "下载", items: ["下载编号", "上传日期", "下载时间", "频道名称", "频道 ID"] },
      { title: "编号", items: ["播放列表 ID", "视频 ID"] },
      { title: "媒体", items: ["分辨率", "比特率", "编码格式", "流媒体格式"] }
    ]
  }
} satisfies Record<
  typeof namingSegmentOptions[number]["key"],
  Record<typeof biliNamingModeOptions[number]["value"], Array<{ title: string; items: string[] }>>
>;
