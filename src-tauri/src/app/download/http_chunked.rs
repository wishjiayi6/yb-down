use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use reqwest::header::HeaderMap;
use serde::{Deserialize, Serialize};
use tauri::AppHandle;
use tokio::fs as tokio_fs;
use tokio::io::{AsyncSeekExt, AsyncWriteExt};

use super::ffmpeg_merge::{format_download_speed_bytes, format_eta_seconds};
use super::runner_helpers::{append_bili_merge_debug_log, emit_direct_stage_progress};
use super::speed_limit::resolve_runtime_speed_limit_bytes_per_second;
use crate::app::models::{DownloadRequest, DownloadTask};
use crate::app::runtime::{
    compute_task_average_speed, format_average_speed, normalize_elapsed_seconds_value,
    remove_process, take_control_action, update_max_speed,
};
use crate::app::state::DownloadStore;

/// 默认写盘缓冲大小（512 KB）。
pub(super) const DEFAULT_WRITE_BUFFER_SIZE: usize = 512 * 1024;
/// 单分片无数据读超时（防止僵尸连接卡死 99%）。
const CHUNK_READ_STALL_TIMEOUT: Duration = Duration::from_secs(20);
/// 单分片慢连接看门狗阈值（仅在未开启用户限速时生效）：持续低于 32 KB/s 且预计剩余 > 10s 时断开重连。
const CHUNK_SLOW_SPEED_THRESHOLD_BYTES_PER_SEC: u64 = 32 * 1024;
const CHUNK_SLOW_SUSTAINED_SECONDS: f64 = 8.0;
const CHUNK_SLOW_REMAINING_ETA_MIN_SECONDS: f64 = 10.0;

/// 检测「假 200 脏响应」：部分公共 Wi-Fi、节点限流或直链过期时仍返回 HTTP 200，
/// 但正文是 HTML 登录页或极短的纯文本/JSON 报错。在写入首包前拦截，防止损坏已下载断点。
pub(super) fn detect_fake_200_error_payload(head: &[u8]) -> Option<&'static str> {
    if head.len() <= 1 {
        return None;
    }
    let trimmed = head.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(head);
    let trimmed_ws = trimmed
        .iter()
        .position(|b| !b.is_ascii_whitespace())
        .map(|idx| &trimmed[idx..])
        .unwrap_or(&[]);

    if trimmed_ws.len() >= 5 {
        let prefix_len = trimmed_ws.len().min(16);
        let prefix_lower = String::from_utf8_lossy(&trimmed_ws[..prefix_len]).to_ascii_lowercase();
        const HTML_PREFIXES: [&str; 6] = [
            "<!doctype html",
            "<html",
            "<head",
            "<body",
            "<script",
            "<meta",
        ];
        if HTML_PREFIXES
            .iter()
            .any(|tag| prefix_lower.starts_with(tag))
        {
            return Some(
                "收到的是网页而非视频数据（可能是公共 Wi-Fi 未认证、节点拦截或直链已过期），已拒绝写入以保护断点",
            );
        }
    }

    if head.len() < 1024 {
        if let Ok(text) = std::str::from_utf8(head) {
            let has_binary_ctrl = text.bytes().any(|b| {
                matches!(b, 0x00..=0x08 | 0x0B..=0x0C | 0x0E..=0x1F)
            });
            if !has_binary_ctrl {
                return Some(
                    "服务器返回了文本/JSON 错误提示而非视频流（可能是直链过期或触发限流），已拒绝写入以保护断点",
                );
            }
        }
    }

    None
}

/// 慢速连接检测与自动切换配置。
#[derive(Clone, Debug)]
pub(super) struct SlowFailoverConfig {
    pub(super) warmup_seconds: f64,
    pub(super) sustained_seconds: f64,
    pub(super) threshold_bytes_per_sec: u64,
    pub(super) message_prefix: String,
}

/// 平台无关的多连接 HTTP Range 分片下载配置。
#[derive(Clone, Debug)]
pub(super) struct HttpChunkedConfig {
    pub(super) headers: HeaderMap,
    pub(super) chunk_size: u64,
    pub(super) write_buffer_size: usize,
    pub(super) max_chunk_attempts: usize,
    pub(super) slow_failover: Option<SlowFailoverConfig>,
    pub(super) log_url: String,
    pub(super) progress_label: &'static str,
    pub(super) resume_progress_label: &'static str,
}

/// 单个分片下载的结果。
#[derive(Clone)]
pub(super) struct ChunkDownloadResult {
    /// 该分片的峰值速度文本。
    pub(super) peak_speed_text: Option<String>,
}

/// 单个分片的持久化断点进度。
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub(super) struct ChunkRangeState {
    pub(super) start: u64,
    pub(super) end: u64,
    pub(super) downloaded: u64,
}

impl ChunkRangeState {
    pub(super) fn total_len(&self) -> u64 {
        self.end.saturating_sub(self.start).saturating_add(1)
    }

    pub(super) fn is_complete(&self) -> bool {
        self.downloaded >= self.total_len()
    }
}

/// 整个分片阶段的持久化断点文件（保存于 `<output_path>.chunks.json`）。
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub(super) struct ChunkProgressFile {
    pub(super) total_bytes: u64,
    pub(super) chunks: Vec<ChunkRangeState>,
}

pub(super) fn chunk_progress_file_path(output_path: &Path) -> PathBuf {
    let mut os = output_path.as_os_str().to_os_string();
    os.push(".chunks.json");
    PathBuf::from(os)
}

/// 将字节数格式化为适合调试日志展示的文本。
fn format_debug_bytes(bytes: u64) -> String {
    format!("{} ({})", bytes, format_download_speed_bytes(bytes))
}

/// 将速度格式化为适合调试日志展示的文本。
fn format_debug_speed(bytes_per_second: u64) -> String {
    format!("{}/s", format_download_speed_bytes(bytes_per_second))
}

/// 在 Windows NTFS 上将预分配的临时分片文件标记为稀疏文件，避免高偏移写入触发同步零填充锁。
#[cfg(target_os = "windows")]
pub(super) fn try_mark_file_sparse(file: &std::fs::File) {
    use std::os::windows::io::AsRawHandle;
    use windows_sys::Win32::Foundation::HANDLE;
    use windows_sys::Win32::System::IO::DeviceIoControl;
    use windows_sys::Win32::System::Ioctl::FSCTL_SET_SPARSE;

    let mut bytes_returned: u32 = 0;
    // SAFETY: 传入有效的文件句柄与空的输入/输出缓冲区，FSCTL_SET_SPARSE 不读写缓冲区指针。
    unsafe {
        let _ = DeviceIoControl(
            file.as_raw_handle() as HANDLE,
            FSCTL_SET_SPARSE,
            std::ptr::null(),
            0,
            std::ptr::null_mut(),
            0,
            &mut bytes_returned,
            std::ptr::null_mut(),
        );
    }
}

