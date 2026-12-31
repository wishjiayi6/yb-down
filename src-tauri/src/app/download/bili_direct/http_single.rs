use std::path::Path;

use tauri::AppHandle;
use tokio::fs as tokio_fs;
use tokio::io::{AsyncWriteExt, BufWriter};

use super::cdn_health::{
    resolve_bili_cdn_slow_threshold_bytes_per_sec, send_bilibili_direct_request,
    BILI_CDN_SLOW_SUSTAINED_SECONDS, BILI_CDN_SLOW_WARMUP_SECONDS,
};
use super::{
    format_bili_direct_debug_bytes, format_bili_direct_debug_speed, summarize_bili_direct_url,
    BILI_DIRECT_WRITE_BUFFER_SIZE,
};
use crate::app::download::ffmpeg_merge::{format_download_speed_bytes, format_eta_seconds};
use crate::app::download::http_chunked::detect_fake_200_error_payload;
use crate::app::download::runner_helpers::{
    append_bili_merge_debug_log, emit_direct_stage_progress,
};
use crate::app::download::speed_limit::resolve_runtime_speed_limit_bytes_per_second;
use crate::app::models::{DownloadRequest, DownloadTask};
use crate::app::runtime::{
    compute_task_average_speed, format_average_speed, normalize_elapsed_seconds_value,
    remove_process, take_control_action,
};
use crate::app::state::DownloadStore;
use crate::app::BILI_USER_AGENT;

