import type {
  ConcurrentFragmentsSettingOption,
  YoutubeCollectionRequestPacingMode
} from "../../downloader/types";

export const biliFailedRetryErrorTypeOptions = [
  {
    value: "chunk-read-failed",
    label: "🔌 分片读取失败",
    description: "例如分片读取中断、响应体解码失败、连接被重置。"
  },
  {
    value: "chunk-request-failed",
    label: "📡 分片请求失败",
    description: "例如分片请求阶段直接报错，出现 error sending request for url。"
  },
  {
    value: "chunk-response-status",
    label: "⚠️ 分片响应异常",
    description: "例如分片请求返回 403、404、5xx 等非预期状态码。"
  },
  {
    value: "direct-response-status",
    label: "🌐 直连资源响应异常",
    description: "例如 B 站直连资源请求返回 403、404、5xx 等状态码。"
  },
  {
    value: "merge-invalid-input",
    label: "🎬 音视频合并输入无效",
    description: "例如 ffmpeg 合并时报 error reading header、Invalid data found when processing input。"
  },
  {
    value: "task-db-locked",
    label: "🔒 任务数据库被锁定",
    description: "例如清理旧任务记录失败、初始化任务数据库失败或更新任务顺序失败，并带有 database is locked。"
  }
] as const;

export const biliFailedRetryCountOptions = [
  {
    value: "1",
    label: "🔂 1 次"
  },
  {
    value: "3",
    label: "🔁 3 次"
  },
  {
    value: "5",
    label: "🔄 5 次"
  }
] as const;

export const youtubeFailedRetryErrorTypeOptions = [
  {
    value: "http-429",
    label: "🚦 429 限流",
    description: "例如请求过多、访问频率过高，被 YouTube 暂时限制。"
  },
  {
    value: "http-403",
    label: "🚫 403 访问拒绝",
    description: "例如资源访问被拒绝、鉴权不足、请求被风控拦截。"
  }
] as const;

export const historyStatusOptions = [
  { value: "all", label: "全部状态" },
  { value: "running", label: "进行中" },
  { value: "finished", label: "已完成" },
  { value: "failed", label: "失败" },
  { value: "paused", label: "已暂停" },
  { value: "cancelled", label: "已取消" }
];

export const historyPlatformOptions = [
  { value: "all", label: "全部来源" },
  { value: "bilibili", label: "B站" },
  { value: "youtube", label: "YouTube" },
  { value: "other", label: "其他" }
];

export const historyGroupOptions = [
  { value: "day", label: "按日期" },
  { value: "status", label: "按状态" },
  { value: "platform", label: "按来源" },
  { value: "none", label: "不分组" }
];

export const historySortOptions = [
  { value: "newest", label: "最新优先" },
  { value: "oldest", label: "最早优先" },
  { value: "title", label: "标题排序" }
];

export const historyPageSizeOptions = [
  { value: "10", label: "10 / 页" },
  { value: "20", label: "20 / 页" },
  { value: "50", label: "50 / 页" },
  { value: "100", label: "100 / 页" }
];

export const historyCleanupStrategyOptions = [
  { value: "filteredRecords", label: "1. 清理筛选结果记录" },
  { value: "completedRecords", label: "2. 清理已完成记录" },
  { value: "failedRecords", label: "3. 清理失败/已取消记录" },
  { value: "allRecords", label: "4. 清空全部历史记录" }
];

export const historyCleanupStrategyTriggerOptions = [
  { value: "filteredRecords", label: "1" },
  { value: "completedRecords", label: "2" },
  { value: "failedRecords", label: "3" },
  { value: "allRecords", label: "4" }
];

export const speedLimitOptions = [
  { value: "unlimited", label: "不限速度" },
  { value: "limit_1000mbps", label: "1000 Mbps" },
  { value: "limit_500mbps", label: "500 Mbps" },
  { value: "limit_200mbps", label: "200 Mbps" },
  { value: "limit_100mbps", label: "100 Mbps" },
  { value: "limit_50mbps", label: "50 Mbps" },
  { value: "limit_20mbps", label: "20 Mbps" },
  { value: "limit_10mbps", label: "10 Mbps" },
  { value: "limit_5mbps", label: "5 Mbps" },
  { value: "limit_1mbps", label: "1 Mbps" }
];

export const concurrencyOptions = [
  { value: "1", label: "1" },
  { value: "2", label: "2" },
  { value: "3", label: "3" },
  { value: "4", label: "4" },
  { value: "5", label: "5" },
  { value: "10", label: "10" }
];

export const fragmentOptions = [
  { value: "auto", label: "自动分片" },
  { value: "0", label: "不分片" },
  { value: "2", label: "2" },
  { value: "4", label: "4" },
  { value: "8", label: "8" },
  { value: "16", label: "16" }
];

export function normalizeFragmentSettingValue(value: ConcurrentFragmentsSettingOption) {
  return value === 1 ? "0" : String(value);
}

export const previewWindowModeOptions = [
  { value: "embedded", label: "内嵌窗口" },
  { value: "webview", label: "webview" }
];

export const youtubeCollectionPacingOptions = [
  {
    value: "steady",
    label: "🛡️ 稳妥",
    description: "YouTube播放列表解析与下载请求间隔最长、最为安全"
  },
  {
    value: "balanced",
    label: "⚖️ 平衡",
    description: "YouTube播放列表解析与下载节奏中等、风控一般"
  },
  {
    value: "burst",
    label: "⚡ 极速",
    description: "YouTube播放列表解析与下载无额外节流、风控较高"
  }
] satisfies Array<{ value: YoutubeCollectionRequestPacingMode; label: string; description: string }>;

export function isPostDownloadAssetStageMessage(message: string) {
  return message.includes("正在处理附加资源")
    || message.includes("正在下载封面")
    || message.includes("正在下载弹幕")
    || message.includes("正在下载字幕")
    || message.includes("封面完成")
    || message.includes("弹幕完成")
    || message.includes("字幕完成")
    || message.includes("音频转换")
    || message.includes("音频转码")
    || message.includes("音频收尾")
    || message.includes("已完成 (");
}