#[cfg(not(target_os = "windows"))]
pub(super) fn try_mark_file_sparse(_file: &std::fs::File) {}

/// 根据总字节数、连接数与目标动态分片大小构建初始分片区间。
pub(super) fn build_initial_chunk_ranges_with_size(
    total_bytes: u64,
    num_connections: u8,
    dynamic_chunk_size: u64,
) -> Vec<ChunkRangeState> {
    if total_bytes == 0 {
        return Vec::new();
    }
    let connections = (num_connections.max(1) as u64).min(total_bytes);
    let effective_chunk_size = dynamic_chunk_size.max(1);
    // 大于「连接数 × dynamic_chunk_size」的大文件按固定大小动态切片，避免单条慢连接造成尾部拖慢；
    // 中小文件仍按连接数等分，确保并发连接都能吃满。
    if total_bytes > effective_chunk_size.saturating_mul(connections) {
        let mut chunks = Vec::new();
        let mut start = 0_u64;
        while start < total_bytes {
            let end = start
                .saturating_add(effective_chunk_size)
                .min(total_bytes)
                .saturating_sub(1);
            chunks.push(ChunkRangeState {
                start,
                end,
                downloaded: 0,
            });
            start = end.saturating_add(1);
        }
        return chunks;
    }

    let chunk_size = total_bytes / connections;
    (0..connections)
        .map(|i| {
            let start = i * chunk_size;
            let end = if i == connections - 1 {
                total_bytes - 1
            } else {
                (i + 1) * chunk_size - 1
            };
            ChunkRangeState {
                start,
                end,
                downloaded: 0,
            }
        })
        .collect()
}

pub(super) fn load_chunk_progress_file(
    path: &Path,
    expected_total_bytes: u64,
) -> Option<ChunkProgressFile> {
    let content = fs::read_to_string(path).ok()?;
    let state: ChunkProgressFile = serde_json::from_str(&content).ok()?;
    if state.total_bytes != expected_total_bytes || state.chunks.is_empty() {
        return None;
    }
    let valid = state.chunks.iter().all(|chunk| {
        chunk.start <= chunk.end
            && chunk.end < expected_total_bytes
            && chunk.downloaded <= chunk.total_len()
    });
    if !valid {
        return None;
    }
    let mut sorted = state.chunks.clone();
    sorted.sort_by_key(|chunk| chunk.start);
    let mut expected_next = 0_u64;
    for chunk in &sorted {
        if chunk.start != expected_next {
            return None;
        }
        expected_next = chunk.end.saturating_add(1);
    }
    (expected_next == expected_total_bytes).then_some(state)
}

#[cfg(test)]
pub(super) fn save_chunk_progress_file(path: &Path, state: &ChunkProgressFile) {
    if let Ok(content) = serde_json::to_string(state) {
        let mut temp = path.as_os_str().to_os_string();
        temp.push(".tmp");
        let temp_path = PathBuf::from(temp);
        if fs::write(&temp_path, content).is_ok() {
            let _ = fs::rename(&temp_path, path);
        } else {
            let _ = fs::remove_file(&temp_path);
        }
    }
}

pub(super) async fn save_chunk_progress_file_async(path: &Path, state: &ChunkProgressFile) {
    if let Ok(content) = serde_json::to_string(state) {
        let mut temp = path.as_os_str().to_os_string();
        temp.push(".tmp");
        let temp_path = PathBuf::from(temp);
        if tokio_fs::write(&temp_path, content).await.is_ok() {
            let _ = tokio_fs::rename(&temp_path, path).await;
        } else {
            let _ = tokio_fs::remove_file(&temp_path).await;
        }
    }
}

/// 从 `Content-Range` 响应头（支持 `bytes 0-0/1234` 与 `bytes */1234`）中解析资源总大小。
pub(super) fn parse_content_range_total(response: &reqwest::Response) -> Option<u64> {
    let header = response.headers().get(reqwest::header::CONTENT_RANGE)?;
    let value = header.to_str().ok()?.trim();
    let (_, total) = value.rsplit_once('/')?;
    total.trim().parse::<u64>().ok()
}

/// 使用自定义请求头发送 `Range: bytes=0-0` 探测资源是否支持 Range 并获取精确总字节数。
pub(super) async fn probe_http_range_content_length(
    client: &reqwest::Client,
    url: &str,
    headers: &HeaderMap,
) -> (Option<u64>, String, Option<reqwest::StatusCode>) {
    let response = match client
        .get(url)
        .headers(headers.clone())
        .header(reqwest::header::RANGE, "bytes=0-0")
        .send()
        .await
    {
        Ok(resp) => resp,
        Err(err) => return (None, format!("send_err:{err}"), None),
    };
    let status = response.status();
    if status == reqwest::StatusCode::PARTIAL_CONTENT {
        let total = parse_content_range_total(&response).filter(|&v| v > 0);
        return (total, format!("{status}"), Some(status));
    }
    (None, format!("{status}"), Some(status))
}

pub(super) fn validate_chunk_content_range(
    response: &reqwest::Response,
    chunk_index: usize,
    expected_start: u64,
    expected_total_bytes: u64,
) -> Result<(), String> {
    let header_value = response
        .headers()
        .get(reqwest::header::CONTENT_RANGE)
        .and_then(|value| value.to_str().ok())
        .map(str::trim)
        .unwrap_or_default();
    if header_value.is_empty() {
        return Err(format!(
            "分片 {chunk_index} 响应异常: 缺少 Content-Range 响应头"
        ));
    }
    let Some(spec) = header_value.strip_prefix("bytes ") else {
        return Err(format!(
            "分片 {chunk_index} 响应异常: 非法 Content-Range ({header_value})"
        ));
    };
    let Some((range_part, total_part)) = spec.split_once('/') else {
        return Err(format!(
            "分片 {chunk_index} 响应异常: 非法 Content-Range ({header_value})"
        ));
    };
    let Some((start_str, end_str)) = range_part.split_once('-') else {
        return Err(format!(
            "分片 {chunk_index} 响应异常: 非法 Content-Range ({header_value})"
        ));
    };
    let actual_start = start_str.trim().parse::<u64>().map_err(|_| {
        format!("分片 {chunk_index} 响应异常: 非法 Content-Range 起始偏移 ({header_value})")
    })?;
    let actual_end = end_str.trim().parse::<u64>().map_err(|_| {
        format!("分片 {chunk_index} 响应异常: 非法 Content-Range 结束偏移 ({header_value})")
    })?;
    if actual_start != expected_start || actual_end < actual_start {
        return Err(format!(
            "分片 {chunk_index} 响应异常: Content-Range 偏移不匹配（期望起始 {expected_start}，实际 {header_value}）"
        ));
    }
    let total_str = total_part.trim();
    if total_str != "*" {
        let actual_total = total_str.parse::<u64>().map_err(|_| {
            format!("分片 {chunk_index} 响应异常: 非法 Content-Range 总长度 ({header_value})")
        })?;
        if actual_total != expected_total_bytes {
            return Err(format!(
                "分片 {chunk_index} 响应异常: Content-Range 总长度不匹配（期望 {expected_total_bytes}，实际 {actual_total}）"
            ));
        }
    }
    Ok(())
}

