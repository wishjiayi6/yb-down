use std::collections::HashMap;

use serde::Deserialize;

use super::bili_bangumi_space::BiliBangumiSpaceSeed;
use crate::app::models::{
    deserialize_optional_string, deserialize_optional_u64, SubtitleTrack, VideoInfo,
};

#[derive(Clone)]
/// 表示一条带过期时间的 YouTube 合集信息缓存。
pub(in crate::app) struct YoutubeCollectionInfoCacheEntry {
    pub(in crate::app) info: VideoInfo,
    pub(in crate::app) expires_at: u64,
}

#[derive(Debug, Clone)]
pub(in crate::app) struct BiliBangumiSpaceSeedCacheEntry {
    pub(in crate::app) seeds: Vec<BiliBangumiSpaceSeed>,
    pub(in crate::app) expires_at: u64,
}

#[derive(Debug, Clone, Default)]
/// 保存从 YouTube 频道页面 HTML 中兜底提取的频道资料。
pub(in crate::app) struct YoutubeChannelHtmlFallback {
    pub(in crate::app) avatar: Option<String>,
    pub(in crate::app) channel_name: Option<String>,
    pub(in crate::app) region: Option<String>,
    pub(in crate::app) total_views: Option<u64>,
    pub(in crate::app) total_views_raw: Option<String>,
    pub(in crate::app) joined_at: Option<String>,
}

#[derive(Debug, Clone, Copy)]
/// 标识当前 B 站合集链接属于番剧还是课堂课程。
pub(in crate::app) enum BiliBangumiKind {
    Bangumi,
    Cheese,
}

#[derive(Debug, Clone)]
/// 表示从 B 站番剧或课程链接中解析出的定位信息。
pub(in crate::app) struct BiliBangumiLocator {
    pub(in crate::app) kind: BiliBangumiKind,
    pub(in crate::app) ep_id: Option<u64>,
    pub(in crate::app) season_id: Option<u64>,
}

#[derive(Debug, Clone)]
/// 表示 B 站番剧或课程中的单个剧集条目。
pub(in crate::app) struct BiliBangumiEpisode {
    pub(in crate::app) ep_id: u64,
    pub(in crate::app) aid: Option<u64>,
    pub(in crate::app) bvid: Option<String>,
    pub(in crate::app) cid: Option<u64>,
    pub(in crate::app) title: Option<String>,
    pub(in crate::app) section_title: Option<String>,
    pub(in crate::app) cover: Option<String>,
    pub(in crate::app) duration: Option<u64>,
    pub(in crate::app) pub_time: Option<u64>,
    pub(in crate::app) access_status_label: Option<String>,
}

#[derive(Debug, Clone)]
/// 汇总 B 站番剧或课程季级别的预览元数据。
pub(in crate::app) struct BiliBangumiSeasonData {
    pub(in crate::app) kind: BiliBangumiKind,
    pub(in crate::app) season_id: Option<u64>,
    pub(in crate::app) title: Option<String>,
    pub(in crate::app) series_title: Option<String>,
    pub(in crate::app) category: Option<String>,
    pub(in crate::app) cover: Option<String>,
    pub(in crate::app) view_count: Option<u64>,
    pub(in crate::app) uploader: Option<String>,
    pub(in crate::app) uploader_uid: Option<String>,
    pub(in crate::app) published_at: Option<u64>,
    pub(in crate::app) current_ep_id: Option<u64>,
    pub(in crate::app) episodes: Vec<BiliBangumiEpisode>,
}

#[derive(Debug, Deserialize)]
/// 表示 B 站通用接口响应包裹结构。
pub(in crate::app) struct BiliApiEnvelope<T> {
    #[serde(rename = "code")]
    pub(in crate::app) _code: i64,
    pub(in crate::app) data: Option<T>,
}

/// 表示 B 站视频详情接口返回的核心视频信息。
#[derive(Debug, Deserialize)]
pub(in crate::app) struct BiliViewData {
    pub(in crate::app) bvid: Option<String>,
    #[serde(default, deserialize_with = "deserialize_optional_u64")]
    pub(in crate::app) aid: Option<u64>,
    pub(in crate::app) title: Option<String>,
    #[serde(
        default,
        alias = "typename",
        alias = "tname_v2",
        deserialize_with = "deserialize_optional_string"
    )]
    pub(in crate::app) tname: Option<String>,
    pub(in crate::app) pic: Option<String>,
    pub(in crate::app) owner: Option<BiliViewOwner>,
    #[serde(default, deserialize_with = "deserialize_optional_u64")]
    pub(in crate::app) pubdate: Option<u64>,
    pub(in crate::app) stat: Option<BiliViewStat>,
    #[serde(default, deserialize_with = "deserialize_optional_u64")]
    pub(in crate::app) duration: Option<u64>,
    #[serde(default, deserialize_with = "deserialize_optional_u64")]
    pub(in crate::app) videos: Option<u64>,
    pub(in crate::app) pages: Option<Vec<BiliViewPage>>,
    pub(in crate::app) ugc_season: Option<BiliUgcSeason>,
    #[serde(default)]
    pub(in crate::app) access_status_label: Option<String>,
}

