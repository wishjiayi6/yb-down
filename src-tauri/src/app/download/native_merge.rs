use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use tokio::fs as tokio_fs;

use super::post_assets::task_output_title_stem;
use super::{
    append_yt_dlp_cookie_args, build_merge_temp_stem, is_bilibili_danmaku_file_name,
    YOUTUBE_NATIVE_MERGE_PROBE_TIMEOUT,
};
use crate::app::models::{
    DownloadLaunchConfig, DownloadNativeMergeSnapshot, DownloadRequest, DownloadTask, FormatInfo,
    VideoInfo,
};
use crate::app::preview::{has_video_track, is_audio_only_format, normalize_container};
use crate::app::runtime::{
    append_bilibili_yt_dlp_compat_args, append_proxy_args, configure_background_command,
    configure_yt_dlp_command, render_command_for_debug, resolve_yt_dlp_command, timing_debug_log,
};
use crate::app::state::DownloadStore;

pub(in crate::app) struct YtDlpNativeMergePlan {
    pub(in crate::app) video_format_id: String,
    pub(in crate::app) audio_format_id: String,
    pub(in crate::app) video_ext: String,
    pub(in crate::app) audio_ext: String,
}

#[derive(Clone, Default)]
pub(super) struct RuntimeNativeMergeObservation {
    pub(super) video_format_id: Option<String>,
    pub(super) audio_format_id: Option<String>,
    pub(super) video_ext: Option<String>,
    pub(super) audio_ext: Option<String>,
}

#[derive(Clone)]
pub(super) struct YtDlpNativeMergePaths {
    pub(super) video_path: PathBuf,
    pub(super) audio_path: PathBuf,
    pub(super) merged_path: PathBuf,
    pub(super) final_path: PathBuf,
}

pub(in crate::app) fn native_merge_plan_to_snapshot(plan: &YtDlpNativeMergePlan) -> DownloadNativeMergeSnapshot {
    DownloadNativeMergeSnapshot {
        video_format_id: plan.video_format_id.clone(),
        audio_format_id: plan.audio_format_id.clone(),
        video_ext: plan.video_ext.clone(),
        audio_ext: plan.audio_ext.clone(),
    }
}

pub(in crate::app) fn native_merge_snapshot_to_plan(snapshot: &DownloadNativeMergeSnapshot) -> YtDlpNativeMergePlan {
    YtDlpNativeMergePlan {
        video_format_id: snapshot.video_format_id.clone(),
        audio_format_id: snapshot.audio_format_id.clone(),
        video_ext: snapshot.video_ext.clone(),
        audio_ext: snapshot.audio_ext.clone(),
    }
}

pub(super) enum NativeMergeStreamKind {
    Video,
    Audio,
}

pub(super) fn is_known_audio_only_format_id(format_id: &str) -> bool {
    let base_id = format_id
        .trim()
        .split(['-', '_'])
        .next()
        .unwrap_or(format_id)
        .trim();
    matches!(
        base_id,
        "139"
            | "140"
            | "141"
            | "171"
            | "172"
            | "249"
            | "250"
            | "251"
            | "256"
            | "258"
            | "327"
            | "328"
            | "599"
            | "600"
            | "30216"
            | "30232"
            | "30250"
            | "30251"
            | "30280"
    )
}

pub(super) fn classify_native_merge_stream(format_id: &str, ext: &str) -> Option<NativeMergeStreamKind> {
    let ext_lower = ext.to_ascii_lowercase();
    if matches!(
        ext_lower.as_str(),
        "m4a" | "aac" | "mp3" | "opus" | "ogg" | "oga" | "flac" | "wav"
    ) {
        return Some(NativeMergeStreamKind::Audio);
    }
    if is_known_audio_only_format_id(format_id) {
        return Some(NativeMergeStreamKind::Audio);
    }
    if matches!(ext_lower.as_str(), "mp4" | "webm" | "mkv" | "mov" | "flv") {
        return Some(NativeMergeStreamKind::Video);
    }
    None
}

