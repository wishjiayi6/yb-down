use super::bili_collection::extract_bilibili_space_locator;
use super::bili_types::BiliFavoriteLocator;
use crate::app::models::CollectionProbeResult;

fn extract_host_lower(url: &str) -> Option<String> {
    let trimmed = url.trim();
    if trimmed.is_empty() {
        return None;
    }
    let candidate = if trimmed.contains("://") {
        trimmed.to_string()
    } else {
        format!("https://{trimmed}")
    };
    reqwest::Url::parse(&candidate)
        .ok()
        .and_then(|parsed| parsed.host_str().map(|host| host.to_ascii_lowercase()))
}

fn host_matches_domain(host: &str, domain: &str) -> bool {
    host == domain || host.ends_with(&format!(".{domain}"))
}

/// 判断给定 URL 是否为 YouTube 相关链接（含 youtube.com、youtu.be、music.youtube.com 等）。
pub(in crate::app) fn is_youtube_url(url: &str) -> bool {
    let Some(host) = extract_host_lower(url) else {
        return false;
    };
    host_matches_domain(&host, "youtube.com") || host_matches_domain(&host, "youtu.be")
}

/// 判断给定 URL 是否为 B 站链接（含 bilibili.com、b23.tv 短链）。
pub(in crate::app) fn is_bilibili_url(url: &str) -> bool {
    let Some(host) = extract_host_lower(url) else {
        return false;
    };
    host_matches_domain(&host, "bilibili.com") || host_matches_domain(&host, "b23.tv")
}

/// 判断给定 URL 是否为 B 站番剧/影视剧/课程播放页链接。
pub(in crate::app) fn is_bilibili_bangumi_url(url: &str) -> bool {
    let normalized = url.trim().to_ascii_lowercase();
    normalized.contains("/bangumi/play/ep")
        || normalized.contains("/bangumi/play/ss")
        || normalized.contains("/cheese/play/ep")
        || normalized.contains("/cheese/play/ss")
}

/// 判断给定 URL 是否为 B 站个人课题页链接。
pub(in crate::app) fn is_bilibili_pugv_space_url(url: &str) -> bool {
    let normalized = url.trim().to_ascii_lowercase();
    normalized.contains("space.bilibili.com/") && normalized.contains("/pugv")
}

/// 判断给定 URL 是否为 B 站个人追番/追剧页链接。
pub(in crate::app) fn is_bilibili_bangumi_space_url(url: &str) -> bool {
    let normalized = url.trim().to_ascii_lowercase();
    normalized.contains("space.bilibili.com/") && normalized.contains("/bangumi")
}

/// B 站来源统一允许走官方接口分支，具体按视频、番剧/影视剧、课程分别处理。
pub(in crate::app) fn should_use_bilibili_official_parser(url: &str) -> bool {
    is_bilibili_url(url)
}

/// 判断给定字符串是否可能是 YouTube 视频 ID（11 位字母数字或 -_ 组成）。
pub(in crate::app) fn is_probable_youtube_id(value: &str) -> bool {
    let trimmed = value.trim();
    trimmed.len() == 11
        && trimmed
            .chars()
            .all(|ch| ch.is_ascii_alphanumeric() || ch == '-' || ch == '_')
}

/// 判断给定字符串是否可能是 B 站 av 号（以 av 开头后接数字）。
pub(in crate::app) fn is_probable_bilibili_av_id(value: &str) -> bool {
    let trimmed = value.trim();
    if trimmed.len() < 3 {
        return false;
    }

    let lower = trimmed.to_ascii_lowercase();
    lower.starts_with("av") && lower[2..].chars().all(|ch| ch.is_ascii_digit())
}

/// 规范化 B 站 av 号格式：去除多余字符，统一为小写 av+数字 的标准形式。
pub(in crate::app) fn normalize_bilibili_av_id(value: &str) -> String {
    let trimmed = value.trim();
    let digits = trimmed
        .chars()
        .skip(2)
        .filter(|ch| ch.is_ascii_digit())
        .collect::<String>();
    format!("av{digits}")
}

