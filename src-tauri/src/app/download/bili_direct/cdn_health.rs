use std::collections::{HashMap, HashSet};
use std::sync::Mutex;

use tauri::AppHandle;

use super::format_bili_direct_request_error;
use crate::app::download::append_bili_merge_debug_log;
use crate::app::models::DownloadTask;
use crate::app::preview::normalize_bili_cdn_host;
use crate::app::runtime::now_seconds;
use crate::app::state::DownloadStore;
use crate::app::BILI_USER_AGENT;

/// B 站 CDN 坏节点连续失败阈值与冷却时长（连续 2 次失败后在 3 分钟内自动排到候选末尾）。
pub(super) const BILI_CDN_FAILURE_THRESHOLD: u32 = 2;
pub(super) const BILI_CDN_BAD_HOST_COOLDOWN_SECONDS: u64 = 3 * 60;
/// CDN 慢速节点自动切换：预热时长（秒）、单任务基准低速阈值（400 KiB/s）及持续判定时长（秒）。
pub(super) const BILI_CDN_SLOW_WARMUP_SECONDS: f64 = 5.0;
pub(super) const BILI_CDN_SLOW_THRESHOLD_BYTES_PER_SEC: u64 = 400 * 1024;
pub(super) const BILI_CDN_SLOW_SUSTAINED_SECONDS: f64 = 4.0;

/// 根据当前活跃网络下载任务数动态计算单任务慢速切换阈值，避免低宽带多并发时误判健康节点，
/// 同时排除已进入本地合并阶段的任务。
pub(super) async fn resolve_bili_cdn_slow_threshold_bytes_per_sec(store: &DownloadStore) -> u64 {
    let active_downloads = store
        .tasks
        .active_network_transfer_jobs
        .lock()
        .await
        .len()
        .max(1);
    match active_downloads {
        1 => BILI_CDN_SLOW_THRESHOLD_BYTES_PER_SEC,
        2 => 300 * 1024,
        3..=4 => 200 * 1024,
        _ => 150 * 1024,
    }
}

#[derive(Default, Clone, Copy)]
pub(super) struct BiliCdnHostHealthState {
    pub(super) consecutive_failures: u32,
    pub(super) cooldown_until: u64,
}

pub(super) static BILI_CDN_BAD_HOSTS: std::sync::OnceLock<Mutex<HashMap<String, BiliCdnHostHealthState>>> =
    std::sync::OnceLock::new();

pub(super) fn bili_cdn_bad_hosts() -> &'static Mutex<HashMap<String, BiliCdnHostHealthState>> {
    BILI_CDN_BAD_HOSTS.get_or_init(|| Mutex::new(HashMap::new()))
}

pub(super) fn extract_bili_cdn_host(url: &str) -> Option<String> {
    reqwest::Url::parse(url)
        .ok()
        .and_then(|parsed| parsed.host_str().map(|host| host.to_ascii_lowercase()))
}

pub(super) fn record_bili_cdn_host_success(url: &str) {
    let Some(host) = extract_bili_cdn_host(url) else {
        return;
    };
    if let Ok(mut hosts) = bili_cdn_bad_hosts().lock() {
        hosts.remove(&host);
    }
}

pub(super) fn record_bili_cdn_host_failure(url: &str, immediate_cooldown: bool) {
    let Some(host) = extract_bili_cdn_host(url) else {
        return;
    };
    let now = now_seconds();
    if let Ok(mut hosts) = bili_cdn_bad_hosts().lock() {
        let entry = hosts.entry(host).or_default();
        entry.consecutive_failures = entry.consecutive_failures.saturating_add(1);
        if immediate_cooldown || entry.consecutive_failures >= BILI_CDN_FAILURE_THRESHOLD {
            entry.cooldown_until = now.saturating_add(BILI_CDN_BAD_HOST_COOLDOWN_SECONDS);
        }
    }
}

pub(super) fn is_bili_cdn_host_cooling(url: &str) -> bool {
    let Some(host) = extract_bili_cdn_host(url) else {
        return false;
    };
    let now = now_seconds();
    let Ok(mut hosts) = bili_cdn_bad_hosts().lock() else {
        return false;
    };
    match hosts.get(&host).copied() {
        Some(state) if state.cooldown_until > now => true,
        Some(state) if state.cooldown_until > 0 => {
            hosts.remove(&host);
            false
        }
        _ => false,
    }
}

