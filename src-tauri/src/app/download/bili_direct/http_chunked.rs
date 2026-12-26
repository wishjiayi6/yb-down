use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use serde::{Deserialize, Serialize};
use tauri::AppHandle;
use tokio::fs as tokio_fs;
use tokio::io::{AsyncSeekExt, AsyncWriteExt};

use super::cdn_health::{
    classify_bili_probe_failover_error, resolve_bili_cdn_slow_threshold_bytes_per_sec,
    BILI_CDN_SLOW_SUSTAINED_SECONDS, BILI_CDN_SLOW_WARMUP_SECONDS,
};
use super::format_select::build_bilibili_direct_http_client;
use super::http_single::{
    download_bilibili_direct_stage_via_http, probe_bilibili_direct_exact_content_length_async,
};
use super::{
    format_bili_direct_debug_bytes, format_bili_direct_debug_speed,
    resolve_auto_bili_direct_connections, summarize_bili_direct_url, try_mark_file_sparse,
    BILI_DIRECT_DYNAMIC_CHUNK_SIZE, BILI_DIRECT_WRITE_BUFFER_SIZE,
};
use crate::app::download::ffmpeg_merge::{format_download_speed_bytes, format_eta_seconds};
use crate::app::download::runner_helpers::{
    append_bili_merge_debug_log, emit_direct_stage_progress,
};
use crate::app::download::speed_limit::resolve_runtime_speed_limit_bytes_per_second;
use crate::app::models::{DownloadRequest, DownloadTask};
use crate::app::runtime::{
    compute_task_average_speed, format_average_speed, normalize_elapsed_seconds_value,
    remove_process, take_control_action, update_max_speed,
};
use crate::app::state::DownloadStore;
use crate::app::BILI_USER_AGENT;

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