/// 从 URL 查询串中提取指定参数值。
pub(in crate::app) fn extract_query_param<'a>(url: &'a str, key: &str) -> Option<&'a str> {
    let query_start = url.find('?')? + 1;
    let query = &url[query_start..];

    for segment in query.split(['&', '#']) {
        let mut parts = segment.splitn(2, '=');
        let current_key = parts.next()?.trim();
        let value = parts.next().unwrap_or_default().trim();
        if current_key.eq_ignore_ascii_case(key) && !value.is_empty() {
            return Some(value);
        }
    }

    None
}

/// 基于链接参数快速判断 YouTube 链接是否可能是播放列表。
pub(in crate::app) fn probe_youtube_collection_fast(url: &str) -> Option<CollectionProbeResult> {
    if !is_youtube_url(url) {
        return None;
    }

    let is_collection = youtube_url_has_list_param(url) || is_likely_youtube_channel_url(url);
    Some(CollectionProbeResult {
        is_collection,
        title: None,
        entry_count: None,
    })
}

/// 检查 YouTube 链接里是否包含非空的 `list` 参数。
pub(in crate::app) fn youtube_url_has_list_param(url: &str) -> bool {
    let trimmed = url.trim();
    let query_start = match trimmed.find('?') {
        Some(index) => index + 1,
        None => return false,
    };

    let query = &trimmed[query_start..];
    for segment in query.split(['&', '#']) {
        let part = segment.trim();
        if part.is_empty() {
            continue;
        }

        let mut pieces = part.splitn(2, '=');
        let key = pieces.next().unwrap_or_default().trim();
        let value = pieces.next().unwrap_or_default().trim();
        if key.eq_ignore_ascii_case("list") && !value.is_empty() {
            return true;
        }
    }

    false
}

/// 为合集探测生成一组候选链接，兼容原始链接和归一化后的链接形式。
pub(in crate::app) fn candidate_collection_probe_urls(url: &str) -> Vec<String> {
    let mut candidates = Vec::new();
    let trimmed = url.trim();
    if trimmed.is_empty() {
        return candidates;
    }

    candidates.push(trimmed.to_string());

    if let Some(normalized) = normalize_bilibili_collection_url(trimmed) {
        if !candidates.iter().any(|value| value == &normalized) {
            candidates.push(normalized);
        }
    }

    if let Some(normalized) = normalize_youtube_collection_url(trimmed) {
        if !candidates.iter().any(|value| value == &normalized) {
            candidates.push(normalized);
        }
    }

    candidates
}

/// 确定合集探测的最终源链接：优先使用归一化后的链接，回退到原始链接。
pub(in crate::app) fn resolve_collection_source_url(url: &str) -> String {
    candidate_collection_probe_urls(url)
        .into_iter()
        .last()
        .unwrap_or_else(|| url.trim().to_string())
}

/// 规范化 B 站合集链接：将收藏夹链接转为 /list/ml 格式，将视频链接提取为纯 BV/av 号形式。
pub(in crate::app) fn normalize_bilibili_collection_url(url: &str) -> Option<String> {
    if !is_bilibili_url(url) {
        return None;
    }

    let trimmed = url.trim();
    if let Some(locator) = extract_bilibili_favorite_locator(trimmed) {
        return match locator {
            BiliFavoriteLocator::Single { media_id } => {
                Some(format!("https://www.bilibili.com/list/ml{media_id}"))
            }
            BiliFavoriteLocator::AllFolders { .. }
            | BiliFavoriteLocator::FollowedCollection { .. } => None,
        };
    }
    if let Some(index) = trimmed.find("/video/") {
        let suffix = &trimmed[index + "/video/".len()..];
        let id = suffix
            .split(['?', '#', '/', '&'])
            .next()
            .map(str::trim)
            .filter(|value| !value.is_empty())?;

        if id.starts_with("BV") || id.starts_with("bv") {
            return Some(format!("https://www.bilibili.com/video/{id}"));
        }
        if is_probable_bilibili_av_id(id) {
            return Some(format!(
                "https://www.bilibili.com/video/{}",
                normalize_bilibili_av_id(id)
            ));
        }
    }

    None
}