pub(super) fn parse_native_merge_temp_component(
    task: &DownloadTask,
    path: &str,
) -> Option<(String, String, NativeMergeStreamKind)> {
    let file_name = Path::new(path).file_name()?.to_string_lossy().to_string();
    let normalized_name = file_name
        .strip_suffix(".part")
        .unwrap_or(file_name.as_str());
    let temp_stem = build_merge_temp_stem(task);
    let prefix = format!("{temp_stem}.");
    let rest = normalized_name.strip_prefix(&prefix)?;
    let mut parts = rest.split('.');
    let format_id = parts
        .next()
        .map(str::trim)
        .filter(|value| !value.is_empty() && *value != "merged")?
        .to_string();
    let ext = parts
        .next()
        .map(str::trim)
        .filter(|value| !value.is_empty())?
        .to_ascii_lowercase();
    if parts.next().is_some() {
        return None;
    }
    let kind = classify_native_merge_stream(&format_id, &ext)?;
    Some((format_id, ext, kind))
}

pub(super) fn runtime_native_merge_observation_to_plan(
    observation: &RuntimeNativeMergeObservation,
) -> Option<YtDlpNativeMergePlan> {
    Some(YtDlpNativeMergePlan {
        video_format_id: observation.video_format_id.clone()?,
        audio_format_id: observation.audio_format_id.clone()?,
        video_ext: observation.video_ext.clone()?,
        audio_ext: observation.audio_ext.clone()?,
    })
}

pub(super) async fn persist_runtime_native_merge_launch_config_async(
    store: &DownloadStore,
    task: &DownloadTask,
    plan: &YtDlpNativeMergePlan,
    source_path: &str,
) {
    let launch_config = DownloadLaunchConfig {
        output_template: build_yt_dlp_native_merge_download_template(task),
        format_argument: Some(format!("{},{}", plan.video_format_id, plan.audio_format_id)),
        use_native_ffmpeg_merge: true,
        native_merge: Some(native_merge_plan_to_snapshot(plan)),
    };

    let mut history_updated = false;
    {
        let mut history = store.tasks.history.lock().await;
        if let Some(item) = history.iter_mut().find(|item| item.id == task.id) {
            if item.launch_config.as_ref() != Some(&launch_config) {
                item.launch_config = Some(launch_config.clone());
                history_updated = true;
            }
        }
    }

    let mut active_updated = false;
    {
        let mut active_tasks = store.tasks.active_tasks.lock().await;
        if let Some(item) = active_tasks.iter_mut().find(|item| item.id == task.id) {
            if item.launch_config.as_ref() != Some(&launch_config) {
                item.launch_config = Some(launch_config.clone());
                active_updated = true;
            }
        }
    }

    timing_debug_log(
        "download:native_merge:runtime_persist",
        &format!(
            "id={} history_updated={} active_updated={} format_argument={} output_template={} source_path={}",
            task.id,
            history_updated,
            active_updated,
            launch_config.format_argument.as_deref().unwrap_or("-"),
            launch_config.output_template,
            source_path,
        ),
    );
}