/// 判断当前候选 URL 是否为基于用户配置的优先 CDN 改写生成的链接（而非原始签发链接）。
/// 只有当候选命中目标 Host/Port 且候选列表中存在同 path/query 但不同 Host/Port 的原始链接时才视为改写链接，
/// 避免不可改写链接（如 /mallxcodeboss/）或冷却重排后的原生节点误跳过冷却统计。
pub(super) fn is_rewritten_preferred_bili_cdn_candidate(
    candidate_url: &str,
    all_candidates: &[String],
    preferred_cdn_host: Option<&str>,
) -> bool {
    let Some((target_host, target_port)) = normalize_bili_cdn_host(preferred_cdn_host) else {
        return false;
    };
    let Ok(candidate) = reqwest::Url::parse(candidate_url) else {
        return false;
    };
    let candidate_host = candidate
        .host_str()
        .map(|host| host.to_ascii_lowercase());
    if candidate_host.as_deref() != Some(target_host.as_str()) || candidate.port() != target_port {
        return false;
    }
    all_candidates.iter().any(|other_url| {
        if other_url == candidate_url {
            return false;
        }
        let Ok(other) = reqwest::Url::parse(other_url) else {
            return false;
        };
        let other_host = other.host_str().map(|host| host.to_ascii_lowercase());
        (other_host.as_deref() != Some(target_host.as_str()) || other.port() != target_port)
            && other.path() == candidate.path()
            && other.query() == candidate.query()
    })
}

/// 判断 Range 探测阶段的异常结果是否应直接触发 CDN 故障转移，避免对坏节点回退单连接再重复超时。
pub(super) fn classify_bili_probe_failover_error(
    probe_status_code: Option<reqwest::StatusCode>,
    probe_status_text: &str,
) -> Option<String> {
    match probe_status_code {
        None => Some(format!("请求 B 站直连资源失败: {probe_status_text}")),
        Some(status)
            if matches!(
                status,
                reqwest::StatusCode::BAD_REQUEST
                    | reqwest::StatusCode::FORBIDDEN
                    | reqwest::StatusCode::NOT_FOUND
                    | reqwest::StatusCode::GONE
                    | reqwest::StatusCode::TOO_MANY_REQUESTS
            ) || status.is_server_error() =>
        {
            Some(format!("B 站直连资源响应异常: {probe_status_text}"))
        }
        _ => None,
    }
}

/// 判断错误是否属于服务端对单条链接的 HTTP 拒绝（400/403/404/410），
/// 改写 Host 后的链接遇到此类拒绝不应连带冷却该 Host 上原生签发的可用链接。
pub(super) fn is_bili_cdn_http_rejection_error(error: &str) -> bool {
    let lower = error.to_ascii_lowercase();
    lower.contains("400 bad request")
        || lower.contains("403 forbidden")
        || lower.contains("404 not found")
        || lower.contains("410 gone")
}

/// 合并并重排单阶段候选 CDN URL：健康节点优先，冷却中节点排在末尾兜底。
pub(super) fn arrange_bili_stage_candidate_urls(primary_url: &str, backup_urls: &[String]) -> Vec<String> {
    let mut healthy = Vec::new();
    let mut cooling = Vec::new();
    let mut seen = HashSet::new();

    for raw in std::iter::once(primary_url).chain(backup_urls.iter().map(String::as_str)) {
        let trimmed = raw.trim();
        if trimmed.is_empty() || !seen.insert(trimmed.to_string()) {
            continue;
        }
        if is_bili_cdn_host_cooling(trimmed) {
            cooling.push(trimmed.to_string());
        } else {
            healthy.push(trimmed.to_string());
        }
    }

    healthy.extend(cooling);
    healthy
}

/// 判断直连阶段错误是否适合切换下一个备用 CDN 节点重试。
pub(super) fn should_failover_bili_cdn_error(error: &str) -> bool {
    let lower = error.to_ascii_lowercase();
    lower.contains("400 bad request")
        || lower.contains("403 forbidden")
        || lower.contains("404 not found")
        || lower.contains("410 gone")
        || lower.contains("429 too many requests")
        || lower.contains("500 internal server error")
        || lower.contains("502 bad gateway")
        || lower.contains("503 service unavailable")
        || lower.contains("504 gateway timeout")
        || lower.contains("520 ")
        || lower.contains("521 ")
        || lower.contains("522 ")
        || lower.contains("523 ")
        || lower.contains("524 ")
        || lower.contains("请求 b 站直连资源失败")
        || lower.contains("读取 b 站直连资源失败")
        || lower.contains("b 站直连资源响应异常")
        || lower.contains("cdn 节点限速过慢")
        || (error.contains("分片")
            && (error.contains("请求失败")
                || error.contains("读取失败")
                || error.contains("响应异常")))
}