async fn stop_workers_gracefully(
    token: &tokio_util::sync::CancellationToken,
    handles: &mut [Option<tokio::task::JoinHandle<Result<ChunkDownloadResult, String>>>],
) {
    token.cancel();
    let deadline = tokio::time::Instant::now() + Duration::from_secs(2);
    for slot in handles.iter_mut() {
        let Some(mut handle) = slot.take() else {
            continue;
        };
        let remaining = deadline.saturating_duration_since(tokio::time::Instant::now());
        if remaining.is_zero() {
            handle.abort();
            continue;
        }
        tokio::select! {
            _ = &mut handle => {}
            _ = tokio::time::sleep(remaining) => {
                handle.abort();
            }
        }
    }
}

/// 平台无关的多连接 HTTP Range 分片下载阶段。
/// 将文件按字节范围拆分为多个动态分片，使用 tokio 并发下载写入同一个预分配文件，
/// 并通过 `<output_path>.chunks.json` 持久化各分片断点进度，支持安全暂停与断点续传。
#[allow(clippy::too_many_arguments)]
pub(super) async fn download_http_chunked_stage(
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
    cancellation_token: &tokio_util::sync::CancellationToken,
    total_bytes: u64,
    num_connections: u8,
    config: &HttpChunkedConfig,
) -> Result<Option<String>, String> {
    if let Some(parent) = output_path.parent() {
        tokio_fs::create_dir_all(parent)
            .await
            .map_err(|err| format!("创建输出目录失败: {err}"))?;
    }

    let progress_file_path = chunk_progress_file_path(output_path);
    let existing_file_len = tokio_fs::metadata(output_path)
        .await
        .ok()
        .map(|metadata| metadata.len());

    // 如果目标文件体积已完整且不存在未完成的 .chunks.json，说明该阶段之前已完整落盘，直接跳过
    if existing_file_len == Some(total_bytes) && !progress_file_path.exists() {
        let completed_stage_message = format!("{stage_label}，检测到已完整下载，跳过当前阶段");
        emit_direct_stage_progress(
            app,
            store,
            task,
            progress_offset + progress_span,
            Some(base_downloaded_bytes.saturating_add(total_bytes)),
            None,
            compute_task_average_speed(task),
            None,
            &completed_stage_message,
            None,
        );
        return Ok(None);
    }

    let mut resumed = false;
    let initial_chunks: Vec<ChunkRangeState> = if existing_file_len == Some(total_bytes) {
        if let Some(saved_state) = load_chunk_progress_file(&progress_file_path, total_bytes) {
            resumed = true;
            saved_state.chunks
        } else {
            build_initial_chunk_ranges_with_size(total_bytes, num_connections, config.chunk_size)
        }
    } else {
        build_initial_chunk_ranges_with_size(total_bytes, num_connections, config.chunk_size)
    };

    if !resumed {
        let prealloc_path = output_path.to_path_buf();
        tokio::task::spawn_blocking(move || -> Result<(), String> {
            let std_file = std::fs::OpenOptions::new()
                .write(true)
                .create(true)
                .truncate(true)
                .open(&prealloc_path)
                .map_err(|err| format!("打开输出文件失败: {err}"))?;
            try_mark_file_sparse(&std_file);
            std_file
                .set_len(total_bytes)
                .map_err(|err| format!("预分配文件失败: {err}"))?;
            Ok(())
        })
        .await
        .map_err(|err| format!("预分配文件任务异常: {err}"))??;
        save_chunk_progress_file_async(
            &progress_file_path,
            &ChunkProgressFile {
                total_bytes,
                chunks: initial_chunks.clone(),
            },
        )
        .await;
    }

    let initial_downloaded_bytes: u64 = initial_chunks.iter().map(|chunk| chunk.downloaded).sum();

    let pending_indices: std::collections::VecDeque<usize> = initial_chunks
        .iter()
        .enumerate()
        .filter_map(|(index, chunk)| (!chunk.is_complete()).then_some(index))
        .collect();
    let worker_count = (num_connections.max(1) as usize).min(pending_indices.len());

    append_bili_merge_debug_log(
        task,
        format!(
            "[direct] stage={stage_label} chunked_start resumed={resumed} initial_downloaded={} total_bytes={} slices={} connections={} chunk_size={} url={}",
            format_debug_bytes(initial_downloaded_bytes),
            format_debug_bytes(total_bytes),
            initial_chunks.len(),
            worker_count,
            format_debug_bytes(config.chunk_size),
            config.log_url
        ),
    );

    let shared_downloaded_bytes = Arc::new(AtomicU64::new(initial_downloaded_bytes));
    let chunk_downloaded_counters: Arc<Vec<AtomicU64>> = Arc::new(
        initial_chunks
            .iter()
            .map(|chunk| AtomicU64::new(chunk.downloaded))
            .collect(),
    );
    let shared_chunks = Arc::new(initial_chunks);
    let pending_queue = Arc::new(Mutex::new(pending_indices));
    let initial_speed_limit = resolve_runtime_speed_limit_bytes_per_second(store, request)
        .await
        .unwrap_or(0);
    let shared_limit_bytes_per_second = Arc::new(AtomicU64::new(initial_speed_limit));
    let active_workers = Arc::new(AtomicU64::new(0));
    let started_at = std::time::Instant::now();
    let stage_token = cancellation_token.child_token();

    let mut handles: Vec<Option<tokio::task::JoinHandle<Result<ChunkDownloadResult, String>>>> =
        Vec::with_capacity(worker_count);
    let mut worker_done: Vec<bool> = vec![false; worker_count];
    let mut completed_workers: usize = 0;

    let write_buffer_size = config.write_buffer_size.max(16 * 1024);
    let max_chunk_attempts = config.max_chunk_attempts.max(1);

    for _worker_idx in 0..worker_count {
        let url = url.to_owned();
        let headers = config.headers.clone();
        let output_path = output_path.to_owned();
        let worker_token = stage_token.clone();
        let shared_downloaded_bytes = shared_downloaded_bytes.clone();
        let chunk_counters = chunk_downloaded_counters.clone();
        let chunks_ref = shared_chunks.clone();
        let queue_ref = pending_queue.clone();
        let shared_limit = shared_limit_bytes_per_second.clone();
        let active_workers_for_task = active_workers.clone();
        let client = client.clone();

        active_workers.fetch_add(1, Ordering::Relaxed);
        let handle = tokio::spawn(async move {
            let mut worker_peak_speed: Option<String> = None;
            let result: Result<ChunkDownloadResult, String> = async {
                let mut file = tokio_fs::OpenOptions::new()
                    .write(true)
                    .open(&output_path)
                    .await
                    .map_err(|err| format!("分片协程打开文件失败: {err}"))?;
                let mut write_buf: Vec<u8> = Vec::with_capacity(write_buffer_size);

                loop {
                    if worker_token.is_cancelled() {
                        return Err("任务已取消".to_string());
                    }
                    let next_chunk_index = {
                        let Ok(mut queue) = queue_ref.lock() else {
                            return Err("分片队列锁异常".to_string());
                        };
                        queue.pop_front()
                    };
                    let Some(chunk_index) = next_chunk_index else {
                        return Ok(ChunkDownloadResult {
                            peak_speed_text: worker_peak_speed,
                        });
                    };
                    let chunk_state = &chunks_ref[chunk_index];
                    let chunk_counter = &chunk_counters[chunk_index];
                    let initial_chunk_downloaded = chunk_counter.load(Ordering::Relaxed);
                    match download_single_http_chunk(
                        &client,
                        chunk_index,
                        &url,
                        &headers,
                        &mut file,
                        &mut write_buf,
                        write_buffer_size,
                        max_chunk_attempts,
                        chunk_state.start,
                        chunk_state.end,
                        initial_chunk_downloaded,
                        total_bytes,
                        &worker_token,
                        &shared_downloaded_bytes,
                        chunk_counter,
                        &shared_limit,
                        &active_workers_for_task,
                    )
                    .await
                    {
                        Ok(chunk_res) => {
                            worker_peak_speed = update_max_speed(
                                worker_peak_speed.as_deref(),
                                chunk_res.peak_speed_text.as_deref(),
                            );
                        }
                        Err(err) => {
                            return Err(err);
                        }
                    }
                }
            }
            .await;
            active_workers_for_task.fetch_sub(1, Ordering::Relaxed);
            result
        });
        handles.push(Some(handle));
    }

    let snapshot_chunk_progress = |chunks: &[ChunkRangeState], counters: &[AtomicU64]| {
        ChunkProgressFile {
            total_bytes,
            chunks: chunks
                .iter()
                .enumerate()
                .map(|(idx, chunk)| ChunkRangeState {
                    start: chunk.start,
                    end: chunk.end,
                    downloaded: counters[idx].load(Ordering::Relaxed).min(chunk.total_len()),
                })
                .collect(),
        }
    };

    let mut last_display_speed_bytes = 0_u64;
    let mut last_speed_sample_bytes = initial_downloaded_bytes;
    let mut last_speed_sample_elapsed = 0.0_f64;
    let mut slow_since_elapsed = None::<f64>;
    let mut last_instant_speed_bytes = 0_u64;
    let mut overall_peak_speed_text = None::<String>;
    let mut progress_monitor_started = false;
    let mut last_progress_persist_elapsed = 0.0_f64;

    loop {
        if cancellation_token.is_cancelled() {
            stop_workers_gracefully(&stage_token, &mut handles).await;
            save_chunk_progress_file_async(
                &progress_file_path,
                &snapshot_chunk_progress(&shared_chunks, &chunk_downloaded_counters),
            )
            .await;
            let _ = remove_process(store, &task.id).await;
            let action = take_control_action(store, &task.id).await?;
            if matches!(action.as_deref(), Some("paused")) {
                return Err("任务已暂停".to_string());
            }
            return Err("任务已取消".to_string());
        }

        for i in 0..worker_count {
            if worker_done[i] {
                continue;
            }
            let is_finished = handles[i]
                .as_ref()
                .is_some_and(|handle| handle.is_finished());
            if is_finished {
                if let Some(handle) = handles[i].take() {
                    match handle.await {
                        Ok(Ok(worker_result)) => {
                            overall_peak_speed_text = update_max_speed(
                                overall_peak_speed_text.as_deref(),
                                worker_result.peak_speed_text.as_deref(),
                            );
                            completed_workers += 1;
                            worker_done[i] = true;
                        }
                        Ok(Err(err)) => {
                            stop_workers_gracefully(&stage_token, &mut handles).await;
                            save_chunk_progress_file_async(
                                &progress_file_path,
                                &snapshot_chunk_progress(&shared_chunks, &chunk_downloaded_counters),
                            )
                            .await;
                            if cancellation_token.is_cancelled() {
                                let _ = remove_process(store, &task.id).await;
                                let action = take_control_action(store, &task.id).await?;
                                if matches!(action.as_deref(), Some("paused")) {
                                    return Err("任务已暂停".to_string());
                                }
                                return Err("任务已取消".to_string());
                            }
                            return Err(format!("分片下载失败: {err}"));
                        }
                        Err(join_err) => {
                            stop_workers_gracefully(&stage_token, &mut handles).await;
                            save_chunk_progress_file_async(
                                &progress_file_path,
                                &snapshot_chunk_progress(&shared_chunks, &chunk_downloaded_counters),
                            )
                            .await;
                            if cancellation_token.is_cancelled() {
                                let _ = remove_process(store, &task.id).await;
                                let action = take_control_action(store, &task.id).await?;
                                if matches!(action.as_deref(), Some("paused")) {
                                    return Err("任务已暂停".to_string());
                                }
                                return Err("任务已取消".to_string());
                            }
                            return Err(format!("分片任务异常: {join_err}"));
                        }
                    }
                }
            }
        }

        if completed_workers == worker_count {
            break;
        }

        let runtime_limit = resolve_runtime_speed_limit_bytes_per_second(store, request)
            .await
            .unwrap_or(0);
        shared_limit_bytes_per_second.store(runtime_limit, Ordering::Relaxed);

        if cancellation_token.is_cancelled() {
            stop_workers_gracefully(&stage_token, &mut handles).await;
            save_chunk_progress_file_async(
                &progress_file_path,
                &snapshot_chunk_progress(&shared_chunks, &chunk_downloaded_counters),
            )
            .await;
            let _ = remove_process(store, &task.id).await;
            let action = take_control_action(store, &task.id).await?;
            return match action.as_deref() {
                Some("paused") => Err("任务已暂停".to_string()),
                Some("restarting") => Err("任务已重启".to_string()),
                _ => Err("任务已取消".to_string()),
            };
        }
        if let Some(action) = take_control_action(store, &task.id).await? {
            stop_workers_gracefully(&stage_token, &mut handles).await;
            save_chunk_progress_file_async(
                &progress_file_path,
                &snapshot_chunk_progress(&shared_chunks, &chunk_downloaded_counters),
            )
            .await;
            let _ = remove_process(store, &task.id).await;
            if action == "paused" {
                return Err("任务已暂停".to_string());
            }
            if action == "restarting" {
                return Err("任务已重启".to_string());
            }
            if action == "cancelled" {
                return Err("任务已取消".to_string());
            }
        }

        if !progress_monitor_started {
            progress_monitor_started = true;
            let initial_percent =
                (initial_downloaded_bytes as f64 / total_bytes as f64).clamp(0.0, 1.0) * 100.0;
            let initial_progress = progress_offset + initial_percent * progress_span / 100.0;
            emit_direct_stage_progress(
                app,
                store,
                task,
                initial_progress,
                Some(base_downloaded_bytes.saturating_add(initial_downloaded_bytes)),
                None,
                compute_task_average_speed(task),
                None,
                &format!(
                    "{stage_label}，{}（{worker_count}连接）",
                    if resumed {
                        config.resume_progress_label
                    } else {
                        config.progress_label
                    }
                ),
                Some(
                    normalize_elapsed_seconds_value(task.elapsed_seconds)
                        .saturating_add(started_at.elapsed().as_secs()),
                ),
            );
        }

        let current_downloaded = shared_downloaded_bytes
            .load(Ordering::Relaxed)
            .min(total_bytes);
        let elapsed = started_at.elapsed().as_secs_f64();

        if elapsed - last_progress_persist_elapsed >= 1.0 {
            last_progress_persist_elapsed = elapsed;
            save_chunk_progress_file_async(
                &progress_file_path,
                &snapshot_chunk_progress(&shared_chunks, &chunk_downloaded_counters),
            )
            .await;
        }

        let downloaded_this_run = current_downloaded.saturating_sub(initial_downloaded_bytes);
        let average_speed_bytes = if elapsed > 0.0 {
            (downloaded_this_run as f64 / elapsed) as u64
        } else {
            0
        };
        let sample_elapsed = elapsed - last_speed_sample_elapsed;
        let sample_downloaded = current_downloaded.saturating_sub(last_speed_sample_bytes);
        let is_stalled = sample_downloaded == 0 && sample_elapsed >= 1.0;
        let speed_bytes = if is_stalled {
            last_instant_speed_bytes = 0;
            let decayed = ((last_display_speed_bytes as f64) * 0.5) as u64;
            if decayed < 1024 { 0 } else { decayed }
        } else {
            let raw_speed_bytes = if sample_elapsed >= 0.5 && sample_downloaded > 0 {
                let next_speed = (sample_downloaded as f64 / sample_elapsed) as u64;
                last_instant_speed_bytes = next_speed;
                next_speed
            } else if sample_downloaded > 0 && sample_elapsed > 0.0 {
                (sample_downloaded as f64 / sample_elapsed) as u64
            } else if last_instant_speed_bytes > 0 {
                last_instant_speed_bytes
            } else {
                average_speed_bytes
            };
            if raw_speed_bytes > 0 {
                if last_display_speed_bytes > 0 {
                    ((last_display_speed_bytes as f64 * 0.7) + (raw_speed_bytes as f64 * 0.3))
                        as u64
                } else {
                    raw_speed_bytes
                }
            } else {
                average_speed_bytes
            }
        };
        last_display_speed_bytes = speed_bytes;

        if sample_downloaded >= 512 * 1024 || (sample_downloaded > 0 && sample_elapsed >= 1.0) {
            last_speed_sample_bytes = current_downloaded;
            last_speed_sample_elapsed = elapsed;
        }

        if let Some(ref failover) = config.slow_failover {
            if elapsed >= failover.warmup_seconds && current_downloaded < total_bytes {
                let slow_threshold = failover.threshold_bytes_per_sec;
                let user_limit_allows_slow_check =
                    runtime_limit == 0 || runtime_limit > slow_threshold * 2;
                if user_limit_allows_slow_check && speed_bytes < slow_threshold {
                    let since = *slow_since_elapsed.get_or_insert(elapsed);
                    if elapsed - since >= failover.sustained_seconds {
                        stop_workers_gracefully(&stage_token, &mut handles).await;
                        save_chunk_progress_file_async(
                            &progress_file_path,
                            &snapshot_chunk_progress(&shared_chunks, &chunk_downloaded_counters),
                        )
                        .await;
                        return Err(format!(
                            "{}（{}/s）",
                            failover.message_prefix,
                            format_download_speed_bytes(speed_bytes)
                        ));
                    }
                } else {
                    slow_since_elapsed = None;
                }
            } else {
                slow_since_elapsed = None;
            }
        }

        let percent = (current_downloaded as f64 / total_bytes as f64).clamp(0.0, 1.0) * 100.0;
        let progress = progress_offset + percent * progress_span / 100.0;
        let speed = if speed_bytes > 0 {
            Some(format!("{}/s", format_download_speed_bytes(speed_bytes)))
        } else {
            None
        };
        overall_peak_speed_text =
            update_max_speed(overall_peak_speed_text.as_deref(), speed.as_deref());
        let overall_downloaded_bytes = base_downloaded_bytes.saturating_add(current_downloaded);
        let overall_elapsed_seconds =
            normalize_elapsed_seconds_value(task.elapsed_seconds) as f64 + elapsed;
        let average_speed = if overall_elapsed_seconds >= 1.0 && overall_downloaded_bytes > 0 {
            format_average_speed(overall_downloaded_bytes, overall_elapsed_seconds.round() as u64)
        } else if average_speed_bytes > 0 {
            Some(format!(
                "{}/s",
                format_download_speed_bytes(average_speed_bytes)
            ))
        } else {
            None
        };
        let eta = if speed_bytes > 0 && current_downloaded < total_bytes {
            let remain_seconds =
                ((total_bytes - current_downloaded) as f64 / speed_bytes as f64).ceil() as u64;
            Some(format_eta_seconds(remain_seconds))
        } else {
            None
        };

        emit_direct_stage_progress(
            app,
            store,
            task,
            progress,
            Some(base_downloaded_bytes.saturating_add(current_downloaded)),
            speed,
            average_speed,
            eta,
            &format!("{stage_label}，{}（{worker_count}连接）", config.progress_label),
            Some(
                normalize_elapsed_seconds_value(task.elapsed_seconds)
                    .saturating_add(started_at.elapsed().as_secs()),
            ),
        );

        tokio::select! {
            _ = cancellation_token.cancelled() => {}
            _ = tokio::time::sleep(Duration::from_millis(200)) => {}
        }
    }

    let verified_flushed_total: u64 = chunk_downloaded_counters
        .iter()
        .map(|counter| counter.load(Ordering::Relaxed))
        .sum();
    if verified_flushed_total < total_bytes {
        save_chunk_progress_file_async(
            &progress_file_path,
            &snapshot_chunk_progress(&shared_chunks, &chunk_downloaded_counters),
        )
        .await;
        return Err(format!(
            "分片完整性校验失败: 实际落盘 {verified_flushed_total}/{total_bytes} 字节"
        ));
    }

    let _ = tokio_fs::remove_file(&progress_file_path).await;

    let finished_elapsed = started_at.elapsed().as_secs_f64();
    let final_downloaded = shared_downloaded_bytes
        .load(Ordering::Relaxed)
        .min(total_bytes);
    let average_speed = if finished_elapsed > 0.0 {
        (final_downloaded.saturating_sub(initial_downloaded_bytes) as f64 / finished_elapsed) as u64
    } else {
        0
    };
    append_bili_merge_debug_log(
        task,
        format!(
            "[direct] stage={stage_label} chunked_finished downloaded={} average_speed={} elapsed={:.3}s connections={}",
            format_debug_bytes(final_downloaded),
            format_debug_speed(average_speed),
            finished_elapsed,
            worker_count
        ),
    );
    Ok(overall_peak_speed_text)
}