/// 判断是否为 YouTube 频道、用户页或 Handle 页等可枚举为视频列表的入口链接。
pub(in crate::app) fn is_likely_youtube_channel_url(url: &str) -> bool {
    let parsed = match reqwest::Url::parse(url.trim()) {
        Ok(value) => value,
        Err(_) => return false,
    };

    let host = parsed.host_str().unwrap_or_default().to_ascii_lowercase();
    if !host.contains("youtube.com") {
        return false;
    }

    let segments = parsed
        .path_segments()
        .map(|items| {
            items
                .filter(|segment| !segment.trim().is_empty())
                .map(|segment| segment.trim().to_ascii_lowercase())
                .collect::<Vec<_>>()
        })
        .unwrap_or_default();

    let Some(first) = segments.first().map(String::as_str) else {
        return false;
    };

    if first.starts_with('@') {
        return true;
    }

    if matches!(first, "channel" | "c" | "user") {
        return segments.get(1).is_some();
    }

    false
}

/// 规范化 YouTube 合集入口：将频道首页、Handle 页等统一指向 `/videos` 列表页面。
pub(in crate::app) fn normalize_youtube_collection_url(url: &str) -> Option<String> {
    if !is_youtube_url(url) {
        return None;
    }

    let parsed = reqwest::Url::parse(url.trim()).ok()?;
    let host = parsed.host_str()?.to_ascii_lowercase();
    if !host.contains("youtube.com") {
        return None;
    }

    let segments = parsed
        .path_segments()
        .map(|items| {
            items
                .filter(|segment| !segment.trim().is_empty())
                .map(|segment| segment.trim().to_string())
                .collect::<Vec<_>>()
        })
        .unwrap_or_default();

    let first = segments.first()?.trim();
    let normalized_path = if first.starts_with('@') {
        format!("/{}/videos", first)
    } else {
        let first_lower = first.to_ascii_lowercase();
        if matches!(first_lower.as_str(), "channel" | "c" | "user") {
            let identifier = segments.get(1)?.trim();
            if identifier.is_empty() {
                return None;
            }
            format!("/{}/{}/videos", first_lower, identifier)
        } else {
            return None;
        }
    };

    let mut normalized = parsed;
    normalized.set_query(None);
    normalized.set_fragment(None);
    normalized.set_path(&normalized_path);
    Some(normalized.to_string())
}

/// 规范化 YouTube 频道关于页入口：将频道首页、Handle 页等统一指向 `/about` 页面。
pub(in crate::app) fn normalize_youtube_about_url(url: &str) -> Option<String> {
    if !is_youtube_url(url) {
        return None;
    }

    let parsed = reqwest::Url::parse(url.trim()).ok()?;
    let host = parsed.host_str()?.to_ascii_lowercase();
    if !host.contains("youtube.com") {
        return None;
    }

    let segments = parsed
        .path_segments()
        .map(|items| {
            items
                .filter(|segment| !segment.trim().is_empty())
                .map(|segment| segment.trim().to_string())
                .collect::<Vec<_>>()
        })
        .unwrap_or_default();

    let first = segments.first()?.trim();
    let normalized_path = if first.starts_with('@') {
        format!("/{}/about", first)
    } else {
        let first_lower = first.to_ascii_lowercase();
        if matches!(first_lower.as_str(), "channel" | "c" | "user") {
            let identifier = segments.get(1)?.trim();
            if identifier.is_empty() {
                return None;
            }
            format!("/{}/{}/about", first_lower, identifier)
        } else {
            return None;
        }
    };

    let mut normalized = parsed;
    normalized.set_query(None);
    normalized.set_fragment(None);
    normalized.set_path(&normalized_path);
    Some(normalized.to_string())
}

/// 规范化 YouTube 频道播放列表入口：将频道首页、Handle 页等统一指向 `/playlists` 页面。
pub(in crate::app) fn normalize_youtube_playlists_url(url: &str) -> Option<String> {
    if !is_youtube_url(url) {
        return None;
    }

    let parsed = reqwest::Url::parse(url.trim()).ok()?;
    let host = parsed.host_str()?.to_ascii_lowercase();
    if !host.contains("youtube.com") {
        return None;
    }

    let segments = parsed
        .path_segments()
        .map(|items| {
            items
                .filter(|segment| !segment.trim().is_empty())
                .map(|segment| segment.trim().to_string())
                .collect::<Vec<_>>()
        })
        .unwrap_or_default();

    let first = segments.first()?.trim();
    let normalized_path = if first.starts_with('@') {
        format!("/{}/playlists", first)
    } else {
        let first_lower = first.to_ascii_lowercase();
        if matches!(first_lower.as_str(), "channel" | "c" | "user") {
            let identifier = segments.get(1)?.trim();
            if identifier.is_empty() {
                return None;
            }
            format!("/{}/{}/playlists", first_lower, identifier)
        } else {
            return None;
        }
    };

    let mut normalized = parsed;
    normalized.set_query(None);
    normalized.set_fragment(None);
    normalized.set_path(&normalized_path);
    Some(normalized.to_string())
}

