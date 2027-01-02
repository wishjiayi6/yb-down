use serde::{Deserialize, Serialize};

use super::SelectedEntry;

/// 用于表示 `DownloadRequest` 的数据结构。
///
/// 该结构体封装了前端发送的下载请求参数，包含视频URL、输出目录、
/// 代理设置、媒体格式选择、字幕和弹幕下载选项等所有下载相关配置。
#[derive(Debug, Serialize, Deserialize, Clone)]
#[serde(rename_all = "camelCase")]
pub(in crate::app) enum BiliNamingMode {
    Single,
    Collection,
}

#[derive(Debug, Serialize, Deserialize, Clone, Default)]
#[serde(rename_all = "camelCase")]
pub(in crate::app) struct BiliNamingRuleSet {
    pub(in crate::app) single: Vec<String>,
    pub(in crate::app) collection: Vec<String>,
    #[serde(default)]
    pub(in crate::app) single_auto_truncate: Option<bool>,
    #[serde(default)]
    pub(in crate::app) collection_auto_truncate: Option<bool>,
}

impl BiliNamingRuleSet {
    pub(in crate::app) fn resolve_auto_truncate(
        &self,
        mode: &BiliNamingMode,
        fallback: bool,
    ) -> bool {
        match mode {
            BiliNamingMode::Single => self.single_auto_truncate.unwrap_or(fallback),
            BiliNamingMode::Collection => self.collection_auto_truncate.unwrap_or(fallback),
        }
    }
}

#[derive(Debug, Serialize, Deserialize, Clone, Default)]
#[serde(rename_all = "camelCase")]
pub(in crate::app) struct BiliNamingTemplateSet {
    pub(in crate::app) outer_folder: BiliNamingRuleSet,
    pub(in crate::app) sub_folder: BiliNamingRuleSet,
    pub(in crate::app) file_name: BiliNamingRuleSet,
}

#[derive(Debug, Serialize, Deserialize, Clone, Default)]
#[serde(rename_all = "camelCase")]
pub(in crate::app) struct YoutubeNamingTemplateSet {
    pub(in crate::app) outer_folder: BiliNamingRuleSet,
    pub(in crate::app) sub_folder: BiliNamingRuleSet,
    pub(in crate::app) file_name: BiliNamingRuleSet,
}

fn default_naming_auto_truncate() -> bool {
    true
}

#[derive(Debug, Serialize, Deserialize, Clone)]
#[serde(rename_all = "camelCase")]
pub(in crate::app) struct DownloadNamingTemplates {
    #[serde(default)]
    pub(in crate::app) bili: BiliNamingTemplateSet,
    #[serde(default)]
    pub(in crate::app) youtube: YoutubeNamingTemplateSet,
    #[serde(default = "default_naming_auto_truncate")]
    pub(in crate::app) auto_truncate: bool,
}

impl Default for DownloadNamingTemplates {
    fn default() -> Self {
        Self {
            bili: BiliNamingTemplateSet::default(),
            youtube: YoutubeNamingTemplateSet::default(),
            auto_truncate: true,
        }
    }
}

#[derive(Debug, Serialize, Deserialize, Clone, Default)]
#[serde(rename_all = "camelCase")]
pub(in crate::app) struct DownloadNamingResolved {
    pub(in crate::app) outer_folder: Option<String>,
    pub(in crate::app) sub_folder: Option<String>,
    pub(in crate::app) file_name: Option<String>,
    #[serde(default)]
    pub(in crate::app) base_output_dir: Option<String>,
    #[serde(default)]
    pub(in crate::app) naming_mode: Option<BiliNamingMode>,
    #[serde(default)]
    pub(in crate::app) download_started_at: Option<u64>,
}

#[derive(Debug, Serialize, Deserialize, Clone, Default, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub(in crate::app) struct DownloadNativeMergeSnapshot {
    pub(in crate::app) video_format_id: String,
    pub(in crate::app) audio_format_id: String,
    pub(in crate::app) video_ext: String,
    pub(in crate::app) audio_ext: String,
}

