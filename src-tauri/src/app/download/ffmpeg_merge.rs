use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::AtomicBool;
use std::sync::Arc;
use std::time::Duration;

use tauri::{async_runtime, AppHandle, Emitter};
use tokio::fs as tokio_fs;
use tokio::io::{AsyncBufReadExt, BufReader as TokioBufReader};
use tokio::sync::Mutex as AsyncMutex;

use super::{
    append_bili_merge_debug_log, build_ffmpeg_progress_message, replace_running_process,
    sync_runtime_task_metrics, INTERNAL_FFMPEG_PROGRESS_PREFIX,
};
use crate::app::models::{DownloadTask, ProgressPayload};
use crate::app::runtime::{
    clear_progress_emit_state, compute_history_task_elapsed_seconds,
    compute_history_task_video_download_elapsed_seconds, compute_task_average_speed,
    configure_background_command, format_average_speed,
    freeze_history_task_download_elapsed_seconds, remove_process, resolve_ffmpeg_command,
    take_control_action, update_history_progress, update_max_speed,
};
use crate::app::state::DownloadStore;

/// 检查 FFmpeg 合并进度监听是否还需要继续运行，并返回诊断信息。
pub(super) async fn inspect_ffmpeg_progress_monitor_state(
    store: &DownloadStore,
    task_id: &str,
) -> (bool, bool, Option<String>, Option<String>) {
    let process_active = {
        let processes = store.proc_registry.processes.lock().await;
        processes.contains_key(task_id)
    };
    let active_task_status = {
        let active_tasks = store.tasks.active_tasks.lock().await;
        active_tasks
            .iter()
            .find(|item| item.id == task_id)
            .map(|item| item.status.clone())
    };
    let history = store.tasks.history.lock().await;
    let history_task_status = history
        .iter()
        .find(|item| item.id == task_id)
        .map(|item| item.status.clone());
    let task_status = active_task_status
        .as_deref()
        .or(history_task_status.as_deref());
    let should_continue = process_active && task_status == Some("running");
    (
        should_continue,
        process_active,
        active_task_status,
        history_task_status,
    )
}

/// 将 FFmpeg 合并阶段的内部进度同步到历史记录和前端事件。
pub(super) fn emit_internal_ffmpeg_progress(
    app: &AppHandle,
    store: &DownloadStore,
    task: &DownloadTask,
    progress: f64,
    speed: Option<String>,
    eta: Option<String>,
    message: String,
    elapsed_seconds_override: Option<u64>,
) {
    let elapsed_seconds = elapsed_seconds_override
        .unwrap_or_else(|| compute_history_task_elapsed_seconds(store, &task.id, task));
    let download_elapsed_seconds =
        freeze_history_task_download_elapsed_seconds(store, &task.id, task);
    let video_download_elapsed_seconds =
        compute_history_task_video_download_elapsed_seconds(store, &task.id, task);

    let live_total_bytes = task
        .total_bytes
        .filter(|value| *value > 0)
        .or_else(|| {
            store.tasks.active_tasks.try_lock().ok().and_then(|tasks| {
                tasks
                    .iter()
                    .find(|item| item.id == task.id)
                    .and_then(|item| item.total_bytes.or(item.video_total_bytes))
            })
        })
        .or_else(|| {
            store.tasks.history.try_lock().ok().and_then(|history| {
                history
                    .iter()
                    .find(|item| item.id == task.id)
                    .and_then(|item| item.total_bytes.or(item.video_total_bytes))
            })
        })
        .or(task.video_total_bytes);
    let effective_download_elapsed = if download_elapsed_seconds > 0 {
        download_elapsed_seconds
    } else {
        elapsed_seconds
    };
    let average_speed = live_total_bytes
        .and_then(|bytes| format_average_speed(bytes, effective_download_elapsed))
        .or_else(|| compute_task_average_speed(task));

    let _ = update_history_progress(
        store,
        &task.id,
        progress,
        None,
        None,
        speed.clone(),
        eta.clone(),
        Some(message.clone()),
        Some(elapsed_seconds),
    );
    let max_speed = update_max_speed(task.max_speed.as_deref(), speed.as_deref());
    sync_runtime_task_metrics(
        store,
        &task.id,
        max_speed.clone(),
        average_speed.clone(),
        Some(elapsed_seconds),
        Some(download_elapsed_seconds),
        Some(video_download_elapsed_seconds),
    );
    let _ = app.emit(
        "download://progress",
        ProgressPayload {
            id: task.id.clone(),
            url: Some(task.url.clone()),
            output_dir: Some(task.output_dir.clone()),
            title: task.title.clone(),
            thumbnail: task.thumbnail.clone(),
            resolution: task.resolution.clone(),
            container: task.container.clone(),
            audio_quality: task.audio_quality.clone(),
            codec: task.codec.clone(),
            audio_codec: task.audio_codec.clone(),
            duration: task.duration,
            total_bytes: live_total_bytes,
            downloaded_bytes: None,
            video_total_bytes: task.video_total_bytes,
            progress: Some(progress),
            speed,
            max_speed,
            average_speed,
            eta,
            message: Some(message),
            status: Some("running".to_string()),
            elapsed_seconds: Some(elapsed_seconds),
            download_elapsed_seconds: Some(download_elapsed_seconds),
            video_download_elapsed_seconds: Some(video_download_elapsed_seconds),
            finished_at: None,
        },
    );
}