pub(super) fn build_initial_chunk_ranges(total_bytes: u64, num_connections: u8) -> Vec<ChunkRangeState> {
    let connections = (num_connections.max(1) as u64).min(total_bytes.max(1));
    // 大于「连接数 × 8 MiB」的大文件按固定 8 MiB 动态切片，避免单条慢连接造成尾部拖慢；
    // 中小文件仍按连接数等分，确保并发连接都能吃满。
    if total_bytes > BILI_DIRECT_DYNAMIC_CHUNK_SIZE.saturating_mul(connections) {
        let mut chunks = Vec::new();
        let mut start = 0_u64;
        while start < total_bytes {
            let end = start
                .saturating_add(BILI_DIRECT_DYNAMIC_CHUNK_SIZE)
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

pub(super) fn load_chunk_progress_file(path: &Path, expected_total_bytes: u64) -> Option<ChunkProgressFile> {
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
    valid.then_some(state)
}

pub(super) fn save_chunk_progress_file(path: &Path, state: &ChunkProgressFile) {
    if let Ok(content) = serde_json::to_string(state) {
        let _ = fs::write(path, content);
    }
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

pub(super) fn resolve_bili_chunk_referer(task: &DownloadTask) -> String {
    if task.url.starts_with("https://www.bilibili.com/")
        || task.url.starts_with("https://m.bilibili.com/")
    {
        task.url.clone()
    } else {
        "https://www.bilibili.com/".to_string()
    }
}

/// 通过多连接分片方式执行 B 站直链下载的单个阶段。
/// 将文件按字节范围拆分为 N 个分片，使用 tokio 并行下载，所有分片写入同一个预分配文件，
/// 并通过 `.chunks.json` 持久化各分片断点进度，支持安全暂停与断点续传。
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
            build_initial_chunk_ranges(total_bytes, num_connections)
        }
    } else {
        build_initial_chunk_ranges(total_bytes, num_connections)
    };

    if !resumed {
        // 预分配稀疏文件并立即写入初始断点状态，避免 NTFS 高偏移同步零填充锁，同时防止中途退回单连接时误判已完成
        let prealloc_path = output_path.to_path_buf();
        tokio::task::spawn_blocking(move || -> Result<(), String> {
            let std_file = std::fs::OpenOptions::new()
                .write(true)
                .create(true)
                .truncate(true)
                .open(&prealloc_path)
                .map_err(|err| format!("打开输出文件失败: {err}"))?;
            #[cfg(target_os = "windows")]
            try_mark_file_sparse(&std_file);
            std_file
                .set_len(total_bytes)
                .map_err(|err| format!("预分配文件失败: {err}"))?;
            Ok(())
        })
        .await
        .map_err(|err| format!("预分配文件任务异常: {err}"))??;
        save_chunk_progress_file(
            &progress_file_path,
            &ChunkProgressFile {
                total_bytes,
                chunks: initial_chunks.clone(),
            },
        );
    }

    let initial_downloaded_bytes: u64 = initial_chunks.iter().map(|chunk| chunk.downloaded).sum();

    // 构建待下载切片队列，由固定数量的工作协程动态领取，彻底消除静态等分尾部慢片拖累
    let pending_indices: std::collections::VecDeque<usize> = initial_chunks
        .iter()
        .enumerate()
        .filter_map(|(index, chunk)| (!chunk.is_complete()).then_some(index))
        .collect();
    let worker_count = (num_connections.max(1) as usize).min(pending_indices.len());

    append_bili_merge_debug_log(
        task,
        format!(
            "[direct] stage={stage_label} chunked_start resumed={resumed} initial_downloaded={} total_bytes={} slices={} connections={} url={}",
            format_bili_direct_debug_bytes(initial_downloaded_bytes),
            format_bili_direct_debug_bytes(total_bytes),
            initial_chunks.len(),
            worker_count,
            summarize_bili_direct_url(url)
        ),
    );

    // 共享的进度计数器、每分片已下载计数、动态限速、待领切片队列及活跃协程计数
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

    let referer = resolve_bili_chunk_referer(task);

    // 启动 worker_count 个常驻工作协程，动态从队列领取下一个未完成切片
    let mut handles: Vec<Option<tokio::task::JoinHandle<Result<ChunkDownloadResult, String>>>> =
        Vec::with_capacity(worker_count);
    let mut worker_done: Vec<bool> = vec![false; worker_count];
    let mut completed_workers: usize = 0;

    for _worker_idx in 0..worker_count {
        let url = url.to_owned();
        let referer = referer.clone();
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
                let mut write_buf: Vec<u8> = Vec::with_capacity(BILI_DIRECT_WRITE_BUFFER_SIZE);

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
                    match download_single_chunk(
                        &client,
                        chunk_index,
                        &url,
                        &referer,
                        &mut file,
                        &mut write_buf,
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

    // 进度监控循环：定期汇总所有分片的下载进度、刷新动态限速并持久化断点
    let mut last_display_speed_bytes = 0_u64;
    let mut last_speed_sample_bytes = initial_downloaded_bytes;
    let mut last_speed_sample_elapsed = 0.0_f64;
    let mut slow_since_elapsed = None::<f64>;
    let mut last_instant_speed_bytes = 0_u64;
    let mut overall_peak_speed_text = None::<String>;
    let mut progress_monitor_started = false;
    let mut last_progress_persist_elapsed = 0.0_f64;

    loop {
        // 优先检查取消/暂停信号，防止工作协程先响应取消退出后被误包装为「分片下载失败: 任务已取消」
        if cancellation_token.is_cancelled() {
            stop_workers_gracefully(&stage_token, &mut handles).await;
            save_chunk_progress_file(
                &progress_file_path,
                &snapshot_chunk_progress(&shared_chunks, &chunk_downloaded_counters),
            );
            let _ = remove_process(store, &task.id).await;
            let action = take_control_action(store, &task.id).await?;
            if matches!(action.as_deref(), Some("paused")) {
                return Err("任务已暂停".to_string());
            }
            return Err("任务已取消".to_string());
        }

        // 检查是否有工作协程完成了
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
                            save_chunk_progress_file(
                                &progress_file_path,
                                &snapshot_chunk_progress(&shared_chunks, &chunk_downloaded_counters),
                            );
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
                            save_chunk_progress_file(
                                &progress_file_path,
                                &snapshot_chunk_progress(&shared_chunks, &chunk_downloaded_counters),
                            );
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

        // 实时刷新动态限速（限速在各工作协程内部执行，监控循环绝不阻塞）
        let runtime_limit = resolve_runtime_speed_limit_bytes_per_second(store, request)
            .await
            .unwrap_or(0);
        shared_limit_bytes_per_second.store(runtime_limit, Ordering::Relaxed);

        // 检查取消/暂停
        if cancellation_token.is_cancelled() {
            stop_workers_gracefully(&stage_token, &mut handles).await;
            save_chunk_progress_file(
                &progress_file_path,
                &snapshot_chunk_progress(&shared_chunks, &chunk_downloaded_counters),
            );
            let _ = remove_process(store, &task.id).await;
            let action = take_control_action(store, &task.id).await?;
            if matches!(action.as_deref(), Some("paused")) {
                return Err("任务已暂停".to_string());
            }
            return Err("任务已取消".to_string());
        }
        if let Some(action) = take_control_action(store, &task.id).await? {
            stop_workers_gracefully(&stage_token, &mut handles).await;
            save_chunk_progress_file(
                &progress_file_path,
                &snapshot_chunk_progress(&shared_chunks, &chunk_downloaded_counters),
            );
            let _ = remove_process(store, &task.id).await;
            if action == "paused" {
                return Err("任务已暂停".to_string());
            }
            if action == "cancelled" {
                return Err("任务已取消".to_string());
            }
        }

        // 首次进度上报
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
                        "正在分片断点续传"
                    } else {
                        "正在分片下载"
                    }
                ),
                Some(
                    normalize_elapsed_seconds_value(task.elapsed_seconds)
                        .saturating_add(started_at.elapsed().as_secs()),
                ),
            );
        }

        // 计算当前总下载进度
        let current_downloaded = shared_downloaded_bytes
            .load(Ordering::Relaxed)
            .min(total_bytes);
        let elapsed = started_at.elapsed().as_secs_f64();

        // 每秒持久化一次各分片断点进度
        if elapsed - last_progress_persist_elapsed >= 1.0 {
            last_progress_persist_elapsed = elapsed;
            save_chunk_progress_file(
                &progress_file_path,
                &snapshot_chunk_progress(&shared_chunks, &chunk_downloaded_counters),
            );
        }

        // 速度计算（仅统计本次运行的增量字节）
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

        if allow_slow_failover
            && elapsed >= BILI_CDN_SLOW_WARMUP_SECONDS
            && current_downloaded < total_bytes
        {
            let slow_threshold = resolve_bili_cdn_slow_threshold_bytes_per_sec(store).await;
            let user_limit_allows_slow_check =
                runtime_limit == 0 || runtime_limit > slow_threshold * 2;
            if user_limit_allows_slow_check && speed_bytes < slow_threshold {
                let since = *slow_since_elapsed.get_or_insert(elapsed);
                if elapsed - since >= BILI_CDN_SLOW_SUSTAINED_SECONDS {
                    stop_workers_gracefully(&stage_token, &mut handles).await;
                    save_chunk_progress_file(
                        &progress_file_path,
                        &snapshot_chunk_progress(&shared_chunks, &chunk_downloaded_counters),
                    );
                    return Err(format!(
                        "当前 CDN 节点限速过慢（{}/s），自动切换备用节点",
                        format_download_speed_bytes(speed_bytes)
                    ));
                }
            } else {
                slow_since_elapsed = None;
            }
        } else {
            slow_since_elapsed = None;
        }

        // 进度计算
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
            &format!("{stage_label}，正在分片下载（{worker_count}连接）"),
            Some(
                normalize_elapsed_seconds_value(task.elapsed_seconds)
                    .saturating_add(started_at.elapsed().as_secs()),
            ),
        );

        // 短暂等待后再次检查（支持取消信号立即唤醒）
        tokio::select! {
            _ = cancellation_token.cancelled() => {}
            _ = tokio::time::sleep(Duration::from_millis(200)) => {}
        }
    }

    // 二次校验所有分片的真实落盘字节之和，确保无缺失后再清理断点元数据文件
    let verified_flushed_total: u64 = chunk_downloaded_counters
        .iter()
        .map(|counter| counter.load(Ordering::Relaxed))
        .sum();
    if verified_flushed_total < total_bytes {
        save_chunk_progress_file(
            &progress_file_path,
            &snapshot_chunk_progress(&shared_chunks, &chunk_downloaded_counters),
        );
        return Err(format!(
            "分片完整性校验失败: 实际落盘 {verified_flushed_total}/{total_bytes} 字节"
        ));
    }

    // 所有分片均已校验通过，清理断点元数据文件
    let _ = fs::remove_file(&progress_file_path);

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
            format_bili_direct_debug_bytes(final_downloaded),
            format_bili_direct_debug_speed(average_speed),
            finished_elapsed,
            worker_count
        ),
    );
    Ok(overall_peak_speed_text)
}

