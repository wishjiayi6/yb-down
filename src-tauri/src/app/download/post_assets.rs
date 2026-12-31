use std::path::{Path, PathBuf};
use std::process::Command;

use tauri::AppHandle;
use tokio::fs as tokio_fs;

use super::clip::{
    clip_downloaded_danmaku_files_async, clip_downloaded_subtitle_files_async,
    resolve_calibrated_clip_window_for_assets_async, resolve_clip_config, ClipAssetMode,
};
use super::danmaku::{
    has_existing_downloaded_danmaku_files_async, normalize_downloaded_danmaku_file_names_async,
    reformat_downloaded_danmaku_files_async, write_utf8_xml_file_async,
};
use super::subtitles::{
    embed_downloaded_subtitles_into_video_async, ensure_subtitles_downloaded,
    normalize_embed_subtitles_mode, try_download_bilibili_danmaku_with_yt_dlp_async,
};
use super::{append_yt_dlp_cookie_args, emit_download_progress};
use crate::app::auth::resolve_bili_cookie_header_async;
use crate::app::models::{DownloadRequest, DownloadTask, ProgressPayload};
use crate::app::preview::{
    build_bilibili_http_client_async, detect_thumbnail_format, fetch_bilibili_danmaku_xml_async,
    is_bilibili_url, normalize_container,
};
use crate::app::runtime::{
    append_bilibili_yt_dlp_compat_args, append_proxy_args, build_output_template,
    compute_history_task_download_elapsed_seconds, compute_history_task_elapsed_seconds,
    compute_history_task_video_download_elapsed_seconds, configure_background_command,
    configure_yt_dlp_command, resolve_ffmpeg_command, resolve_yt_dlp_command,
    sanitize_output_title, update_history_progress,
};
use crate::app::state::DownloadStore;
use crate::app::BILI_USER_AGENT;

/// 在下载完成后推断任务最终文件大小，优先使用命令输出路径，再回退到目录扫描结果。
pub(super) async fn resolve_completed_file_size_async(
    task: &DownloadTask,
    hinted_path: Option<String>,
) -> Option<u64> {
    let hinted_size = if let Some(path) = hinted_path {
        let candidate = PathBuf::from(&path);
        let resolved = if candidate.is_absolute() {
            candidate
        } else {
            PathBuf::from(&task.output_dir).join(candidate)
        };
        let hinted_name = resolved
            .file_name()
            .map(|value| value.to_string_lossy().to_string());
        if hinted_name
            .as_deref()
            .is_some_and(is_download_sidecar_file_name)
        {
            None
        } else {
            tokio_fs::metadata(resolved)
                .await
                .ok()
                .map(|metadata| metadata.len())
        }
    } else {
        None
    };

    let mut scanned_size = None;
    let mut entries = tokio_fs::read_dir(&task.output_dir).await.ok()?;
    while let Some(entry) = entries.next_entry().await.ok()? {
        let path = entry.path();
        let file_type = entry.file_type().await.ok()?;
        if !file_type.is_file() {
            continue;
        }
        let name = path.file_name()?.to_string_lossy().to_string();
        if !matches_task_output_file_name(task, &name) {
            continue;
        }
        if is_download_sidecar_file_name(&name) {
            continue;
        }
        let metadata = entry.metadata().await.ok()?;
        let modified = metadata.modified().ok()?;
        let len = metadata.len();
        match scanned_size {
            Some((current_modified, _)) if current_modified >= modified => {}
            _ => scanned_size = Some((modified, len)),
        }
    }

    scanned_size
        .map(|(_, len)| len)
        .or(hinted_size)
        .or(task.total_bytes)
}

/// 提取并清理任务标题，生成用于匹配输出文件名的基础名称。
pub(super) fn task_output_title_stem(task: &DownloadTask) -> Option<String> {
    task.file_name
        .as_deref()
        .or(task.title.as_deref())
        .map(sanitize_output_title)
        .filter(|value| !value.is_empty())
}

/// 为原生合并流程生成带任务 ID 的临时文件名前缀。
pub(super) fn build_merge_temp_stem(task: &DownloadTask) -> String {
    format!("merge_[{}]", task.id)
}

