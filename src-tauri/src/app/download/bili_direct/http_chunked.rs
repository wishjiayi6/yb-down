use std::fs;
use std::path::Path;

use reqwest::header::{HeaderMap, HeaderValue, REFERER, USER_AGENT};
use tauri::AppHandle;

use super::cdn_health::{
    classify_bili_probe_failover_error, resolve_bili_cdn_slow_threshold_bytes_per_sec,
    BILI_CDN_SLOW_SUSTAINED_SECONDS, BILI_CDN_SLOW_WARMUP_SECONDS,
};
use super::format_select::build_bilibili_direct_http_client;
use super::http_single::{
    download_bilibili_direct_stage_via_http, probe_bilibili_direct_exact_content_length_async,
};
use super::{
    format_bili_direct_debug_bytes, resolve_auto_bili_direct_connections,
    summarize_bili_direct_url, BILI_DIRECT_DYNAMIC_CHUNK_SIZE, BILI_DIRECT_WRITE_BUFFER_SIZE,
};
use crate::app::download::http_chunked::{
    download_http_chunked_stage, HttpChunkedConfig, SlowFailoverConfig,
};
#[cfg(test)]
pub(super) use crate::app::download::http_chunked::{
    build_initial_chunk_ranges_with_size, chunk_progress_file_path, load_chunk_progress_file,
    save_chunk_progress_file, ChunkProgressFile, ChunkRangeState,
};
#[cfg(not(test))]
pub(super) use crate::app::download::http_chunked::chunk_progress_file_path;
use crate::app::download::runner_helpers::append_bili_merge_debug_log;
use crate::app::models::{DownloadRequest, DownloadTask};
use crate::app::runtime::{remove_process, take_control_action};
use crate::app::state::DownloadStore;
use crate::app::BILI_USER_AGENT;

#[cfg(test)]
pub(super) fn build_initial_chunk_ranges(total_bytes: u64, num_connections: u8) -> Vec<ChunkRangeState> {
    build_initial_chunk_ranges_with_size(total_bytes, num_connections, BILI_DIRECT_DYNAMIC_CHUNK_SIZE)
}

pub(super) fn resolve_bili_chunk_referer(task: &DownloadTask) -> String {
    if task.url.starts_with("https://www.bilibili.com/")
        || task.url.starts_with("https://m.bilibili.com/")
    {
        task.url.clone()
    } else {
        "https://www.bilibili.com/".to_string()
    }
}

fn build_bili_chunk_headers(referer: &str) -> HeaderMap {
    let mut headers = HeaderMap::new();
    // 不向 B 站 CDN 携带 Cookie，仅带视频页 Referer 与 User-Agent，降低 403 风险
    if let Ok(value) = HeaderValue::from_str(referer) {
        headers.insert(REFERER, value);
    }
    headers.insert(USER_AGENT, HeaderValue::from_static(BILI_USER_AGENT));
    headers
}

/// 通过多连接分片方式执行 B 站直链下载的单个阶段（委托给平台无关的 `http_chunked` 引擎）。
#[allow(clippy::too_many_arguments)]
pub(super) async fn download_bilibili_direct_stage_via_http_chunked(
    app: &AppHandle,
    store: &DownloadStore,
    task: &DownloadTask,
    request: &DownloadRequest,
    client: &reqwest::Client,
    stage_label: &str,
    base_downloaded_bytes: u64,
    progress_offset: f64,
    progress_span: f64,
    url: &str,
    output_path: &Path,
    _cookie_header: Option<&str>,
    cancellation_token: &tokio_util::sync::CancellationToken,
    total_bytes: u64,
    num_connections: u8,
    allow_slow_failover: bool,
) -> Result<Option<String>, String> {
    let referer = resolve_bili_chunk_referer(task);
    let headers = build_bili_chunk_headers(&referer);
    let slow_failover = if allow_slow_failover {
        let threshold_bytes_per_sec = resolve_bili_cdn_slow_threshold_bytes_per_sec(store).await;
        Some(SlowFailoverConfig {
            warmup_seconds: BILI_CDN_SLOW_WARMUP_SECONDS,
            sustained_seconds: BILI_CDN_SLOW_SUSTAINED_SECONDS,
            threshold_bytes_per_sec,
            message_prefix: "当前 CDN 节点限速过慢，自动切换备用节点".to_string(),
        })
    } else {
        None
    };

    let config = HttpChunkedConfig {
        headers,
        chunk_size: BILI_DIRECT_DYNAMIC_CHUNK_SIZE,
        write_buffer_size: BILI_DIRECT_WRITE_BUFFER_SIZE,
        max_chunk_attempts: 3,
        slow_failover,
        log_url: summarize_bili_direct_url(url),
        progress_label: "正在分片下载",
        resume_progress_label: "正在分片断点续传",
    };

    download_http_chunked_stage(
        app,
        store,
        task,
        request,
        client,
        stage_label,
        base_downloaded_bytes,
        progress_offset,
        progress_span,
        url,
        output_path,
        cancellation_token,
        total_bytes,
        num_connections,
        &config,
    )
    .await
}