#[derive(Debug, Serialize, Deserialize, Clone, Default, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub(in crate::app) struct DownloadLaunchConfig {
    pub(in crate::app) output_template: String,
    #[serde(default)]
    pub(in crate::app) format_argument: Option<String>,
    #[serde(default)]
    pub(in crate::app) use_native_ffmpeg_merge: bool,
    #[serde(default)]
    pub(in crate::app) native_merge: Option<DownloadNativeMergeSnapshot>,
}

#[derive(Debug, Serialize, Deserialize, Clone)]
#[cfg_attr(test, derive(Default))]
#[serde(rename_all = "camelCase")]
pub(in crate::app) struct DownloadRequest {
    /// 要下载的视频URL地址
    pub(in crate::app) url: String,
    /// 自定义输出目录，为空时使用默认下载目录
    pub(in crate::app) output_dir: Option<String>,
    /// 传递给 yt-dlp 的额外命令行参数
    pub(in crate::app) extra_args: Option<String>,
    /// 从指定浏览器读取 cookies（如 "chrome", "firefox"）
    pub(in crate::app) cookies_from_browser: Option<String>,
    /// cookies 文件的路径
    pub(in crate::app) cookies_file: Option<String>,
    #[serde(default)]
    pub(in crate::app) youtube_cookie_mode: Option<String>,
    /// 代理模式（如 "system", "custom", "none"）
    #[serde(default)]
    pub(in crate::app) proxy_mode: Option<String>,
    /// 代理服务器地址
    #[serde(default)]
    pub(in crate::app) proxy_address: Option<String>,
    /// 代理服务器端口
    #[serde(default)]
    pub(in crate::app) proxy_port: Option<String>,
    /// 代理用户名（如需认证）
    #[serde(default)]
    pub(in crate::app) proxy_username: Option<String>,
    /// 代理密码（如需认证）
    #[serde(default)]
    pub(in crate::app) proxy_password: Option<String>,
    /// B站解析模式（如 "app", "web"）
    #[serde(default)]
    pub(in crate::app) bili_parse_mode: Option<String>,
    /// B站官方直连优先使用的 CDN 域名（商业或自定义 CDN）
    #[serde(default)]
    pub(in crate::app) bili_cdn_host: Option<String>,
    /// B站合集解析模式
    #[serde(default)]
    pub(in crate::app) bili_collection_parse_mode: Option<String>,
    /// 硬件加速类型（如 "cuda", "qsv", "nvenc"）
    pub(in crate::app) hardware_accel: Option<String>,
    /// 下载速度限制（如 "limit_100mbps" 表示预设的 100 Mbps 档位）
    pub(in crate::app) speed_limit: Option<String>,
    /// 并发下载的分片数量
    pub(in crate::app) concurrent_fragments: Option<u32>,
    /// 最大并发下载数
    pub(in crate::app) max_concurrent_downloads: Option<u32>,
    /// YouTube 合集请求节流策略
    #[serde(default)]
    pub(in crate::app) youtube_collection_request_pacing_mode: Option<String>,
    /// 媒体下载模式（如 "video", "audio", "thumbnail"）
    pub(in crate::app) media_mode: String,
    /// 选定的分辨率（如 "1080p", "720p"）
    pub(in crate::app) selected_resolution: Option<String>,
    /// 选定的容器格式（如 "mp4", "mkv", "webm"）
    pub(in crate::app) selected_container: Option<String>,
    /// 选定的缩略图格式（如 "jpg", "png", "webp"）
    pub(in crate::app) selected_thumbnail_format: Option<String>,
    /// 选定下载的字幕语言列表
    pub(in crate::app) selected_subtitles: Option<Vec<String>>,
    /// 字幕输出格式（如 "srt", "vtt", "ass"）
    pub(in crate::app) subtitle_format: Option<String>,
    /// 视频与字幕自动合并策略（"off" 关闭 | "keep" 合并并保留外挂字幕 | "delete" 合并后清理外挂字幕）
    #[serde(default)]
    pub(in crate::app) embed_subtitles_mode: Option<String>,
    /// 音频质量选择（如 "best", "128k"）
    pub(in crate::app) audio_quality: Option<String>,
    /// 视频编码选择（如 "h264", "h265", "av1"）
    pub(in crate::app) codec: Option<String>,
    /// 音频编码选择（如 "aac", "opus", "mp3"）
    pub(in crate::app) audio_codec: Option<String>,
    /// 选定的音轨信息
    #[serde(default)]
    pub(in crate::app) selected_audio_track: Option<AudioTrack>,
    /// 是否下载合集/播放列表
    pub(in crate::app) download_collection: bool,
    /// YouTube 频道解析范围（all/videos/shorts/playlists）
    #[serde(default)]
    pub(in crate::app) youtube_channel_parse_scope: Option<String>,
    /// B站 UP 空间解析范围（all/videos/collections/series）
    #[serde(default)]
    pub(in crate::app) bilibili_space_parse_scope: Option<String>,
    /// B站收藏夹根页解析范围（created/followed）
    #[serde(default)]
    pub(in crate::app) bilibili_favorite_parse_scope: Option<String>,
    /// 预览请求追踪 ID，仅用于日志诊断
    #[serde(default)]
    pub(in crate::app) debug_request_id: Option<String>,
    /// 预览请求来源，仅用于日志诊断
    #[serde(default)]
    pub(in crate::app) debug_request_source: Option<String>,
    /// 合集下载时选中的条目列表
    pub(in crate::app) selected_entries: Option<Vec<SelectedEntry>>,
    /// 预览信息种子数据，用于填充默认下载选项
    pub(in crate::app) preview: Option<PreviewSeed>,
    /// 是否下载弹幕文件
    pub(in crate::app) download_danmaku: bool,
    /// 是否下载缩略图
    pub(in crate::app) download_thumbnail: bool,
    /// 是否下载字幕
    pub(in crate::app) download_subtitles: bool,
    /// 是否启用时间片裁剪下载（仅单视频生效）
    #[serde(default)]
    pub(in crate::app) clip_enabled: bool,
    /// 时间片开始时间（秒，支持小数）
    #[serde(default)]
    pub(in crate::app) clip_start: Option<f64>,
    /// 时间片结束时间（秒，支持小数）
    #[serde(default)]
    pub(in crate::app) clip_end: Option<f64>,
    /// 时间片裁剪模式（"precise" 精准模式 | "fast" 极速模式）
    #[serde(default)]
    pub(in crate::app) clip_mode: Option<String>,
    /// 时间片下字幕/弹幕处理策略（"skip" 跳过 | "full" 下载全片 | "clip" 同步裁剪）
    #[serde(default)]
    pub(in crate::app) clip_subtitle_danmaku_mode: Option<String>,
    #[serde(default)]
    pub(in crate::app) naming_templates: DownloadNamingTemplates,
}