/// 判断文件名是否属于指定下载任务：通过任务 ID 标记或主文件名+合法扩展后缀匹配，避免误伤同名带版本号/括号的其他文件。
pub(in crate::app) fn matches_task_output_file_name(task: &DownloadTask, file_name: &str) -> bool {
    let task_marker = format!("[{}]", task.id);
    if file_name.contains(&task_marker) {
        return true;
    }

    task_output_title_stem(task).as_deref().is_some_and(|stem| {
        if file_name == stem {
            return true;
        }
        let Some(rest) = file_name.strip_prefix(stem) else {
            return false;
        };
        let Some(after_dot) = rest.trim_start().strip_prefix('.') else {
            return false;
        };
        // 排除类似 "Episode 1" 误匹配 "Episode 1.5.mp4" 的数字子版本号，
        // 仅允许字母开头的扩展名或已知中间/附属后缀（如 .mp4 / .video.mp4 / .zh-CN.srt / .f137.mp4）
        after_dot
            .chars()
            .next()
            .is_some_and(|first| first.is_ascii_alphabetic())
    })
}

/// 判断文件名是否属于下载过程中的附属文件或中间文件。
pub(super) fn is_download_sidecar_file_name(file_name: &str) -> bool {
    let lower = file_name.to_ascii_lowercase();
    lower.ends_with(".part")
        || lower.ends_with(".ytdl")
        || lower.ends_with(".temp")
        || lower.ends_with(".xml")
        || lower.ends_with(".srt")
        || lower.ends_with(".ass")
        || lower.ends_with(".ssa")
        || lower.ends_with(".vtt")
        || lower.ends_with(".lrc")
        || lower.ends_with(".json")
        || lower.ends_with(".json3")
        || lower.ends_with(".bcc")
        || lower.ends_with(".srv1")
        || lower.ends_with(".srv2")
        || lower.ends_with(".srv3")
        || lower.ends_with(".ttml")
        || lower.ends_with(".jpg")
        || lower.ends_with(".jpeg")
        || lower.ends_with(".png")
        || lower.ends_with(".webp")
        || lower.ends_with(".bmp")
        || lower.ends_with(".avif")
}

/// 检查任务输出目录中是否已经存在对应的封面图片文件。
pub(super) async fn has_existing_downloaded_thumbnail_files_async(task: &DownloadTask) -> bool {
    let mut entries = match tokio_fs::read_dir(&task.output_dir).await {
        Ok(entries) => entries,
        Err(_) => return false,
    };

    while let Ok(Some(entry)) = entries.next_entry().await {
        let file_type = match entry.file_type().await {
            Ok(file_type) => file_type,
            Err(_) => continue,
        };
        if !file_type.is_file() {
            continue;
        }

        let file_name = entry.file_name();
        let file_name = file_name.to_string_lossy();
        let lower = file_name.to_ascii_lowercase();
        if matches_task_output_file_name(task, &file_name)
            && (lower.ends_with(".jpg")
                || lower.ends_with(".jpeg")
                || lower.ends_with(".png")
                || lower.ends_with(".webp")
                || lower.ends_with(".bmp")
                || lower.ends_with(".avif"))
        {
            return true;
        }
    }

    false
}

