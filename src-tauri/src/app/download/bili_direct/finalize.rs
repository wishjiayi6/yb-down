use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::Arc;
use std::time::Duration;

use tauri::{async_runtime, AppHandle};
use tokio::fs as tokio_fs;
use tokio::io::{AsyncBufReadExt, BufReader as TokioBufReader};
use tokio::sync::Mutex as AsyncMutex;

use super::cdn_health::{
    arrange_bili_stage_candidate_urls, extract_bili_cdn_host, is_bili_cdn_http_rejection_error,
    is_rewritten_preferred_bili_cdn_candidate, record_bili_cdn_host_failure,
    record_bili_cdn_host_success, should_failover_bili_cdn_error,
};
use super::http_chunked::download_bilibili_direct_stage_auto;
use super::DirectDownloadFiles;
use crate::app::download::ffmpeg_merge::{
    emit_internal_ffmpeg_progress, parse_ffmpeg_native_progress_line,
    run_ffmpeg_native_merge_with_fallback, FfmpegMergeOutcome,
};
use crate::app::download::runner_helpers::{
    append_bili_merge_debug_log, build_ffmpeg_progress_message, replace_running_process,
    DIRECT_FFMPEG_PROGRESS_END,
};
use crate::app::download::{build_merge_temp_stem, DIRECT_FFMPEG_PROGRESS_START};
use crate::app::models::{DownloadRequest, DownloadTask};
use crate::app::runtime::{
    clear_progress_emit_state, compute_history_task_elapsed_seconds, configure_background_command,
    remove_process, resolve_ffmpeg_command, take_control_action,
};
use crate::app::state::DownloadStore;

/// 执行 B 站直链下载的单个阶段，遇到 403/节点异常时自动切换备用 CDN 节点并冷却坏节点。
pub(super) async fn run_bilibili_direct_stage(
    app: &AppHandle,
    store: &DownloadStore,
    task: &DownloadTask,
    request: &DownloadRequest,
    stage_label: &str,
    base_downloaded_bytes: u64,
    progress_offset: f64,
    progress_span: f64,
    url: &str,
    backup_urls: &[String],
    output_path: &Path,
    cookie_header: Option<&str>,
    cancellation_token: &tokio_util::sync::CancellationToken,
    stream_total_bytes: Option<u64>,
) -> Result<Option<String>, String> {
    let candidates = arrange_bili_stage_candidate_urls(url, backup_urls);
    let mut last_error = String::new();

    for (index, candidate_url) in candidates.iter().enumerate() {
        let allow_slow_failover = index + 1 < candidates.len();
        match download_bilibili_direct_stage_auto(
            app,
            store,
            task,
            request,
            stage_label,
            base_downloaded_bytes,
            progress_offset,
            progress_span,
            candidate_url,
            output_path,
            cookie_header,
            cancellation_token,
            stream_total_bytes,
            allow_slow_failover,
        )
        .await
        {
            Ok(max_speed) => {
                record_bili_cdn_host_success(candidate_url);
                return Ok(max_speed);
            }
            Err(err) => {
                if cancellation_token.is_cancelled() {
                    return Err(err);
                }
                if should_failover_bili_cdn_error(&err) {
                    let is_preferred_rewritten_candidate =
                        is_rewritten_preferred_bili_cdn_candidate(
                            candidate_url,
                            &candidates,
                            request.bili_cdn_host.as_deref(),
                        );
                    // 单次慢速切换只触发当前任务切往备用节点，走常规连续失败阈值（2 次）再全局冷却，
                    // 避免偶发波动或低宽带并发误伤所有正常任务共用的商业 CDN。
                    if !(is_preferred_rewritten_candidate && is_bili_cdn_http_rejection_error(&err))
                    {
                        record_bili_cdn_host_failure(candidate_url, false);
                    }
                    if index + 1 < candidates.len() {
                        append_bili_merge_debug_log(
                            task,
                            format!(
                                "[direct] stage={stage_label} cdn_failover failed_host={} next_index={}/{} err={err}",
                                extract_bili_cdn_host(candidate_url).unwrap_or_else(|| "-".to_string()),
                                index + 2,
                                candidates.len()
                            ),
                        );
                        last_error = err;
                        continue;
                    }
                }
                return Err(err);
            }
        }
    }

    Err(if last_error.is_empty() {
        "未找到可用的 B 站直连下载节点".to_string()
    } else {
        last_error
    })
}