/// 规范化 YouTube 频道 Shorts 入口：将频道首页、Handle 页等统一指向 `/shorts` 页面。
pub(in crate::app) fn normalize_youtube_shorts_url(url: &str) -> Option<String> {
    if !is_youtube_url(url) {
        return None;
    }

    let parsed = reqwest::Url::parse(url.trim()).ok()?;
    let host = parsed.host_str()?.to_ascii_lowercase();
    if !host.contains("youtube.com") {
        return None;
    }

    let segments = parsed
        .path_segments()
        .map(|items| {
            items
                .filter(|segment| !segment.trim().is_empty())
                .map(|segment| segment.trim().to_string())
                .collect::<Vec<_>>()
        })
        .unwrap_or_default();

    let first = segments.first()?.trim();
    let normalized_path = if first.starts_with('@') {
        format!("/{}/shorts", first)
    } else {
        let first_lower = first.to_ascii_lowercase();
        if matches!(first_lower.as_str(), "channel" | "c" | "user") {
            let identifier = segments.get(1)?.trim();
            if identifier.is_empty() {
                return None;
            }
            format!("/{}/{}/shorts", first_lower, identifier)
        } else {
            return None;
        }
    };

    let mut normalized = parsed;
    normalized.set_query(None);
    normalized.set_fragment(None);
    normalized.set_path(&normalized_path);
    Some(normalized.to_string())
}

/// 从 B 站收藏夹链接中提取 media_id（从查询参数 fid/media_id 或路径中的 ml 前缀获取）。
pub(super) fn extract_bilibili_favorite_locator(url: &str) -> Option<BiliFavoriteLocator> {
    if !is_bilibili_url(url) {
        return None;
    }

    let trimmed = url.trim();
    let favorite_type = extract_query_param(trimmed, "ftype")
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(str::to_ascii_lowercase);
    if favorite_type.as_deref() == Some("collect") {
        let up_mid = extract_bilibili_space_locator(trimmed).map(|locator| locator.mid);
        let folder_id = extract_query_param(trimmed, "fid")
            .or_else(|| extract_query_param(trimmed, "media_id"))
            .and_then(|value| value.trim().parse::<u64>().ok())?;
        let content_type = extract_query_param(trimmed, "ctype")
            .and_then(|value| value.trim().parse::<u64>().ok());
        return Some(BiliFavoriteLocator::FollowedCollection {
            up_mid,
            folder_id,
            content_type,
        });
    }

    let media_id = extract_query_param(trimmed, "media_id")
        .or_else(|| extract_query_param(trimmed, "fid"))
        .and_then(|value| value.trim().parse::<u64>().ok())
        .or_else(|| extract_bilibili_media_id_from_text(trimmed));
    if let Some(media_id) = media_id {
        return Some(BiliFavoriteLocator::Single { media_id });
    }

    if is_bilibili_space_favlist_url(trimmed) {
        return extract_bilibili_space_locator(trimmed).map(|locator| {
            BiliFavoriteLocator::AllFolders {
                up_mid: locator.mid,
            }
        });
    }

    None
}

/// 从文本中扫描 ml 前缀后接数字的模式，提取收藏夹的 media_id。
fn extract_bilibili_media_id_from_text(text: &str) -> Option<u64> {
    let lower = text.trim().to_ascii_lowercase();
    if !lower.contains("/list/ml") && !lower.contains("/medialist/play/ml") {
        return None;
    }
    let bytes = lower.as_bytes();
    let mut index = 0usize;

    while index + 3 <= bytes.len() {
        if bytes[index] == b'/' && bytes[index + 1] == b'm' && bytes[index + 2] == b'l' {
            let start = index + 3;
            let mut end = start;
            while end < bytes.len() && bytes[end].is_ascii_digit() {
                end += 1;
            }
            if end > start {
                return lower[start..end].parse::<u64>().ok();
            }
        }
        index += 1;
    }

    None
}

