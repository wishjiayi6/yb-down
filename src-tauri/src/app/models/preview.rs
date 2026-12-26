use std::collections::HashMap;

use serde::{Deserialize, Serialize};

use super::{
    deserialize_optional_f64, deserialize_optional_i64, deserialize_optional_string,
    deserialize_optional_u64, AudioTrack, HeroMetric,
};

/// 用于表示 `VideoInfo` 的数据结构。
///
/// 解析 yt-dlp 输出的原始视频信息，包含视频元数据（标题、分辨率、编码等）、
/// 可用格式列表、字幕信息以及播放列表条目等完整视频描述数据。
#[derive(Debug, Deserialize, Clone)]
pub(in crate::app) struct VideoInfo {
    /// 视频标题
    pub(in crate::app) title: Option<String>,
    /// 上传者名称（yt-dlp 字段：uploader）
    #[serde(default, deserialize_with = "deserialize_optional_string")]
    pub(in crate::app) uploader: Option<String>,
    /// 频道名称（yt-dlp 字段：channel）
    #[serde(default, deserialize_with = "deserialize_optional_string")]
    pub(in crate::app) channel: Option<String>,
    /// 上传者 ID（yt-dlp 字段：uploader_id）
    #[serde(
        rename = "uploader_id",
        default,
        deserialize_with = "deserialize_optional_string"
    )]
    pub(in crate::app) uploader_uid: Option<String>,
    /// 频道 ID（yt-dlp 字段：channel_id）
    #[serde(default, deserialize_with = "deserialize_optional_string")]
    pub(in crate::app) channel_id: Option<String>,
    /// 上传日期（yt-dlp 字段：upload_date，格式通常为 YYYYMMDD）
    #[serde(default, deserialize_with = "deserialize_optional_string")]
    pub(in crate::app) upload_date: Option<String>,
    /// 发布日期（yt-dlp 字段：release_date）
    #[serde(default, deserialize_with = "deserialize_optional_string")]
    pub(in crate::app) release_date: Option<String>,
    /// 视频分类（单值）
    #[serde(default)]
    pub(in crate::app) category: Option<String>,
    /// 视频分类列表（如 yt-dlp 返回的 categories）
    #[serde(default)]
    pub(in crate::app) categories: Option<Vec<String>>,
    /// 缩略图URL
    pub(in crate::app) thumbnail: Option<String>,
    /// 所有可用缩略图信息列表
    pub(in crate::app) thumbnails: Option<Vec<ThumbnailInfo>>,
    /// 视频分辨率描述（如 "1920x1080"）
    pub(in crate::app) resolution: Option<String>,
    /// 文件扩展名/容器格式（如 "mp4", "webm"）
    pub(in crate::app) ext: Option<String>,
    /// 视频编码格式（如 "h264", "vp9"），"none" 表示无视频
    pub(in crate::app) vcodec: Option<String>,
    /// 音频编码格式（如 "aac", "opus"），"none" 表示无音频
    pub(in crate::app) acodec: Option<String>,
    /// 音频平均码率（kbps）
    #[serde(default, deserialize_with = "deserialize_optional_u64")]
    pub(in crate::app) abr: Option<u64>,
    /// 音频采样率（Hz）
    #[serde(default, deserialize_with = "deserialize_optional_u64")]
    pub(in crate::app) asr: Option<u64>,
    /// 视频宽度（像素）
    #[serde(default, deserialize_with = "deserialize_optional_u64")]
    pub(in crate::app) width: Option<u64>,
    /// 视频高度（像素）
    #[serde(default, deserialize_with = "deserialize_optional_u64")]
    pub(in crate::app) height: Option<u64>,
    /// 视频时长（秒）
    #[serde(default, deserialize_with = "deserialize_optional_u64")]
    pub(in crate::app) duration: Option<u64>,
    /// 文件大小（字节）
    #[serde(default, deserialize_with = "deserialize_optional_u64")]
    pub(in crate::app) filesize: Option<u64>,
    /// 预估文件大小（字节）
    #[serde(default, deserialize_with = "deserialize_optional_u64")]
    pub(in crate::app) filesize_approx: Option<u64>,
    /// 视频播放次数
    #[serde(default, deserialize_with = "deserialize_optional_u64")]
    pub(in crate::app) view_count: Option<u64>,
    /// 频道订阅数/关注数（yt-dlp 字段：channel_follower_count）
    #[serde(default, deserialize_with = "deserialize_optional_u64")]
    pub(in crate::app) channel_follower_count: Option<u64>,
    /// 上传者关注数（兼容部分 extractor 返回 uploader_follower_count）
    #[serde(default, deserialize_with = "deserialize_optional_u64")]
    pub(in crate::app) uploader_follower_count: Option<u64>,
    /// 频道创建日期（部分 extractor 可能直接返回）
    #[serde(default, deserialize_with = "deserialize_optional_string")]
    pub(in crate::app) channel_creation_date: Option<String>,
    /// 最后修改日期，部分频道列表可作为创建日期的备选字段
    #[serde(default, deserialize_with = "deserialize_optional_string")]
    pub(in crate::app) modified_date: Option<String>,
    /// 播放列表中的视频总数
    #[serde(default, deserialize_with = "deserialize_optional_u64")]
    pub(in crate::app) playlist_count: Option<u64>,
    /// 视频可访问性标识（yt-dlp 字段：availability，如 `subscriber_only`）
    #[serde(default, deserialize_with = "deserialize_optional_string")]
    pub(in crate::app) availability: Option<String>,
    /// 已提取的播放列表条目数
    #[serde(default, deserialize_with = "deserialize_optional_u64")]
    pub(in crate::app) n_entries: Option<u64>,
    /// 手动上传的字幕，按语言代码分组
    pub(in crate::app) subtitles: Option<HashMap<String, Vec<SubtitleTrack>>>,
    /// 自动生成的字幕，按语言代码分组
    pub(in crate::app) automatic_captions: Option<HashMap<String, Vec<SubtitleTrack>>>,
    /// 视频所有可用格式信息列表
    pub(in crate::app) formats: Option<Vec<FormatInfo>>,
    /// 已请求下载的格式信息（由 yt-dlp -f 参数选定后的结果）
    pub(in crate::app) requested_downloads: Option<Vec<FormatInfo>>,
    /// 已请求合并的格式列表（视频+音频分离下载时）
    pub(in crate::app) requested_formats: Option<Vec<FormatInfo>>,
    /// 音轨元数据列表（yt-dlp `audio_tracks` 字段）
    #[serde(default)]
    pub(in crate::app) audio_tracks: Option<Vec<YtDlpAudioTrackInfo>>,
    /// 播放列表/合集中的视频条目列表
    pub(in crate::app) entries: Option<Vec<PlaylistEntry>>,
}