/// 探测 yt-dlp 的请求格式，判断是否需要走本地 FFmpeg 合并流程。
pub(super) async fn resolve_yt_dlp_native_merge_plan_async(
    _task: &DownloadTask,
    request: &DownloadRequest,
    format_selector: &str,
) -> Result<Option<YtDlpNativeMergePlan>, String> {
    /// 判断格式信息中是否包含可用的音轨。
    fn has_audio_track(format: &FormatInfo) -> bool {
        format
            .acodec
            .as_deref()
            .map(str::trim)
            .is_some_and(|value| !value.is_empty() && value != "none" && value != "unknown")
    }

    /// 在同一组格式列表中查找可配对的视频流和音频流。
    fn find_requested_stream_pair(formats: &[FormatInfo]) -> Option<(&FormatInfo, &FormatInfo)> {
        let video = formats
            .iter()
            .find(|format| has_video_track(format) && !has_audio_track(format));
        let audio = formats.iter().find(|format| is_audio_only_format(format));
        video.zip(audio)
    }

    /// 跨格式列表与下载列表查找可配对的视频流和音频流。
    fn find_requested_stream_pair_across_lists<'a>(
        requested_formats: &'a [FormatInfo],
        requested_downloads: &'a [FormatInfo],
    ) -> Option<(&'a FormatInfo, &'a FormatInfo)> {
        let video = requested_formats
            .iter()
            .chain(requested_downloads.iter())
            .find(|format| has_video_track(format) && !has_audio_track(format));
        let audio = requested_formats
            .iter()
            .chain(requested_downloads.iter())
            .find(|format| is_audio_only_format(format));
        video.zip(audio)
    }

    if request.media_mode == "audio" || request.media_mode == "video" {
        return Ok(None);
    }

    let mut probe_request = request.clone();
    probe_request.extra_args = None;
    let mut command = Command::new(resolve_yt_dlp_command());
    configure_background_command(&mut command);
    configure_yt_dlp_command(&mut command);
    command.arg("--ignore-config");
    append_bilibili_yt_dlp_compat_args(&mut command, &probe_request.url);
    command
        .arg("--dump-single-json")
        .arg("--ignore-no-formats-error")
        .arg("--no-warnings")
        .arg("--simulate")
        .arg("--no-playlist")
        .arg("--encoding")
        .arg("utf-8")
        .args(["-f", format_selector]);

    append_proxy_args(&mut command, &probe_request, "--proxy");
    let _used_cookie_paths = append_yt_dlp_cookie_args(&mut command, &probe_request).await;

    command.stdout(Stdio::piped()).stderr(Stdio::piped());
    command.arg(&probe_request.url);
    let debug_command = render_command_for_debug(&command);
    let mut tokio_command = tokio::process::Command::from(command);
    tokio_command.kill_on_drop(true);
    let child = tokio_command
        .spawn()
        .map_err(|err| format!("获取 yt-dlp 合并计划失败: {err}"))?;

    let output =
        match tokio::time::timeout(YOUTUBE_NATIVE_MERGE_PROBE_TIMEOUT, child.wait_with_output())
            .await
        {
            Ok(result) => result.map_err(|err| format!("获取 yt-dlp 合并计划失败: {err}"))?,
            Err(_) => return Ok(None),
        };

    if !output.status.success() {
        let error = String::from_utf8_lossy(&output.stderr).trim().to_string();
        return Err(if error.is_empty() {
            "获取 yt-dlp 合并计划失败".to_string()
        } else {
            format!("获取 yt-dlp 合并计划失败: {error} | yt-dlp命令: {debug_command}")
        });
    }

    let stdout_text = String::from_utf8_lossy(&output.stdout);
    let json_payload = stdout_text
        .lines()
        .rev()
        .map(str::trim)
        .find(|line| line.starts_with('{'))
        .unwrap_or_else(|| stdout_text.trim());
    if json_payload.is_empty() {
        return Ok(None);
    }
    let video_info = match serde_json::from_str::<VideoInfo>(json_payload) {
        Ok(video_info) => video_info,
        Err(_) => return Ok(None),
    };
    let requested_formats = video_info.requested_formats.as_deref().unwrap_or(&[]);
    let requested_downloads = video_info.requested_downloads.as_deref().unwrap_or(&[]);
    let requested_pair = find_requested_stream_pair(requested_formats)
        .or_else(|| find_requested_stream_pair(requested_downloads))
        .or_else(|| {
            find_requested_stream_pair_across_lists(requested_formats, requested_downloads)
        });
    let Some((video, audio)) = requested_pair else {
        return Ok(None);
    };

    let video_format_id = video
        .format_id
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .ok_or_else(|| "未找到视频 format_id".to_string())?
        .to_string();
    let audio_format_id = audio
        .format_id
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .ok_or_else(|| "未找到音频 format_id".to_string())?
        .to_string();
    let video_ext = normalize_container(video.ext.as_deref()).unwrap_or_else(|| "mp4".to_string());
    let audio_ext = normalize_container(audio.ext.as_deref()).unwrap_or_else(|| "m4a".to_string());
    Ok(Some(YtDlpNativeMergePlan {
        video_format_id,
        audio_format_id,
        video_ext,
        audio_ext,
    }))
}

/// 根据原生合并方案构建视频、音频和最终文件的临时路径。
pub(super) fn build_yt_dlp_native_merge_temp_paths(
    task: &DownloadTask,
    plan: &YtDlpNativeMergePlan,
) -> YtDlpNativeMergePaths {
    let temp_stem = build_merge_temp_stem(task);
    let final_stem = task_output_title_stem(task).unwrap_or_else(|| format!("video [{}]", task.id));
    let video_path = PathBuf::from(&task.output_dir).join(format!(
        "{temp_stem}.{}.{}",
        plan.video_format_id, plan.video_ext
    ));
    let audio_path = PathBuf::from(&task.output_dir).join(format!(
        "{temp_stem}.{}.{}",
        plan.audio_format_id, plan.audio_ext
    ));
    let final_ext = task
        .container
        .clone()
        .or_else(|| normalize_container(Some(&plan.video_ext)))
        .unwrap_or_else(|| "mp4".to_string());
    let merged_path =
        PathBuf::from(&task.output_dir).join(format!("{temp_stem}.merged.{final_ext}"));
    let final_path = PathBuf::from(&task.output_dir).join(format!("{final_stem}.{final_ext}"));
    YtDlpNativeMergePaths {
        video_path,
        audio_path,
        merged_path,
        final_path,
    }
}