/// 验证 `parse_ffmpeg_progress_out_time_us` 的行为是否符合预期。
pub(super) fn parse_ffmpeg_progress_out_time_us(value: &str) -> Option<u64> {
    if let Ok(parsed) = value.trim().parse::<u64>() {
        return Some(parsed);
    }

    let mut parts = value.trim().split(':');
    let hours = parts.next()?.trim().parse::<u64>().ok()?;
    let minutes = parts.next()?.trim().parse::<u64>().ok()?;
    let seconds_part = parts.next()?.trim();
    if parts.next().is_some() {
        return None;
    }

    let (seconds_text, fraction_text) = seconds_part
        .split_once('.')
        .map(|(seconds, fraction)| (seconds.trim(), Some(fraction.trim())))
        .unwrap_or((seconds_part, None));
    let seconds = seconds_text.parse::<u64>().ok()?;
    let fraction_us = fraction_text
        .map(|fraction| {
            let digits = fraction
                .chars()
                .take(6)
                .filter(|ch| ch.is_ascii_digit())
                .collect::<String>();
            if digits.is_empty() {
                return 0_u64;
            }
            let padded = format!("{digits:0<6}");
            padded.parse::<u64>().unwrap_or(0)
        })
        .unwrap_or(0);

    Some(
        hours
            .saturating_mul(3_600_000_000)
            .saturating_add(minutes.saturating_mul(60_000_000))
            .saturating_add(seconds.saturating_mul(1_000_000))
            .saturating_add(fraction_us),
    )
}

/// 解析 FFmpeg `-progress` 输出中的关键字段并返回是否已结束。
pub(super) fn parse_ffmpeg_native_progress_line(
    line: &str,
    out_time_us: &mut Option<u64>,
    speed: &mut Option<String>,
) -> Option<bool> {
    let (key, value) = line.split_once('=')?;
    let value = value.trim();
    match key.trim() {
        "out_time_us" | "out_time_ms" => {
            if let Some(parsed) = parse_ffmpeg_progress_out_time_us(value) {
                *out_time_us = Some(parsed);
            }
            None
        }
        "out_time" => {
            if let Some(parsed) = parse_ffmpeg_progress_out_time_us(value) {
                *out_time_us = Some(parsed);
            }
            None
        }
        "speed" => {
            let normalized = value.trim_end_matches('x').trim();
            if normalized.is_empty() || normalized == "N/A" {
                *speed = None;
            } else {
                *speed = Some(format!("{normalized}x"));
            }
            None
        }
        "progress" => Some(value.eq_ignore_ascii_case("end")),
        _ => None,
    }
}

/// 从 FFmpeg 错误输出中提取并去重合并失败信息。
pub(super) async fn collect_ffmpeg_merge_errors_from_reader<R>(reader: R) -> Vec<String>
where
    R: tokio::io::AsyncRead + Unpin,
{
    let mut reader = TokioBufReader::new(reader).lines();
    let mut errors = Vec::new();

    while let Ok(Some(line)) = reader.next_line().await {
        if errors.len() >= 3 {
            continue;
        }
        if let Some(error) = normalize_ffmpeg_merge_error_line(&line) {
            if !errors.iter().any(|item| item == &error) {
                errors.push(error);
            }
        }
    }

    errors
}

/// 单次 FFmpeg 合并调用的结果：正常完成或因运行时控制动作（如切换限速）被重启中断。
pub(in crate::app) enum FfmpegMergeRunOutcome {
    Completed,
    Restarting,
}