/// 并行执行下载后附加资源（封面/弹幕/字幕），每完成一项实时推进进度（99.1% -> 99.9%）并上报具体状态文案。
pub(super) async fn run_post_download_assets_with_progress(
    app: &AppHandle,
    store: &DownloadStore,
    task: &DownloadTask,
    request: &DownloadRequest,
    use_native_ffmpeg_merge: bool,
    elapsed_override: Option<u64>,
    source_tag: &str,
    calibrated_clip_window: Option<(f64, f64)>,
) -> Vec<String> {
    let clip_config = resolve_clip_config(request);
    let skip_clip_sub_danmaku = clip_config
        .map(|clip| clip.subtitle_danmaku_mode == ClipAssetMode::Skip)
        .unwrap_or(false);
    let should_clip_sub_danmaku = match clip_config
        .filter(|clip| clip.subtitle_danmaku_mode == ClipAssetMode::Clip)
    {
        Some(clip) => {
            if let Some((cal_start, cal_end)) = calibrated_clip_window {
                Some(super::clip::ClipConfig {
                    start: cal_start,
                    end: cal_end,
                    ..clip
                })
            } else {
                Some(resolve_calibrated_clip_window_for_assets_async(task, &clip).await)
            }
        }
        None => None,
    };
    let effective_download_danmaku = request.download_danmaku && !skip_clip_sub_danmaku;
    let effective_download_subtitles = request.download_subtitles && !skip_clip_sub_danmaku;

    let mut initial_pending: Vec<&'static str> = Vec::new();
    if request.download_thumbnail {
        initial_pending.push("封面");
    }
    if effective_download_danmaku {
        initial_pending.push("弹幕");
    }
    if effective_download_subtitles {
        initial_pending.push("字幕");
    }
    let total_steps = initial_pending.len();
    if total_steps == 0 {
        return Vec::new();
    }

    let state_lock = std::sync::Mutex::new((Vec::<&'static str>::new(), initial_pending));
    let download_elapsed = compute_history_task_download_elapsed_seconds(store, &task.id, task);
    let video_download_elapsed =
        compute_history_task_video_download_elapsed_seconds(store, &task.id, task);

    let emit_step = |done: &[&'static str], pending: &[&'static str]| {
        let completed = done.len();
        let progress = (99.1 + (completed as f64 / total_steps as f64) * 0.8).min(99.9);
        let message = if pending.is_empty() {
            format!("{}已完成 ({total_steps}/{total_steps})", done.join("、"))
        } else if done.is_empty() {
            format!("正在下载{} (0/{total_steps})", pending.join("、"))
        } else {
            format!(
                "{}完成 · 正在下载{} ({completed}/{total_steps})",
                done.join("、"),
                pending.join("、")
            )
        };
        let elapsed = elapsed_override
            .unwrap_or_else(|| compute_history_task_elapsed_seconds(store, &task.id, task));
        let _ = update_history_progress(
            store,
            &task.id,
            progress,
            None,
            None,
            None,
            None,
            Some(message.clone()),
            Some(elapsed),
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
                downloaded_bytes: task.total_bytes,
                video_total_bytes: task.video_total_bytes,
                progress: Some(progress),
                speed: None,
                max_speed: task.max_speed.clone(),
                average_speed: task.average_speed.clone(),
                eta: None,
                message: Some(message),
                status: Some("running".to_string()),
                elapsed_seconds: Some(elapsed),
                download_elapsed_seconds: Some(download_elapsed),
                video_download_elapsed_seconds: Some(video_download_elapsed),
                finished_at: None,
            },
            source_tag,
        );
    };

    let mark_completed = |label: &'static str| {
        if let Ok(mut guard) = state_lock.lock() {
            let (done, pending) = &mut *guard;
            if let Some(pos) = pending.iter().position(|item| *item == label) {
                pending.remove(pos);
                done.push(label);
                emit_step(done, pending);
            }
        }
    };

    if let Ok(guard) = state_lock.lock() {
        emit_step(&guard.0, &guard.1);
    }

    let (
        thumbnail_warning,
        (danmaku_warning, danmaku_post_warning, danmaku_reformat_warning),
        subtitle_warning,
    ) = tokio::join!(
        async {
            if !request.download_thumbnail {
                return None;
            }
            let warn = if use_native_ffmpeg_merge {
                let yt_dlp_warning =
                    ensure_thumbnail_downloaded_with_yt_dlp_async(task, request)
                        .await
                        .err();
                if yt_dlp_warning.is_some() {
                    yt_dlp_warning
                } else {
                    ensure_bilibili_thumbnail_downloaded(task, request)
                        .await
                        .err()
                }
            } else {
                ensure_bilibili_thumbnail_downloaded(task, request)
                    .await
                    .err()
            };
            mark_completed("封面");
            warn
        },
        async {
            if !effective_download_danmaku {
                return (None, None, None);
            }
            let dm_warn = ensure_bilibili_danmaku_downloaded(task, request)
                .await
                .err();
            let post_warn = normalize_downloaded_danmaku_file_names_async(task)
                .await
                .err();
            let reformat_warn = reformat_downloaded_danmaku_files_async(task).await.err();
            if let Some(clip) = should_clip_sub_danmaku {
                let _ = clip_downloaded_danmaku_files_async(task, &clip).await;
            }
            mark_completed("弹幕");
            (dm_warn, post_warn, reformat_warn)
        },
        async {
            if !effective_download_subtitles {
                return None;
            }
            let warn = ensure_subtitles_downloaded(task, request).await.err();
            if let Some(clip) = should_clip_sub_danmaku {
                let _ = clip_downloaded_subtitle_files_async(task, &clip).await;
            }
            let embed_mode =
                normalize_embed_subtitles_mode(request.embed_subtitles_mode.as_deref());
            super::runner_helpers::append_bili_merge_debug_log(
                task,
                format!(
                    "[post_assets:subtitle] sub_warn={:?} embed_mode={embed_mode} raw_embed={:?} media_mode={}",
                    warn, request.embed_subtitles_mode, request.media_mode
                ),
            );
            let embed_warn = if request.media_mode != "audio" && embed_mode != "off" {
                embed_downloaded_subtitles_into_video_async(task, request)
                    .await
                    .err()
            } else {
                None
            };
            mark_completed("字幕");
            warn.or(embed_warn)
        },
    );

    [
        thumbnail_warning,
        danmaku_warning,
        danmaku_post_warning,
        danmaku_reformat_warning,
        subtitle_warning,
    ]
    .into_iter()
    .flatten()
    .collect()
}