#[derive(Debug, Deserialize)]
/// 表示 B 站视频统计信息中的播放量字段。
pub(in crate::app) struct BiliViewStat {
    #[serde(default, deserialize_with = "deserialize_optional_u64")]
    pub(in crate::app) view: Option<u64>,
}

#[derive(Debug, Deserialize)]
/// 表示 B 站视频作者信息。
pub(in crate::app) struct BiliViewOwner {
    #[serde(default, deserialize_with = "deserialize_optional_string")]
    pub(in crate::app) name: Option<String>,
    #[serde(default, deserialize_with = "deserialize_optional_u64")]
    pub(in crate::app) mid: Option<u64>,
}

/// 表示 B 站分 P 视频中的单个分 P 信息。
#[derive(Debug, Deserialize, Clone)]
pub(in crate::app) struct BiliViewPage {
    #[serde(default, deserialize_with = "deserialize_optional_u64")]
    pub(in crate::app) page: Option<u64>,
    #[serde(default, deserialize_with = "deserialize_optional_u64")]
    pub(in crate::app) cid: Option<u64>,
    #[serde(default, deserialize_with = "deserialize_optional_u64")]
    pub(in crate::app) duration: Option<u64>,
    pub(in crate::app) part: Option<String>,
}

/// 表示 B 站 UGC 合集信息。
#[derive(Debug, Deserialize, Clone)]
pub(in crate::app) struct BiliUgcSeason {
    #[serde(
        default,
        alias = "season_id",
        deserialize_with = "deserialize_optional_u64"
    )]
    pub(in crate::app) id: Option<u64>,
    pub(in crate::app) title: Option<String>,
    pub(in crate::app) sections: Option<Vec<BiliUgcSeasonSection>>,
}

/// 表示 B 站 UGC 合集中的分组区块。
#[derive(Debug, Deserialize, Clone)]
pub(in crate::app) struct BiliUgcSeasonSection {
    pub(in crate::app) episodes: Option<Vec<BiliUgcSeasonEpisode>>,
}

/// 表示 B 站 UGC 合集中的单个视频条目。
#[derive(Debug, Deserialize, Clone)]
pub(in crate::app) struct BiliUgcSeasonEpisode {
    pub(in crate::app) bvid: Option<String>,
    #[serde(default, deserialize_with = "deserialize_optional_u64")]
    pub(in crate::app) aid: Option<u64>,
    #[serde(rename = "cid", default, deserialize_with = "deserialize_optional_u64")]
    pub(in crate::app) cid: Option<u64>,
    pub(in crate::app) title: Option<String>,
    pub(in crate::app) arc: Option<BiliUgcSeasonEpisodeArc>,
    #[serde(default)]
    pub(in crate::app) access_status_label: Option<String>,
}

/// 表示 B 站 UGC 合集条目中的补充视频信息。
#[derive(Debug, Deserialize, Clone)]
pub(in crate::app) struct BiliUgcSeasonEpisodeArc {
    pub(in crate::app) title: Option<String>,
    pub(in crate::app) pic: Option<String>,
    #[serde(default, deserialize_with = "deserialize_optional_u64")]
    pub(in crate::app) duration: Option<u64>,
    #[serde(default)]
    pub(in crate::app) is_charging_arc: Option<serde_json::Value>,
    #[serde(default)]
    pub(in crate::app) is_upower_exclusive: Option<serde_json::Value>,
    #[serde(default, deserialize_with = "deserialize_optional_u64")]
    pub(in crate::app) elec_arc_type: Option<u64>,
}

/// 表示从普通 B 站视频链接中提取出的定位信息。
#[derive(Debug, Clone)]
pub(in crate::app) struct BiliVideoLocator {
    pub(in crate::app) bvid: Option<String>,
    pub(in crate::app) aid: Option<u64>,
    pub(in crate::app) page: Option<usize>,
}

/// 表示 B 站空间视频列表的 UP 主定位信息。
#[derive(Debug, Clone)]
pub(in crate::app) struct BiliSpaceLocator {
    pub(in crate::app) mid: u64,
}

/// 表示 B 站收藏夹入口的定位方式。
#[derive(Debug, Clone)]
pub(in crate::app) enum BiliFavoriteLocator {
    Single {
        media_id: u64,
    },
    AllFolders {
        up_mid: u64,
    },
    FollowedCollection {
        up_mid: Option<u64>,
        folder_id: u64,
        content_type: Option<u64>,
    },
}

