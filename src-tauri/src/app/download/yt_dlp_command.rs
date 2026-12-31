use std::process::{Command, Stdio};

use super::clip::{ffmpeg_supports_https_protocol, resolve_clip_config, ClipAssetMode};
use super::speed_limit::{
    append_bilibili_network_stability_args, append_speed_limit_bytes_args,
    append_youtube_network_stability_args, resolve_runtime_speed_limit_bytes_per_second,
};
use super::{
    append_yt_dlp_cookie_args, normalize_audio_extract_format,
    should_apply_audio_quality_postprocess, should_download_audio_without_extract,
    YT_DLP_SELECTED_STREAM_PRINT_TEMPLATE,
};
use crate::app::models::{DownloadRequest, DownloadTask};
use crate::app::runtime::{
    append_bilibili_yt_dlp_compat_args, append_ffmpeg_hardware_accel_args, append_proxy_args,
    configure_background_command, configure_yt_dlp_command, resolve_yt_dlp_command,
    split_shell_like,
};
use crate::app::state::DownloadStore;

pub(super) struct PreparedYtDlpCommand {
    pub(super) command: Command,
    pub(super) has_custom_format: bool,
    pub(super) native_audio_convert_target: Option<&'static str>,
}

/// 根据任务与运行配置构建完整的 `yt-dlp` 下载命令及原生音频转码目标。
pub(super) async fn build_yt_dlp_download_command(
    store: &DownloadStore,
    task: &DownloadTask,
    request: &DownloadRequest,
    output_template: &str,
    format_selector: &str,
    format_argument: Option<&str>,
    use_native_ffmpeg_merge: bool,
    is_youtube_collection_related_download: bool,
) -> PreparedYtDlpCommand {
    let mut command = Command::new(resolve_yt_dlp_command());
    configure_background_command(&mut command);
    configure_yt_dlp_command(&mut command);
    append_bilibili_yt_dlp_compat_args(&mut command, &request.url);
    let clip_config = resolve_clip_config(request);
    command
        .env("PYTHONUNBUFFERED", "1")
        .arg("--newline")
        .arg("--progress")
        .arg("--no-simulate")
        .arg("--print")
        .arg(YT_DLP_SELECTED_STREAM_PRINT_TEMPLATE)
        .arg("--no-quiet")
        .arg("--windows-filenames")
        .arg("--encoding")
        .arg("utf-8")
        .arg("-P")
        .arg(&task.output_dir)
        .arg("-o")
        .arg(output_template);

    let extra_args_tokens = request
        .extra_args
        .as_deref()
        .map(split_shell_like)
        .unwrap_or_default();

    if let Some(clip) = clip_config {
        // 仅当当前 FFmpeg 支持网络协议时交由 yt-dlp 直接 --download-sections；
        // 精简版 FFmpeg (--disable-network) 下由下载完成后本地 FFmpeg 就地裁剪。
        if ffmpeg_supports_https_protocol() {
            command
                .arg("--download-sections")
                .arg(clip.yt_dlp_section_arg());
            let has_custom_downloader_args = extra_args_tokens.iter().any(|arg| {
                arg == "--downloader-args" || arg.starts_with("--downloader-args=")
            });
            if !has_custom_downloader_args {
                // 为 FFmpeg 远程拉流裁剪注入网络断线重连与读写超时，防止网络抖动导致静默截断并误报退出码 0
                command.arg("--downloader-args").arg(
                    "ffmpeg_i:-rw_timeout 20000000 -reconnect 1 -reconnect_on_network_error 1 -reconnect_on_http_error 5xx -reconnect_delay_max 8",
                );
            }
            if clip.precise {
                command.arg("--force-keyframes-at-cuts");
            }
        } else {
            command.arg("--continue").arg("--part");
        }
    } else {
        command.arg("--continue").arg("--part");
    }

    if !use_native_ffmpeg_merge {
        append_ffmpeg_hardware_accel_args(&mut command, request);
    }
    let effective_speed_limit_bytes =
        resolve_runtime_speed_limit_bytes_per_second(store, request).await;
    append_speed_limit_bytes_args(&mut command, effective_speed_limit_bytes);
    append_bilibili_network_stability_args(&mut command, &request.url);
    append_youtube_network_stability_args(
        &mut command,
        &request.url,
        is_youtube_collection_related_download,
        request.youtube_collection_request_pacing_mode.as_deref(),
        &extra_args_tokens,
    );
    let has_custom_concurrent_fragments = extra_args_tokens.iter().any(|arg| {
        arg == "-N"
            || arg == "--concurrent-fragments"
            || arg.starts_with("--concurrent-fragments=")
    });
    if !has_custom_concurrent_fragments {
        if let Some(concurrent_fragments) = request.concurrent_fragments.filter(|value| *value > 0) {
            command.args(["--concurrent-fragments", &concurrent_fragments.to_string()]);
        }
    }

    if request.download_collection {
        command.arg("--yes-playlist");
    } else {
        command.arg("--no-playlist");
    }

    let has_custom_format = extra_args_tokens.iter().any(|arg| {
        matches!(arg.as_str(), "-f" | "--format")
            || arg.starts_with("--format=")
            || (arg.starts_with("-f") && arg.len() > 2)
    });

    let native_audio_convert_target = if request.media_mode == "audio" && !has_custom_format {
        let audio_format = normalize_audio_extract_format(request.selected_container.as_deref());
        if should_download_audio_without_extract(audio_format, request.audio_codec.as_deref()) {
            None
        } else {
            Some(audio_format)
        }
    } else {
        None
    };

    if request.media_mode == "audio" {
        let audio_format = normalize_audio_extract_format(request.selected_container.as_deref());
        if native_audio_convert_target.is_some() {
            command.args(["--print", "after_move:FILE: %(filepath)s"]);
            command.args(["-f", format_argument.unwrap_or(format_selector)]);
        } else if should_download_audio_without_extract(audio_format, request.audio_codec.as_deref()) {
            command.args(["-f", format_argument.unwrap_or(format_selector)]);
        } else {
            command.args(["-x", "--audio-format", audio_format]);
            if let Some(audio_quality) = request
                .audio_quality
                .as_deref()
                .map(str::trim)
                .filter(|value| !value.is_empty())
                .filter(|_| {
                    should_apply_audio_quality_postprocess(
                        audio_format,
                        request.audio_codec.as_deref(),
                    )
                })
            {
                command.args(["--audio-quality", audio_quality]);
            }
        }
    } else if !has_custom_format {
        if let Some(format_argument) = format_argument {
            command.args(["-f", format_argument]);
        }
    }

    if request.media_mode != "audio" && !use_native_ffmpeg_merge {
        if let Some(container) = request
            .selected_container
            .as_deref()
            .map(str::trim)
            .filter(|value| !value.is_empty())
        {
            if matches!(
                container.to_ascii_lowercase().as_str(),
                "mp4" | "mov" | "mkv" | "webm"
            ) {
                if request.media_mode == "video" {
                    command.args(["--remux-video", container]);
                } else {
                    command.args(["--merge-output-format", container]);
                }
            }
        }
    }

    if request.download_thumbnail && !use_native_ffmpeg_merge {
        command.arg("--write-thumbnail");
        if let Some(format) = request
            .selected_thumbnail_format
            .as_deref()
            .map(str::trim)
            .filter(|value| !value.is_empty())
        {
            command.args(["--convert-thumbnails", format]);
        }
    }

    let skip_clip_danmaku = clip_config
        .map(|clip| clip.subtitle_danmaku_mode == ClipAssetMode::Skip)
        .unwrap_or(false);
    if request.download_danmaku && !skip_clip_danmaku {
        command.arg("--write-subs");
        command.args(["--sub-langs", "danmaku"]);
    }

    append_proxy_args(&mut command, request, "--proxy");

    let _used_cookie_paths = append_yt_dlp_cookie_args(&mut command, request).await;

    if let Some(extra_args) = request.extra_args.as_deref() {
        for arg in split_shell_like(extra_args) {
            command.arg(arg);
        }
    }

    command
        .arg(&task.url)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());

    PreparedYtDlpCommand {
        command,
        has_custom_format,
        native_audio_convert_target,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn make_task(url: &str) -> DownloadTask {
        DownloadTask {
            id: "test-task".to_string(),
            url: url.to_string(),
            output_dir: "D:\\Downloads".to_string(),
            media_mode: "av".to_string(),
            title: Some("Test".to_string()),
            status: "running".to_string(),
            ..Default::default()
        }
    }

    fn collect_args(cmd: &Command) -> Vec<String> {
        cmd.get_args()
            .map(|a| a.to_string_lossy().to_string())
            .collect()
    }

    #[test]
    fn build_yt_dlp_download_command_handles_av_collection_thumbnail_danmaku_and_fragments() {
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .expect("rt");
        rt.block_on(async {
            let store = DownloadStore::default();
            let url = "https://www.youtube.com/watch?v=dQw4w9WgXcQ";
            let task = make_task(url);
            let request = DownloadRequest {
                url: url.to_string(),
                media_mode: "av".to_string(),
                selected_container: Some("mkv".to_string()),
                download_collection: true,
                download_thumbnail: true,
                selected_thumbnail_format: Some("jpg".to_string()),
                download_danmaku: true,
                concurrent_fragments: Some(4),
                ..Default::default()
            };

            let prepared = build_yt_dlp_download_command(
                &store,
                &task,
                &request,
                "%(title)s.%(ext)s",
                "bestvideo+bestaudio",
                Some("137+140"),
                false,
                false,
            )
            .await;

            assert!(!prepared.has_custom_format);
            assert_eq!(prepared.native_audio_convert_target, None);
            let args = collect_args(&prepared.command);
            assert!(args.contains(&"--yes-playlist".to_string()));
            assert!(args.contains(&"--merge-output-format".to_string()));
            assert!(args.contains(&"mkv".to_string()));
            assert!(args.contains(&"--write-thumbnail".to_string()));
            assert!(args.contains(&"--convert-thumbnails".to_string()));
            assert!(args.contains(&"--sub-langs".to_string()));
            assert!(args.contains(&"danmaku".to_string()));
            assert!(args.contains(&"--concurrent-fragments".to_string()));
            assert!(args.contains(&"4".to_string()));
            assert!(args.contains(&"137+140".to_string()));
            assert_eq!(args.last().map(String::as_str), Some(url));
        });
    }

    #[test]
    fn build_yt_dlp_download_command_respects_custom_format_and_custom_fragments_in_extra_args() {
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .expect("rt");
        rt.block_on(async {
            let store = DownloadStore::default();
            let url = "https://www.youtube.com/watch?v=abc12345678";
            let task = make_task(url);
            let request = DownloadRequest {
                url: url.to_string(),
                media_mode: "video".to_string(),
                selected_container: Some("mp4".to_string()),
                concurrent_fragments: Some(8),
                extra_args: Some("-f 248 -N 2".to_string()),
                ..Default::default()
            };

            let prepared = build_yt_dlp_download_command(
                &store,
                &task,
                &request,
                "%(title)s.%(ext)s",
                "bestvideo",
                Some("137"),
                false,
                false,
            )
            .await;

            assert!(prepared.has_custom_format);
            let args = collect_args(&prepared.command);
            assert!(args.contains(&"--no-playlist".to_string()));
            assert!(args.contains(&"--remux-video".to_string()));
            // Must not inject default --concurrent-fragments when -N is already in extra_args
            assert!(!args.contains(&"--concurrent-fragments".to_string()));
            // Must not inject format_argument 137 when -f is already in extra_args
            assert!(!args.contains(&"137".to_string()));
            assert!(args.contains(&"248".to_string()));
        });
    }

    #[test]
    fn build_yt_dlp_download_command_sets_native_audio_convert_target_for_mp3() {
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .expect("rt");
        rt.block_on(async {
            let store = DownloadStore::default();
            let url = "https://www.youtube.com/watch?v=abc12345678";
            let task = make_task(url);
            let request = DownloadRequest {
                url: url.to_string(),
                media_mode: "audio".to_string(),
                selected_container: Some("mp3".to_string()),
                ..Default::default()
            };

            let prepared = build_yt_dlp_download_command(
                &store,
                &task,
                &request,
                "%(title)s.%(ext)s",
                "bestaudio/best",
                None,
                false,
                false,
            )
            .await;

            assert_eq!(prepared.native_audio_convert_target, Some("mp3"));
            let args = collect_args(&prepared.command);
            assert!(args.contains(&"after_move:FILE: %(filepath)s".to_string()));
            assert!(!args.contains(&"-x".to_string()));
        });
    }

    #[test]
    fn build_yt_dlp_download_command_native_merge_and_runtime_speed_limit() {
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .expect("rt");
        rt.block_on(async {
            let store = DownloadStore::default();
            *store.runtime_config.runtime_speed_limit.lock().await = Some("limit_10mbps".to_string());
            let url = "https://www.youtube.com/watch?v=abc12345678";
            let task = make_task(url);
            let request = DownloadRequest {
                url: url.to_string(),
                media_mode: "av".to_string(),
                selected_container: Some("mp4".to_string()),
                download_thumbnail: true,
                speed_limit: Some("limit_100mbps".to_string()),
                ..Default::default()
            };

            let prepared = build_yt_dlp_download_command(
                &store,
                &task,
                &request,
                "%(title)s.%(ext)s",
                "bestvideo+bestaudio",
                Some("137+140"),
                true,
                false,
            )
            .await;

            assert_eq!(prepared.native_audio_convert_target, None);
            let args = collect_args(&prepared.command);
            // Native merge omits --merge-output-format and --write-thumbnail
            assert!(!args.contains(&"--merge-output-format".to_string()));
            assert!(!args.contains(&"--write-thumbnail".to_string()));
            // Runtime speed limit (10Mbps -> 1_250_000 bytes/s) overrides request speed_limit
            assert!(args.contains(&"--limit-rate".to_string()));
            assert!(args.contains(&"1250000".to_string()));
        });
    }
}