/// 用于表示 `VideoPreview` 的数据结构。
///
/// 前端视频预览展示用的结构体，包含视频基本信息以及各种可选配置项
/// （分辨率、容器格式、字幕、编码等），用于用户在下载前预览和选择参数。
#[derive(Debug, Serialize, Clone)]
#[serde(rename_all = "camelCase")]
pub(in crate::app) struct VideoPreview {
    /// 视频标题
    pub(in crate::app) title: Option<String>,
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
    /// 缩略图URL
    pub(in crate::app) thumbnail: Option<String>,
    /// 缩略图格式
    pub(in crate::app) thumbnail_format: Option<String>,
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
    /// 视频播放次数
    pub(in crate::app) view_count: Option<u64>,
    #[serde(default)]
    pub(in crate::app) hero_metrics: Option<Vec<HeroMetric>>,
    /// 可选分辨率列表
    pub(in crate::app) resolution_options: Vec<VideoOption>,
    /// 可选容器格式列表
    pub(in crate::app) container_options: Vec<VideoOption>,
    /// 可选缩略图格式列表
    pub(in crate::app) thumbnail_options: Vec<VideoOption>,
    /// 可选字幕列表
    pub(in crate::app) subtitle_options: Vec<SubtitleOption>,
    /// 可选音频质量列表
    pub(in crate::app) audio_quality_options: Vec<VideoOption>,
    /// 可选视频编码列表
    pub(in crate::app) codec_options: Vec<VideoOption>,
    /// 可选音频编码列表
    pub(in crate::app) audio_codec_options: Vec<VideoOption>,
    /// 可选音轨列表
    #[serde(default)]
    pub(in crate::app) audio_tracks: Vec<AudioTrack>,
    /// 访问状态标签（如 "充电专属"、"会员专享"、"付费"）
    #[serde(default)]
    pub(in crate::app) access_status_label: Option<String>,
    /// 是否为合集/播放列表
    pub(in crate::app) is_collection: bool,
    /// 合集中的视频总数
    pub(in crate::app) entry_count: Option<u64>,
    /// 合集中各视频的预览条目列表
    pub(in crate::app) entries: Vec<VideoPreviewEntry>,
}