/// 带容器兼容兜底的 FFmpeg 合并最终结果。
pub(in crate::app) enum FfmpegMergeOutcome {
    Completed { output_path: PathBuf },
    Restarting,
}

/// MP4/MOV 合并启用 `-movflags +faststart` 的最大输入总大小（1 GiB）；
/// 超过该阈值的超大本地视频跳过二次全盘重写，避免 99% 卡顿与双倍磁盘 IO。
pub(super) const FFMPEG_FASTSTART_MAX_INPUT_BYTES: u64 = 1024 * 1024 * 1024;

/// 判断输出容器和输入总大小是否适合启用 `-movflags +faststart`。
pub(super) fn should_enable_ffmpeg_faststart(output_path: &Path, total_input_bytes: Option<u64>) -> bool {
    let output_ext = output_path
        .extension()
        .and_then(|value| value.to_str())
        .map(|value| value.to_ascii_lowercase())
        .unwrap_or_default();
    matches!(output_ext.as_str(), "mp4" | "mov")
        && total_input_bytes.is_none_or(|bytes| bytes <= FFMPEG_FASTSTART_MAX_INPUT_BYTES)
}

/// 构造 FFmpeg 原生音视频合并参数（显式流映射、按大小启用 MP4/MOV faststart，按需音频转 AAC 256k）。
pub(in crate::app) fn build_ffmpeg_native_merge_args(
    video_path: &Path,
    audio_path: &Path,
    output_path: &Path,
    transcode_audio_to_aac: bool,
    enable_faststart: bool,
) -> Vec<String> {
    let mut args = vec![
        "-y".to_string(),
        "-i".to_string(),
        video_path.to_string_lossy().to_string(),
        "-i".to_string(),
        audio_path.to_string_lossy().to_string(),
        "-map".to_string(),
        "0:v:0".to_string(),
        "-map".to_string(),
        "1:a:0".to_string(),
        "-c:v".to_string(),
        "copy".to_string(),
    ];

    if transcode_audio_to_aac {
        args.extend([
            "-c:a".to_string(),
            "aac".to_string(),
            "-b:a".to_string(),
            "256k".to_string(),
        ]);
    } else {
        args.extend(["-c:a".to_string(), "copy".to_string()]);
    }

    if enable_faststart {
        args.extend(["-movflags".to_string(), "+faststart".to_string()]);
    }

    args.push(output_path.to_string_lossy().to_string());
    args
}

/// 判断首次无损合并失败后是否值得尝试容器兼容兜底（音频转 AAC / 回退 MKV）。
/// 对磁盘满、权限不足、输入流损坏或进程启动失败等明确非封装兼容错误直接短路返回，避免重复空跑 FFmpeg。
pub(super) fn should_try_ffmpeg_container_fallback(error: &str) -> bool {
    let lower = error.to_ascii_lowercase();
    let non_compatibility_error = lower.contains("no space left")
        || lower.contains("disk full")
        || lower.contains("permission denied")
        || lower.contains("access is denied")
        || lower.contains("no such file")
        || lower.contains("cannot find the file")
        || lower.contains("invalid data found when processing input")
        || lower.contains("moov atom not found")
        || lower.contains("error reading header")
        || error.contains("空间不足")
        || error.contains("拒绝访问")
        || error.contains("找不到指定的文件")
        || error.contains("启动 ffmpeg 合并失败");
    !non_compatibility_error
}