/// 构建原生合并模式下供 yt-dlp 使用的临时输出模板。
pub(super) fn build_yt_dlp_native_merge_download_template(task: &DownloadTask) -> String {
    format!("{}.%(format_id)s.%(ext)s", build_merge_temp_stem(task))
}

pub(super) async fn infer_native_merge_plan_from_existing_files_async(
    task: &DownloadTask,
) -> Option<YtDlpNativeMergePlan> {
    let temp_stem = build_merge_temp_stem(task);
    let mut entries = tokio_fs::read_dir(&task.output_dir).await.ok()?;
    let mut video_candidate: Option<(String, String)> = None;
    let mut audio_candidate: Option<(String, String)> = None;

    while let Some(entry) = entries.next_entry().await.ok()? {
        let file_type = entry.file_type().await.ok()?;
        if !file_type.is_file() {
            continue;
        }

        let file_name = entry.file_name().to_string_lossy().to_string();
        if !file_name.starts_with(&temp_stem) {
            continue;
        }

        let normalized_name = file_name
            .strip_suffix(".part")
            .unwrap_or(file_name.as_str())
            .to_string();
        let prefix = format!("{temp_stem}.");
        let Some(rest) = normalized_name.strip_prefix(&prefix) else {
            continue;
        };
        let mut parts = rest.split('.');
        let Some(format_id) = parts
            .next()
            .map(str::trim)
            .filter(|value| !value.is_empty())
        else {
            continue;
        };
        if format_id == "merged" {
            continue;
        }
        let Some(ext) = parts
            .next()
            .map(str::trim)
            .filter(|value| !value.is_empty())
        else {
            continue;
        };
        if parts.next().is_some() {
            continue;
        }

        let ext_lower = ext.to_ascii_lowercase();
        match classify_native_merge_stream(format_id, &ext_lower) {
            Some(NativeMergeStreamKind::Audio) => {
                if audio_candidate.is_none() {
                    audio_candidate = Some((format_id.to_string(), ext_lower));
                }
            }
            Some(NativeMergeStreamKind::Video) => {
                if video_candidate.is_none() {
                    video_candidate = Some((format_id.to_string(), ext_lower));
                }
            }
            None => {}
        }
    }

    let (video_format_id, video_ext) = video_candidate?;
    let (audio_format_id, audio_ext) = audio_candidate?;
    Some(YtDlpNativeMergePlan {
        video_format_id,
        audio_format_id,
        video_ext,
        audio_ext,
    })
}

/// 判断当前任务是否属于已有下载进度的续传场景。
pub(super) fn is_resume_like_task(task: &DownloadTask) -> bool {
    task.progress > 0.0
        || task.elapsed_seconds > 0
        || task.downloaded_bytes.unwrap_or(0) > 0
        || task.download_elapsed_seconds.unwrap_or(0) > 0
        || task.video_download_elapsed_seconds.unwrap_or(0) > 0
}