/// 用于表示 `PreviewSeed` 的数据结构。
///
/// 存储从视频预览信息中提取的关键元数据，用于在发起下载请求时
/// 作为默认值填充到下载参数中，避免重复解析视频信息。
#[derive(Debug, Serialize, Deserialize, Clone)]
#[cfg_attr(test, derive(Default))]
#[serde(rename_all = "camelCase")]
pub(in crate::app) struct PreviewSeed {
    #[serde(default)]
    pub(in crate::app) collection_title: Option<String>,
    #[serde(default)]
    pub(in crate::app) collection_id: Option<String>,
    #[serde(default)]
    pub(in crate::app) entry_title: Option<String>,
    #[serde(default)]
    pub(in crate::app) av_id: Option<String>,
    #[serde(default)]
    pub(in crate::app) bv_id: Option<String>,
    #[serde(default)]
    pub(in crate::app) cid: Option<String>,
    #[serde(default)]
    pub(in crate::app) uploader: Option<String>,
    #[serde(default)]
    pub(in crate::app) uploader_uid: Option<String>,
    #[serde(default)]
    pub(in crate::app) category: Option<String>,
    #[serde(default)]
    pub(in crate::app) published_at: Option<String>,
    /// 视频标题
    pub(in crate::app) title: Option<String>,
    /// 缩略图URL
    pub(in crate::app) thumbnail: Option<String>,
    /// 缩略图格式（如 "jpg", "webp"）
    pub(in crate::app) thumbnail_format: Option<String>,
    /// 视频分辨率（如 "1920x1080"）
    pub(in crate::app) resolution: Option<String>,
    /// 容器格式（如 "mp4", "mkv"）
    pub(in crate::app) container: Option<String>,
    /// 音频质量标识
    pub(in crate::app) audio_quality: Option<String>,
    /// 视频编码格式
    pub(in crate::app) codec: Option<String>,
    /// 音频编码格式
    pub(in crate::app) audio_codec: Option<String>,
    /// 视频时长（秒）
    pub(in crate::app) duration: Option<u64>,
    /// 文件总大小（字节）
    pub(in crate::app) total_bytes: Option<u64>,
    #[serde(default)]
    pub(in crate::app) video_total_bytes: Option<u64>,
    /// 视频播放次数
    pub(in crate::app) view_count: Option<u64>,
    #[serde(default)]
    pub(in crate::app) hero_metrics: Option<Vec<HeroMetric>>,
}