/// 当用户启用封面下载且本地缺失时，补抓 B 站封面并写入输出目录。
pub(super) async fn ensure_bilibili_thumbnail_downloaded(
    task: &DownloadTask,
    request: &DownloadRequest,
) -> Result<(), String> {
    if !request.download_thumbnail
        || !is_bilibili_url(&request.url)
        || has_existing_downloaded_thumbnail_files_async(task).await
    {
        return Ok(());
    }

    let thumbnail_url = task
        .thumbnail
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .ok_or_else(|| "未找到可下载的 B 站封面".to_string())?;

    let client = build_bilibili_http_client_async(request).await?;
    let mut request_builder = client
        .get(thumbnail_url)
        .header("Referer", "https://www.bilibili.com")
        .header("User-Agent", BILI_USER_AGENT);
    if let Some(cookie_header) = resolve_bili_cookie_header_async(None).await {
        request_builder = request_builder.header(reqwest::header::COOKIE, cookie_header);
    }

    let bytes = request_builder
        .send()
        .await
        .map_err(|err| format!("请求 B 站封面失败: {err}"))?
        .error_for_status()
        .map_err(|err| format!("B 站封面接口返回错误: {err}"))?
        .bytes()
        .await
        .map_err(|err| format!("读取 B 站封面内容失败: {err}"))?;

    let stem = task
        .file_name
        .as_deref()
        .or(task.title.as_deref())
        .map(sanitize_output_title)
        .filter(|value| !value.is_empty())
        .unwrap_or_else(|| "video".to_string());
    let source_ext = detect_thumbnail_format(Some(thumbnail_url)).unwrap_or_else(|| "jpg".to_string());
    let target_ext = request
        .selected_thumbnail_format
        .as_deref()
        .and_then(|value| normalize_container(Some(value)))
        .unwrap_or_else(|| source_ext.clone());
    let final_path = PathBuf::from(&task.output_dir).join(format!("{stem}.{target_ext}"));
    if target_ext != source_ext {
        let ffmpeg_path = resolve_ffmpeg_command();
        let temp_source =
            PathBuf::from(&task.output_dir).join(format!("{stem}.thumb_src.{source_ext}"));
        tokio_fs::write(&temp_source, &bytes)
            .await
            .map_err(|err| format!("写入 B 站封面临时文件失败: {err}"))?;
        let mut std_cmd = Command::new(ffmpeg_path);
        configure_background_command(&mut std_cmd);
        let convert_ok = tokio::time::timeout(
            std::time::Duration::from_secs(30),
            tokio::process::Command::from(std_cmd)
                .kill_on_drop(true)
                .arg("-y")
                .arg("-i")
                .arg(&temp_source)
                .arg(&final_path)
                .output(),
        )
        .await
        .ok()
        .and_then(Result::ok)
        .map(|out| out.status.success())
        .unwrap_or(false);
        let _ = tokio_fs::remove_file(&temp_source).await;
        if convert_ok {
            return Ok(());
        }
        let fallback_path = PathBuf::from(&task.output_dir).join(format!("{stem}.{source_ext}"));
        tokio_fs::write(fallback_path, &bytes)
            .await
            .map_err(|err| format!("写入 B 站封面文件失败: {err}"))?;
        return Ok(());
    }
    tokio_fs::write(final_path, &bytes)
        .await
        .map_err(|err| format!("写入 B 站封面文件失败: {err}"))?;
    Ok(())
}