/// 表示 B 站空间视频搜索接口的主体数据。
#[derive(Debug, Deserialize, Clone)]
pub(in crate::app) struct BiliSpaceArcSearchData {
    pub(in crate::app) list: Option<BiliSpaceArcSearchList>,
    pub(in crate::app) page: Option<BiliSpaceArcSearchPage>,
}

/// 表示 B 站空间视频搜索结果列表。
#[derive(Debug, Deserialize, Clone)]
pub(in crate::app) struct BiliSpaceArcSearchList {
    pub(in crate::app) vlist: Option<Vec<BiliSpaceVideoItem>>,
}

/// 表示 B 站空间视频搜索结果的分页信息。
#[derive(Debug, Deserialize, Clone)]
pub(in crate::app) struct BiliSpaceArcSearchPage {
    #[serde(default, deserialize_with = "deserialize_optional_u64")]
    pub(in crate::app) count: Option<u64>,
    #[serde(default, deserialize_with = "deserialize_optional_u64")]
    pub(in crate::app) ps: Option<u64>,
}

/// 表示 B 站空间视频列表中的单个视频摘要。
#[derive(Debug, Deserialize, Clone)]
pub(in crate::app) struct BiliSpaceVideoItem {
    pub(in crate::app) bvid: Option<String>,
    #[serde(default, deserialize_with = "deserialize_optional_u64")]
    pub(in crate::app) aid: Option<u64>,
    pub(in crate::app) title: Option<String>,
    pub(in crate::app) pic: Option<String>,
    pub(in crate::app) length: Option<String>,
    pub(in crate::app) author: Option<String>,
    #[serde(default)]
    pub(in crate::app) is_charging_arc: Option<serde_json::Value>,
    #[serde(default)]
    pub(in crate::app) is_upower_exclusive: Option<serde_json::Value>,
    #[serde(default, deserialize_with = "deserialize_optional_u64")]
    pub(in crate::app) elec_arc_type: Option<u64>,
    #[serde(default)]
    pub(in crate::app) badge: Option<String>,
}

/// 表示已缓存的 B 站 WBI mixin key 及其过期时间。
#[derive(Debug, Clone)]
pub(in crate::app) struct BiliWbiMixinKeyCacheEntry {
    pub(in crate::app) mixin_key: String,
    pub(in crate::app) expires_at: u64,
}

/// 表示单页收藏夹接口返回的收藏夹内容。
#[derive(Debug, Clone)]
pub(in crate::app) struct BiliFavoriteListData {
    pub(in crate::app) info: Option<BiliFavoriteInfo>,
    pub(in crate::app) medias: Vec<BiliFavoriteMedia>,
    pub(in crate::app) has_more: bool,
}

/// 表示收藏夹目录列表接口返回的数据。
#[derive(Debug, Clone)]
pub(in crate::app) struct BiliFavoriteFolderListData {
    pub(in crate::app) list: Vec<BiliFavoriteFolder>,
}

/// 表示“TA 追的收藏夹”列表接口返回的数据。
#[derive(Debug, Clone)]
pub(in crate::app) struct BiliCollectedFavoriteFolderListData {
    pub(in crate::app) list: Vec<BiliFavoriteFolder>,
    pub(in crate::app) has_more: bool,
}

/// 表示单个 B 站收藏夹目录摘要。
#[derive(Debug, Clone)]
pub(in crate::app) struct BiliFavoriteFolder {
    pub(in crate::app) id: Option<u64>,
    pub(in crate::app) title: Option<String>,
    pub(in crate::app) cover: Option<String>,
    pub(in crate::app) media_count: Option<u64>,
    pub(in crate::app) upper_name: Option<String>,
    pub(in crate::app) upper_mid: Option<u64>,
    pub(in crate::app) target_url: Option<String>,
}

/// 表示收藏夹本身的基础信息。
#[derive(Debug, Clone)]
pub(in crate::app) struct BiliFavoriteInfo {
    pub(in crate::app) id: Option<u64>,
    pub(in crate::app) fid: Option<u64>,
    pub(in crate::app) title: Option<String>,
    pub(in crate::app) mid: Option<u64>,
    pub(in crate::app) folder_type: Option<u64>,
    pub(in crate::app) target_url: Option<String>,
    pub(in crate::app) cover: Option<String>,
    pub(in crate::app) media_count: Option<u64>,
    pub(in crate::app) upper_name: Option<String>,
    pub(in crate::app) upper_mid: Option<u64>,
}