#[derive(Debug, Serialize, Deserialize, Clone)]
#[serde(rename_all = "camelCase")]
pub(in crate::app) struct HeroMetric {
    pub(in crate::app) label: String,
    pub(in crate::app) value: String,
}

/// 用于表示可选音轨的数据结构。
///
/// 音轨信息主要用于 YouTube 多配音/多语言场景，
/// 前端可据此展示音轨列表并让用户选择下载时优先使用的音轨。
#[derive(Debug, Serialize, Deserialize, Clone)]
#[serde(rename_all = "camelCase")]
pub(in crate::app) struct AudioTrack {
    /// 音轨唯一标识，优先使用语言代码。
    pub(in crate::app) id: String,
    /// 音轨显示名称，如“中文（简体）”“English”。
    pub(in crate::app) name: String,
    /// 语言代码，如 `en`、`ja`、`zh-Hans`。
    pub(in crate::app) language: String,
    /// 对应 yt-dlp 格式 ID。
    pub(in crate::app) format_id: String,
}

/// 用于表示 `DownloadTask` 的数据结构。
///
/// 表示一个完整的下载任务，包含下载请求参数、视频元数据信息
/// 以及实时下载状态（进度、速度、剩余时间等），用于跟踪和管理下载生命周期。
#[derive(Debug, Serialize, Deserialize, Clone)]
#[cfg_attr(test, derive(Default))]
#[serde(rename_all = "camelCase")]
pub(in crate::app) struct DownloadTask {
    /// 下载任务唯一标识符
    pub(in crate::app) id: String,
    /// 要下载的视频URL地址
    pub(in crate::app) url: String,
    /// 输出目录路径
    pub(in crate::app) output_dir: String,
    #[serde(default)]
    pub(in crate::app) file_name: Option<String>,
    /// 传递给 yt-dlp 的额外命令行参数
    pub(in crate::app) extra_args: Option<String>,
    /// 从指定浏览器读取 cookies
    pub(in crate::app) cookies_from_browser: Option<String>,
    /// cookies 文件的路径
    pub(in crate::app) cookies_file: Option<String>,
    #[serde(default)]
    pub(in crate::app) youtube_cookie_mode: Option<String>,
    /// 代理模式（如 "system", "custom", "none"）
    #[serde(default)]
    pub(in crate::app) proxy_mode: Option<String>,
    /// 代理服务器地址
    #[serde(default)]
    pub(in crate::app) proxy_address: Option<String>,
    /// 代理服务器端口
    #[serde(default)]
    pub(in crate::app) proxy_port: Option<String>,
    /// 代理用户名
    #[serde(default)]
    pub(in crate::app) proxy_username: Option<String>,
    /// 代理密码
    #[serde(default)]
    pub(in crate::app) proxy_password: Option<String>,
    /// B站解析模式
    #[serde(default)]
    pub(in crate::app) bili_parse_mode: Option<String>,
    /// B站官方直连优先使用的 CDN 域名
    #[serde(default)]
    pub(in crate::app) bili_cdn_host: Option<String>,
    /// B站合集解析模式
    #[serde(default)]
    pub(in crate::app) bili_collection_parse_mode: Option<String>,
    /// 硬件加速类型
    pub(in crate::app) hardware_accel: Option<String>,
    /// 下载速度限制
    pub(in crate::app) speed_limit: Option<String>,
    /// 并发下载的分片数量
    pub(in crate::app) concurrent_fragments: Option<u32>,
    /// 最大并发下载数
    pub(in crate::app) max_concurrent_downloads: Option<u32>,
    /// YouTube 合集请求节流策略
    #[serde(default)]
    pub(in crate::app) youtube_collection_request_pacing_mode: Option<String>,
    /// 媒体下载模式
    pub(in crate::app) media_mode: String,
    /// 选定下载的字幕语言列表
    #[serde(default)]
    pub(in crate::app) selected_subtitles: Option<Vec<String>>,
    /// 字幕输出格式
    #[serde(default)]
    pub(in crate::app) subtitle_format: Option<String>,
    /// 视频与字幕自动合并策略（"off" | "keep" | "delete"）
    #[serde(default)]
    pub(in crate::app) embed_subtitles_mode: Option<String>,
    /// 是否下载弹幕
    pub(in crate::app) download_danmaku: bool,
    /// 是否下载缩略图
    pub(in crate::app) download_thumbnail: bool,
    /// 是否下载字幕
    pub(in crate::app) download_subtitles: bool,
    /// 是否启用时间片裁剪下载
    #[serde(default)]
    pub(in crate::app) clip_enabled: bool,
    /// 时间片开始时间（秒）
    #[serde(default)]
    pub(in crate::app) clip_start: Option<f64>,
    /// 时间片结束时间（秒）
    #[serde(default)]
    pub(in crate::app) clip_end: Option<f64>,
    /// 时间片裁剪模式（"precise" | "fast"）
    #[serde(default)]
    pub(in crate::app) clip_mode: Option<String>,
    /// 时间片下字幕/弹幕处理策略（"skip" | "full" | "clip"）
    #[serde(default)]
    pub(in crate::app) clip_subtitle_danmaku_mode: Option<String>,
    #[serde(default)]
    pub(in crate::app) naming_resolved: Option<DownloadNamingResolved>,
    /// 视频标题
    pub(in crate::app) title: Option<String>,
    #[serde(default)]
    pub(in crate::app) collection_title: Option<String>,
    #[serde(default)]
    pub(in crate::app) collection_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(in crate::app) collection_group_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(in crate::app) collection_order: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(in crate::app) collection_total_count: Option<u32>,
    #[serde(default)]
    pub(in crate::app) entry_title: Option<String>,
    #[serde(default)]
    pub(in crate::app) av_id: Option<String>,
    #[serde(default)]
    pub(in crate::app) bv_id: Option<String>,
    #[serde(default)]
    pub(in crate::app) cid: Option<String>,
    #[serde(default)]
    pub(in crate::app) uploader: Option<String>,
    #[serde(default)]
    pub(in crate::app) uploader_uid: Option<String>,
    #[serde(default)]
    pub(in crate::app) category: Option<String>,
    #[serde(default)]
    pub(in crate::app) published_at: Option<String>,
    /// 缩略图URL
    pub(in crate::app) thumbnail: Option<String>,
    /// 视频分辨率
    pub(in crate::app) resolution: Option<String>,
    /// 容器格式
    pub(in crate::app) container: Option<String>,
    /// 音频质量标识
    pub(in crate::app) audio_quality: Option<String>,
    /// 视频编码格式
    pub(in crate::app) codec: Option<String>,
    /// 音频编码格式
    pub(in crate::app) audio_codec: Option<String>,
    /// 选中的音轨信息
    #[serde(default)]
    pub(in crate::app) selected_audio_track: Option<AudioTrack>,
    /// 视频时长（秒）
    pub(in crate::app) duration: Option<u64>,
    /// 文件总大小（字节）
    pub(in crate::app) total_bytes: Option<u64>,
    #[serde(default)]
    pub(in crate::app) video_total_bytes: Option<u64>,
    /// 当前已下载字节数（字节）
    #[serde(default)]
    pub(in crate::app) downloaded_bytes: Option<u64>,
    /// 下载进度百分比（0.0 ~ 1.0）
    pub(in crate::app) progress: f64,
    /// 当前任务状态（如 "downloading", "completed", "error"）
    pub(in crate::app) status: String,
    /// 当前下载速度（如 "2.5MB/s"）
    pub(in crate::app) speed: Option<String>,
    #[serde(default)]
    pub(in crate::app) max_speed: Option<String>,
    #[serde(default)]
    pub(in crate::app) average_speed: Option<String>,
    /// 预计剩余时间
    pub(in crate::app) eta: Option<String>,
    /// 最近一条状态消息
    pub(in crate::app) last_message: Option<String>,
    /// 最近一条错误消息
    #[serde(default)]
    pub(in crate::app) last_error_message: Option<String>,
    /// 任务开始时间（Unix 时间戳，毫秒）
    #[serde(default)]
    pub(in crate::app) started_at: Option<u64>,
    /// 已经过的下载时间（秒）
    #[serde(default)]
    pub(in crate::app) elapsed_seconds: u64,
    #[serde(default)]
    pub(in crate::app) download_elapsed_seconds: Option<u64>,
    #[serde(default)]
    pub(in crate::app) video_download_elapsed_seconds: Option<u64>,
    /// 任务完成时间（格式化的时间字符串）
    pub(in crate::app) finished_at: Option<String>,
    #[serde(default)]
    pub(in crate::app) launch_config: Option<DownloadLaunchConfig>,
}