/// 发送 B 站直连请求。
pub(super) async fn send_bilibili_direct_request(
    app: &AppHandle,
    store: &DownloadStore,
    task: &DownloadTask,
    client: &reqwest::Client,
    stage_label: &str,
    url: &str,
    range_start: Option<u64>,
    _cookie_header: Option<&str>,
    log_tag: &str,
) -> Result<reqwest::Response, String> {
    let referer = if task.url.starts_with("https://www.bilibili.com/")
        || task.url.starts_with("https://m.bilibili.com/")
    {
        task.url.as_str()
    } else {
        "https://www.bilibili.com/"
    };
    let mut request_builder = client
        .get(url)
        .header("Referer", referer)
        .header("User-Agent", BILI_USER_AGENT);
    if let Some(existing_bytes) = range_start.filter(|value| *value > 0) {
        request_builder =
            request_builder.header(reqwest::header::RANGE, format!("bytes={existing_bytes}-"));
    }
    request_builder.send().await.map_err(|err| {
        let detail = format_bili_direct_request_error(&err);
        append_bili_merge_debug_log(
            task,
            format!("[direct] stage={stage_label} {log_tag}_request_error detail={detail}"),
        );
        let _ = app;
        let _ = store;
        format!("请求 B 站直连资源失败: {err}")
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn is_rewritten_preferred_bili_cdn_candidate_detects_rewritten_vs_native() {
        let rewritten = "https://upos-sz-mirrorcos.bilivideo.com/upgcxcode/123.m4s?e=1".to_string();
        let native = "https://upos-sz-mirrorali.bilivideo.com/upgcxcode/123.m4s?e=1".to_string();
        let all = vec![rewritten.clone(), native.clone()];

        assert!(is_rewritten_preferred_bili_cdn_candidate(
            &rewritten,
            &all,
            Some("upos-sz-mirrorcos.bilivideo.com")
        ));
        assert!(!is_rewritten_preferred_bili_cdn_candidate(
            &native,
            &all,
            Some("upos-sz-mirrorcos.bilivideo.com")
        ));
        // If no original URL with different host exists, it is not treated as rewritten
        assert!(!is_rewritten_preferred_bili_cdn_candidate(
            &rewritten,
            std::slice::from_ref(&rewritten),
            Some("upos-sz-mirrorcos.bilivideo.com")
        ));
    }

    #[test]
    fn is_bili_cdn_http_rejection_error_matches_4xx_rejections_only() {
        assert!(is_bili_cdn_http_rejection_error("HTTP 403 Forbidden"));
        assert!(is_bili_cdn_http_rejection_error("404 Not Found"));
        assert!(is_bili_cdn_http_rejection_error("410 Gone"));
        assert!(is_bili_cdn_http_rejection_error("400 Bad Request"));
        assert!(!is_bili_cdn_http_rejection_error("503 Service Unavailable"));
        assert!(!is_bili_cdn_http_rejection_error("connection timed out"));
    }

    #[test]
    fn resolve_bili_cdn_slow_threshold_scales_with_active_downloads() {
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .expect("rt");
        rt.block_on(async {
            let store = DownloadStore::default();
            assert_eq!(
                resolve_bili_cdn_slow_threshold_bytes_per_sec(&store).await,
                400 * 1024
            );
            {
                let mut active = store.tasks.active_network_transfer_jobs.lock().await;
                active.insert("t1".to_string());
                active.insert("t2".to_string());
            }
            assert_eq!(
                resolve_bili_cdn_slow_threshold_bytes_per_sec(&store).await,
                300 * 1024
            );
            {
                let mut active = store.tasks.active_network_transfer_jobs.lock().await;
                active.insert("t3".to_string());
            }
            assert_eq!(
                resolve_bili_cdn_slow_threshold_bytes_per_sec(&store).await,
                200 * 1024
            );
            {
                let mut active = store.tasks.active_network_transfer_jobs.lock().await;
                active.insert("t4".to_string());
                active.insert("t5".to_string());
            }
            assert_eq!(
                resolve_bili_cdn_slow_threshold_bytes_per_sec(&store).await,
                150 * 1024
            );
        });
    }
}