/// 通过 HTTP 执行 B 站直链下载的单个阶段，并处理续传、限速与进度上报。
pub(super) async fn download_bilibili_direct_stage_via_http(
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
    cookie_header: Option<&str>,
    cancellation_token: &tokio_util::sync::CancellationToken,
    allow_slow_failover: bool,
) -> Result<Option<String>, String> {
    if let Some(parent) = output_path.parent() {
        tokio_fs::create_dir_all(parent)
            .await
            .map_err(|err| format!("创建输出目录失败: {err}"))?;
    }

    let existing_bytes = tokio_fs::metadata(output_path)
        .await
        .ok()
        .map(|metadata| metadata.len())
        .unwrap_or(0);
    append_bili_merge_debug_log(
        task,
        format!(
            "[direct] stage={stage_label} start output={} existing_bytes={} url={}",
            output_path.display(),
            format_bili_direct_debug_bytes(existing_bytes),
            summarize_bili_direct_url(url)
        ),
    );

    let (mut response, mut resumed, mut restarted, mut total_bytes, already_completed) = tokio::select! {
        _ = cancellation_token.cancelled() => {
            let _ = remove_process(store, &task.id).await;
            let action = take_control_action(store, &task.id).await?;
            if matches!(action.as_deref(), Some("paused")) {
                return Err("任务已暂停".to_string());
            }
            return Err("任务已取消".to_string());
        }
        res = open_bilibili_direct_stage_response(
            app,
            store,
            task,
            client,
            stage_label,
            base_downloaded_bytes,
            progress_offset,
            progress_span,
            url,
            existing_bytes,
            cookie_header,
        ) => res?,
    };
    if already_completed {
        return Ok(None);
    }
    append_bili_merge_debug_log(
        task,
        format!(
            "[direct] stage={stage_label} transfer_mode resumed={} restarted={} total_bytes={}",
            resumed,
            restarted,
            total_bytes
                .map(format_bili_direct_debug_bytes)
                .unwrap_or_else(|| "unknown".to_string())
        ),
    );
    let raw_file = if resumed {
        tokio_fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(output_path)
            .await
            .map_err(|err| format!("打开续传文件失败: {err}"))?
    } else {
        tokio_fs::File::create(output_path)
            .await
            .map_err(|err| format!("创建临时文件失败: {err}"))?
    };
    let mut file = BufWriter::with_capacity(BILI_DIRECT_WRITE_BUFFER_SIZE, raw_file);
    let mut downloaded_bytes = if resumed { existing_bytes } else { 0 };
    let started_at = std::time::Instant::now();
    let initial_stage_message = if resumed {
        format!("{stage_label}，正在断点续传")
    } else if restarted {
        format!("{stage_label}，服务器不支持续传，已重新下载")
    } else {
        format!("{stage_label}，正在下载")
    };
    append_bili_merge_debug_log(
        task,
        format!(
            "[direct] stage={stage_label} initial_state downloaded_bytes={} message={}",
            format_bili_direct_debug_bytes(downloaded_bytes),
            initial_stage_message
        ),
    );

    emit_direct_stage_progress(
        app,
        store,
        task,
        if restarted {
            progress_offset
        } else if let Some(total) = total_bytes.filter(|value| *value > 0) {
            progress_offset
                + (downloaded_bytes as f64 / total as f64).clamp(0.0, 1.0) * progress_span
        } else {
            progress_offset
        },
        Some(base_downloaded_bytes.saturating_add(downloaded_bytes)),
        None,
        compute_task_average_speed(task),
        None,
        &initial_stage_message,
        Some(
            normalize_elapsed_seconds_value(task.elapsed_seconds)
                .saturating_add(started_at.elapsed().as_secs()),
        ),
    );

    let mut last_speed_sample_downloaded_bytes = downloaded_bytes;
    let mut last_speed_sample_elapsed_seconds = 0.0_f64;
    let mut last_instant_speed_bytes = 0_u64;
    let mut last_display_speed_bytes = 0_u64;
    let mut peak_speed_bytes = 0_u64;
    let mut read_retry_attempted = false;
    let mut first_packet_checked = false;
    let mut last_housekeeping_elapsed = -1.0_f64;
    let mut slow_since_elapsed = None::<f64>;
    let mut cached_limit_bytes_per_second =
        resolve_runtime_speed_limit_bytes_per_second(store, request).await;
    let mut throttle_window_start = std::time::Instant::now();
    let mut throttle_window_bytes = 0_u64;
    let mut last_throttle_limit = cached_limit_bytes_per_second;
    loop {
        let chunk = tokio::select! {
            _ = cancellation_token.cancelled() => {
                let _ = file.flush().await;
                let _ = remove_process(store, &task.id).await;
                let action = take_control_action(store, &task.id).await?;
                if matches!(action.as_deref(), Some("paused")) {
                    return Err("任务已暂停".to_string());
                }
                return Err("任务已取消".to_string());
            }
            chunk = response.chunk() => {
                match chunk {
                    Ok(chunk) => chunk,
                    Err(err) => {
                        let error = format!("读取 B 站直连资源失败 {err}");
                        if !read_retry_attempted && should_retry_bilibili_direct_read_error(&error) {
                            read_retry_attempted = true;
                            append_bili_merge_debug_log(
                                task,
                                format!(
                                    "[direct] stage={stage_label} read_retry current_bytes={} reason={}",
                                    format_bili_direct_debug_bytes(downloaded_bytes),
                                    error
                                ),
                            );
                            file.flush()
                                .await
                                .map_err(|flush_err| format!("刷新文件失败: {flush_err}"))?;
                            drop(file);
                            let (
                                reopened_response,
                                retry_resumed,
                                retry_restarted,
                                retry_total_bytes,
                                retry_already_completed,
                            ) = tokio::select! {
                                _ = cancellation_token.cancelled() => {
                                    let _ = remove_process(store, &task.id).await;
                                    let action = take_control_action(store, &task.id).await?;
                                    if matches!(action.as_deref(), Some("paused")) {
                                        return Err("任务已暂停".to_string());
                                    }
                                    if matches!(action.as_deref(), Some("restarting")) {
                                        return Err("任务已重启".to_string());
                                    }
                                    return Err("任务已取消".to_string());
                                }
                                res = open_bilibili_direct_stage_response(
                                    app,
                                    store,
                                    task,
                                    client,
                                    stage_label,
                                    base_downloaded_bytes,
                                    progress_offset,
                                    progress_span,
                                    url,
                                    downloaded_bytes,
                                    cookie_header,
                                ) => res?,
                            };
                            if retry_already_completed {
                                return Ok((peak_speed_bytes > 0).then(|| {
                                    format!("{}/s", format_download_speed_bytes(peak_speed_bytes))
                                }));
                            }
                            response = reopened_response;
                            resumed = retry_resumed;
                            restarted = retry_restarted;
                            if retry_total_bytes.is_some() {
                                total_bytes = retry_total_bytes;
                            }
                            let reopened_raw = if retry_resumed {
                                tokio_fs::OpenOptions::new()
                                    .create(true)
                                    .append(true)
                                    .open(output_path)
                                    .await
                                    .map_err(|open_err| format!("打开续传文件失败: {open_err}"))?
                            } else {
                                tokio_fs::File::create(output_path)
                                    .await
                                    .map_err(|open_err| format!("创建临时文件失败: {open_err}"))?
                            };
                            if !retry_resumed && retry_restarted {
                                downloaded_bytes = 0;
                                last_speed_sample_downloaded_bytes = 0;
                                last_speed_sample_elapsed_seconds = 0.0;
                                last_instant_speed_bytes = 0;
                                last_display_speed_bytes = 0;
                            }
                            file = BufWriter::with_capacity(
                                BILI_DIRECT_WRITE_BUFFER_SIZE,
                                reopened_raw,
                            );
                            first_packet_checked = false;
                            continue;
                        }
                        let _ = file.flush().await;
                        return Err(error);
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
                let _ = file.flush().await;
                return Err(format!("读取 B 站直连资源失败: {reason}"));
            }
        }

        file.write_all(&chunk)
            .await
            .map_err(|err| format!("写入临时文件失败: {err}"))?;
        downloaded_bytes = downloaded_bytes.saturating_add(chunk.len() as u64);

        // 仅按 200ms 节奏刷新限速/控制状态/进度，避免每 16 KB 网络包都加两次异步锁和格式化字符串
        let elapsed = started_at.elapsed().as_secs_f64();
        let should_run_housekeeping =
            last_housekeeping_elapsed < 0.0 || elapsed - last_housekeeping_elapsed >= 0.2;

        if should_run_housekeeping {
            last_housekeeping_elapsed = elapsed;
            cached_limit_bytes_per_second =
                resolve_runtime_speed_limit_bytes_per_second(store, request).await;

            if let Some(action) = take_control_action(store, &task.id).await? {
                let _ = file.flush().await;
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
        }

        if let Some(limit_bytes_per_second) = cached_limit_bytes_per_second {
            if last_throttle_limit != Some(limit_bytes_per_second) {
                last_throttle_limit = Some(limit_bytes_per_second);
                throttle_window_start = std::time::Instant::now();
                throttle_window_bytes = 0;
            }
            throttle_window_bytes = throttle_window_bytes.saturating_add(chunk.len() as u64);
            let window_elapsed = throttle_window_start.elapsed().as_secs_f64();
            let expected_seconds = throttle_window_bytes as f64 / limit_bytes_per_second as f64;
            if expected_seconds > window_elapsed {
                let sleep_seconds = (expected_seconds - window_elapsed).min(1.0);
                if sleep_seconds.is_finite() && sleep_seconds > 0.005 {
                    tokio::select! {
                        _ = cancellation_token.cancelled() => {
                            let _ = file.flush().await;
                            let _ = remove_process(store, &task.id).await;
                            let action = take_control_action(store, &task.id).await?;
                            if matches!(action.as_deref(), Some("paused")) {
                                return Err("任务已暂停".to_string());
                            }
                            if matches!(action.as_deref(), Some("restarting")) {
                                return Err("任务已重启".to_string());
                            }
                            return Err("任务已取消".to_string());
                        }
                        _ = tokio::time::sleep(std::time::Duration::from_secs_f64(sleep_seconds)) => {}
                    }
                }
            }
            let updated_elapsed = throttle_window_start.elapsed().as_secs_f64();
            if updated_elapsed >= 1.0 {
                let budget_used = (limit_bytes_per_second as f64 * updated_elapsed) as u64;
                throttle_window_bytes = throttle_window_bytes.saturating_sub(budget_used);
                throttle_window_start = std::time::Instant::now();
            }
        } else {
            last_throttle_limit = None;
            throttle_window_bytes = 0;
            throttle_window_start = std::time::Instant::now();
        }

        if !should_run_housekeeping {
            continue;
        }

        let average_speed_bytes = if elapsed > 0.0 {
            ((downloaded_bytes.saturating_sub(if resumed { existing_bytes } else { 0 })) as f64
                / elapsed) as u64
        } else {
            0
        };
        let sample_elapsed = elapsed - last_speed_sample_elapsed_seconds;
        let sample_downloaded = downloaded_bytes.saturating_sub(last_speed_sample_downloaded_bytes);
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
                    (((last_display_speed_bytes as f64) * 0.7) + ((raw_speed_bytes as f64) * 0.3))
                        as u64
                } else {
                    raw_speed_bytes
                }
            } else {
                average_speed_bytes
            }
        };
        last_display_speed_bytes = speed_bytes;
        peak_speed_bytes = peak_speed_bytes.max(speed_bytes);
        if sample_downloaded >= 512 * 1024 || (sample_downloaded > 0 && sample_elapsed >= 1.0) {
            last_speed_sample_downloaded_bytes = downloaded_bytes;
            last_speed_sample_elapsed_seconds = elapsed;
        }
        if allow_slow_failover && elapsed >= BILI_CDN_SLOW_WARMUP_SECONDS {
            let slow_threshold = resolve_bili_cdn_slow_threshold_bytes_per_sec(store).await;
            let user_limit_allows_slow_check = cached_limit_bytes_per_second
                .is_none_or(|limit| limit > slow_threshold * 2);
            if user_limit_allows_slow_check && speed_bytes < slow_threshold {
                let since = *slow_since_elapsed.get_or_insert(elapsed);
                if elapsed - since >= BILI_CDN_SLOW_SUSTAINED_SECONDS {
                    let _ = file.flush().await;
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
        let speed = if speed_bytes > 0 {
            Some(format!("{}/s", format_download_speed_bytes(speed_bytes)))
        } else {
            None
        };
        let overall_downloaded_bytes = base_downloaded_bytes.saturating_add(downloaded_bytes);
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
        let (progress, eta) = if let Some(total) = total_bytes.filter(|value| *value > 0) {
            let percent = (downloaded_bytes as f64 / total as f64).clamp(0.0, 1.0) * 100.0;
            let eta = if speed_bytes > 0 && downloaded_bytes < total {
                let remain_seconds =
                    ((total - downloaded_bytes) as f64 / speed_bytes as f64).ceil() as u64;
                Some(format_eta_seconds(remain_seconds))
            } else {
                None
            };
            (progress_offset + percent * progress_span / 100.0, eta)
        } else {
            let stepped = progress_offset
                + (downloaded_bytes as f64 / (8.0 * 1024.0 * 1024.0)).min(progress_span);
            (stepped.min(progress_offset + progress_span), None)
        };
        let progress_stage_message = if resumed {
            format!("{stage_label}，正在断点续传")
        } else if restarted {
            format!("{stage_label}，服务器不支持续传，已重新下载")
        } else {
            format!("{stage_label}，正在下载")
        };
        emit_direct_stage_progress(
            app,
            store,
            task,
            progress,
            Some(base_downloaded_bytes.saturating_add(downloaded_bytes)),
            speed,
            average_speed,
            eta,
            &progress_stage_message,
            Some(
                normalize_elapsed_seconds_value(task.elapsed_seconds)
                    .saturating_add(started_at.elapsed().as_secs()),
            ),
        );
    }

    file.flush()
        .await
        .map_err(|err| format!("刷新文件失败: {err}"))?;
    if let Some(expected_total) = total_bytes.filter(|value| *value > 0) {
        if downloaded_bytes < expected_total {
            return Err(format!(
                "读取 B 站直连资源失败：流提前结束，文件不完整 ({downloaded_bytes}/{expected_total})"
            ));
        }
    }
    let finished_elapsed = started_at.elapsed().as_secs_f64();
    let average_speed = if finished_elapsed > 0.0 {
        (downloaded_bytes.saturating_sub(if resumed { existing_bytes } else { 0 }) as f64
            / finished_elapsed) as u64
    } else {
        0
    };
    append_bili_merge_debug_log(
        task,
        format!(
            "[direct] stage={stage_label} finished downloaded={} effective_downloaded={} average_speed={} elapsed={:.3}s",
            format_bili_direct_debug_bytes(downloaded_bytes),
            format_bili_direct_debug_bytes(
                downloaded_bytes.saturating_sub(if resumed { existing_bytes } else { 0 })
            ),
            format_bili_direct_debug_speed(average_speed),
            finished_elapsed
        ),
    );
    Ok((peak_speed_bytes > 0)
        .then(|| format!("{}/s", format_download_speed_bytes(peak_speed_bytes))))
}

/// 发送 1 字节 Range 请求探测 B 站直连流的精确 HTTP 文件大小（不携带 Cookie/Origin，降低 CDN 403 风险）。
pub(super) async fn probe_bilibili_direct_exact_content_length_async(
    client: &reqwest::Client,
    url: &str,
    referer: &str,
) -> (Option<u64>, String, Option<reqwest::StatusCode>) {
    let response = match client
        .get(url)
        .header(reqwest::header::REFERER, referer)
        .header(reqwest::header::USER_AGENT, BILI_USER_AGENT)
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

/// 从 `Content-Range` 响应头（支持 `bytes 0-0/1234` 与 `bytes */1234`）中解析资源总大小。
pub(super) fn parse_content_range_total(response: &reqwest::Response) -> Option<u64> {
    let header = response.headers().get(reqwest::header::CONTENT_RANGE)?;
    let value = header.to_str().ok()?.trim();
    let (_, total) = value.rsplit_once('/')?;
    total.trim().parse::<u64>().ok()
}

pub(super) async fn open_bilibili_direct_stage_response(
    app: &AppHandle,
    store: &DownloadStore,
    task: &DownloadTask,
    client: &reqwest::Client,
    stage_label: &str,
    base_downloaded_bytes: u64,
    progress_offset: f64,
    progress_span: f64,
    url: &str,
    existing_bytes: u64,
    cookie_header: Option<&str>,
) -> Result<(reqwest::Response, bool, bool, Option<u64>, bool), String> {
    append_bili_merge_debug_log(
        task,
        format!(
            "[direct] stage={stage_label} request range={} cookie_present={}",
            if existing_bytes > 0 {
                format!("bytes={existing_bytes}-")
            } else {
                "none".to_string()
            },
            cookie_header
                .map(str::trim)
                .is_some_and(|value| !value.is_empty())
        ),
    );

    let response = send_bilibili_direct_request(
        app,
        store,
        task,
        client,
        stage_label,
        url,
        (existing_bytes > 0).then_some(existing_bytes),
        cookie_header,
        "",
    )
    .await?;
    let status = response.status();
    let response_content_length = response.content_length();
    let response_content_range = response
        .headers()
        .get(reqwest::header::CONTENT_RANGE)
        .and_then(|value| value.to_str().ok())
        .unwrap_or("-");
    let response_server = response
        .headers()
        .get(reqwest::header::SERVER)
        .and_then(|value| value.to_str().ok())
        .unwrap_or("-");
    append_bili_merge_debug_log(
        task,
        format!(
            "[direct] stage={stage_label} response status={} content_length={} content_range={} server={}",
            status,
            response_content_length
                .map(format_bili_direct_debug_bytes)
                .unwrap_or_else(|| "unknown".to_string()),
            response_content_range,
            response_server
        ),
    );

    if status == reqwest::StatusCode::RANGE_NOT_SATISFIABLE && existing_bytes > 0 {
        if let Some(total_bytes) =
            parse_range_not_satisfiable_total(&response).filter(|total| existing_bytes == *total)
        {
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
            append_bili_merge_debug_log(
                task,
                format!(
                    "[direct] stage={stage_label} skip_completed existing_bytes={} total_bytes={}",
                    format_bili_direct_debug_bytes(existing_bytes),
                    format_bili_direct_debug_bytes(total_bytes)
                ),
            );
            return Ok((response, true, false, Some(total_bytes), true));
        }

        append_bili_merge_debug_log(
            task,
            format!(
                "[direct] stage={stage_label} range_416 existing_bytes={} retry_without_range=true",
                format_bili_direct_debug_bytes(existing_bytes)
            ),
        );
        let fallback_response = send_bilibili_direct_request(
            app,
            store,
            task,
            client,
            stage_label,
            url,
            None,
            cookie_header,
            ":fallback",
        )
        .await?;
        append_bili_merge_debug_log(
            task,
            format!(
                "[direct] stage={stage_label} fallback_response status={} content_length={} content_range={}",
                fallback_response.status(),
                fallback_response
                    .content_length()
                    .map(format_bili_direct_debug_bytes)
                    .unwrap_or_else(|| "unknown".to_string()),
                fallback_response
                    .headers()
                    .get(reqwest::header::CONTENT_RANGE)
                    .and_then(|value| value.to_str().ok())
                    .unwrap_or("-")
            ),
        );
        let fallback_status = fallback_response.status();
        if !fallback_status.is_success() {
            return Err(format!("B 站直连资源响应异常: {fallback_status}"));
        }

        if let Some(total_bytes) = fallback_response
            .content_length()
            .filter(|total| existing_bytes == *total)
        {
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
            append_bili_merge_debug_log(
                task,
                format!(
                    "[direct] stage={stage_label} skip_completed_after_fallback existing_bytes={} total_bytes={}",
                    format_bili_direct_debug_bytes(existing_bytes),
                    format_bili_direct_debug_bytes(total_bytes)
                ),
            );
            return Ok((fallback_response, true, false, Some(total_bytes), true));
        }

        let total_bytes = fallback_response.content_length();
        return Ok((fallback_response, false, true, total_bytes, false));
    }

    if !status.is_success() {
        return Err(format!("B 站直连资源响应异常: {status}"));
    }

    let resumed = existing_bytes > 0 && status == reqwest::StatusCode::PARTIAL_CONTENT;
    let restarted = existing_bytes > 0 && !resumed;
    let total_bytes = if resumed {
        parse_content_range_total(&response).or_else(|| {
            response
                .content_length()
                .map(|len| len.saturating_add(existing_bytes))
        })
    } else {
        response.content_length()
    };
    Ok((response, resumed, restarted, total_bytes, false))
}

/// 从 `416 Range Not Satisfiable` 响应头中解析资源总大小。
pub(super) fn parse_range_not_satisfiable_total(response: &reqwest::Response) -> Option<u64> {
    let header = response.headers().get(reqwest::header::CONTENT_RANGE)?;
    let value = header.to_str().ok()?.trim();
    value.strip_prefix("bytes */")?.parse::<u64>().ok()
}

/// 判断是否应对 B 站直连资源读取失败执行一次自动重试。
pub(super) fn should_retry_bilibili_direct_read_error(error: &str) -> bool {
    let lower = error.to_ascii_lowercase();
    lower.contains("读取 b 站直连资源失败") && lower.contains("error decoding response body")
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};

    #[test]
    fn should_retry_bilibili_direct_read_error_filters_matching_messages() {
        assert!(should_retry_bilibili_direct_read_error(
            "读取 B 站直连资源失败: error decoding response body"
        ));
        assert!(!should_retry_bilibili_direct_read_error(
            "B 站直连资源响应异常: 403 Forbidden"
        ));
        assert!(!should_retry_bilibili_direct_read_error(
            "任务已取消"
        ));
    }

    #[test]
    fn parse_range_headers_from_loopback_response() {
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .expect("rt");
        rt.block_on(async {
            let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
                .await
                .expect("bind");
            let addr = listener.local_addr().expect("addr");
            let server = tokio::spawn(async move {
                let (mut sock, _) = listener.accept().await.expect("accept");
                let mut buf = [0u8; 512];
                let _ = sock.read(&mut buf).await;
                sock.write_all(
                    b"HTTP/1.1 416 Range Not Satisfiable\r\nContent-Range: bytes */2048\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
                )
                .await
                .expect("write");
            });

            let client = reqwest::Client::builder()
                .no_proxy()
                .build()
                .expect("client");
            let resp = client
                .get(format!("http://{addr}/test"))
                .send()
                .await
                .expect("resp");
            assert_eq!(parse_range_not_satisfiable_total(&resp), Some(2048));
            assert_eq!(parse_content_range_total(&resp), Some(2048));
            server.await.expect("join");
        });
    }
}