/// 执行带容器兼容兜底的 FFmpeg 原生合并：先无损 copy，失败时按需转码音频为 AAC 或回退无损 MKV。
pub(in crate::app) async fn run_ffmpeg_native_merge_with_fallback(
    app: &AppHandle,
    store: &DownloadStore,
    task: &DownloadTask,
    video_path: &Path,
    audio_path: &Path,
    merged_path: &Path,
    stage_label: &'static str,
    stage_start: f64,
    stage_end: f64,
    progress_total_bytes: Option<u64>,
    elapsed_seconds_base: Option<u64>,
) -> Result<FfmpegMergeOutcome, String> {
    let actual_input_bytes = match (
        tokio_fs::metadata(video_path).await.ok().map(|m| m.len()),
        tokio_fs::metadata(audio_path).await.ok().map(|m| m.len()),
    ) {
        (Some(v), Some(a)) => Some(v.saturating_add(a)),
        (Some(v), None) => Some(v),
        (None, Some(a)) => Some(a),
        (None, None) => progress_total_bytes,
    };
    let effective_total_bytes = actual_input_bytes
        .filter(|value| *value > 0)
        .or(progress_total_bytes);
    let mut merge_task = task.clone();
    if let Some(bytes) = effective_total_bytes {
        merge_task.total_bytes = Some(bytes);
    }
    let enable_faststart = should_enable_ffmpeg_faststart(merged_path, effective_total_bytes);
    let primary_args = build_ffmpeg_native_merge_args(
        video_path,
        audio_path,
        merged_path,
        false,
        enable_faststart,
    );
    match run_ffmpeg_native_merge_with_progress(
        app,
        store,
        &merge_task,
        primary_args,
        stage_label,
        stage_start,
        stage_end,
        Some(merged_path.to_path_buf()),
        effective_total_bytes,
        elapsed_seconds_base,
    )
    .await
    {
        Ok(FfmpegMergeRunOutcome::Completed) => {
            return Ok(FfmpegMergeOutcome::Completed {
                output_path: merged_path.to_path_buf(),
            });
        }
        Ok(FfmpegMergeRunOutcome::Restarting) => {
            return Ok(FfmpegMergeOutcome::Restarting);
        }
        Err(first_err) => {
            if first_err == "任务已暂停" || first_err == "任务已取消" {
                return Err(first_err);
            }
            if !should_try_ffmpeg_container_fallback(&first_err) {
                append_bili_merge_debug_log(
                    task,
                    format!(
                        "ffmpeg copy merge failed with non-compatibility error ({first_err}), skipping container fallback"
                    ),
                );
                return Err(first_err);
            }

            let target_ext = merged_path
                .extension()
                .and_then(|value| value.to_str())
                .map(|value| value.to_ascii_lowercase())
                .unwrap_or_default();

            if matches!(target_ext.as_str(), "mp4" | "mov") {
                append_bili_merge_debug_log(
                    task,
                    format!(
                        "ffmpeg copy merge failed ({first_err}), retrying with AAC audio transcode"
                    ),
                );
                let aac_args = build_ffmpeg_native_merge_args(
                    video_path,
                    audio_path,
                    merged_path,
                    true,
                    enable_faststart,
                );
                match run_ffmpeg_native_merge_with_progress(
                    app,
                    store,
                    &merge_task,
                    aac_args,
                    stage_label,
                    stage_start,
                    stage_end,
                    Some(merged_path.to_path_buf()),
                    effective_total_bytes,
                    elapsed_seconds_base,
                )
                .await
                {
                    Ok(FfmpegMergeRunOutcome::Completed) => {
                        return Ok(FfmpegMergeOutcome::Completed {
                            output_path: merged_path.to_path_buf(),
                        });
                    }
                    Ok(FfmpegMergeRunOutcome::Restarting) => {
                        return Ok(FfmpegMergeOutcome::Restarting);
                    }
                    Err(aac_err) if aac_err == "任务已暂停" || aac_err == "任务已取消" => {
                        return Err(aac_err);
                    }
                    Err(aac_err) => {
                        append_bili_merge_debug_log(
                            task,
                            format!("ffmpeg AAC fallback failed ({aac_err})"),
                        );
                    }
                }
            }

            if target_ext != "mkv" {
                let fallback_mkv = merged_path.with_extension("mkv");
                append_bili_merge_debug_log(
                    task,
                    format!(
                        "ffmpeg merge falling back to lossless MKV container: {}",
                        fallback_mkv.display()
                    ),
                );
                let mkv_args = build_ffmpeg_native_merge_args(
                    video_path,
                    audio_path,
                    &fallback_mkv,
                    false,
                    false,
                );
                match run_ffmpeg_native_merge_with_progress(
                    app,
                    store,
                    &merge_task,
                    mkv_args,
                    stage_label,
                    stage_start,
                    stage_end,
                    Some(fallback_mkv.clone()),
                    effective_total_bytes,
                    elapsed_seconds_base,
                )
                .await
                {
                    Ok(FfmpegMergeRunOutcome::Completed) => {
                        return Ok(FfmpegMergeOutcome::Completed {
                            output_path: fallback_mkv,
                        });
                    }
                    Ok(FfmpegMergeRunOutcome::Restarting) => {
                        return Ok(FfmpegMergeOutcome::Restarting);
                    }
                    Err(mkv_err) if mkv_err == "任务已暂停" || mkv_err == "任务已取消" => {
                        return Err(mkv_err);
                    }
                    Err(_) => {}
                }
            }

            Err(first_err)
        }
    }
}