/// 把单流直链下载的临时文件转换为目标封装/格式并移动到最终输出文件路径。
pub(in crate::app::download) async fn finalize_direct_single_stream_async(
    source_path: &Path,
    final_path: &Path,
) -> Result<(), String> {
    finalize_direct_single_stream_with_progress_async(source_path, final_path, None).await
}

/// 把单流直链下载的临时文件转换为目标封装/格式并移动到最终输出文件路径，支持上报 FFmpeg 转码进度。
pub(in crate::app::download) async fn finalize_direct_single_stream_with_progress_async(
    source_path: &Path,
    final_path: &Path,
    progress_ctx: Option<(&AppHandle, &DownloadStore, &DownloadTask)>,
) -> Result<(), String> {
    if source_path == final_path {
        return Ok(());
    }
    if let Some(parent) = final_path.parent() {
        tokio_fs::create_dir_all(parent)
            .await
            .map_err(|err| format!("创建输出目录失败: {err}"))?;
    }
    let source_ext = source_path
        .extension()
        .and_then(|v| v.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    let target_ext = final_path
        .extension()
        .and_then(|v| v.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    let compatible_direct_rename = source_ext == target_ext
        || (matches!(source_ext.as_str(), "m4a" | "mp4" | "m4s")
            && matches!(target_ext.as_str(), "m4a" | "mp4"));

    if !compatible_direct_rename && !target_ext.is_empty() {
        let converted_temp = final_path.with_extension(format!("converting.{target_ext}"));
        let target_label = target_ext.to_ascii_uppercase();
        let stage_prefix = format!("音频转码为 {target_label} 中");
        let convert_started_at = std::time::Instant::now();
        let convert_elapsed_base = progress_ctx
            .map(|(_, store, task)| compute_history_task_elapsed_seconds(store, &task.id, task));

        if let (Some((app, store, task)), Some(elapsed_base)) =
            (progress_ctx, convert_elapsed_base)
        {
            let _ = clear_progress_emit_state(store, &task.id);
            emit_internal_ffmpeg_progress(
                app,
                store,
                task,
                DIRECT_FFMPEG_PROGRESS_START,
                None,
                None,
                format!("{stage_prefix} 0.0%"),
                Some(elapsed_base),
            );
        }

        let mut std_cmd = Command::new(resolve_ffmpeg_command());
        configure_background_command(&mut std_cmd);
        let mut cmd = tokio::process::Command::from(std_cmd);
        cmd.args([
            "-y",
            "-hide_banner",
            "-loglevel",
            "error",
            "-nostats",
            "-progress",
            "pipe:1",
        ])
        .arg("-i")
        .arg(source_path);
        match target_ext.as_str() {
            "mp3" => {
                cmd.args(["-vn", "-c:a", "libmp3lame", "-q:a", "2"]);
            }
            "m4a" => {
                cmd.args(["-vn", "-c:a", "aac", "-b:a", "192k"]);
            }
            "flac" => {
                cmd.args(["-vn", "-c:a", "flac"]);
            }
            "wav" => {
                cmd.args(["-vn", "-c:a", "pcm_s16le"]);
            }
            "opus" => {
                cmd.args(["-vn", "-c:a", "libopus", "-b:a", "192k"]);
            }
            _ => {
                cmd.args(["-c", "copy"]);
            }
        }
        cmd.arg(&converted_temp)
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());

        let child = Arc::new(AsyncMutex::new(
            cmd.spawn()
                .map_err(|err| format!("FFmpeg 转封装/转码失败: {err}"))?,
        ));
        if let Some((_, store, task)) = progress_ctx {
            replace_running_process(store, &task.id, child.clone()).await?;
        }
        let stdout = child.lock().await.stdout.take();
        let stderr = child.lock().await.stderr.take();

        let stderr_handle = async_runtime::spawn(async move {
            let mut collected = Vec::new();
            if let Some(stderr) = stderr {
                let mut lines = TokioBufReader::new(stderr).lines();
                while let Ok(Some(line)) = lines.next_line().await {
                    let trimmed = line.trim();
                    if !trimmed.is_empty() {
                        collected.push(trimmed.to_string());
                    }
                }
            }
            collected
        });

        if let Some(stdout) = stdout {
            let mut lines = TokioBufReader::new(stdout).lines();
            let mut out_time_us = None::<u64>;
            let mut speed = None::<String>;
            let duration_us = progress_ctx
                .and_then(|(_, _, task)| task.duration)
                .map(|value| value.saturating_mul(1_000_000));
            let mut last_ratio = 0.0_f64;
            let mut last_emit_at = std::time::Instant::now()
                .checked_sub(Duration::from_millis(250))
                .unwrap_or_else(std::time::Instant::now);

            while let Ok(Some(line)) = lines.next_line().await {
                let Some(is_end) =
                    parse_ffmpeg_native_progress_line(&line, &mut out_time_us, &mut speed)
                else {
                    continue;
                };
                if let (Some((app, store, task)), Some(elapsed_base)) =
                    (progress_ctx, convert_elapsed_base)
                {
                    let ratio = if is_end {
                        1.0
                    } else if let Some((total, current)) =
                        duration_us.filter(|value| *value > 0).zip(out_time_us)
                    {
                        (current as f64 / total as f64).clamp(0.0, 1.0).max(last_ratio)
                    } else {
                        last_ratio
                    };
                    last_ratio = ratio;

                    if is_end || last_emit_at.elapsed() >= Duration::from_millis(200) {
                        last_emit_at = std::time::Instant::now();
                        let progress = DIRECT_FFMPEG_PROGRESS_START
                            + (DIRECT_FFMPEG_PROGRESS_END - DIRECT_FFMPEG_PROGRESS_START) * ratio;
                        let percent = (ratio * 100.0).clamp(0.0, 100.0);
                        let elapsed =
                            elapsed_base.saturating_add(convert_started_at.elapsed().as_secs());
                        emit_internal_ffmpeg_progress(
                            app,
                            store,
                            task,
                            progress,
                            speed.clone(),
                            None,
                            format!("{stage_prefix} {percent:.1}%"),
                            Some(elapsed),
                        );
                    }
                }
            }
        }

        let status = {
            let mut child_guard = child.lock().await;
            child_guard
                .wait()
                .await
                .map_err(|err| format!("等待 FFmpeg 转封装/转码结束失败: {err}"))?
        };
        let stderr_lines = stderr_handle.await.unwrap_or_default();
        if let Some((_, store, task)) = progress_ctx {
            if let Some(action) = take_control_action(store, &task.id).await? {
                let _ = tokio_fs::remove_file(&converted_temp).await;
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
            let _ = remove_process(store, &task.id).await;
        }
        if !status.success() {
            let _ = tokio_fs::remove_file(&converted_temp).await;
            let detail = stderr_lines
                .last()
                .map(String::as_str)
                .unwrap_or("未知错误");
            return Err(format!("FFmpeg 转封装/转码为 .{target_ext} 失败: {detail}"));
        }
        if tokio_fs::try_exists(final_path)
            .await
            .map_err(|err| format!("检查最终文件失败 {err}"))?
        {
            tokio_fs::remove_file(final_path)
                .await
                .map_err(|err| format!("清理旧输出文件失败 {err}"))?;
        }
        tokio_fs::rename(&converted_temp, final_path)
            .await
            .map_err(|err| format!("写入最终文件失败 {err}"))?;
        let _ = tokio_fs::remove_file(source_path).await;
        return Ok(());
    }

    if tokio_fs::try_exists(final_path)
        .await
        .map_err(|err| format!("检查最终文件失败 {err}"))?
    {
        tokio_fs::remove_file(final_path)
            .await
            .map_err(|err| format!("清理旧输出文件失败 {err}"))?;
    }
    tokio_fs::rename(source_path, final_path)
        .await
        .map_err(|err| format!("写入最终文件失败 {err}"))
}

/// 合并 `merge_bilibili_direct_streams` 对应数据，生成统一结果并返回实际落盘路径（可能因容器兼容兜底变为 `.mkv`）。
pub(super) async fn merge_bilibili_direct_streams(
    app: &AppHandle,
    store: &DownloadStore,
    task: &DownloadTask,
    _request: &DownloadRequest,
    files: &DirectDownloadFiles,
) -> Result<Option<PathBuf>, String> {
    let video_path = files
        .video_path
        .as_ref()
        .ok_or_else(|| "缺少视频流文件".to_string())?;
    let audio_path = files
        .audio_path
        .as_ref()
        .ok_or_else(|| "缺少音频流文件".to_string())?;

    let final_ext = files
        .final_path
        .extension()
        .and_then(|value| value.to_str())
        .filter(|value| !value.trim().is_empty())
        .unwrap_or("mp4");
    let merged_temp_path = PathBuf::from(&task.output_dir)
        .join(format!("{}.merged.{final_ext}", build_merge_temp_stem(task)));

    append_bili_merge_debug_log(
        task,
        format!(
            "merge_bilibili_direct_streams video={} audio={} temp_merged={} final={}",
            video_path.display(),
            audio_path.display(),
            merged_temp_path.display(),
            files.final_path.display()
        ),
    );
    let actual_input_bytes = match (
        tokio_fs::metadata(video_path).await.ok().map(|m| m.len()),
        tokio_fs::metadata(audio_path).await.ok().map(|m| m.len()),
    ) {
        (Some(v), Some(a)) => Some(v.saturating_add(a)),
        (Some(v), None) => Some(v),
        (None, Some(a)) => Some(a),
        (None, None) => task.total_bytes,
    };
    let mut merge_task = task.clone();
    if let Some(bytes) = actual_input_bytes.filter(|value| *value > 0) {
        merge_task.total_bytes = Some(bytes);
    }
    let merge_elapsed_base = compute_history_task_elapsed_seconds(store, &task.id, &merge_task);
    let _ = clear_progress_emit_state(store, &task.id);
    emit_internal_ffmpeg_progress(
        app,
        store,
        &merge_task,
        DIRECT_FFMPEG_PROGRESS_START,
        None,
        None,
        build_ffmpeg_progress_message("FFmpeg 合并 0.0%", 0.0),
        Some(merge_elapsed_base),
    );
    let actual_merged_path = match run_ffmpeg_native_merge_with_fallback(
        app,
        store,
        &merge_task,
        video_path,
        audio_path,
        &merged_temp_path,
        "FFmpeg 合并 0.0%",
        DIRECT_FFMPEG_PROGRESS_START,
        DIRECT_FFMPEG_PROGRESS_END,
        merge_task.total_bytes,
        Some(merge_elapsed_base),
    )
    .await?
    {
        FfmpegMergeOutcome::Completed { output_path } => output_path,
        FfmpegMergeOutcome::Restarting => return Ok(None),
    };

    let actual_final_path = if actual_merged_path == merged_temp_path {
        files.final_path.clone()
    } else if let Some(ext) = actual_merged_path.extension() {
        files.final_path.with_extension(ext)
    } else {
        files.final_path.clone()
    };
    finalize_direct_single_stream_async(&actual_merged_path, &actual_final_path).await?;
    let _ = tokio_fs::remove_file(video_path).await;
    let _ = tokio_fs::remove_file(audio_path).await;
    Ok(Some(actual_final_path))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finalize_direct_single_stream_handles_noop_compatible_rename_and_overwrite() {
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .expect("rt");
        rt.block_on(async {
            let dir = std::env::temp_dir().join(format!(
                "yb_finalize_test_{}_{}",
                std::process::id(),
                std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .unwrap()
                    .as_nanos()
            ));
            let _ = tokio_fs::create_dir_all(&dir).await;

            // source == final is a no-op
            let same = dir.join("same.mp4");
            tokio_fs::write(&same, b"data").await.expect("write");
            finalize_direct_single_stream_async(&same, &same)
                .await
                .expect("noop");
            assert_eq!(tokio_fs::read(&same).await.expect("read"), b"data");

            // compatible rename .m4s -> .m4a creates missing parent dir and overwrites existing file
            let src = dir.join("audio.m4s");
            let dst = dir.join("nested").join("final.m4a");
            tokio_fs::write(&src, b"new-audio").await.expect("write src");
            tokio_fs::create_dir_all(dst.parent().unwrap())
                .await
                .expect("mkdir");
            tokio_fs::write(&dst, b"old-audio").await.expect("write dst");
            finalize_direct_single_stream_async(&src, &dst)
                .await
                .expect("rename");
            assert!(!src.exists());
            assert_eq!(tokio_fs::read(&dst).await.expect("read dst"), b"new-audio");

            let _ = tokio_fs::remove_dir_all(&dir).await;
        });
    }
}