/// 用于表示 `CollectionProbeResult` 的数据结构。
///
/// 合集/播放列表探测结果，用于判断给定URL是否指向一个合集，
/// 并返回合集标题和条目数量。
#[derive(Debug, Serialize, Deserialize, Clone)]
#[serde(rename_all = "camelCase")]
pub(in crate::app) struct CollectionProbeResult {
    /// URL是否指向合集/播放列表
    pub(in crate::app) is_collection: bool,
    /// 合集标题
    pub(in crate::app) title: Option<String>,
    /// 合集中的视频总数
    pub(in crate::app) entry_count: Option<u64>,
}

/// 用于表示 `FormatInfo` 的数据结构。
///
/// 表示视频的单一可用格式信息，由 yt-dlp 解析输出，
/// 包含格式ID、分辨率、编码、码率、文件大小等格式描述。
#[allow(dead_code)]
#[derive(Debug, Deserialize, Clone)]
pub(in crate::app) struct FormatInfo {
    /// 格式唯一标识符（yt-dlp 中的 format_id）
    pub(in crate::app) format_id: Option<String>,
    /// 分辨率描述（如 "1920x1080" 或 "audio only"）
    pub(in crate::app) resolution: Option<String>,
    /// 文件扩展名
    pub(in crate::app) ext: Option<String>,
    /// 视频编码格式
    pub(in crate::app) vcodec: Option<String>,
    /// 音频编码格式
    pub(in crate::app) acodec: Option<String>,
    /// 格式对应的直接下载URL
    pub(in crate::app) url: Option<String>,
    /// 下载协议（如 "https", "m3u8_native"）
    pub(in crate::app) protocol: Option<String>,
    /// 音轨语言代码
    #[serde(default, deserialize_with = "deserialize_optional_string")]
    pub(in crate::app) language: Option<String>,
    /// 格式备注（如 "English (US) original (default)"、"Chinese (Simplified) dubbed"）
    #[serde(default, deserialize_with = "deserialize_optional_string")]
    pub(in crate::app) format_note: Option<String>,
    /// yt-dlp 语言优先级（原声/默认音轨通常更高，如 10）
    #[serde(default, deserialize_with = "deserialize_optional_i64")]
    pub(in crate::app) language_preference: Option<i64>,
    /// HTTP 请求头（可能包含鉴权信息）
    pub(in crate::app) http_headers: Option<HashMap<String, String>>,
    /// 总码率（kbps，包含音视频）
    #[serde(default, deserialize_with = "deserialize_optional_f64")]
    pub(in crate::app) tbr: Option<f64>,
    /// 音频平均码率（kbps）
    #[serde(default, deserialize_with = "deserialize_optional_u64")]
    pub(in crate::app) abr: Option<u64>,
    /// 音频采样率（Hz）
    #[serde(default, deserialize_with = "deserialize_optional_u64")]
    pub(in crate::app) asr: Option<u64>,
    /// 视频宽度（像素）
    #[serde(default, deserialize_with = "deserialize_optional_u64")]
    pub(in crate::app) width: Option<u64>,
    /// 视频高度（像素）
    #[serde(default, deserialize_with = "deserialize_optional_u64")]
    pub(in crate::app) height: Option<u64>,
    /// 文件大小（字节）
    #[serde(default, deserialize_with = "deserialize_optional_u64")]
    pub(in crate::app) filesize: Option<u64>,
    /// 预估文件大小（字节）
    #[serde(default, deserialize_with = "deserialize_optional_u64")]
    pub(in crate::app) filesize_approx: Option<u64>,
}

/// 用于表示 `SubtitleTrack` 的数据结构。
///
/// 表示单条字幕轨道的信息，包含字幕格式和下载URL。
#[derive(Debug, Deserialize, Clone)]
pub(in crate::app) struct SubtitleTrack {
    /// 字幕文件格式（如 "srt", "vtt", "ass"）
    pub(in crate::app) ext: Option<String>,
    /// 字幕文件下载URL
    pub(in crate::app) url: Option<String>,
}