/// 启动 FFmpeg 执行原生音视频合并，并持续上报合并进度。
pub(super) async fn run_ffmpeg_native_merge_with_progress(
    app: &AppHandle,
    store: &DownloadStore,
    task: &DownloadTask,
    ffmpeg_args: Vec<String>,
    stage_label: &'static str,
    stage_start: f64,
    stage_end: f64,
    progress_output_path: Option<PathBuf>,
    progress_total_bytes: Option<u64>,
    elapsed_seconds_base: Option<u64>,
) -> Result<FfmpegMergeRunOutcome, String> {
    let cleanup_output_path = progress_output_path.clone();
    let merge_started_at = std::time::Instant::now();
    let mut command = Command::new(resolve_ffmpeg_command());
    configure_background_command(&mut command);
    command
        .arg("-progress")
        .arg("pipe:1")
        .arg("-nostats")
        .args(&ffmpeg_args)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());

    let child = Arc::new(AsyncMutex::new(
        tokio::process::Command::from(command)
            .spawn()
            .map_err(|err| format!("启动 ffmpeg 合并失败: {err}"))?,
    ));
    replace_running_process(store, &task.id, child.clone()).await?;

    let _ = clear_progress_emit_state(store, &task.id);
    emit_internal_ffmpeg_progress(
        app,
        store,
        task,
        stage_start,
        None,
        None,
        format!(
            "{INTERNAL_FFMPEG_PROGRESS_PREFIX}{}",
            stage_label
                .rsplit_once(' ')
                .map(|(prefix, _)| prefix)
                .unwrap_or(stage_label)
        ),
        elapsed_seconds_base,
    );

    let stdout = child
        .lock()
        .await
        .stdout
        .take()
        .ok_or_else(|| "无法读取 ffmpeg stdout".to_string())?;
    let stderr = child
        .lock()
        .await
        .stderr
        .take()
        .ok_or_else(|| "无法读取 ffmpeg stderr".to_string())?;

    let app_stdout = app.clone();
    let store_stdout = store.clone();
    let task_stdout = task.clone();
    let progress_output_path_stdout = progress_output_path.clone();
    let merge_finished = Arc::new(AtomicBool::new(false));
    let merge_finished_stdout = merge_finished.clone();
    let elapsed_seconds_base_stdout = elapsed_seconds_base;
    let merge_started_at_stdout = merge_started_at;
    let emitted_progress_ratio = Arc::new(std::sync::Mutex::new(0.0_f64));
    let emitted_progress_ratio_stdout = emitted_progress_ratio.clone();
    let stdout_handle = async_runtime::spawn(async move {
        let mut lines = TokioBufReader::new(stdout).lines();
        let mut out_time_us = None::<u64>;
        let mut speed = None::<String>;
        let duration_us = task_stdout
            .duration
            .map(|value| value.saturating_mul(1_000_000));
        let mut last_progress_ratio = 0.0_f64;

        while let Ok(Some(line)) = lines.next_line().await {
            if merge_finished_stdout.load(std::sync::atomic::Ordering::Relaxed) {
                break;
            }
            let progress_end =
                parse_ffmpeg_native_progress_line(&line, &mut out_time_us, &mut speed);
            // FFmpeg `-progress pipe:1` 以 `progress=continue|end` 作为每个快照块的结束标记，
            // 仅在块边界检查任务状态并上报进度，避免对每行 key=value 重复加锁与 stat。
            let Some(is_end) = progress_end else {
                continue;
            };
            let (should_continue, _process_active, _active_task_status, _history_task_status) =
                inspect_ffmpeg_progress_monitor_state(&store_stdout, &task_stdout.id).await;
            if !should_continue {
                break;
            }

            let ratio_from_out_time = duration_us
                .filter(|value| *value > 0)
                .zip(out_time_us)
                .map(|(total, current)| (current as f64 / total as f64).clamp(0.0, 1.0));
            let ratio_from_output_size = if ratio_from_out_time.is_none() {
                match progress_output_path_stdout
                    .as_ref()
                    .zip(progress_total_bytes.filter(|value| *value > 0))
                {
                    Some((path, total)) => tokio_fs::metadata(path)
                        .await
                        .ok()
                        .map(|metadata| (metadata.len() as f64 / total as f64).clamp(0.0, 1.0)),
                    None => None,
                }
            } else {
                None
            };

            let ratio = if is_end {
                Some(1.0)
            } else {
                ratio_from_out_time
                    .or(ratio_from_output_size)
                    .map(|value| value.max(last_progress_ratio))
            };
            if let Some(value) = ratio {
                last_progress_ratio = value;
            }
            if is_end {
                merge_finished_stdout.store(true, std::sync::atomic::Ordering::Relaxed);
            }
            let ratio = ratio.map(|value| {
                let mut emitted = emitted_progress_ratio_stdout
                    .lock()
                    .unwrap_or_else(|poisoned| poisoned.into_inner());
                let monotonic = value.max(*emitted);
                *emitted = monotonic;
                monotonic
            });
            let progress = ratio
                .map(|value| stage_start + (stage_end - stage_start).max(0.0) * value)
                .unwrap_or(stage_start);
            let message =
                build_ffmpeg_progress_message(stage_label, ratio.unwrap_or_default() * 100.0);
            let elapsed_seconds_override = elapsed_seconds_base_stdout
                .map(|base| base.saturating_add(merge_started_at_stdout.elapsed().as_secs()));
            emit_internal_ffmpeg_progress(
                &app_stdout,
                &store_stdout,
                &task_stdout,
                progress,
                speed.clone(),
                None,
                message,
                elapsed_seconds_override,
            );
        }
    });
    let stderr_handle = async_runtime::spawn(collect_ffmpeg_merge_errors_from_reader(stderr));
    let app_size = app.clone();
    let store_size = store.clone();
    let task_size = task.clone();
    let merge_finished_size = merge_finished.clone();
    let elapsed_seconds_base_size = elapsed_seconds_base;
    let merge_started_at_size = merge_started_at;
    let emitted_progress_ratio_size = emitted_progress_ratio.clone();
    let output_size_handle = async_runtime::spawn(async move {
        // 已知视频时长时 FFmpeg -progress 已能提供精确 out_time_us 与 speed，避免 400ms stat 轮询和倍速闪烁。
        if task_size.duration.filter(|value| *value > 0).is_some() {
            return;
        }
        let Some(output_path) = progress_output_path else {
            return;
        };
        let Some(total_bytes) = progress_total_bytes.filter(|value| *value > 0) else {
            return;
        };

        let mut last_ratio = 0.0_f64;
        loop {
            if merge_finished_size.load(std::sync::atomic::Ordering::Relaxed) {
                break;
            }
            let (should_continue, _process_active, _active_task_status, _history_task_status) =
                inspect_ffmpeg_progress_monitor_state(&store_size, &task_size.id).await;
            if !should_continue {
                break;
            }

            tokio::time::sleep(Duration::from_millis(400)).await;
            if merge_finished_size.load(std::sync::atomic::Ordering::Relaxed) {
                break;
            }
            let ratio = match tokio_fs::metadata(&output_path).await {
                Ok(metadata) => (metadata.len() as f64 / total_bytes as f64).clamp(0.0, 0.995),
                Err(_) => continue,
            };
            if ratio <= last_ratio + 0.003 {
                continue;
            }

            last_ratio = ratio;
            let ratio = {
                let mut emitted = emitted_progress_ratio_size
                    .lock()
                    .unwrap_or_else(|poisoned| poisoned.into_inner());
                let monotonic = ratio.max(*emitted);
                *emitted = monotonic;
                monotonic
            };
            emit_internal_ffmpeg_progress(
                &app_size,
                &store_size,
                &task_size,
                stage_start + (stage_end - stage_start).max(0.0) * ratio,
                None,
                None,
                build_ffmpeg_progress_message(stage_label, ratio * 100.0),
                elapsed_seconds_base_size
                    .map(|base| base.saturating_add(merge_started_at_size.elapsed().as_secs())),
            );
        }
    });

    let status = {
        let mut child = child.lock().await;
        child
            .wait()
            .await
            .map_err(|err| format!("等待 ffmpeg 合并失败: {err}"))?
    };
    merge_finished.store(true, std::sync::atomic::Ordering::Relaxed);
    let _ = stdout_handle.await;
    let _ = output_size_handle.await;
    let ffmpeg_errors = stderr_handle.await.unwrap_or_default();
    let _ = remove_process(store, &task.id).await;

    if let Some(action) = take_control_action(store, &task.id).await? {
        if let Some(path) = cleanup_output_path.as_ref() {
            let _ = tokio_fs::remove_file(path).await;
        }
        if action == "restarting" {
            return Ok(FfmpegMergeRunOutcome::Restarting);
        }
        if action == "paused" {
            return Err("任务已暂停".to_string());
        }
        if action == "cancelled" {
            return Err("任务已取消".to_string());
        }
    }

    if !status.success() {
        if let Some(path) = cleanup_output_path.as_ref() {
            let _ = tokio_fs::remove_file(path).await;
        }
        append_bili_merge_debug_log(
            task,
            format!("run_ffmpeg_native_merge_with_progress failed status={status}"),
        );
        return Err(build_ffmpeg_merge_failure_message(&ffmpeg_errors));
    }

    append_bili_merge_debug_log(
        task,
        format!(
            "run_ffmpeg_native_merge_with_progress success stderr={:?}",
            ffmpeg_errors
        ),
    );

    Ok(FfmpegMergeRunOutcome::Completed)
}

