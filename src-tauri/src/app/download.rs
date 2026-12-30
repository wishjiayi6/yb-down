use std::sync::Arc;

use tauri::{async_runtime, AppHandle, Emitter};
use tokio::{
    fs as tokio_fs,
    io::{AsyncBufReadExt, BufReader as TokioBufReader},
    sync::Mutex as AsyncMutex,
};

use crate::app::auth::{
    invalidate_youtube_webview_precheck_cache, is_youtube_webview_auth_source,
    refresh_youtube_webview_cookie_file_for_request, sync_youtube_webview_cookies_from_app,
};
use crate::app::models::{DownloadLaunchConfig, DownloadRequest, DownloadTask, ProgressPayload};
use crate::app::preview::{
    is_bilibili_url, is_youtube_url, resolve_bilibili_direct_download_plan_async,
};
use crate::app::runtime::{
    build_download_failure_message, build_format_selector, build_output_template,
    clear_progress_emit_state, compute_history_task_download_elapsed_seconds,
    compute_history_task_elapsed_seconds, compute_history_task_timing_snapshot,
    compute_history_task_video_download_elapsed_seconds, compute_task_average_speed,
    ensure_youtube_po_token_provider_for_request, format_average_speed,
    freeze_history_task_download_elapsed_seconds_with_value,
    freeze_history_task_video_download_elapsed_seconds, normalize_elapsed_seconds_value,
    now_string, remove_process, render_command_for_debug, take_control_action, timing_debug_log,
    update_history_last_error, update_history_metadata, update_history_metadata_async,
    update_history_progress, update_history_status, update_max_speed,
    upsert_completed_history_task,
};
use crate::app::state::DownloadStore;

#[path = "download/bili_direct/mod.rs"]
mod bili_direct;
#[path = "download/clip.rs"]
pub(in crate::app) mod clip;
#[path = "download/probe.rs"]
pub(in crate::app) mod probe;
#[path = "download/http_chunked.rs"]
mod http_chunked;
#[path = "download/youtube_direct.rs"]
mod youtube_direct;
#[path = "download/danmaku.rs"]
mod danmaku;
#[path = "download/retry_policy.rs"]
mod retry_policy;
#[path = "download/subtitles.rs"]
mod subtitles;
#[path = "download/native_merge.rs"]
pub(in crate::app) mod native_merge;
#[path = "download/post_assets.rs"]
mod post_assets;
#[path = "download/ffmpeg_merge.rs"]
mod ffmpeg_merge;
#[path = "download/speed_limit.rs"]
mod speed_limit;
#[path = "download/yt_dlp_command.rs"]
mod yt_dlp_command;
#[path = "download/yt_dlp_output.rs"]
mod yt_dlp_output;
#[path = "download/runner_helpers.rs"]
mod runner_helpers;
use runner_helpers::*;
pub(super) use runner_helpers::{
    append_bili_merge_debug_log, emit_download_progress, should_restart_running_task_for_speed_limit,
};
use native_merge::*;
use post_assets::*;
pub(super) use post_assets::matches_task_output_file_name;
use ffmpeg_merge::*;
pub(super) use speed_limit::*;
use yt_dlp_output::*;

use bili_direct::*;
use danmaku::*;
use retry_policy::*;

pub(super) const INTERNAL_FFMPEG_PROGRESS_PREFIX: &str = "__FFMPEG_MERGE_PROGRESS__:";
const INTERNAL_YT_DLP_STREAM_METADATA_PREFIX: &str = "__YBDOWN_SELECTED_STREAM__:";
const YT_DLP_SELECTED_STREAM_PRINT_TEMPLATE: &str =
    "before_dl:__YBDOWN_SELECTED_STREAM__:resolution=%(resolution)s|width=%(width)s|height=%(height)s|vcodec=%(vcodec)s|acodec=%(acodec)s|abr=%(abr)s";
const DIRECT_FFMPEG_PROGRESS_START: f64 = 98.0;

/// 根据任务配置启动下载进程，并在结束后处理合并、补资源和状态更新。
pub(super) async fn spawn_download_process(
    app: &AppHandle,
    store: &DownloadStore,
    task: DownloadTask,
    request: DownloadRequest,
) -> Result<(), String> {
    Box::pin(spawn_download_process_inner(
        app, store, task, request, true, true, 0, false,
    ))
    .await
}

/// 向前端和历史记录上报当前下载任务的阶段性状态文案。
async fn emit_download_stage_message(
    app: &AppHandle,
    store: &DownloadStore,
    task: &DownloadTask,
    message: &str,
    source: &str,
) {
    let elapsed_seconds = compute_history_task_elapsed_seconds(store, &task.id, task);
    let _ = update_history_progress(
        store,
        &task.id,
        task.progress,
        None,
        None,
        None,
        None,
        Some(message.to_string()),
        Some(elapsed_seconds),
    );
    let _ = emit_download_progress(
        app,
        store,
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
            total_bytes: task.total_bytes,
            downloaded_bytes: task.downloaded_bytes,
            video_total_bytes: task.video_total_bytes,
            progress: Some(task.progress),
            speed: None,
            max_speed: task.max_speed.clone(),
            average_speed: task.average_speed.clone(),
            eta: None,
            message: Some(message.to_string()),
            status: Some("running".to_string()),
            elapsed_seconds: Some(elapsed_seconds),
            download_elapsed_seconds: None,
            video_download_elapsed_seconds: None,
            finished_at: None,
        },
        source,
    );
}