/// 用于表示 `ThumbnailInfo` 的数据结构。
///
/// 表示单张缩略图的信息，包含缩略图文件格式。
#[derive(Debug, Deserialize, Clone)]
pub(in crate::app) struct ThumbnailInfo {
    /// 缩略图文件格式（如 "jpg", "png", "webp"）
    pub(in crate::app) ext: Option<String>,
}

/// 用于表示 yt-dlp 返回的原始音轨元数据。
#[derive(Debug, Deserialize, Clone)]
#[serde(rename_all = "camelCase")]
pub(in crate::app) struct YtDlpAudioTrackInfo {
    #[serde(default, deserialize_with = "deserialize_optional_string")]
    pub(in crate::app) language: Option<String>,
    #[serde(default, deserialize_with = "deserialize_optional_string")]
    pub(in crate::app) name: Option<String>,
}

/// 用于表示 `VideoOption` 的数据结构。
///
/// 表示前端下拉选择框中的一个选项，包含显示标签、实际值以及可选的文件大小信息。
/// 用于分辨率、容器格式、编码等可选项的展示。
#[derive(Debug, Serialize, Clone)]
#[serde(rename_all = "camelCase")]
pub(in crate::app) struct VideoOption {
    /// 选项的显示文本
    pub(in crate::app) label: String,
    /// 选项的实际值（传给 yt-dlp 的参数值）
    pub(in crate::app) value: String,
    /// 选择该选项时的预估文件大小（字节）
    pub(in crate::app) total_bytes: Option<u64>,
}

/// 用于表示 `SubtitleOption` 的数据结构。
///
/// 表示字幕选项，包含显示标签和语言代码值。
#[derive(Debug, Serialize, Clone)]
#[serde(rename_all = "camelCase")]
pub(in crate::app) struct SubtitleOption {
    /// 字幕语言的显示文本（如 "中文（简体）"）
    pub(in crate::app) label: String,
    /// 字幕语言代码（如 "zh-Hans"）
    pub(in crate::app) value: String,
}

/// 用于表示 `GpuInfo` 的数据结构。
///
/// 表示 GPU 硬件信息，用于硬件加速编解码时检测和选择可用的 GPU 设备。
#[derive(Debug, Serialize, Clone)]
#[serde(rename_all = "camelCase")]
pub(in crate::app) struct GpuInfo {
    /// GPU 设备名称
    pub(in crate::app) name: String,
    /// 驱动程序版本
    pub(in crate::app) driver_version: Option<String>,
    /// 视频处理器名称
    pub(in crate::app) video_processor: Option<String>,
    /// 显存大小（字节）
    pub(in crate::app) adapter_ram: Option<u64>,
}

/// 用于表示 `VideoPreviewEntry` 的数据结构。
///
/// 合集/播放列表中单个视频的预览条目，包含标题、缩略图、时长、分辨率、大小和URL。
#[derive(Debug, Serialize, Clone)]
#[serde(rename_all = "camelCase")]
pub(in crate::app) struct VideoPreviewEntry {
    /// 视频标题
    pub(in crate::app) title: Option<String>,
    #[serde(default)]
    pub(in crate::app) collection_title: Option<String>,
    #[serde(default)]
    pub(in crate::app) collection_kind: Option<String>,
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
    #[serde(default)]
    pub(in crate::app) access_status_label: Option<String>,
    /// 缩略图URL
    pub(in crate::app) thumbnail: Option<String>,
    /// 视频时长（秒）
    pub(in crate::app) duration: Option<u64>,
    /// 视频分辨率
    pub(in crate::app) resolution: Option<String>,
    /// 文件大小（字节）
    pub(in crate::app) total_bytes: Option<u64>,
    /// 视频URL地址
    pub(in crate::app) url: String,
}