/// 把秒数格式化为 `MM:SS` 或 `HH:MM:SS` 的剩余时间文本。
pub(super) fn format_eta_seconds(seconds: u64) -> String {
    let hours = seconds / 3600;
    let minutes = (seconds % 3600) / 60;
    let secs = seconds % 60;
    if hours > 0 {
        format!("{hours:02}:{minutes:02}:{secs:02}")
    } else {
        format!("{minutes:02}:{secs:02}")
    }
}

/// 把每秒字节数格式化为带单位的下载速度文本。
pub(super) fn format_download_speed_bytes(bytes: u64) -> String {
    let units = ["B", "KB", "MB", "GB", "TB"];
    let mut size = bytes as f64;
    let mut index = 0_usize;
    while size >= 1024.0 && index < units.len() - 1 {
        size /= 1024.0;
        index += 1;
    }

    if index == 0 || size >= 100.0 {
        format!("{:.0} {}", size, units[index])
    } else {
        format!("{:.1} {}", size, units[index])
    }
}

/// 规范化 FFmpeg 错误输出行，只保留有意义的失败信息。
pub(super) fn normalize_ffmpeg_merge_error_line(line: &str) -> Option<String> {
    let trimmed = line.trim();
    if trimmed.is_empty() || trimmed.chars().all(|value| value == '?') {
        return None;
    }

    let lower = trimmed.to_ascii_lowercase();
    let is_error = lower.contains("error")
        || lower.contains("failed")
        || lower.contains("invalid")
        || lower.contains("unable")
        || lower.contains("cannot")
        || lower.contains("could not")
        || lower.contains("no such file")
        || lower.contains("not found")
        || lower.contains("permission denied")
        || lower.contains("denied")
        || lower.contains("no space left")
        || lower.contains("disk full")
        || lower.contains("unsupported")
        || lower.contains("incompatible")
        || lower.contains("not currently supported")
        || lower.contains("is not supported")
        || lower.contains("only supports")
        || lower.contains("moov atom")
        || trimmed.contains("失败")
        || trimmed.contains("错误")
        || trimmed.contains("无法")
        || trimmed.contains("拒绝")
        || trimmed.contains("不存在")
        || trimmed.contains("空间不足");

    if !is_error {
        return None;
    }

    Some(trimmed.chars().take(240).collect())
}