/// 当用户启用弹幕下载且本地缺失时，补抓 B 站弹幕并写入输出目录。
pub(super) async fn ensure_bilibili_danmaku_downloaded(
    task: &DownloadTask,
    request: &DownloadRequest,
) -> Result<(), String> {
    if !request.download_danmaku
        || !is_bilibili_url(&request.url)
        || has_existing_downloaded_danmaku_files_async(task).await
    {
        return Ok(());
    }

    if matches!(request.bili_parse_mode.as_deref(), Some("yt-dlp")) {
        return Ok(());
    }

    let fetched_content = fetch_bilibili_danmaku_xml_async(request).await?;
    let official_content = fetched_content
        .as_deref()
        .filter(|content| content.contains("<d p="));
    if official_content.is_none()
        && try_download_bilibili_danmaku_with_yt_dlp_async(task, request).await?
    {
        return Ok(());
    }
    let Some(content) = official_content else {
        return Err("未找到可下载的B 站弹幕".to_string());
    };

    let stem = task
        .file_name
        .as_deref()
        .or(task.title.as_deref())
        .map(sanitize_output_title)
        .filter(|value| !value.is_empty())
        .unwrap_or_else(|| "video".to_string());
    let path = PathBuf::from(&task.output_dir).join(format!("{stem}.xml"));
    write_utf8_xml_file_async(&path, &content)
        .await
        .map_err(|err| format!("写入 B 站弹幕文件失败 {err}"))?;
    Ok(())
}


/// 将下载器返回的相对输出路径解析为实际文件路径。
pub(super) fn resolve_download_output_path(task: &DownloadTask, path: &str) -> PathBuf {
    let candidate = PathBuf::from(path);
    if candidate.is_absolute() {
        candidate
    } else {
        PathBuf::from(&task.output_dir).join(candidate)
    }
}

/// 判断下载器输出路径是否与预期目标文件路径一致。
pub(super) fn output_path_matches(task: &DownloadTask, expected: &Path, actual: &str) -> bool {
    let resolved = resolve_download_output_path(task, actual);
    resolved == expected || resolved.file_name() == expected.file_name()
}