/// 启动对应的后台异步任务。
async fn spawn_download_process_inner(
    app: &AppHandle,
    store: &DownloadStore,
    mut task: DownloadTask,
    mut request: DownloadRequest,
    allow_relaxed_retry: bool,
    allow_webview_cookie_refresh_retry: bool,
    failed_retry_attempt: u32,
    skip_youtube_cookies: bool,
) -> Result<(), String> {
    if is_youtube_url(&request.url) {
        emit_download_stage_message(
            app,
            store,
            &task,
            "正在准备 YouTube 下载环境",
            "download:stage:pot",
        )
        .await;
    }
    if let Err(err) = ensure_youtube_po_token_provider_for_request(&request, &request.url).await {
        eprintln!("[pot-provider] 下载前启动失败，已降级继续执行: {err}");
    }
    if skip_youtube_cookies && is_youtube_url(&request.url) {
        request.cookies_file = None;
        request.cookies_from_browser = None;
    } else {
        if is_youtube_url(&request.url) {
            emit_download_stage_message(
                app,
                store,
                &task,
                "正在准备下载参数",
                "download:stage:cookie",
            )
            .await;
        }
        let _ = tokio::time::timeout(
            YOUTUBE_COOKIE_REFRESH_TIMEOUT,
            refresh_youtube_webview_cookie_file_for_request(app, &mut request),
        )
        .await;
    }

    if should_use_bilibili_direct_download(&request) {
        emit_download_stage_message(
            app,
            store,
            &task,
            "正在获取 B 站播放地址",
            "download:stage:bili_plan",
        )
        .await;
        match resolve_bilibili_direct_download_plan_async(&request, &task).await {
            Ok(Some(plan)) => {
                check_pause_or_cancel_before_process_start(store, &task.id).await?;
                return spawn_bilibili_direct_download_process(app, store, task, request, plan)
                    .await;
            }
            Ok(None) => {}
            Err(err) => {
                if err != "任务已暂停" && err != "任务已取消" {
                    let config = store.runtime_config.bili_failed_retry_config.lock().await.clone();
                    if config.enabled {
                        if let Some(error_type) =
                            classify_bili_failed_retry_error_for_yt_dlp(&err, "")
                        {
                            if config.error_types.iter().any(|item| item == error_type)
                                && failed_retry_attempt < config.retry_count
                            {
                                let next_attempt = failed_retry_attempt.saturating_add(1);
                                let backoff_secs =
                                    failed_retry_backoff_seconds(false, next_attempt);
                                let retry_message = format!(
                                    "命中 B站失败重试条件（{}），{} 秒后重试 ({}/{})",
                                    bili_failed_retry_type_label(error_type),
                                    backoff_secs,
                                    next_attempt,
                                    config.retry_count
                                );
                                let _ = update_history_last_error(
                                    store,
                                    &task.id,
                                    Some(err.clone()),
                                );
                                let _ = update_history_status(
                                    store,
                                    &task.id,
                                    "running",
                                    Some(retry_message.clone()),
                                    None,
                                    None,
                                    None,
                                )
                                .await;
                                let _ = emit_download_progress(
                                    app,
                                    store,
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
                                        total_bytes: task.total_bytes,
                                        downloaded_bytes: task.downloaded_bytes,
                                        video_total_bytes: task.video_total_bytes,
                                        progress: None,
                                        speed: None,
                                        max_speed: task.max_speed.clone(),
                                        average_speed: task.average_speed.clone(),
                                        eta: None,
                                        message: Some(retry_message),
                                        status: Some("running".to_string()),
                                        elapsed_seconds: None,
                                        download_elapsed_seconds: task.download_elapsed_seconds,
                                        video_download_elapsed_seconds: task
                                            .video_download_elapsed_seconds,
                                        finished_at: None,
                                    },
                                    "bili_direct:plan_retry",
                                );
                                wait_failed_retry_backoff_or_control(
                                    store,
                                    &task.id,
                                    backoff_secs,
                                )
                                .await?;
                                return Box::pin(spawn_download_process_inner(
                                    app,
                                    store,
                                    task,
                                    request,
                                    allow_relaxed_retry,
                                    allow_webview_cookie_refresh_retry,
                                    next_attempt,
                                    skip_youtube_cookies,
                                ))
                                .await;
                            }
                        }
                    }
                }
                return Err(err);
            }
        }
    }

    let bilibili_yt_dlp_selection = if is_bilibili_url(&request.url)
        && matches!(request.bili_parse_mode.as_deref(), Some("yt-dlp"))
    {
        match tokio::time::timeout(
            DOWNLOAD_PROBE_TIMEOUT,
            build_precise_bilibili_yt_dlp_selector_async(&request),
        )
        .await
        {
            Ok(selection) => selection,
            Err(_) => None,
        }
    } else {
        None
    };
    let (bilibili_yt_dlp_precise_selector, bilibili_precomputed_merge_plan) =
        match bilibili_yt_dlp_selection {
            Some((selector, plan)) => (Some(selector), plan),
            None => (None, None),
        };
    let format_selector = bilibili_yt_dlp_precise_selector
        .clone()
        .unwrap_or_else(|| build_format_selector(&request));
    let is_collection_entry_task = task
        .collection_title
        .as_deref()
        .map(str::trim)
        .is_some_and(|value| !value.is_empty());
    let resume_like_task = is_resume_like_task(&task);
    if youtube_direct::should_attempt_youtube_direct_fast_path(
        &request,
        &task,
        is_collection_entry_task,
        resume_like_task,
    ) {
        emit_download_stage_message(
            app,
            store,
            &task,
            "正在探测 YouTube 直链加速通道",
            "download:stage:youtube_direct_probe",
        )
        .await;
        match youtube_direct::try_download_youtube_direct_fast_path(
            app,
            store,
            &mut task,
            &request,
            &format_selector,
        )
        .await
        {
            Ok(true) => return Ok(()),
            Ok(false) => {
                emit_download_stage_message(
                    app,
                    store,
                    &task,
                    "使用原生下载通道",
                    "download:stage:youtube_direct_fallback",
                )
                .await;
            }
            Err(err) => return Err(err),
        }
    }
    let is_clip_download = clip::resolve_clip_config(&request).is_some();
    let persisted_launch_config = task.launch_config.clone();
    let inferred_native_merge_plan = if resume_like_task && !is_clip_download {
        infer_native_merge_plan_from_existing_files_async(&task).await
    } else {
        None
    };
    let native_merge_plan = if is_clip_download {
        None
    } else if inferred_native_merge_plan.is_some() {
        inferred_native_merge_plan
    } else if let Some(native_merge) = persisted_launch_config
        .as_ref()
        .and_then(|config| config.native_merge.as_ref())
    {
        Some(native_merge_snapshot_to_plan(native_merge))
    } else if request.media_mode != "audio"
        && request.media_mode != "video"
        && !request.download_collection
        && !is_collection_entry_task
        && !resume_like_task
    {
        if bilibili_precomputed_merge_plan.is_some() {
            bilibili_precomputed_merge_plan
        } else {
            match resolve_yt_dlp_native_merge_plan_async(&task, &request, &format_selector).await {
                Ok(plan) => plan,
                Err(err) => {
                    timing_debug_log(
                        "download:native_merge:probe_fallback",
                        &format!("id={} error={}", task.id, err),
                    );
                    None
                }
            }
        }
    } else {
        None
    };
    let use_native_ffmpeg_merge = if is_clip_download {
        false
    } else if native_merge_plan.is_some() {
        true
    } else {
        persisted_launch_config
            .as_ref()
            .map(|config| config.use_native_ffmpeg_merge)
            .unwrap_or(false)
    };
    let native_merge_paths = native_merge_plan
        .as_ref()
        .map(|plan| build_yt_dlp_native_merge_temp_paths(&task, plan));
    let is_youtube_collection_related_download =
        is_youtube_url(&request.url) && (request.download_collection || is_collection_entry_task);
    let output_template = if use_native_ffmpeg_merge {
        build_yt_dlp_native_merge_download_template(&task)
    } else {
        persisted_launch_config
            .as_ref()
            .map(|config| config.output_template.clone())
            .unwrap_or_else(|| build_output_template(&task))
    };
    let format_argument = if request.media_mode == "audio" {
        persisted_launch_config
            .as_ref()
            .and_then(|config| config.format_argument.clone())
    } else if use_native_ffmpeg_merge {
        native_merge_plan
            .as_ref()
            .map(|plan| format!("{},{}", plan.video_format_id, plan.audio_format_id))
    } else {
        persisted_launch_config
            .as_ref()
            .and_then(|config| config.format_argument.clone())
            .or_else(|| Some(format_selector.clone()))
    };
    let next_launch_config = DownloadLaunchConfig {
        output_template: output_template.clone(),
        format_argument: format_argument.clone(),
        use_native_ffmpeg_merge,
        native_merge: native_merge_plan
            .as_ref()
            .map(native_merge_plan_to_snapshot),
    };
    if task.launch_config.as_ref() != Some(&next_launch_config) {
        task.launch_config = Some(next_launch_config);
        update_history_metadata_async(store, &task).await?;
    }

    timing_debug_log(
        "download:native_merge:decision",
        &format!(
            "id={} resume_like_task={} progress={} elapsed_seconds={} downloaded_bytes={} download_elapsed_seconds={} video_download_elapsed_seconds={} request_media_mode={} request_download_collection={} is_collection_entry_task={} inferred_native_merge={} persisted_launch_config={} use_native_ffmpeg_merge={} output_template_mode={} format_selector={} format_argument={} output_template={}",
            task.id,
            resume_like_task,
            task.progress,
            task.elapsed_seconds,
            task.downloaded_bytes
                .map(|value| value.to_string())
                .unwrap_or_else(|| "-".to_string()),
            task.download_elapsed_seconds
                .map(|value| value.to_string())
                .unwrap_or_else(|| "-".to_string()),
            task.video_download_elapsed_seconds
                .map(|value| value.to_string())
                .unwrap_or_else(|| "-".to_string()),
            request.media_mode,
            request.download_collection,
            is_collection_entry_task,
            native_merge_plan.is_some(),
            persisted_launch_config.is_some(),
            use_native_ffmpeg_merge,
            if use_native_ffmpeg_merge {
                "native-merge-temp"
            } else {
                "standard"
            },
            format_selector,
            format_argument
                .as_deref()
                .unwrap_or("-"),
            output_template,
        ),
    );

    if is_bilibili_url(&request.url) && matches!(request.bili_parse_mode.as_deref(), Some("yt-dlp"))
    {
        append_yt_dlp_bili_debug_log(
            &task,
            format!(
                "request url={} collection_title={:?} media_mode={} selected_resolution={:?} task_resolution={:?} selected_container={:?} codec={:?} audio_codec={:?} audio_quality={:?} precise_selector={:?} final_selector={}",
                request.url,
                task.collection_title,
                request.media_mode,
                request.selected_resolution,
                task.resolution,
                request.selected_container,
                request.codec,
                request.audio_codec,
                request.audio_quality,
                bilibili_yt_dlp_precise_selector,
                format_selector
            ),
        );
    }

    let yt_dlp_command::PreparedYtDlpCommand {
        command,
        has_custom_format,
        native_audio_convert_target,
    } = yt_dlp_command::build_yt_dlp_download_command(
        store,
        &task,
        &request,
        &output_template,
        &format_selector,
        format_argument.as_deref(),
        use_native_ffmpeg_merge,
        is_youtube_collection_related_download,
    )
    .await;
    check_pause_or_cancel_before_process_start(store, &task.id).await?;
    let debug_command = render_command_for_debug(&command);
    let startup_status_message = "正在开始下载".to_string();
    let elapsed_seconds = compute_history_task_elapsed_seconds(store, &task.id, &task);
    let _ = update_history_progress(
        store,
        &task.id,
        task.progress,
        None,
        None,
        None,
        None,
        Some(startup_status_message.clone()),
        Some(elapsed_seconds),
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
            total_bytes: task.total_bytes,
            downloaded_bytes: None,
            video_total_bytes: task.video_total_bytes,
            progress: Some(task.progress),
            speed: None,
            max_speed: task.max_speed.clone(),
            average_speed: task.average_speed.clone(),
            eta: None,
            message: Some(startup_status_message),
            status: Some("running".to_string()),
            elapsed_seconds: Some(elapsed_seconds),
            download_elapsed_seconds: None,
            video_download_elapsed_seconds: None,
            finished_at: None,
        },
    );

    let child = Arc::new(AsyncMutex::new(
        tokio::process::Command::from(command)
            .spawn()
            .map_err(|err| format!("启动 yt-dlp 失败: {err} | yt-dlp命令: {debug_command}"))?,
    ));
    let run_started_at = std::time::Instant::now();
    let process_started_at = Arc::new(AsyncMutex::new(None::<std::time::Instant>));
    let local_video_download_elapsed_seconds = Arc::new(AsyncMutex::new(None::<u64>));
    let runtime_native_merge_observation =
        Arc::new(AsyncMutex::new(RuntimeNativeMergeObservation::default()));

    replace_running_process(store, &task.id, child.clone()).await?;

    let stdout = child
        .lock()
        .await
        .stdout
        .take()
        .ok_or_else(|| "无法读取 yt-dlp stdout".to_string())?;
    let stderr = child
        .lock()
        .await
        .stderr
        .take()
        .ok_or_else(|| "无法读取 yt-dlp stderr".to_string())?;

    let app_stdout = app.clone();
    let task_stdout = task.clone();
    let store_stdout = store.clone();
    let process_started_at_stdout = process_started_at.clone();
    let local_video_download_elapsed_seconds_stdout = local_video_download_elapsed_seconds.clone();
    let native_merge_paths_stdout = native_merge_paths.clone();
    let runtime_native_merge_observation_stdout = runtime_native_merge_observation.clone();
    let output_path = Arc::new(AsyncMutex::new(None::<String>));
    let local_peak_speed = Arc::new(AsyncMutex::new(None::<String>));
    let local_peak_speed_stdout = local_peak_speed.clone();
    let output_path_stdout = output_path.clone();
    let stdout_handle = async_runtime::spawn(async move {
        let mut reader = TokioBufReader::new(stdout).lines();
        while let Ok(Some(line)) = reader.next_line().await {
            handle_yt_dlp_line(
                &app_stdout,
                &store_stdout,
                &task_stdout,
                line,
                false,
                Some(&output_path_stdout),
                Some(&local_peak_speed_stdout),
                Some(&local_video_download_elapsed_seconds_stdout),
                native_merge_paths_stdout.as_ref(),
                Some(&runtime_native_merge_observation_stdout),
                Some(&process_started_at_stdout),
                None,
            )
            .await;
        }
    });

    let app_stderr = app.clone();
    let task_stderr = task.clone();
    let store_stderr = store.clone();
    let process_started_at_stderr = process_started_at.clone();
    let local_video_download_elapsed_seconds_stderr = local_video_download_elapsed_seconds.clone();
    let native_merge_paths_stderr = native_merge_paths.clone();
    let runtime_native_merge_observation_stderr = runtime_native_merge_observation.clone();
    let output_path_stderr = output_path.clone();
    let local_peak_speed_stderr = local_peak_speed.clone();
    let stderr_lines = Arc::new(AsyncMutex::new(
        std::collections::VecDeque::<String>::with_capacity(200),
    ));
    let stderr_lines_handle = stderr_lines.clone();
    let stderr_handle = async_runtime::spawn(async move {
        let mut reader = TokioBufReader::new(stderr).lines();
        while let Ok(Some(line)) = reader.next_line().await {
            {
                let mut lines = stderr_lines_handle.lock().await;
                if lines.len() >= 200 {
                    lines.pop_front();
                }
                lines.push_back(line.clone());
            }
            handle_yt_dlp_line(
                &app_stderr,
                &store_stderr,
                &task_stderr,
                line,
                true,
                Some(&output_path_stderr),
                Some(&local_peak_speed_stderr),
                Some(&local_video_download_elapsed_seconds_stderr),
                native_merge_paths_stderr.as_ref(),
                Some(&runtime_native_merge_observation_stderr),
                Some(&process_started_at_stderr),
                None,
            )
            .await;
        }
    });

    let status = {
        let mut child = child.lock().await;
        child
            .wait()
            .await
            .map_err(|err| format!("等待下载进程失败: {err}"))?
    };
    let _ = stdout_handle.await;
    let _ = stderr_handle.await;
    remove_process(store, &task.id).await?;

    let control_action = take_control_action(store, &task.id).await?;

    if let Some(action) = control_action {
        if action == "restarting" {
            return Ok(());
        }
        if action == "paused" {
            return Err("任务已暂停".to_string());
        }
        if action == "cancelled" {
            return Err("任务已取消".to_string());
        }
    }

    let stderr_text = {
        let lines = stderr_lines.lock().await;
        lines.iter().cloned().collect::<Vec<_>>().join("\n")
    };
    let pre_run_elapsed_seconds = normalize_elapsed_seconds_value(task.elapsed_seconds);
    let current_run_elapsed_seconds = process_started_at
        .try_lock()
        .ok()
        .and_then(|started_at| started_at.as_ref().map(|value| value.elapsed().as_secs()))
        .unwrap_or_else(|| run_started_at.elapsed().as_secs());
    let local_download_elapsed_seconds = pre_run_elapsed_seconds
        .saturating_add(current_run_elapsed_seconds)
        .max(1);
    let local_video_download_elapsed_seconds_value = local_video_download_elapsed_seconds
        .try_lock()
        .ok()
        .and_then(|value| *value);
    let local_peak_speed_value = local_peak_speed
        .try_lock()
        .ok()
        .and_then(|speed| speed.clone());
    let mut local_merge_elapsed_seconds = 0_u64;

    if is_bilibili_url(&request.url) && matches!(request.bili_parse_mode.as_deref(), Some("yt-dlp"))
    {
        let stderr_summary = stderr_text
            .lines()
            .rev()
            .take(4)
            .collect::<Vec<_>>()
            .into_iter()
            .rev()
            .collect::<Vec<_>>()
            .join(" | ");
        append_yt_dlp_bili_debug_log(
            &task,
            format!(
                "process_exit success={} code={:?} selected_resolution={:?} task_resolution={:?} final_selector={} stderr_tail={}",
                status.success(),
                status.code(),
                request.selected_resolution,
                task.resolution,
                format_selector,
                stderr_summary
            ),
        );
    }

    if !status.success()
        && allow_relaxed_retry
        && should_retry_with_relaxed_codec_filters(&request, &stderr_text)
    {
        let mut retry_task = task.clone();
        retry_task.codec = None;
        retry_task.audio_codec = None;
        retry_task.launch_config = None;
        let retry_request = build_relaxed_codec_retry_request(&request);
        let retry_message = "当前视频不提供所选编码，已自动放宽编码条件后重试".to_string();
        let elapsed_seconds = compute_history_task_elapsed_seconds(store, &task.id, &task);
        let _ = update_history_progress(
            store,
            &task.id,
            task.progress,
            None,
            None,
            None,
            None,
            Some(retry_message.clone()),
            Some(elapsed_seconds),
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
                codec: None,
                audio_codec: None,
                duration: task.duration,
                total_bytes: task.total_bytes,
                downloaded_bytes: None,
                video_total_bytes: task.video_total_bytes,
                progress: Some(task.progress),
                speed: None,
                max_speed: task.max_speed.clone(),
                average_speed: task.average_speed.clone(),
                eta: None,
                message: Some(retry_message),
                status: Some("running".to_string()),
                elapsed_seconds: Some(elapsed_seconds),
                download_elapsed_seconds: Some(compute_history_task_download_elapsed_seconds(
                    store, &task.id, &task,
                )),
                video_download_elapsed_seconds: Some(
                    compute_history_task_video_download_elapsed_seconds(store, &task.id, &task),
                ),
                finished_at: None,
            },
        );
        return Box::pin(spawn_download_process_inner(
            app,
            store,
            retry_task,
            retry_request,
            true,
            allow_webview_cookie_refresh_retry,
            failed_retry_attempt,
            skip_youtube_cookies,
        ))
        .await;
    }

    if !status.success()
        && allow_relaxed_retry
        && should_retry_collection_with_relaxed_format(&task, &request, &stderr_text)
    {
        let mut retry_task = task.clone();
        retry_task.launch_config = None;
        let retry_request = build_relaxed_youtube_collection_retry_request(&request);
        let retry_message = "当前视频不提供所选格式，已自动放宽格式条件后重试".to_string();
        let elapsed_seconds = compute_history_task_elapsed_seconds(store, &task.id, &task);
        let _ = update_history_progress(
            store,
            &task.id,
            task.progress,
            None,
            None,
            None,
            None,
            Some(retry_message.clone()),
            Some(elapsed_seconds),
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
                total_bytes: task.total_bytes,
                downloaded_bytes: None,
                video_total_bytes: task.video_total_bytes,
                progress: Some(task.progress),
                speed: None,
                max_speed: task.max_speed.clone(),
                average_speed: task.average_speed.clone(),
                eta: None,
                message: Some(retry_message),
                status: Some("running".to_string()),
                elapsed_seconds: Some(elapsed_seconds),
                download_elapsed_seconds: Some(compute_history_task_download_elapsed_seconds(
                    store, &task.id, &task,
                )),
                video_download_elapsed_seconds: Some(
                    compute_history_task_video_download_elapsed_seconds(store, &task.id, &task),
                ),
                finished_at: None,
            },
        );
        return Box::pin(spawn_download_process_inner(
            app,
            store,
            retry_task,
            retry_request,
            false,
            allow_webview_cookie_refresh_retry,
            failed_retry_attempt,
            skip_youtube_cookies,
        ))
        .await;
    }

    if status.success() {
        // yt-dlp 网络流已下载完毕：提前释放网络下载槽位，让队列中的下一个视频在本任务合并/后处理期间立刻开始下载
        crate::app::release_network_download_slot_and_pump(app, store, &task.id).await;
        let is_yt_dlp_internal_audio_extract =
            has_custom_format && request.media_mode == "audio";
        if !is_yt_dlp_internal_audio_extract {
            let _ = freeze_history_task_download_elapsed_seconds_with_value(
                store,
                &task.id,
                &task,
                local_download_elapsed_seconds,
            );
        }
        let output_hint = if let Some(paths) = native_merge_paths.as_ref() {
            let _merge_permit = match store.tasks.merge_semaphore.clone().try_acquire_owned() {
                Ok(permit) => Some(permit),
                Err(_) => {
                    let _ = emit_download_progress(
                        app,
                        store,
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
                            total_bytes: task.total_bytes,
                            downloaded_bytes: task.total_bytes,
                            video_total_bytes: task.video_total_bytes,
                            progress: Some(DIRECT_FFMPEG_PROGRESS_START),
                            speed: None,
                            max_speed: task.max_speed.clone(),
                            average_speed: task.average_speed.clone(),
                            eta: None,
                            message: Some("等待合并队列".to_string()),
                            status: Some("running".to_string()),
                            elapsed_seconds: Some(local_download_elapsed_seconds),
                            download_elapsed_seconds: Some(local_download_elapsed_seconds),
                            video_download_elapsed_seconds: task.video_download_elapsed_seconds,
                            finished_at: None,
                        },
                        "yt_dlp:merge_queue",
                    );
                    store.tasks.merge_semaphore.clone().acquire_owned().await.ok()
                }
            };
            let merge_started_at = std::time::Instant::now();
            let actual_merged_path = match run_ffmpeg_native_merge_with_fallback(
                app,
                store,
                &task,
                &paths.video_path,
                &paths.audio_path,
                &paths.merged_path,
                "FFmpeg 合并 0.0%",
                DIRECT_FFMPEG_PROGRESS_START,
                DIRECT_FFMPEG_PROGRESS_END,
                task.total_bytes,
                None,
            )
            .await
            {
                Ok(FfmpegMergeOutcome::Completed { output_path }) => output_path,
                Ok(FfmpegMergeOutcome::Restarting) => return Ok(()),
                Err(merge_err) => {
                    if is_bilibili_url(&request.url)
                        && merge_err != "任务已暂停"
                        && merge_err != "任务已取消"
                    {
                        let config = store.runtime_config.bili_failed_retry_config.lock().await.clone();
                        if config.enabled {
                            if let Some(error_type) =
                                classify_bili_failed_retry_error_for_yt_dlp(&merge_err, "")
                            {
                                if config.error_types.iter().any(|item| item == error_type)
                                    && failed_retry_attempt < config.retry_count
                                {
                                    let _ = tokio_fs::remove_file(&paths.video_path).await;
                                    let _ = tokio_fs::remove_file(&paths.audio_path).await;
                                    let _ = tokio_fs::remove_file(&paths.merged_path).await;
                                    let _ = remove_process(store, &task.id).await;
                                    let _ = clear_progress_emit_state(store, &task.id);
                                    let next_attempt = failed_retry_attempt.saturating_add(1);
                                    let backoff_secs =
                                        failed_retry_backoff_seconds(false, next_attempt);
                                    let retry_message = format!(
                                        "命中 B站失败重试条件（{}），{} 秒后重试 ({}/{})",
                                        bili_failed_retry_type_label(error_type),
                                        backoff_secs,
                                        next_attempt,
                                        config.retry_count
                                    );
                                    let _ = update_history_last_error(
                                        store,
                                        &task.id,
                                        Some(merge_err.clone()),
                                    );
                                    let _ = update_history_status(
                                        store,
                                        &task.id,
                                        "running",
                                        Some(retry_message.clone()),
                                        None,
                                        None,
                                        None,
                                    )
                                    .await;
                                    let _ = emit_download_progress(
                                        app,
                                        store,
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
                                            total_bytes: task.total_bytes,
                                            downloaded_bytes: task.downloaded_bytes,
                                            video_total_bytes: task.video_total_bytes,
                                            progress: None,
                                            speed: None,
                                            max_speed: task.max_speed.clone(),
                                            average_speed: task.average_speed.clone(),
                                            eta: None,
                                            message: Some(retry_message),
                                            status: Some("running".to_string()),
                                            elapsed_seconds: None,
                                            download_elapsed_seconds: task.download_elapsed_seconds,
                                            video_download_elapsed_seconds: task
                                                .video_download_elapsed_seconds,
                                            finished_at: None,
                                        },
                                        "yt_dlp:merge_retry",
                                    );
                                    wait_failed_retry_backoff_or_control(
                                        store,
                                        &task.id,
                                        backoff_secs,
                                    )
                                    .await?;
                                    return Box::pin(spawn_download_process_inner(
                                        app,
                                        store,
                                        task,
                                        request,
                                        allow_relaxed_retry,
                                        allow_webview_cookie_refresh_retry,
                                        next_attempt,
                                        skip_youtube_cookies,
                                    ))
                                    .await;
                                }
                            }
                        }
                    }
                    return Err(merge_err);
                }
            };
            local_merge_elapsed_seconds = merge_started_at.elapsed().as_secs();
            let actual_final_path = if actual_merged_path == paths.merged_path {
                paths.final_path.clone()
            } else if let Some(ext) = actual_merged_path.extension() {
                paths.final_path.with_extension(ext)
            } else {
                paths.final_path.clone()
            };
            finalize_direct_single_stream_async(&actual_merged_path, &actual_final_path).await?;
            rename_native_merge_danmaku_file_async(&task).await?;
            let _ = tokio_fs::remove_file(&paths.video_path).await;
            let _ = tokio_fs::remove_file(&paths.audio_path).await;
            remove_process(store, &task.id).await?;
            Some(actual_final_path.to_string_lossy().to_string())
        } else if let Some(target_audio_format) = native_audio_convert_target {
            let frozen_download_elapsed = local_download_elapsed_seconds.max(1);
            let _ = freeze_history_task_download_elapsed_seconds_with_value(
                store,
                &task.id,
                &task,
                frozen_download_elapsed,
            );
            let mut source_path = output_path
                .try_lock()
                .ok()
                .and_then(|path| path.clone())
                .map(|raw| resolve_download_output_path(&task, &raw))
                .filter(|path| path.is_file());
            if source_path.is_none() {
                if let Ok(mut entries) = tokio_fs::read_dir(&task.output_dir).await {
                    while let Ok(Some(entry)) = entries.next_entry().await {
                        let path = entry.path();
                        let Ok(file_type) = entry.file_type().await else {
                            continue;
                        };
                        if !file_type.is_file() {
                            continue;
                        }
                        let Some(name) = path.file_name().map(|v| v.to_string_lossy().to_string()) else {
                            continue;
                        };
                        if !matches_task_output_file_name(&task, &name)
                            || is_download_sidecar_file_name(&name)
                        {
                            continue;
                        }
                        let ext = path
                            .extension()
                            .and_then(|v| v.to_str())
                            .unwrap_or("")
                            .to_ascii_lowercase();
                        if ext != target_audio_format {
                            source_path = Some(path);
                            break;
                        }
                    }
                }
            }
            if let Some(source_path) = source_path {
                let final_path = source_path.with_extension(target_audio_format);
                let convert_started_at = std::time::Instant::now();
                // 精简版 FFmpeg 下开启时间片时，跳过整首全量音频转码，交由下方本地时间片一次性直剪并转码，避免二次有损重编码
                let defer_audio_convert_to_local_clip =
                    clip::resolve_clip_config(&request).is_some()
                        && !clip::ffmpeg_supports_https_protocol();
                if defer_audio_convert_to_local_clip {
                    Some(source_path.to_string_lossy().to_string())
                } else {
                    finalize_direct_single_stream_with_progress_async(
                        &source_path,
                        &final_path,
                        Some((app, store, &task)),
                    )
                    .await?;
                    local_merge_elapsed_seconds = convert_started_at.elapsed().as_secs();
                    Some(final_path.to_string_lossy().to_string())
                }
            } else {
                output_path.try_lock().ok().and_then(|path| path.clone())
            }
        } else {
            output_path.try_lock().ok().and_then(|path| path.clone())
        };

        let mut calibrated_clip_window = None::<(f64, f64)>;
        let output_hint = if let Some(clip) = clip::resolve_clip_config(&request) {
            if !clip::ffmpeg_supports_https_protocol() {
                let desired_ext = native_audio_convert_target;
                if let Some(outcome) = clip::clip_local_single_file_in_place_async(
                    app,
                    store,
                    &task,
                    &request,
                    output_hint.as_deref(),
                    desired_ext,
                    &clip,
                )
                .await?
                {
                    calibrated_clip_window = outcome.calibrated_subtitle_window;
                    Some(outcome.output_path.to_string_lossy().to_string())
                } else {
                    output_hint
                }
            } else {
                output_hint
            }
        } else {
            output_hint
        };

        let _ = clear_progress_emit_state(store, &task.id);
        let warnings = run_post_download_assets_with_progress(
            app,
            store,
            &task,
            &request,
            use_native_ffmpeg_merge,
            None,
            "yt_dlp:post_process",
            calibrated_clip_window,
        )
        .await;
        let actual_total_bytes = resolve_completed_file_size_async(&task, output_hint).await;
        let completion_message = if warnings.is_empty() {
            "下载完成".to_string()
        } else {
            format!("下载完成，但部分附加资源处理失败: {}", warnings.join("；"))
        };
        let finished_at = now_string();
        if actual_total_bytes != task.total_bytes {
            let mut next_task = task.clone();
            next_task.total_bytes = actual_total_bytes;
            update_history_metadata(store, &next_task).await?;
        }
        if local_download_elapsed_seconds > 0 {
            let _ = freeze_history_task_download_elapsed_seconds_with_value(
                store,
                &task.id,
                &task,
                local_download_elapsed_seconds,
            );
        }
        let local_video_download_elapsed_seconds = if request.media_mode == "audio" {
            0
        } else {
            local_video_download_elapsed_seconds_value.unwrap_or(local_download_elapsed_seconds)
        };
        if local_video_download_elapsed_seconds > 0 {
            let _ = freeze_history_task_video_download_elapsed_seconds(
                store,
                &task.id,
                &task,
                local_video_download_elapsed_seconds,
            );
        }
        let completed_timing_snapshot =
            compute_history_task_timing_snapshot(store, &task.id, &task);
        let completed_download_elapsed_seconds = if is_yt_dlp_internal_audio_extract {
            if completed_timing_snapshot.download_elapsed_seconds > 0 {
                completed_timing_snapshot.download_elapsed_seconds
            } else {
                local_download_elapsed_seconds.max(1)
            }
        } else {
            completed_timing_snapshot
                .download_elapsed_seconds
                .max(local_download_elapsed_seconds)
                .max(1)
        };
        let completed_video_download_elapsed_seconds = if request.media_mode == "audio" {
            0
        } else {
            completed_timing_snapshot
                .video_download_elapsed_seconds
                .max(local_video_download_elapsed_seconds)
        };
        let completed_elapsed_seconds = completed_timing_snapshot
            .elapsed_seconds
            .max(local_download_elapsed_seconds + local_merge_elapsed_seconds)
            .max(completed_download_elapsed_seconds);
        let active_task_snapshot = {
            store
                .tasks.active_tasks
                .try_lock()
                .ok()
                .and_then(|tasks| tasks.iter().find(|item| item.id == task.id).cloned())
        };
        let mut completed_task_for_history = active_task_snapshot.clone().unwrap_or_else(|| {
            store
                .tasks.history
                .try_lock()
                .ok()
                .and_then(|history| history.iter().find(|item| item.id == task.id).cloned())
                .unwrap_or_else(|| task.clone())
        });
        completed_task_for_history.total_bytes = actual_total_bytes;
        completed_task_for_history.elapsed_seconds = completed_elapsed_seconds;
        completed_task_for_history.download_elapsed_seconds =
            (completed_download_elapsed_seconds > 0).then_some(completed_download_elapsed_seconds);
        completed_task_for_history.video_download_elapsed_seconds =
            (completed_video_download_elapsed_seconds > 0)
                .then_some(completed_video_download_elapsed_seconds);
        completed_task_for_history.status = "finished".to_string();
        completed_task_for_history.speed = None;
        completed_task_for_history.eta = None;
        completed_task_for_history.finished_at = Some(finished_at.clone());
        completed_task_for_history.last_message = Some(completion_message.clone());
        completed_task_for_history.max_speed = update_max_speed(
            completed_task_for_history.max_speed.as_deref(),
            local_peak_speed_value
                .as_deref()
                .or(task.max_speed.as_deref()),
        )
        .or(completed_task_for_history.max_speed.clone());
        completed_task_for_history.average_speed =
            compute_task_average_speed(&completed_task_for_history);
        if completed_task_for_history.average_speed.is_none() {
            completed_task_for_history.average_speed = actual_total_bytes
                .and_then(|bytes| format_average_speed(bytes, completed_download_elapsed_seconds));
        }
        update_history_metadata(store, &completed_task_for_history).await?;
        update_history_status(
            store,
            &task.id,
            "finished",
            Some(completion_message.clone()),
            Some(100.0),
            Some(completed_elapsed_seconds),
            Some(finished_at.clone()),
        )
        .await?;
        let completed_task_snapshot = {
            let history = store.tasks.history.lock().await;
            history.iter().find(|item| item.id == task.id).cloned()
        };
        let completed_task_for_completed_list = completed_task_snapshot
            .as_ref()
            .unwrap_or(&completed_task_for_history);
        upsert_completed_history_task(store, completed_task_for_completed_list).await?;
        let payload = ProgressPayload {
            id: task.id.clone(),
            url: Some(task.url.clone()),
            output_dir: Some(task.output_dir.clone()),
            title: completed_task_for_completed_list
                .title
                .clone()
                .or_else(|| task.title.clone()),
            thumbnail: completed_task_for_completed_list
                .thumbnail
                .clone()
                .or_else(|| task.thumbnail.clone()),
            resolution: completed_task_for_completed_list
                .resolution
                .clone()
                .or_else(|| task.resolution.clone()),
            container: completed_task_for_completed_list
                .container
                .clone()
                .or_else(|| task.container.clone()),
            audio_quality: completed_task_for_completed_list
                .audio_quality
                .clone()
                .or_else(|| task.audio_quality.clone()),
            codec: completed_task_for_completed_list
                .codec
                .clone()
                .or_else(|| task.codec.clone()),
            audio_codec: completed_task_for_completed_list
                .audio_codec
                .clone()
                .or_else(|| task.audio_codec.clone()),
            duration: completed_task_for_completed_list.duration.or(task.duration),
            total_bytes: actual_total_bytes,
            downloaded_bytes: actual_total_bytes,
            video_total_bytes: task.video_total_bytes,
            progress: Some(100.0),
            speed: None,
            max_speed: completed_task_snapshot
                .as_ref()
                .and_then(|item| item.max_speed.clone())
                .or_else(|| completed_task_for_history.max_speed.clone())
                .or_else(|| local_peak_speed_value.clone())
                .or_else(|| task.max_speed.clone()),
            average_speed: completed_task_snapshot
                .as_ref()
                .and_then(|item| item.average_speed.clone())
                .or_else(|| completed_task_for_history.average_speed.clone()),
            eta: None,
            message: Some(completion_message.clone()),
            status: Some("finished".to_string()),
            elapsed_seconds: Some(completed_elapsed_seconds),
            download_elapsed_seconds: (completed_download_elapsed_seconds > 0)
                .then_some(completed_download_elapsed_seconds),
            video_download_elapsed_seconds: Some(completed_video_download_elapsed_seconds),
            finished_at: Some(finished_at.clone()),
        };

        let _ = emit_download_progress(app, store, payload, "yt_dlp:finished");
        Ok(())
    } else {
        let _ = clear_progress_emit_state(store, &task.id);
        let failure_message = build_download_failure_message(store, &task.id, status.code());
        if allow_webview_cookie_refresh_retry
            && is_youtube_webview_auth_source().await
            && should_refresh_youtube_webview_cookies_after_failure(
                &request,
                &failure_message,
                &stderr_text,
            )
        {
            eprintln!(
                "[youtube-webview-cookie-refresh][detected] id={} url={} cookies_file={} failure_message={} stderr_tail={}",
                task.id,
                request.url,
                request.cookies_file.as_deref().unwrap_or("-"),
                failure_message,
                stderr_text
                    .lines()
                    .rev()
                    .take(4)
                    .collect::<Vec<_>>()
                    .into_iter()
                    .rev()
                    .collect::<Vec<_>>()
                    .join(" | ")
            );
            eprintln!(
                "[youtube-webview-cookie-refresh][start] id={} url={}",
                task.id,
                request.url
            );
            invalidate_youtube_webview_precheck_cache();
            if let Ok(cookie_path) = sync_youtube_webview_cookies_from_app(app).await {
                eprintln!(
                    "[youtube-webview-cookie-refresh][success] id={} url={} synced_cookie_path={}",
                    task.id,
                    request.url,
                    cookie_path.to_string_lossy()
                );
                let retry_message =
                    "检测到本地授权已过期，已自动刷新并重试"
                        .to_string();
                let _ = update_history_last_error(store, &task.id, Some(failure_message.clone()));
                let _ = update_history_status(
                    store,
                    &task.id,
                    "running",
                    Some(retry_message.clone()),
                    None,
                    None,
                    None,
                )
                .await;
                let _ = emit_download_progress(
                    app,
                    store,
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
                        total_bytes: task.total_bytes,
                        downloaded_bytes: task.downloaded_bytes,
                        video_total_bytes: task.video_total_bytes,
                        progress: None,
                        speed: None,
                        max_speed: task.max_speed.clone(),
                        average_speed: task.average_speed.clone(),
                        eta: None,
                        message: Some(retry_message),
                        status: Some("running".to_string()),
                        elapsed_seconds: None,
                        download_elapsed_seconds: task.download_elapsed_seconds,
                        video_download_elapsed_seconds: task.video_download_elapsed_seconds,
                        finished_at: None,
                    },
                    "yt_dlp:webview_cookie_refresh_retry",
                );
                eprintln!(
                    "[youtube-webview-cookie-refresh][retry] id={} url={} retry_after_sync=true",
                    task.id,
                    request.url
                );
                return Box::pin(spawn_download_process_inner(
                    app,
                    store,
                    task,
                    request,
                    allow_relaxed_retry,
                    false,
                    failed_retry_attempt,
                    skip_youtube_cookies,
                ))
                .await;
            } else {
                eprintln!(
                    "[youtube-webview-cookie-refresh][failed] id={} url={} sync_failed=true",
                    task.id,
                    request.url
                );
            }
        }
        if !skip_youtube_cookies
            && should_retry_youtube_without_cookies_after_failure(
                &request,
                &failure_message,
                &stderr_text,
            )
        {
            let retry_message =
                "携带 YouTube Cookie 无法获取格式，正在尝试不带 Cookie 重试".to_string();
            let _ = update_history_last_error(store, &task.id, Some(failure_message.clone()));
            let _ = update_history_status(
                store,
                &task.id,
                "running",
                Some(retry_message.clone()),
                None,
                None,
                None,
            )
            .await;
            let _ = emit_download_progress(
                app,
                store,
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
                    total_bytes: task.total_bytes,
                    downloaded_bytes: task.downloaded_bytes,
                    video_total_bytes: task.video_total_bytes,
                    progress: None,
                    speed: None,
                    max_speed: task.max_speed.clone(),
                    average_speed: task.average_speed.clone(),
                    eta: None,
                    message: Some(retry_message),
                    status: Some("running".to_string()),
                    elapsed_seconds: None,
                    download_elapsed_seconds: task.download_elapsed_seconds,
                    video_download_elapsed_seconds: task.video_download_elapsed_seconds,
                    finished_at: None,
                },
                "yt_dlp:youtube_cookieless_retry",
            );
            let mut cookieless_request = request.clone();
            cookieless_request.cookies_file = None;
            cookieless_request.cookies_from_browser = None;
            return Box::pin(spawn_download_process_inner(
                app,
                store,
                task,
                cookieless_request,
                allow_relaxed_retry,
                false,
                failed_retry_attempt,
                true,
            ))
            .await;
        }
        let is_bilibili_yt_dlp = is_bilibili_url(&request.url)
            && matches!(request.bili_parse_mode.as_deref(), Some("yt-dlp"));
        if is_bilibili_yt_dlp
            && should_fallback_bilibili_yt_dlp_to_direct(&request, &failure_message, &stderr_text)
        {
            if let Ok(Some(direct_plan)) =
                resolve_bilibili_direct_download_plan_async(&request, &task).await
            {
                let fallback_message =
                    "yt-dlp 无法解析当前 B 站资源，已自动回退 B 站官方直连下载".to_string();
                let _ = update_history_status(
                    store,
                    &task.id,
                    "running",
                    Some(fallback_message),
                    None,
                    None,
                    None,
                )
                .await;
                return spawn_bilibili_direct_download_process(
                    app,
                    store,
                    task,
                    request,
                    direct_plan,
                )
                .await;
            }
        }
        if is_bilibili_yt_dlp {
            let config = store.runtime_config.bili_failed_retry_config.lock().await.clone();
            if config.enabled {
                if let Some(error_type) =
                    classify_bili_failed_retry_error_for_yt_dlp(&failure_message, &stderr_text)
                {
                    if config.error_types.iter().any(|item| item == error_type)
                        && failed_retry_attempt < config.retry_count
                    {
                        let next_attempt = failed_retry_attempt.saturating_add(1);
                        let backoff_secs = failed_retry_backoff_seconds(false, next_attempt);
                        let retry_message = format!(
                            "命中 B站失败重试条件（{}），{} 秒后重试 ({}/{})",
                            bili_failed_retry_type_label(error_type),
                            backoff_secs,
                            next_attempt,
                            config.retry_count
                        );
                        let _ = update_history_last_error(
                            store,
                            &task.id,
                            Some(failure_message.clone()),
                        );
                        let _ = update_history_status(
                            store,
                            &task.id,
                            "running",
                            Some(retry_message.clone()),
                            None,
                            None,
                            None,
                        )
                        .await;
                        let _ = emit_download_progress(
                            app,
                            store,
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
                                total_bytes: task.total_bytes,
                                downloaded_bytes: task.downloaded_bytes,
                                video_total_bytes: task.video_total_bytes,
                                progress: None,
                                speed: None,
                                max_speed: task.max_speed.clone(),
                                average_speed: task.average_speed.clone(),
                                eta: None,
                                message: Some(retry_message),
                                status: Some("running".to_string()),
                                elapsed_seconds: None,
                                download_elapsed_seconds: task.download_elapsed_seconds,
                                video_download_elapsed_seconds: task.video_download_elapsed_seconds,
                                finished_at: None,
                            },
                            "yt_dlp:retry",
                        );
                        wait_failed_retry_backoff_or_control(store, &task.id, backoff_secs).await?;
                        return Box::pin(spawn_download_process_inner(
                            app,
                            store,
                            task,
                            request,
                            allow_relaxed_retry,
                            allow_webview_cookie_refresh_retry,
                            next_attempt,
                            skip_youtube_cookies,
                        ))
                        .await;
                    }
                }
            }
        }
        let is_youtube_task = is_youtube_url(&request.url);
        if is_youtube_task {
            let config = store.runtime_config.youtube_failed_retry_config.lock().await.clone();
            if config.enabled {
                if let Some(error_type) =
                    classify_youtube_failed_retry_error(&failure_message, &stderr_text)
                {
                    if config.error_types.iter().any(|item| item == error_type)
                        && failed_retry_attempt < config.retry_count
                    {
                        let next_attempt = failed_retry_attempt.saturating_add(1);
                        let backoff_secs = failed_retry_backoff_seconds(true, next_attempt);
                        let retry_message = format!(
                            "命中 YouTube 失败重试条件（{}），{} 秒后重试 ({}/{})",
                            youtube_failed_retry_type_label(error_type),
                            backoff_secs,
                            next_attempt,
                            config.retry_count
                        );
                        let _ = update_history_last_error(
                            store,
                            &task.id,
                            Some(failure_message.clone()),
                        );
                        let _ = update_history_status(
                            store,
                            &task.id,
                            "running",
                            Some(retry_message.clone()),
                            None,
                            None,
                            None,
                        )
                        .await;
                        let _ = emit_download_progress(
                            app,
                            store,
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
                                total_bytes: task.total_bytes,
                                downloaded_bytes: task.downloaded_bytes,
                                video_total_bytes: task.video_total_bytes,
                                progress: None,
                                speed: None,
                                max_speed: task.max_speed.clone(),
                                average_speed: task.average_speed.clone(),
                                eta: None,
                                message: Some(retry_message),
                                status: Some("running".to_string()),
                                elapsed_seconds: None,
                                download_elapsed_seconds: task.download_elapsed_seconds,
                                video_download_elapsed_seconds: task.video_download_elapsed_seconds,
                                finished_at: None,
                            },
                            "yt_dlp:youtube_retry",
                        );
                        wait_failed_retry_backoff_or_control(store, &task.id, backoff_secs).await?;
                        return Box::pin(spawn_download_process_inner(
                            app,
                            store,
                            task,
                            request,
                            allow_relaxed_retry,
                            allow_webview_cookie_refresh_retry,
                            next_attempt,
                            skip_youtube_cookies,
                        ))
                        .await;
                    }
                }
            }
        }
        Err(failure_message)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;
    use std::process::Command;

    #[test]
    fn parse_speed_limit_supports_mbps_and_legacy_megabytes() {
        assert_eq!(
            canonicalize_speed_limit_value("limit_1000mbps").as_deref(),
            Some("limit_1000mbps")
        );
        assert_eq!(
            canonicalize_speed_limit_value("1000Mbps").as_deref(),
            Some("limit_1000mbps")
        );
        assert_eq!(
            canonicalize_speed_limit_value("1000M").as_deref(),
            Some("limit_1000mbps")
        );
        assert_eq!(
            parse_speed_limit_bytes_per_second("limit_1000mbps"),
            Some(125_000_000)
        );
        assert_eq!(parse_speed_limit_bytes_per_second("5Mbps"), Some(625_000));
    }

    #[test]
    fn build_ffmpeg_native_merge_args_maps_streams_and_faststart_for_mp4() {
        let copy_args = build_ffmpeg_native_merge_args(
            Path::new("v.mp4"),
            Path::new("a.m4a"),
            Path::new("out.mp4"),
            false,
            true,
        );
        assert!(copy_args.windows(2).any(|w| w == ["-map", "0:v:0"]));
        assert!(copy_args.windows(2).any(|w| w == ["-map", "1:a:0"]));
        assert!(copy_args.windows(2).any(|w| w == ["-c:v", "copy"]));
        assert!(copy_args.windows(2).any(|w| w == ["-c:a", "copy"]));
        assert!(copy_args.windows(2).any(|w| w == ["-movflags", "+faststart"]));

        let aac_args = build_ffmpeg_native_merge_args(
            Path::new("v.mp4"),
            Path::new("a.opus"),
            Path::new("out.mp4"),
            true,
            true,
        );
        assert!(aac_args.windows(2).any(|w| w == ["-c:a", "aac"]));
        assert!(aac_args.windows(2).any(|w| w == ["-b:a", "256k"]));

        let large_mp4_args = build_ffmpeg_native_merge_args(
            Path::new("v.mp4"),
            Path::new("a.m4a"),
            Path::new("out.mp4"),
            false,
            false,
        );
        assert!(!large_mp4_args.iter().any(|arg| arg == "-movflags"));

        assert!(should_enable_ffmpeg_faststart(
            Path::new("out.mp4"),
            Some(500 * 1024 * 1024)
        ));
        assert!(!should_enable_ffmpeg_faststart(
            Path::new("out.mp4"),
            Some(2 * 1024 * 1024 * 1024)
        ));
        assert!(!should_enable_ffmpeg_faststart(
            Path::new("out.mkv"),
            Some(100 * 1024 * 1024)
        ));

        let mkv_args = build_ffmpeg_native_merge_args(
            Path::new("v.webm"),
            Path::new("a.opus"),
            Path::new("out.mkv"),
            false,
            false,
        );
        assert!(!mkv_args.iter().any(|arg| arg == "-movflags"));
    }

    #[test]
    fn parse_yt_dlp_selected_stream_metadata_extracts_actual_resolution_and_codecs() {
        let parsed = parse_yt_dlp_selected_stream_metadata(
            "__YBDOWN_SELECTED_STREAM__:resolution=1280x720|width=1280|height=720|vcodec=avc1.4d401f|acodec=mp4a.40.2|abr=129.4",
        )
        .expect("should parse metadata");
        assert_eq!(parsed.resolution.as_deref(), Some("1280x720"));
        assert_eq!(parsed.codec.as_deref(), Some("H.264"));
        assert_eq!(parsed.audio_codec.as_deref(), Some("AAC"));
        assert_eq!(parsed.audio_quality.as_deref(), Some("129K"));

        let audio_only = parse_yt_dlp_selected_stream_metadata(
            "__YBDOWN_SELECTED_STREAM__:resolution=audio only|width=NA|height=NA|vcodec=none|acodec=opus|abr=160",
        )
        .expect("should parse audio-only metadata");
        assert_eq!(audio_only.resolution, None);
        assert_eq!(audio_only.codec, None);
        assert_eq!(audio_only.audio_codec.as_deref(), Some("Opus"));
        assert_eq!(audio_only.audio_quality.as_deref(), Some("160K"));
    }

    #[test]
    fn ffmpeg_container_fallback_skips_io_and_corrupted_input_errors() {
        assert!(!should_try_ffmpeg_container_fallback(
            "音视频合并失败: No space left on device"
        ));
        assert!(!should_try_ffmpeg_container_fallback(
            "音视频合并失败: Invalid data found when processing input"
        ));
        assert!(!should_try_ffmpeg_container_fallback(
            "音视频合并失败: moov atom not found"
        ));
        assert!(!should_try_ffmpeg_container_fallback(
            "音视频合并失败: Permission denied"
        ));
        assert!(should_try_ffmpeg_container_fallback(
            "音视频合并失败: Could not find tag for codec opus in stream #1, codec not currently supported in container"
        ));

        assert!(normalize_ffmpeg_merge_error_line("No space left on device").is_some());
        assert!(normalize_ffmpeg_merge_error_line(
            "[mp4 @ 0x1] track 1: codec frame size is not set / unsupported codec"
        )
        .is_some());
        assert!(normalize_ffmpeg_merge_error_line("Tag vp09 incompatible with output codec").is_some());
    }

    #[test]
    fn youtube_network_stability_args_respect_pacing_and_deduplicate_custom_sleep() {
        let collect_args = |cmd: &Command| -> Vec<String> {
            cmd.get_args()
                .map(|arg| arg.to_string_lossy().to_string())
                .collect()
        };

        let mut steady_cmd = Command::new("yt-dlp");
        append_youtube_network_stability_args(
            &mut steady_cmd,
            "https://www.youtube.com/watch?v=dQw4w9WgXcQ",
            true,
            Some("steady"),
            &[],
        );
        let steady_args = collect_args(&steady_cmd);
        assert!(steady_args.windows(2).any(|w| w == ["--sleep-requests", "3"]));
        assert!(steady_args.windows(2).any(|w| w == ["--sleep-interval", "1"]));
        assert!(steady_args.windows(2).any(|w| w == ["--max-sleep-interval", "5"]));

        let mut balanced_cmd = Command::new("yt-dlp");
        append_youtube_network_stability_args(
            &mut balanced_cmd,
            "https://www.youtube.com/watch?v=dQw4w9WgXcQ",
            true,
            Some("balanced"),
            &[],
        );
        let balanced_args = collect_args(&balanced_cmd);
        assert!(balanced_args.windows(2).any(|w| w == ["--sleep-requests", "1"]));
        assert!(balanced_args.windows(2).any(|w| w == ["--max-sleep-interval", "3"]));

        let mut burst_cmd = Command::new("yt-dlp");
        append_youtube_network_stability_args(
            &mut burst_cmd,
            "https://www.youtube.com/watch?v=dQw4w9WgXcQ",
            true,
            Some("burst"),
            &[],
        );
        let burst_args = collect_args(&burst_cmd);
        assert!(!burst_args.iter().any(|arg| arg == "--sleep-requests"));

        let mut custom_cmd = Command::new("yt-dlp");
        let custom_extra = vec![
            "--sleep-requests=0.2".to_string(),
            "--min-sleep-interval".to_string(),
            "2".to_string(),
            "--max-sleep-interval=9".to_string(),
        ];
        append_youtube_network_stability_args(
            &mut custom_cmd,
            "https://www.youtube.com/watch?v=dQw4w9WgXcQ",
            true,
            Some("steady"),
            &custom_extra,
        );
        let custom_args = collect_args(&custom_cmd);
        assert!(!custom_args.iter().any(|arg| arg == "--sleep-requests"));
        assert!(!custom_args.iter().any(|arg| arg == "--sleep-interval"));
        assert!(!custom_args.iter().any(|arg| arg == "--max-sleep-interval"));
    }
}