/// 表示收藏夹中的单个媒体条目。
#[derive(Debug, Clone)]
pub(in crate::app) struct BiliFavoriteMedia {
    pub(in crate::app) id: Option<u64>,
    pub(in crate::app) media_type: Option<u64>,
    pub(in crate::app) title: Option<String>,
    pub(in crate::app) cover: Option<String>,
    pub(in crate::app) duration: Option<u64>,
    pub(in crate::app) bvid: Option<String>,
    pub(in crate::app) link: Option<String>,
    pub(in crate::app) access_status_label: Option<String>,
}

/// 表示用于生成 WBI 签名的导航接口数据。
#[derive(Debug, Deserialize)]
pub(in crate::app) struct BiliNavDataForWbi {
    pub(in crate::app) wbi_img: Option<BiliWbiImg>,
}

/// 表示导航接口中携带的 WBI 图片信息。
#[derive(Debug, Deserialize)]
pub(in crate::app) struct BiliWbiImg {
    pub(in crate::app) img_url: Option<String>,
    pub(in crate::app) sub_url: Option<String>,
}

/// 表示 B 站播放地址接口返回的数据。
#[derive(Debug, Default, Deserialize)]
pub(in crate::app) struct BiliPlayurlData {
    #[serde(default, deserialize_with = "deserialize_optional_u64")]
    pub(in crate::app) timelength: Option<u64>,
    pub(in crate::app) dash: Option<BiliDashData>,
    pub(in crate::app) subtitles: Option<HashMap<String, Vec<SubtitleTrack>>>,
    pub(in crate::app) automatic_captions: Option<HashMap<String, Vec<SubtitleTrack>>>,
}

/// 表示 B 站 DASH 音视频流集合。
#[derive(Debug, Deserialize)]
pub(in crate::app) struct BiliDashData {
    pub(in crate::app) video: Option<Vec<BiliDashStream>>,
    pub(in crate::app) audio: Option<Vec<BiliDashStream>>,
}

/// 表示单条 B 站 DASH 音频或视频流。
#[derive(Debug, Deserialize, Clone)]
pub(in crate::app) struct BiliDashStream {
    #[serde(alias = "base_url", alias = "baseUrl")]
    pub(in crate::app) base_url: Option<String>,
    #[serde(default, alias = "backup_url", alias = "backupUrl")]
    pub(in crate::app) backup_url: Option<Vec<String>>,
    pub(in crate::app) codecs: Option<String>,
    pub(in crate::app) mime_type: Option<String>,
    #[serde(default, deserialize_with = "deserialize_optional_u64")]
    pub(in crate::app) width: Option<u64>,
    #[serde(default, deserialize_with = "deserialize_optional_u64")]
    pub(in crate::app) height: Option<u64>,
    #[serde(default, deserialize_with = "deserialize_optional_u64")]
    pub(in crate::app) bandwidth: Option<u64>,
}

/// 表示 B 站字幕列表数据。
#[derive(Debug, Deserialize)]
pub(in crate::app) struct BiliSubtitleData {
    #[serde(alias = "subtitles", alias = "list")]
    pub(in crate::app) list: Option<Vec<BiliSubtitleItem>>,
}

/// 表示单条 B 站字幕或自动字幕信息。
#[derive(Debug, Deserialize)]
pub(in crate::app) struct BiliSubtitleItem {
    pub(in crate::app) lan: Option<String>,
    pub(in crate::app) lan_doc: Option<String>,
    pub(in crate::app) subtitle_url: Option<String>,
    #[serde(default, deserialize_with = "deserialize_optional_u64")]
    pub(in crate::app) ai_type: Option<u64>,
}

/// 表示一条可直接下载的 B 站音视频流。
#[derive(Debug, Clone)]
pub(in crate::app) struct BiliDirectStream {
    pub(in crate::app) url: String,
    pub(in crate::app) backup_urls: Vec<String>,
    pub(in crate::app) container: String,
    pub(in crate::app) codec: Option<String>,
    pub(in crate::app) resolution: Option<String>,
    pub(in crate::app) audio_quality: Option<String>,
    pub(in crate::app) total_bytes: Option<u64>,
}

/// 表示当前 B 站视频的直链下载方案。
#[derive(Debug, Clone)]
pub(in crate::app) struct BiliDirectDownloadPlan {
    pub(in crate::app) title: Option<String>,
    pub(in crate::app) thumbnail: Option<String>,
    pub(in crate::app) duration: Option<u64>,
    pub(in crate::app) total_bytes: Option<u64>,
    pub(in crate::app) output_container: String,
    pub(in crate::app) video_stream: Option<BiliDirectStream>,
    pub(in crate::app) audio_stream: Option<BiliDirectStream>,
    pub(in crate::app) cookie_header: Option<String>,
}