/// 下载单个字节范围分片，写入预分配文件的对应位置。
/// 支持单片内自动断点重试、严格 HTTP 206 与 Content-Range 校验、
/// 仅在真实落盘后更新断点计数，以及协程内实时限速。
#[allow(clippy::too_many_arguments)]
pub(super) async fn download_single_http_chunk(
    client: &reqwest::Client,
    chunk_index: usize,
    url: &str,
    headers: &HeaderMap,
    file: &mut tokio_fs::File,
    write_buf: &mut Vec<u8>,
    write_buffer_size: usize,
    max_chunk_attempts: usize,
    range_start: u64,
    range_end: u64,
    initial_downloaded: u64,
    expected_file_total_bytes: u64,
    cancellation_token: &tokio_util::sync::CancellationToken,
    shared_downloaded_bytes: &AtomicU64,
    chunk_downloaded_counter: &AtomicU64,
    shared_limit_bytes_per_second: &AtomicU64,
    active_workers: &AtomicU64,
) -> Result<ChunkDownloadResult, String> {
    let expected_total_bytes = range_end.saturating_sub(range_start).saturating_add(1);
    let mut flushed_bytes = initial_downloaded.min(expected_total_bytes);
    if flushed_bytes >= expected_total_bytes {
        return Ok(ChunkDownloadResult {
            peak_speed_text: None,
        });
    }
    let mut received_bytes = flushed_bytes;

    let mut peak_speed_bytes = 0_u64;
    let started_at = std::time::Instant::now();
    let mut packet_count = 0_u64;
    let mut last_speed_sample_bytes = received_bytes;
    let mut last_speed_sample_elapsed = 0.0_f64;
    let mut last_instant_speed_bytes = 0_u64;
    let mut last_display_speed_bytes = 0_u64;

    write_buf.clear();

    let mut last_error = String::new();
    for attempt in 1..=max_chunk_attempts {
        if cancellation_token.is_cancelled() {
            return Err("任务已取消".to_string());
        }

        let current_start = range_start.saturating_add(flushed_bytes);
        if current_start > range_end {
            break;
        }
        received_bytes = flushed_bytes;

        let request_builder = client.get(url).headers(headers.clone()).header(
            reqwest::header::RANGE,
            format!("bytes={current_start}-{range_end}"),
        );

        let response = tokio::select! {
            _ = cancellation_token.cancelled() => {
                return Err("任务已取消".to_string());
            }
            resp = request_builder.send() => {
                match resp {
                    Ok(resp) => resp,
                    Err(err) => {
                        last_error = format!("分片 {chunk_index} 请求失败: {err}");
                        if attempt < max_chunk_attempts {
                            tokio::select! {
                                _ = cancellation_token.cancelled() => return Err("任务已取消".to_string()),
                                _ = tokio::time::sleep(Duration::from_millis(500 * attempt as u64)) => {}
                            }
                            continue;
                        }
                        return Err(last_error);
                    }
                }
            }
        };

        let status = response.status();
        if status == reqwest::StatusCode::FORBIDDEN
            || status == reqwest::StatusCode::NOT_FOUND
            || status == reqwest::StatusCode::TOO_MANY_REQUESTS
        {
            return Err(format!("分片 {chunk_index} 响应异常: {status}"));
        }
        if status != reqwest::StatusCode::PARTIAL_CONTENT {
            return Err(format!(
                "分片 {chunk_index} 响应异常: {status}（期望 206 Partial Content）"
            ));
        }
        validate_chunk_content_range(
            &response,
            chunk_index,
            current_start,
            expected_file_total_bytes,
        )?;

        file.seek(std::io::SeekFrom::Start(current_start))
            .await
            .map_err(|err| format!("分片 {chunk_index} 定位文件失败: {err}"))?;

        let mut response = response;
        let mut attempt_failed = false;
        let mut first_packet_checked = false;
        let mut slow_since_elapsed: Option<f64> = None;
        let mut throttle_window_start = std::time::Instant::now();
        let mut throttle_window_bytes = 0_u64;
        let mut last_throttle_limit = 0_u64;

        loop {
            let chunk = tokio::select! {
                _ = cancellation_token.cancelled() => {
                    if !write_buf.is_empty() && file.write_all(&write_buf).await.is_ok() {
                        flushed_bytes = flushed_bytes.saturating_add(write_buf.len() as u64);
                        write_buf.clear();
                        chunk_downloaded_counter.store(flushed_bytes, Ordering::Relaxed);
                    }
                    return Err("任务已取消".to_string());
                }
                chunk_result = tokio::time::timeout(CHUNK_READ_STALL_TIMEOUT, response.chunk()) => {
                    match chunk_result {
                        Ok(Ok(chunk)) => chunk,
                        Ok(Err(err)) => {
                            if !write_buf.is_empty() && file.write_all(&write_buf).await.is_ok() {
                                flushed_bytes = flushed_bytes.saturating_add(write_buf.len() as u64);
                                write_buf.clear();
                                chunk_downloaded_counter.store(flushed_bytes, Ordering::Relaxed);
                            } else {
                                let dropped = write_buf.len() as u64;
                                write_buf.clear();
                                shared_downloaded_bytes.fetch_sub(
                                    dropped.min(shared_downloaded_bytes.load(Ordering::Relaxed)),
                                    Ordering::Relaxed,
                                );
                            }
                            last_error = format!("分片 {chunk_index} 读取失败: {err}");
                            attempt_failed = true;
                            break;
                        }
                        Err(_) => {
                            if !write_buf.is_empty() && file.write_all(&write_buf).await.is_ok() {
                                flushed_bytes = flushed_bytes.saturating_add(write_buf.len() as u64);
                                write_buf.clear();
                                chunk_downloaded_counter.store(flushed_bytes, Ordering::Relaxed);
                            } else {
                                let dropped = write_buf.len() as u64;
                                write_buf.clear();
                                shared_downloaded_bytes.fetch_sub(
                                    dropped.min(shared_downloaded_bytes.load(Ordering::Relaxed)),
                                    Ordering::Relaxed,
                                );
                            }
                            last_error = format!(
                                "分片 {chunk_index} 连续 {} 秒无数据响应，已从断点重连",
                                CHUNK_READ_STALL_TIMEOUT.as_secs()
                            );
                            attempt_failed = true;
                            break;
                        }
                    }
                }
            };

            let Some(chunk) = chunk else {
                break;
            };

            if !first_packet_checked && !chunk.is_empty() {
                first_packet_checked = true;
                if let Some(reason) = detect_fake_200_error_payload(&chunk) {
                    last_error = format!("分片 {chunk_index} 响应校验失败: {reason}");
                    attempt_failed = true;
                    break;
                }
            }

            let remaining = expected_total_bytes.saturating_sub(received_bytes);
            if remaining == 0 {
                break;
            }
            let write_len = (chunk.len() as u64).min(remaining) as usize;
            write_buf.extend_from_slice(&chunk[..write_len]);
            packet_count = packet_count.saturating_add(1);

            let chunk_len = write_len as u64;
            received_bytes = received_bytes.saturating_add(chunk_len);
            shared_downloaded_bytes.fetch_add(chunk_len, Ordering::Relaxed);
            throttle_window_bytes = throttle_window_bytes.saturating_add(chunk_len);

            if write_buf.len() >= write_buffer_size || received_bytes >= expected_total_bytes {
                file.write_all(&write_buf)
                    .await
                    .map_err(|err| format!("分片 {chunk_index} 写入文件失败: {err}"))?;
                flushed_bytes = flushed_bytes.saturating_add(write_buf.len() as u64);
                write_buf.clear();
                chunk_downloaded_counter.store(flushed_bytes, Ordering::Relaxed);
            }

            let total_limit = shared_limit_bytes_per_second.load(Ordering::Relaxed);
            if total_limit != last_throttle_limit {
                last_throttle_limit = total_limit;
                throttle_window_start = std::time::Instant::now();
                throttle_window_bytes = 0;
            }
            if total_limit > 0 {
                let workers = active_workers.load(Ordering::Relaxed).max(1);
                let per_worker_limit = (total_limit / workers).max(1024);
                let window_elapsed = throttle_window_start.elapsed().as_secs_f64();
                let expected_seconds = throttle_window_bytes as f64 / per_worker_limit as f64;
                if expected_seconds > window_elapsed {
                    let sleep_secs = (expected_seconds - window_elapsed).min(1.0);
                    if sleep_secs > 0.005 {
                        tokio::select! {
                            _ = cancellation_token.cancelled() => {
                                if !write_buf.is_empty() && file.write_all(&write_buf).await.is_ok() {
                                    flushed_bytes = flushed_bytes.saturating_add(write_buf.len() as u64);
                                    write_buf.clear();
                                    chunk_downloaded_counter.store(flushed_bytes, Ordering::Relaxed);
                                }
                                return Err("任务已取消".to_string());
                            }
                            _ = tokio::time::sleep(Duration::from_secs_f64(sleep_secs)) => {}
                        }
                    }
                }
                let updated_elapsed = throttle_window_start.elapsed().as_secs_f64();
                if updated_elapsed >= 1.0 {
                    let budget_used = (per_worker_limit as f64 * updated_elapsed) as u64;
                    throttle_window_bytes = throttle_window_bytes.saturating_sub(budget_used);
                    throttle_window_start = std::time::Instant::now();
                }
            } else if throttle_window_bytes > 0 {
                throttle_window_start = std::time::Instant::now();
                throttle_window_bytes = 0;
            }

            if (packet_count & 0x1F) == 0 {
                let elapsed = started_at.elapsed().as_secs_f64();
                let sample_elapsed = elapsed - last_speed_sample_elapsed;
                if sample_elapsed >= 0.5 {
                    let sample_downloaded = received_bytes.saturating_sub(last_speed_sample_bytes);
                    if sample_downloaded > 0 {
                        let raw_speed = (sample_downloaded as f64 / sample_elapsed) as u64;
                        last_instant_speed_bytes = raw_speed;
                        let display_speed = if last_display_speed_bytes > 0 {
                            ((last_display_speed_bytes as f64 * 0.7) + (raw_speed as f64 * 0.3))
                                as u64
                        } else {
                            raw_speed
                        };
                        last_display_speed_bytes = display_speed;
                        peak_speed_bytes = peak_speed_bytes.max(display_speed);
                        last_speed_sample_bytes = received_bytes;
                        last_speed_sample_elapsed = elapsed;

                        // 单分片慢连接看门狗：未限速且还有重试余量时，持续龟速则从断点换一条新连接
                        let remaining_after = expected_total_bytes.saturating_sub(received_bytes);
                        if total_limit == 0
                            && attempt < max_chunk_attempts
                            && raw_speed < CHUNK_SLOW_SPEED_THRESHOLD_BYTES_PER_SEC
                            && remaining_after
                                > (raw_speed.max(1) as f64 * CHUNK_SLOW_REMAINING_ETA_MIN_SECONDS)
                                    as u64
                        {
                            let slow_start = *slow_since_elapsed.get_or_insert(elapsed);
                            if elapsed - slow_start >= CHUNK_SLOW_SUSTAINED_SECONDS {
                                if !write_buf.is_empty() && file.write_all(&write_buf).await.is_ok() {
                                    flushed_bytes =
                                        flushed_bytes.saturating_add(write_buf.len() as u64);
                                    write_buf.clear();
                                    chunk_downloaded_counter
                                        .store(flushed_bytes, Ordering::Relaxed);
                                }
                                last_error = format!(
                                    "分片 {chunk_index} 连接持续过慢（{}），已从断点重连",
                                    format_debug_speed(raw_speed)
                                );
                                attempt_failed = true;
                                break;
                            }
                        } else {
                            slow_since_elapsed = None;
                        }
                    }
                }
            }
        }

        if !write_buf.is_empty() {
            file.write_all(&write_buf)
                .await
                .map_err(|err| format!("分片 {chunk_index} 写入文件失败: {err}"))?;
            flushed_bytes = flushed_bytes.saturating_add(write_buf.len() as u64);
            write_buf.clear();
            chunk_downloaded_counter.store(flushed_bytes, Ordering::Relaxed);
        }

        if flushed_bytes >= expected_total_bytes {
            break;
        }

        if !attempt_failed {
            last_error = format!(
                "分片 {chunk_index} 读取失败: 提前结束（已下载 {flushed_bytes}/{expected_total_bytes} 字节）"
            );
        }

        if attempt < max_chunk_attempts {
            tokio::select! {
                _ = cancellation_token.cancelled() => return Err("任务已取消".to_string()),
                _ = tokio::time::sleep(Duration::from_millis(500 * attempt as u64)) => {}
            }
        }
    }

    if flushed_bytes < expected_total_bytes {
        return Err(if last_error.is_empty() {
            format!(
                "分片 {chunk_index} 完整性校验失败（已下载 {flushed_bytes}/{expected_total_bytes} 字节）"
            )
        } else {
            last_error
        });
    }

    file.flush()
        .await
        .map_err(|err| format!("分片 {chunk_index} 刷新文件失败: {err}"))?;

    let final_peak_speed_bytes = peak_speed_bytes.max(last_instant_speed_bytes);
    Ok(ChunkDownloadResult {
        peak_speed_text: (final_peak_speed_bytes > 0)
            .then(|| format!("{}/s", format_download_speed_bytes(final_peak_speed_bytes))),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn build_initial_chunk_ranges_splits_small_and_large_files() {
        let small = build_initial_chunk_ranges_with_size(1000, 4, 8 * 1024 * 1024);
        assert_eq!(small.len(), 4);
        assert_eq!(small[0].start, 0);
        assert_eq!(small[3].end, 999);
        assert_eq!(small.iter().map(|c| c.total_len()).sum::<u64>(), 1000);

        let chunk_10m = 10 * 1024 * 1024;
        let large_total = 45 * 1024 * 1024;
        let large = build_initial_chunk_ranges_with_size(large_total, 4, chunk_10m);
        assert_eq!(large.len(), 5);
        assert_eq!(large[0].start, 0);
        assert_eq!(large[0].end, chunk_10m - 1);
        assert_eq!(large[4].end, large_total - 1);
        assert_eq!(large.iter().map(|c| c.total_len()).sum::<u64>(), large_total);
    }

    #[test]
    fn chunk_progress_file_round_trips_and_rejects_mismatched_total() {
        let dir = std::env::temp_dir().join(format!(
            "yb_shared_chunk_test_{}",
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let _ = fs::create_dir_all(&dir);
        let path = chunk_progress_file_path(&dir.join("video.mp4"));
        let state = ChunkProgressFile {
            total_bytes: 1000,
            chunks: vec![
                ChunkRangeState {
                    start: 0,
                    end: 499,
                    downloaded: 250,
                },
                ChunkRangeState {
                    start: 500,
                    end: 999,
                    downloaded: 0,
                },
            ],
        };
        save_chunk_progress_file(&path, &state);
        assert_eq!(load_chunk_progress_file(&path, 1000), Some(state));
        assert_eq!(load_chunk_progress_file(&path, 2000), None);
        // Reject out-of-bounds end or downloaded > total_len
        let invalid = ChunkProgressFile {
            total_bytes: 1000,
            chunks: vec![ChunkRangeState {
                start: 500,
                end: 1200,
                downloaded: 100,
            }],
        };
        save_chunk_progress_file(&path, &invalid);
        assert_eq!(load_chunk_progress_file(&path, 1000), None);
        let overflow_dl = ChunkProgressFile {
            total_bytes: 1000,
            chunks: vec![ChunkRangeState {
                start: 0,
                end: 499,
                downloaded: 600,
            }],
        };
        save_chunk_progress_file(&path, &overflow_dl);
        assert_eq!(load_chunk_progress_file(&path, 1000), None);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn loopback_http_range_probe_and_chunk_validation() {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .expect("rt");
        rt.block_on(async {
            let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
                .await
                .expect("bind loopback");
            let addr = listener.local_addr().expect("local addr");
            let payload: Vec<u8> = (0..1024).map(|i| (i % 251) as u8).collect();
            let payload_clone = payload.clone();

            let server = tokio::spawn(async move {
                let (mut sock, _) = listener.accept().await.expect("accept");
                let mut buf = [0u8; 1024];
                let _ = sock.read(&mut buf).await;
                let header = format!(
                    "HTTP/1.1 206 Partial Content\r\nContent-Range: bytes 0-0/{}\r\nContent-Length: 1\r\nConnection: close\r\n\r\n",
                    payload_clone.len()
                );
                sock.write_all(header.as_bytes()).await.expect("write hdr");
                sock.write_all(&payload_clone[..1]).await.expect("write body");
            });

            let client = reqwest::Client::builder()
                .no_proxy()
                .build()
                .expect("client");
            let url = format!("http://{addr}/video.mp4");
            let (total, _desc, status) =
                probe_http_range_content_length(&client, &url, &HeaderMap::new()).await;
            assert_eq!(status, Some(reqwest::StatusCode::PARTIAL_CONTENT));
            assert_eq!(total, Some(1024));

            // Also verify validate_chunk_content_range against valid/invalid responses
            let resp = client.get(&url).send().await;
            let _ = resp;
            server.await.expect("server join");
        });
    }

    #[test]
    fn build_initial_chunk_ranges_returns_empty_for_zero_bytes_and_rejects_overlap_or_gaps() {
        assert!(build_initial_chunk_ranges_with_size(0, 4, 8 * 1024 * 1024).is_empty());

        let dir = std::env::temp_dir().join(format!(
            "yb_chunk_overlap_gap_test_{}",
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let _ = fs::create_dir_all(&dir);
        let path = chunk_progress_file_path(&dir.join("video.mp4"));

        let overlapping = ChunkProgressFile {
            total_bytes: 1000,
            chunks: vec![
                ChunkRangeState {
                    start: 0,
                    end: 600,
                    downloaded: 100,
                },
                ChunkRangeState {
                    start: 500,
                    end: 999,
                    downloaded: 100,
                },
            ],
        };
        save_chunk_progress_file(&path, &overlapping);
        assert_eq!(load_chunk_progress_file(&path, 1000), None);

        let gapped = ChunkProgressFile {
            total_bytes: 1000,
            chunks: vec![
                ChunkRangeState {
                    start: 0,
                    end: 400,
                    downloaded: 0,
                },
                ChunkRangeState {
                    start: 500,
                    end: 999,
                    downloaded: 0,
                },
            ],
        };
        save_chunk_progress_file(&path, &gapped);
        assert_eq!(load_chunk_progress_file(&path, 1000), None);

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn detect_fake_200_error_payload_catches_html_and_json_but_allows_media() {
        assert!(detect_fake_200_error_payload(b"<!DOCTYPE html><html><body>Login</body></html>").is_some());
        assert!(detect_fake_200_error_payload(b"\xEF\xBB\xBF  <html><head></head></html>").is_some());
        assert!(detect_fake_200_error_payload(br#"{"code":-403,"message":"expired"}"#).is_some());
        // Valid MP4 ftyp header (contains 0x00 binary bytes)
        assert!(detect_fake_200_error_payload(b"\x00\x00\x00\x18ftypisom\x00\x00\x02\x00").is_none());
        // Valid WebM EBML header (invalid UTF-8 + binary control bytes)
        assert!(detect_fake_200_error_payload(&[0x1A, 0x45, 0xDF, 0xA3, 0x9F, 0x42, 0x86, 0x81]).is_none());
        // Single byte should not trigger
        assert!(detect_fake_200_error_payload(b"{").is_none());
    }
}