fn is_bilibili_space_favlist_url(url: &str) -> bool {
    let parsed = match reqwest::Url::parse(url.trim()) {
        Ok(value) => value,
        Err(_) => return false,
    };

    let host = parsed.host_str().unwrap_or_default().to_ascii_lowercase();
    if !host.starts_with("space.bilibili.com") {
        return false;
    }

    parsed
        .path_segments()
        .map(|segments| {
            segments
                .filter(|segment| !segment.trim().is_empty())
                .any(|segment| segment.trim().eq_ignore_ascii_case("favlist"))
        })
        .unwrap_or(false)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    /// 探测YouTube合集fastdetects频道links。
    fn probe_youtube_collection_fast_detects_channel_links() {
        assert!(
            probe_youtube_collection_fast("https://www.youtube.com/@OpenAI")
                .expect("channel url should be recognized")
                .is_collection
        );
        assert!(
            probe_youtube_collection_fast("https://www.youtube.com/channel/UC123456")
                .expect("channel url should be recognized")
                .is_collection
        );
        assert!(
            !probe_youtube_collection_fast("https://www.youtube.com/watch?v=demo1234567")
                .expect("watch url should be recognized")
                .is_collection
        );
    }

    #[test]
    /// 规范化对应输入、路径或结果。
    fn normalize_youtube_collection_url_maps_channel_variants_to_videos_tab() {
        assert_eq!(
            normalize_youtube_collection_url("https://www.youtube.com/@OpenAI"),
            Some("https://www.youtube.com/@OpenAI/videos".to_string())
        );
        assert_eq!(
            normalize_youtube_collection_url("https://www.youtube.com/channel/UC123456/featured"),
            Some("https://www.youtube.com/channel/UC123456/videos".to_string())
        );
        assert_eq!(
            normalize_youtube_collection_url("https://www.youtube.com/user/Google?view=0"),
            Some("https://www.youtube.com/user/Google/videos".to_string())
        );
        assert_eq!(
            normalize_youtube_collection_url("https://www.youtube.com/watch?v=demo1234567"),
            None
        );
    }

    #[test]
    fn url_classifiers_and_param_extractors_handle_bili_and_youtube_variants() {
        assert!(is_youtube_url("https://www.youtube.com/watch?v=dQw4w9WgXcQ"));
        assert!(is_youtube_url("https://youtu.be/dQw4w9WgXcQ"));
        assert!(!is_youtube_url("https://www.bilibili.com/video/BV1xx411c7mD"));

        assert!(is_bilibili_url("https://www.bilibili.com/video/BV1xx411c7mD"));
        assert!(is_bilibili_url("https://b23.tv/abc123"));
        assert!(is_bilibili_bangumi_url("https://www.bilibili.com/bangumi/play/ep12345"));
        assert!(is_bilibili_pugv_space_url("https://space.bilibili.com/123/pugv"));
        assert!(is_bilibili_bangumi_space_url("https://space.bilibili.com/123/bangumi"));

        assert!(is_probable_youtube_id("dQw4w9WgXcQ"));
        assert!(!is_probable_youtube_id("short"));
        assert!(is_probable_bilibili_av_id("av170001"));
        assert_eq!(normalize_bilibili_av_id("AV170001"), "av170001");

        assert_eq!(
            extract_query_param("https://www.youtube.com/watch?v=abc&list=PL123", "list").as_deref(),
            Some("PL123")
        );
        assert!(youtube_url_has_list_param("https://www.youtube.com/watch?v=abc&list=PL123"));
        assert!(!youtube_url_has_list_param("https://www.youtube.com/watch?v=abc"));

        let fav = extract_bilibili_favorite_locator("https://space.bilibili.com/42/favlist?fid=987654");
        assert!(fav.is_some());

        assert!(!is_youtube_url("https://evil.com/youtube.com"));
        assert!(!is_youtube_url("https://evil.com/?next=https://www.youtube.com"));
        assert!(!is_bilibili_url("https://evil.com/bilibili.com"));
        assert!(!is_bilibili_url("https://notbilibili.com/video/BV1xx411c7mD"));
    }
}