/// 根据提取到的错误信息拼装 FFmpeg 合并失败提示。
pub(super) fn build_ffmpeg_merge_failure_message(errors: &[String]) -> String {
    if errors.is_empty() {
        return "音视频合并失败".to_string();
    }

    format!("音视频合并失败: {}", errors.join(" | "))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;

    #[test]
    fn parse_ffmpeg_progress_out_time_us_handles_raw_and_clock_formats() {
        assert_eq!(parse_ffmpeg_progress_out_time_us("1250000"), Some(1_250_000));
        assert_eq!(parse_ffmpeg_progress_out_time_us("0"), Some(0));
        assert_eq!(
            parse_ffmpeg_progress_out_time_us("01:02:03.5"),
            Some(3_723_500_000)
        );
        assert_eq!(
            parse_ffmpeg_progress_out_time_us("00:00:10.123456"),
            Some(10_123_456)
        );
        assert_eq!(
            parse_ffmpeg_progress_out_time_us("00:01:00.123456789"),
            Some(60_123_456)
        );
        assert_eq!(parse_ffmpeg_progress_out_time_us("-500"), None);
        assert_eq!(parse_ffmpeg_progress_out_time_us("N/A"), None);
        assert_eq!(parse_ffmpeg_progress_out_time_us("01:02:03:04"), None);
    }

    #[test]
    fn parse_ffmpeg_native_progress_line_tracks_time_speed_and_end_flag() {
        let mut out_time_us = None;
        let mut speed = None;

        assert_eq!(
            parse_ffmpeg_native_progress_line("out_time_us=2500000", &mut out_time_us, &mut speed),
            None
        );
        assert_eq!(out_time_us, Some(2_500_000));

        assert_eq!(
            parse_ffmpeg_native_progress_line("speed= 4.2x", &mut out_time_us, &mut speed),
            None
        );
        assert_eq!(speed.as_deref(), Some("4.2x"));

        assert_eq!(
            parse_ffmpeg_native_progress_line("speed=N/A", &mut out_time_us, &mut speed),
            None
        );
        assert_eq!(speed, None);

        assert_eq!(
            parse_ffmpeg_native_progress_line("progress=continue", &mut out_time_us, &mut speed),
            Some(false)
        );
        assert_eq!(
            parse_ffmpeg_native_progress_line("progress=end", &mut out_time_us, &mut speed),
            Some(true)
        );
    }

    #[test]
    fn faststart_and_merge_args_respect_container_size_and_transcode_options() {
        assert!(should_enable_ffmpeg_faststart(Path::new("out.mp4"), None));
        assert!(should_enable_ffmpeg_faststart(
            Path::new("out.MOV"),
            Some(FFMPEG_FASTSTART_MAX_INPUT_BYTES)
        ));
        assert!(!should_enable_ffmpeg_faststart(
            Path::new("out.mp4"),
            Some(FFMPEG_FASTSTART_MAX_INPUT_BYTES + 1)
        ));
        assert!(!should_enable_ffmpeg_faststart(
            Path::new("out.mkv"),
            Some(1024)
        ));

        let copy_args = build_ffmpeg_native_merge_args(
            Path::new("v.mp4"),
            Path::new("a.m4a"),
            Path::new("out.mp4"),
            false,
            true,
        );
        assert!(copy_args.contains(&"copy".to_string()));
        assert!(copy_args.contains(&"+faststart".to_string()));
        assert!(!copy_args.contains(&"aac".to_string()));

        let aac_args = build_ffmpeg_native_merge_args(
            Path::new("v.mp4"),
            Path::new("a.opus"),
            Path::new("out.mp4"),
            true,
            false,
        );
        assert!(aac_args.contains(&"aac".to_string()));
        assert!(aac_args.contains(&"256k".to_string()));
        assert!(!aac_args.contains(&"+faststart".to_string()));
    }

    #[test]
    fn container_fallback_eta_speed_and_error_formatting() {
        assert!(!should_try_ffmpeg_container_fallback("No space left on device"));
        assert!(!should_try_ffmpeg_container_fallback("Permission denied"));
        assert!(!should_try_ffmpeg_container_fallback("Invalid data found when processing input"));
        assert!(!should_try_ffmpeg_container_fallback("磁盘空间不足"));
        assert!(should_try_ffmpeg_container_fallback("Could not find tag for codec opus in stream #1"));

        assert_eq!(format_eta_seconds(59), "00:59");
        assert_eq!(format_eta_seconds(3599), "59:59");
        assert_eq!(format_eta_seconds(3600), "01:00:00");
        assert_eq!(format_download_speed_bytes(512), "512 B");
        assert_eq!(format_download_speed_bytes(2048), "2.0 KB");
        assert_eq!(format_download_speed_bytes(150 * 1024 * 1024), "150 MB");

        assert_eq!(build_ffmpeg_merge_failure_message(&[]), "音视频合并失败");
        assert_eq!(
            build_ffmpeg_merge_failure_message(&["err1".to_string(), "err2".to_string()]),
            "音视频合并失败: err1 | err2"
        );
        assert_eq!(normalize_ffmpeg_merge_error_line("????"), None);
        assert_eq!(normalize_ffmpeg_merge_error_line("frame=123 fps=30"), None);
    }

    #[test]
    fn collect_ffmpeg_merge_errors_dedupes_and_caps_at_three() {
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .expect("rt");
        rt.block_on(async {
            let log = "info line\nError opening input\nError opening input\nPermission denied\nFailed to open output\nInvalid argument extra\n";
            let errors = collect_ffmpeg_merge_errors_from_reader(Cursor::new(log.as_bytes())).await;
            assert_eq!(errors.len(), 3);
            assert_eq!(errors[0], "Error opening input");
            assert_eq!(errors[1], "Permission denied");
            assert_eq!(errors[2], "Failed to open output");
        });
    }
}