/// 使用 yt-dlp 单独补下载任务封面文件。
pub(super) async fn ensure_thumbnail_downloaded_with_yt_dlp_async(
    task: &DownloadTask,
    request: &DownloadRequest,
) -> Result<(), String> {
    if !request.download_thumbnail || has_existing_downloaded_thumbnail_files_async(task).await {
        return Ok(());
    }

    let mut command = Command::new(resolve_yt_dlp_command());
    configure_background_command(&mut command);
    configure_yt_dlp_command(&mut command);
    append_bilibili_yt_dlp_compat_args(&mut command, &request.url);
    command
        .arg("--skip-download")
        .arg("--no-playlist")
        .arg("--windows-filenames")
        .arg("--encoding")
        .arg("utf-8")
        .arg("-P")
        .arg(&task.output_dir)
        .arg("-o")
        .arg(build_output_template(task))
        .arg("--write-thumbnail");

    if let Some(format) = request
        .selected_thumbnail_format
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
    {
        command.args(["--convert-thumbnails", format]);
    }

    append_proxy_args(&mut command, request, "--proxy");
    let _used_cookie_paths = append_yt_dlp_cookie_args(&mut command, request).await;
    command.arg(&task.url);

    let output = tokio::time::timeout(
        std::time::Duration::from_secs(45),
        tokio::process::Command::from(command)
            .kill_on_drop(true)
            .output(),
    )
    .await
    .map_err(|_| "下载封面超时（45秒）".to_string())?
    .map_err(|err| format!("启动封面下载失败: {err}"))?;
    if !output.status.success() && !has_existing_downloaded_thumbnail_files_async(task).await {
        let stderr = String::from_utf8_lossy(&output.stderr).trim().to_string();
        return Err(if stderr.is_empty() {
            "下载封面失败".to_string()
        } else {
            format!("下载封面失败: {stderr}")
        });
    }

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use uuid::Uuid;

    #[test]
    fn matches_task_output_file_name_avoids_numeric_version_collision_and_sidecar_detection() {
        let task = DownloadTask {
            id: "task-1".to_string(),
            title: Some("Episode 1".to_string()),
            ..Default::default()
        };

        assert!(matches_task_output_file_name(&task, "Episode 1.mp4"));
        assert!(matches_task_output_file_name(&task, "Episode 1 .mp4"));
        assert!(matches_task_output_file_name(&task, "Episode 1 .zh-Hant.vtt"));
        assert!(matches_task_output_file_name(&task, "Episode 1.jpg"));
        assert!(matches_task_output_file_name(&task, "Episode 1.zh-CN.srt"));
        assert!(matches_task_output_file_name(&task, "Episode 1.xml"));
        assert!(matches_task_output_file_name(&task, "merge_[task-1].137.mp4"));
        assert!(!matches_task_output_file_name(&task, "Episode 1.5.mp4"));
        assert!(!matches_task_output_file_name(&task, "Episode 10.mp4"));

        assert!(is_download_sidecar_file_name("Episode 1.jpg"));
        assert!(is_download_sidecar_file_name("Episode 1.webp"));
        assert!(is_download_sidecar_file_name("Episode 1.zh-CN.srt"));
        assert!(is_download_sidecar_file_name("Episode 1.xml"));
        assert!(is_download_sidecar_file_name("Episode 1.part"));
        assert!(!is_download_sidecar_file_name("Episode 1.mp4"));
        assert!(!is_download_sidecar_file_name("Episode 1.m4a"));
    }

    #[test]
    fn resolve_completed_file_size_and_thumbnail_detection_ignore_sidecars() {
        let dir = std::env::temp_dir().join(format!("yb_down_post_assets_{}", Uuid::new_v4()));
        std::fs::create_dir_all(&dir).expect("create temp dir");
        std::fs::write(dir.join("Demo.jpg"), vec![0u8; 500]).expect("write cover");
        std::fs::write(dir.join("Demo.xml"), vec![0u8; 300]).expect("write danmaku");
        std::fs::write(dir.join("Demo.zh-CN.srt"), vec![0u8; 200]).expect("write sub");
        std::fs::write(dir.join("Demo.mp4"), vec![0u8; 4096]).expect("write video");

        let task = DownloadTask {
            id: "t-post".to_string(),
            title: Some("Demo".to_string()),
            output_dir: dir.to_string_lossy().to_string(),
            ..Default::default()
        };

        let rt = tokio::runtime::Runtime::new().expect("rt");
        let (size, has_thumb) = rt.block_on(async {
            let size = resolve_completed_file_size_async(
                &task,
                Some(dir.join("Demo.jpg").to_string_lossy().to_string()),
            )
            .await;
            let has_thumb = has_existing_downloaded_thumbnail_files_async(&task).await;
            (size, has_thumb)
        });

        assert_eq!(size, Some(4096));
        assert!(has_thumb);

        let _ = std::fs::remove_dir_all(&dir);
    }
}