/// 用于表示 `PlaylistEntry` 的数据结构。
///
/// 解析 yt-dlp 输出的播放列表条目，包含视频ID、标题、缩略图、
/// 各种URL地址以及视频尺寸、时长、文件大小等元数据。
#[derive(Debug, Deserialize, Clone)]
pub(in crate::app) struct PlaylistEntry {
    /// 视频唯一标识符
    pub(in crate::app) id: Option<String>,
    /// 视频标题
    pub(in crate::app) title: Option<String>,
    /// 上传者名称（yt-dlp 字段：uploader）
    #[serde(default, deserialize_with = "deserialize_optional_string")]
    pub(in crate::app) uploader: Option<String>,
    /// 频道名称（yt-dlp 字段：channel）
    #[serde(default, deserialize_with = "deserialize_optional_string")]
    pub(in crate::app) channel: Option<String>,
    /// 上传者 ID（yt-dlp 字段：uploader_id）
    #[serde(
        rename = "uploader_id",
        default,
        deserialize_with = "deserialize_optional_string"
    )]
    pub(in crate::app) uploader_uid: Option<String>,
    /// 频道 ID（yt-dlp 字段：channel_id）
    #[serde(default, deserialize_with = "deserialize_optional_string")]
    pub(in crate::app) channel_id: Option<String>,
    /// 上传日期（yt-dlp 字段：upload_date，格式通常为 YYYYMMDD）
    #[serde(default, deserialize_with = "deserialize_optional_string")]
    pub(in crate::app) upload_date: Option<String>,
    /// 发布日期（yt-dlp 字段：release_date）
    #[serde(default, deserialize_with = "deserialize_optional_string")]
    pub(in crate::app) release_date: Option<String>,
    /// 视频分类（单值）
    #[serde(default)]
    pub(in crate::app) category: Option<String>,
    /// 视频分类列表（如 yt-dlp 返回的 categories）
    #[serde(default)]
    pub(in crate::app) categories: Option<Vec<String>>,
    /// 缩略图URL
    pub(in crate::app) thumbnail: Option<String>,
    /// 视频分辨率
    pub(in crate::app) resolution: Option<String>,
    /// 视频可访问性标识（yt-dlp 字段：availability，如 `subscriber_only`）
    #[serde(default, deserialize_with = "deserialize_optional_string")]
    pub(in crate::app) availability: Option<String>,
    /// 视频网页URL（B站/YouTube等网站上的页面地址）
    pub(in crate::app) webpage_url: Option<String>,
    /// 原始URL（播放列表中的原始链接）
    pub(in crate::app) original_url: Option<String>,
    /// 视频直接URL
    pub(in crate::app) url: Option<String>,
    /// 视频宽度（像素）
    #[serde(default, deserialize_with = "deserialize_optional_u64")]
    pub(in crate::app) width: Option<u64>,
    /// 视频高度（像素）
    #[serde(default, deserialize_with = "deserialize_optional_u64")]
    pub(in crate::app) height: Option<u64>,
    /// 视频时长（秒）
    #[serde(default, deserialize_with = "deserialize_optional_u64")]
    pub(in crate::app) duration: Option<u64>,
    /// 文件大小（字节）
    #[serde(default, deserialize_with = "deserialize_optional_u64")]
    pub(in crate::app) filesize: Option<u64>,
    /// 预估文件大小（字节）
    #[serde(default, deserialize_with = "deserialize_optional_u64")]
    pub(in crate::app) filesize_approx: Option<u64>,
    /// 所属播放列表标题（yt-dlp 字段：playlist_title）
    #[serde(default, deserialize_with = "deserialize_optional_string")]
    pub(in crate::app) playlist_title: Option<String>,
}

/// 用于表示 `SelectedEntry` 的数据结构。
#[derive(Debug, Serialize, Deserialize, Clone)]
#[serde(rename_all = "camelCase")]
pub(in crate::app) struct SelectedEntry {
    pub(in crate::app) title: Option<String>,
    #[serde(default)]
    pub(in crate::app) favorite_folder_title: Option<String>,
    #[serde(default)]
    pub(in crate::app) collection_title: Option<String>,
    #[serde(default)]
    pub(in crate::app) collection_id: Option<String>,
    #[serde(default)]
    pub(in crate::app) collection_kind: Option<String>,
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
    #[serde(default)]
    pub(in crate::app) access_status_label: Option<String>,
    pub(in crate::app) thumbnail: Option<String>,
    pub(in crate::app) duration: Option<u64>,
    pub(in crate::app) resolution: Option<String>,
    pub(in crate::app) container: Option<String>,
    pub(in crate::app) audio_quality: Option<String>,
    pub(in crate::app) codec: Option<String>,
    pub(in crate::app) audio_codec: Option<String>,
    pub(in crate::app) total_bytes: Option<u64>,
    pub(in crate::app) url: String,
}