/// 用于表示 `RuntimeDownloadPreferences` 的数据结构。
///
/// 存储运行时下载偏好设置，包含速度限制和最大并发下载数等全局配置。
#[derive(Debug, Serialize, Deserialize, Clone)]
#[serde(rename_all = "camelCase")]
pub(in crate::app) struct RuntimeDownloadPreferences {
    /// 下载速度限制（如 "limit_100mbps" 表示预设的 100 Mbps 档位，空字符串表示不限速）
    pub(in crate::app) speed_limit: String,
    /// 最大同时进行的下载任务数
    pub(in crate::app) max_concurrent_downloads: u32,
    /// 是否允许写入下载历史记录
    pub(in crate::app) write_history_enabled: bool,
}

/// 用于表示 `ToolUpdateInfo` 的数据结构。
///
/// 表示外部工具（如 yt-dlp、ffmpeg）的更新信息，包含工具名称、
/// 当前版本、最新版本以及是否有可用更新。
#[derive(Debug, Serialize, Deserialize, Clone)]
#[serde(rename_all = "camelCase")]
pub(in crate::app) struct ToolUpdateInfo {
    /// 工具标识名（如 "yt-dlp", "ffmpeg"）
    pub(in crate::app) tool: String,
    /// 工具显示名称（如 "yt-dlp 视频下载器"）
    pub(in crate::app) display_name: String,
    /// 已安装的版本号
    pub(in crate::app) installed_version: Option<String>,
    /// 最新可用版本号
    pub(in crate::app) latest_version: Option<String>,
    /// 是否有可用更新
    pub(in crate::app) update_available: bool,
    /// 附加提示消息
    pub(in crate::app) message: String,
}