/// 通过 HTTP 执行 B 站直链下载的单个阶段（自动选择单连接或多连接分片模式）。
/// 当 concurrent_fragments > 1 且已知 total_bytes 时使用多连接分片下载，否则回退到单连接。
pub(super) async fn download_bilibili_direct_stage_auto(
    app: &AppHandle,
    store: &DownloadStore,
    task: &DownloadTask,
    request: &DownloadRequest,
    stage_label: &str,
    base_downloaded_bytes: u64,
    progress_offset: f64,
    progress_span: f64,
    url: &str,
    output_path: &Path,
    cookie_header: Option<&str>,
    cancellation_token: &tokio_util::sync::CancellationToken,
    stream_total_bytes: Option<u64>,
    allow_slow_failover: bool,
) -> Result<Option<String>, String> {
    let is_auto_mode = request.concurrent_fragments.is_none();
    let explicit_connections = request
        .concurrent_fragments
        .map(|v| if v <= 1 { 1 } else { v.min(16) as u8 });
    let should_probe_for_chunked = match explicit_connections {
        Some(n) => n > 1,
        None => stream_total_bytes
            .filter(|&v| v > 0)
            .map(|est| resolve_auto_bili_direct_connections(est) > 1)
            .unwrap_or(true),
    };

    let client = build_bilibili_direct_http_client(request)?;
    let referer = resolve_bili_chunk_referer(task);

    let mut resolved_connections = explicit_connections.unwrap_or(1);
    if should_probe_for_chunked {
        let (probed_exact_total, probe_status_text, probe_status_code) = tokio::select! {
            _ = cancellation_token.cancelled() => {
                let _ = remove_process(store, &task.id).await;
                let action = take_control_action(store, &task.id).await?;
                if matches!(action.as_deref(), Some("paused")) {
                    return Err("任务已暂停".to_string());
                }
                return Err("任务已取消".to_string());
            }
            res = probe_bilibili_direct_exact_content_length_async(&client, url, &referer) => res,
        };
        if let Some(probe_error) =
            classify_bili_probe_failover_error(probe_status_code, &probe_status_text)
        {
            return Err(probe_error);
        }
        if let Some(total_bytes) = probed_exact_total.filter(|&v| v > 0) {
            let num_connections = explicit_connections
                .unwrap_or_else(|| resolve_auto_bili_direct_connections(total_bytes));
            resolved_connections = num_connections;
            if num_connections > 1 {
                append_bili_merge_debug_log(
                    task,
                    format!(
                        "[direct] stage={stage_label} mode=chunked auto={is_auto_mode} connections={} exact_total_bytes={}",
                        num_connections,
                        format_bili_direct_debug_bytes(total_bytes)
                    ),
                );
                return download_bilibili_direct_stage_via_http_chunked(
                    app,
                    store,
                    task,
                    request,
                    &client,
                    stage_label,
                    base_downloaded_bytes,
                    progress_offset,
                    progress_span,
                    url,
                    output_path,
                    cookie_header,
                    cancellation_token,
                    total_bytes,
                    num_connections,
                    allow_slow_failover,
                )
                .await;
            }
        }
    }

    // 回退到单连接模式前，若存在未完成的分片断点元数据，清理稀疏预分配文件以防单连接误判已完成
    let progress_file_path = chunk_progress_file_path(output_path);
    if progress_file_path.exists() {
        let _ = fs::remove_file(&progress_file_path);
        let _ = fs::remove_file(output_path);
    }

    append_bili_merge_debug_log(
        task,
        format!(
            "[direct] stage={stage_label} mode=single auto={is_auto_mode} connections={} total_bytes_known={}",
            resolved_connections,
            stream_total_bytes
                .filter(|&v| v > 0)
                .map(format_bili_direct_debug_bytes)
                .unwrap_or_else(|| "unknown".to_string()),
        ),
    );
    download_bilibili_direct_stage_via_http(
        app,
        store,
        task,
        request,
        &client,
        stage_label,
        base_downloaded_bytes,
        progress_offset,
        progress_span,
        url,
        output_path,
        cookie_header,
        cancellation_token,
        allow_slow_failover,
    )
    .await
}

#[cfg(test)]
mod tests {
    use super::*;
    use reqwest::header::COOKIE;

    #[test]
    fn resolve_bili_chunk_referer_and_headers_omit_cookie() {
        let mut task = DownloadTask::default();
        task.url = "https://www.bilibili.com/video/BV1xx411c7mD".to_string();
        assert_eq!(
            resolve_bili_chunk_referer(&task),
            "https://www.bilibili.com/video/BV1xx411c7mD"
        );

        task.url = "https://m.bilibili.com/video/BV1xx411c7mD".to_string();
        assert_eq!(
            resolve_bili_chunk_referer(&task),
            "https://m.bilibili.com/video/BV1xx411c7mD"
        );

        task.url = "https://b23.tv/abc123".to_string();
        assert_eq!(resolve_bili_chunk_referer(&task), "https://www.bilibili.com/");

        let headers = build_bili_chunk_headers("https://www.bilibili.com/video/BV1xx411c7mD");
        assert_eq!(
            headers.get(REFERER).and_then(|v| v.to_str().ok()),
            Some("https://www.bilibili.com/video/BV1xx411c7mD")
        );
        assert!(headers.get(USER_AGENT).is_some());
        assert!(headers.get(COOKIE).is_none());
    }

    #[test]
    fn build_initial_chunk_ranges_handles_zero_small_and_large_payloads() {
        assert!(build_initial_chunk_ranges(0, 4).is_empty());

        let small = build_initial_chunk_ranges(1000, 4);
        assert_eq!(small.len(), 4);
        assert_eq!(small.first().unwrap().start, 0);
        assert_eq!(small.last().unwrap().end, 999);

        let large_total = BILI_DIRECT_DYNAMIC_CHUNK_SIZE * 5 + 123;
        let large = build_initial_chunk_ranges(large_total, 4);
        assert_eq!(large.len(), 6);
        assert_eq!(large.last().unwrap().end, large_total - 1);
    }
}