/// 下载单个字节范围分片，写入预分配文件的对应位置。
/// 支持单片内自动断点重试（最多 3 次）、严格 HTTP 206 与 Content-Range 校验、
/// 仅在真实落盘后更新断点计数，以及协程内实时限速。
#[allow(clippy::too_many_arguments)]
pub(super) async fn download_single_chunk(
    client: &reqwest::Client,
    chunk_index: usize,
    url: &str,
    referer: &str,
    file: &mut tokio_fs::File,
    write_buf: &mut Vec<u8>,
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
    const MAX_CHUNK_ATTEMPTS: usize = 3;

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
    for attempt in 1..=MAX_CHUNK_ATTEMPTS {
        if cancellation_token.is_cancelled() {
            return Err("任务已取消".to_string());
        }

        let current_start = range_start.saturating_add(flushed_bytes);
        if current_start > range_end {
            break;
        }
        received_bytes = flushed_bytes;

        // 不向 B 站 CDN 携带 Cookie，仅带视频页 Referer 与 User-Agent，降低 403 风险
        let request_builder = client
            .get(url)
            .header("Referer", referer)
            .header("User-Agent", BILI_USER_AGENT)
            .header(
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
                        if attempt < MAX_CHUNK_ATTEMPTS {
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
        if status == reqwest::StatusCode::FORBIDDEN || status == reqwest::StatusCode::NOT_FOUND {
            return Err(format!("分片 {chunk_index} 响应异常: {status}"));
        }
        // 严格校验 HTTP 206 与 Content-Range 起始偏移，防止服务端忽略或错位返回 Range 导致写坏文件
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
        let mut throttle_window_start = std::time::Instant::now();
        let mut throttle_window_bytes = 0_u64;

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
                chunk = response.chunk() => {
                    match chunk {
                        Ok(chunk) => chunk,
                        Err(err) => {
                            if !write_buf.is_empty() && file.write_all(&write_buf).await.is_ok() {
                                flushed_bytes = flushed_bytes.saturating_add(write_buf.len() as u64);
                                write_buf.clear();
                                chunk_downloaded_counter.store(flushed_bytes, Ordering::Relaxed);
                            } else {
                                write_buf.clear();
                            }
                            last_error = format!("分片 {chunk_index} 读取失败: {err}");
                            attempt_failed = true;
                            break;
                        }
                    }
                }
            };

            let Some(chunk) = chunk else {
                break;
            };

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

            // 攒满 512 KB 缓冲或到达分片末尾时才落盘，并仅在 write_all 成功后更新持久化断点计数
            if write_buf.len() >= BILI_DIRECT_WRITE_BUFFER_SIZE
                || received_bytes >= expected_total_bytes
            {
                file.write_all(&write_buf)
                    .await
                    .map_err(|err| format!("分片 {chunk_index} 写入文件失败: {err}"))?;
                flushed_bytes = flushed_bytes.saturating_add(write_buf.len() as u64);
                write_buf.clear();
                chunk_downloaded_counter.store(flushed_bytes, Ordering::Relaxed);
            }

            // 工作协程内动态限速（按当前活跃分片数均分总带宽上限）
            let total_limit = shared_limit_bytes_per_second.load(Ordering::Relaxed);
            if total_limit > 0 {
                let workers = active_workers.load(Ordering::Relaxed).max(1);
                let per_worker_limit = (total_limit / workers).max(16 * 1024);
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
                if window_elapsed >= 1.0 {
                    throttle_window_start = std::time::Instant::now();
                    throttle_window_bytes = 0;
                }
            } else if throttle_window_bytes > 0 {
                throttle_window_start = std::time::Instant::now();
                throttle_window_bytes = 0;
            }

            // 分片内速度计算：每 32 个包（约 512 KB）才采样一次整数峰值，避免热路径字符串分配与解析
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

        if attempt < MAX_CHUNK_ATTEMPTS {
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
        // 自动模式下：若估算大小明显 <= 5 MiB 直接走单连接，避免额外 Range 探测；
        // 若估算大小 > 5 MiB 或未知（例如合集/批量任务），先 Range 探测再按精确体积自动分配连接数。
        None => stream_total_bytes
            .filter(|&v| v > 0)
            .map(|est| resolve_auto_bili_direct_connections(est) > 1)
            .unwrap_or(true),
    };

    let client = build_bilibili_direct_http_client(request)?;
    let referer = resolve_bili_chunk_referer(task);

    // 多连接分片下载条件：允许分片且能通过 Range 探测到精确的 HTTP Content-Length
    // （避免直接使用码率估算体积，防止分片越界 416 或尾部截断）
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

    // 回退到单连接模式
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