#[derive(Debug, Serialize, Deserialize, Clone)]
#[serde(rename_all = "camelCase")]
pub(in crate::app) struct YtDlpPluginRuntimeInfo {
    pub(in crate::app) channel: String,
    pub(in crate::app) command_path: String,
    pub(in crate::app) plugin_dir: String,
    pub(in crate::app) deno_path: String,
    pub(in crate::app) bgutil_server_home: String,
    pub(in crate::app) bgutil_server_ready: bool,
    pub(in crate::app) bgutil_provider_running: bool,
    pub(in crate::app) provider_server_url_hint: String,
    pub(in crate::app) provider_error: Option<String>,
}

#[derive(Debug, Serialize, Deserialize, Clone)]
#[serde(rename_all = "camelCase")]
pub(in crate::app) struct YtDlpPoTokenDiagnostic {
    pub(in crate::app) test_url: String,
    pub(in crate::app) command_path: String,
    pub(in crate::app) plugin_dir: String,
    pub(in crate::app) provider_server_url_hint: String,
    pub(in crate::app) provider_reachable: bool,
    pub(in crate::app) plugin_discovered: bool,
    pub(in crate::app) provider_registered: bool,
    pub(in crate::app) provider_attempted: bool,
    pub(in crate::app) success: bool,
    pub(in crate::app) summary: String,
    pub(in crate::app) details: Vec<String>,
    pub(in crate::app) log_excerpt: String,
}