/// 将原生合并流程生成的临时弹幕文件重命名为最终文件名。
pub(super) async fn rename_native_merge_danmaku_file_async(task: &DownloadTask) -> Result<(), String> {
    let temp_stem = build_merge_temp_stem(task);
    let final_stem = task_output_title_stem(task).unwrap_or_else(|| format!("video [{}]", task.id));
    let final_path = PathBuf::from(&task.output_dir).join(format!("{final_stem}.xml"));
    let mut entries = tokio_fs::read_dir(&task.output_dir)
        .await
        .map_err(|err| format!("读取下载目录失败: {err}"))?;
    let mut temp_paths = Vec::new();

    while let Some(entry) = entries
        .next_entry()
        .await
        .map_err(|err| format!("读取下载目录失败: {err}"))?
    {
        let file_type = match entry.file_type().await {
            Ok(file_type) => file_type,
            Err(_) => continue,
        };
        if !file_type.is_file() {
            continue;
        }

        let path = entry.path();
        let Some(file_name) = path
            .file_name()
            .map(|value| value.to_string_lossy().to_string())
        else {
            continue;
        };
        if !file_name.starts_with(&temp_stem) || !is_bilibili_danmaku_file_name(&file_name) {
            continue;
        }
        temp_paths.push(path);
    }

    let mut final_exists = tokio_fs::metadata(&final_path).await.is_ok();
    for path in temp_paths {
        if !final_exists {
            tokio_fs::rename(&path, &final_path)
                .await
                .map_err(|err| format!("重命名弹幕文件失败: {err}"))?;
            final_exists = true;
            continue;
        }

        let _ = tokio_fs::remove_file(&path).await;
    }

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn classify_native_merge_stream_distinguishes_audio_and_video() {
        assert!(is_known_audio_only_format_id("140"));
        assert!(is_known_audio_only_format_id("140-drc"));
        assert!(is_known_audio_only_format_id("30280"));
        assert!(!is_known_audio_only_format_id("137"));

        assert!(matches!(
            classify_native_merge_stream("251", "webm"),
            Some(NativeMergeStreamKind::Audio)
        ));
        assert!(matches!(
            classify_native_merge_stream("999", "m4a"),
            Some(NativeMergeStreamKind::Audio)
        ));
        assert!(matches!(
            classify_native_merge_stream("137", "mp4"),
            Some(NativeMergeStreamKind::Video)
        ));
        assert!(classify_native_merge_stream("999", "txt").is_none());
    }

    #[test]
    fn parse_native_merge_temp_component_parses_part_and_skips_merged() {
        let task = DownloadTask {
            id: "task-abc".to_string(),
            title: Some("Demo".to_string()),
            ..Default::default()
        };
        let stem = build_merge_temp_stem(&task);

        let video = parse_native_merge_temp_component(&task, &format!("D:/Out/{stem}.137.mp4.part"));
        assert!(matches!(
            video,
            Some((ref id, ref ext, NativeMergeStreamKind::Video)) if id == "137" && ext == "mp4"
        ));

        let audio = parse_native_merge_temp_component(&task, &format!("D:/Out/{stem}.140.m4a"));
        assert!(matches!(
            audio,
            Some((ref id, ref ext, NativeMergeStreamKind::Audio)) if id == "140" && ext == "m4a"
        ));

        assert!(parse_native_merge_temp_component(&task, &format!("D:/Out/{stem}.merged.mp4")).is_none());
    }

    #[test]
    fn native_merge_plan_round_trips_through_snapshot_and_observation() {
        let plan = YtDlpNativeMergePlan {
            video_format_id: "137".to_string(),
            audio_format_id: "140".to_string(),
            video_ext: "mp4".to_string(),
            audio_ext: "m4a".to_string(),
        };
        let snapshot = native_merge_plan_to_snapshot(&plan);
        let restored = native_merge_snapshot_to_plan(&snapshot);
        assert_eq!(restored.video_format_id, "137");
        assert_eq!(restored.audio_format_id, "140");

        let partial_obs = RuntimeNativeMergeObservation {
            video_format_id: Some("137".to_string()),
            ..Default::default()
        };
        assert!(runtime_native_merge_observation_to_plan(&partial_obs).is_none());
    }

    #[test]
    fn infer_native_merge_plan_and_resume_like_task() {
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .expect("rt");
        rt.block_on(async {
            let dir = std::env::temp_dir().join(format!(
                "yb_native_merge_test_{}_{}",
                std::process::id(),
                std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .unwrap()
                    .as_nanos()
            ));
            let _ = tokio_fs::create_dir_all(&dir).await;
            let task = DownloadTask {
                id: "nm-1".to_string(),
                title: Some("MergeDemo".to_string()),
                output_dir: dir.to_string_lossy().to_string(),
                ..Default::default()
            };
            assert!(!is_resume_like_task(&task));
            let mut resumed = task.clone();
            resumed.progress = 12.0;
            assert!(is_resume_like_task(&resumed));

            let stem = build_merge_temp_stem(&task);
            let v = dir.join(format!("{stem}.137.mp4.part"));
            let a = dir.join(format!("{stem}.140.m4a"));
            let m = dir.join(format!("{stem}.merged.mp4"));
            tokio_fs::write(&v, b"v").await.expect("write v");
            tokio_fs::write(&a, b"a").await.expect("write a");
            tokio_fs::write(&m, b"m").await.expect("write m");

            let inferred = infer_native_merge_plan_from_existing_files_async(&task)
                .await
                .expect("inferred plan");
            assert_eq!(inferred.video_format_id, "137");
            assert_eq!(inferred.audio_format_id, "140");
            assert_eq!(inferred.video_ext, "mp4");
            assert_eq!(inferred.audio_ext, "m4a");

            let _ = tokio_fs::remove_dir_all(&dir).await;
        });
    }
}