/// 用于表示 `ProgressPayload` 的数据结构。
///
/// 下载进度事件负载，用于向前端实时推送下载过程中的状态更新，
/// 包含视频信息、下载进度、速度、状态等实时数据。
#[derive(Debug, Serialize, Deserialize, Clone)]
#[cfg_attr(test, derive(Default))]
#[serde(rename_all = "camelCase")]
pub(in crate::app) struct ProgressPayload {
    /// 下载任务唯一标识符
    pub(in crate::app) id: String,
    /// 视频URL地址
    pub(in crate::app) url: Option<String>,
    /// 输出目录路径
    pub(in crate::app) output_dir: Option<String>,
    /// 视频标题
    pub(in crate::app) title: Option<String>,
    /// 缩略图URL
    pub(in crate::app) thumbnail: Option<String>,
    /// 视频分辨率
    pub(in crate::app) resolution: Option<String>,
    /// 容器格式
    pub(in crate::app) container: Option<String>,
    /// 音频质量标识
    pub(in crate::app) audio_quality: Option<String>,
    /// 视频编码格式
    pub(in crate::app) codec: Option<String>,
    /// 音频编码格式
    pub(in crate::app) audio_codec: Option<String>,
    /// 视频时长（秒）
    pub(in crate::app) duration: Option<u64>,
    /// 文件总大小（字节）
    pub(in crate::app) total_bytes: Option<u64>,
    /// 当前已下载字节数（字节）
    #[serde(default)]
    pub(in crate::app) downloaded_bytes: Option<u64>,
    /// 下载进度百分比（0.0 ~ 1.0）
    #[serde(default)]
    pub(in crate::app) video_total_bytes: Option<u64>,
    pub(in crate::app) progress: Option<f64>,
    /// 当前下载速度
    pub(in crate::app) speed: Option<String>,
    #[serde(default)]
    pub(in crate::app) max_speed: Option<String>,
    #[serde(default)]
    pub(in crate::app) average_speed: Option<String>,
    /// 预计剩余时间
    pub(in crate::app) eta: Option<String>,
    /// 状态消息
    pub(in crate::app) message: Option<String>,
    /// 当前任务状态
    pub(in crate::app) status: Option<String>,
    /// 已经过的下载时间（秒）
    pub(in crate::app) elapsed_seconds: Option<u64>,
    pub(in crate::app) download_elapsed_seconds: Option<u64>,
    pub(in crate::app) video_download_elapsed_seconds: Option<u64>,
    /// 任务完成时间
    pub(in crate::app) finished_at: Option<String>,
}
