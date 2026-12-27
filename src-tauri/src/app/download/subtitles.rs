use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::process::Command;

use serde::Deserialize;
use tokio::fs as tokio_fs;

use super::append_yt_dlp_cookie_args;
use super::danmaku::is_bilibili_danmaku_file_name;
use super::post_assets::{matches_task_output_file_name, task_output_title_stem};
use crate::app::auth::resolve_bili_cookie_header_async;
use crate::app::models::{DownloadRequest, DownloadTask, SubtitleTrack};
use crate::app::preview::{
    fetch_bilibili_video_info_official_async, is_bilibili_url, is_youtube_url,
};
use crate::app::runtime::{
    append_proxy_args, build_output_template, configure_background_command,
    configure_bilibili_http_client_builder, configure_yt_dlp_command, resolve_yt_dlp_command,
};
use crate::app::BILI_USER_AGENT;
/// 用于表示 `BiliSubtitleFile` 的数据结构。#[derive(Debug, Deserialize)]
#[derive(Debug, Deserialize)]
struct BiliSubtitleFile {
    body: Option<Vec<BiliSubtitleCue>>,
}

/// 用于表示 `BiliSubtitleCue` 的数据结构。#[derive(Debug, Deserialize)]
#[derive(Debug, Deserialize)]
struct BiliSubtitleCue {
    from: Option<f64>,
    to: Option<f64>,
    content: Option<String>,
}

/// Build a resolved Bilibili subtitle track.
struct ResolvedBiliSubtitleTrack<'a> {
    language: String,
    is_auto: bool,
    track: &'a SubtitleTrack,
}

/// 检查任务输出目录中是否已存在已下载的字幕文件。
async fn has_existing_downloaded_subtitle_files_async(task: &DownloadTask) -> bool {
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
        let name = match entry.path().file_name() {
            Some(name) => name.to_string_lossy().to_string(),
            None => continue,
        };
        let lower = name.to_ascii_lowercase();
        if matches_task_output_file_name(task, &name)
            && !lower.ends_with(".info.json")
            && !lower.ends_with(".chunks.json")
            && (lower.ends_with(".srt")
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
                || lower.ends_with(".ttml"))
        {
            return true;
        }
    }

    false
}

/// 检查任务输出目录中是否已存在已下载的弹幕文件。
async fn has_existing_downloaded_danmaku_files_async(task: &DownloadTask) -> bool {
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
        if matches_task_output_file_name(task, &file_name)
            && is_bilibili_danmaku_file_name(&file_name)
        {
            return true;
        }
    }

    false
}

/// 按内置语言优先级，从手动字幕或自动字幕里挑出默认下载轨道。
fn resolve_default_bilibili_subtitle_track<'a>(
    subtitles: &'a HashMap<String, Vec<SubtitleTrack>>,
    automatic_captions: &'a HashMap<String, Vec<SubtitleTrack>>,
) -> Option<ResolvedBiliSubtitleTrack<'a>> {
    let preferred_languages = ["zh-CN", "zh-Hans", "zh-Hant", "zh-TW", "zh-HK", "zh", "en"];

    let pick_from_map = |items: &'a HashMap<String, Vec<SubtitleTrack>>, is_auto: bool| {
        preferred_languages
            .iter()
            .find_map(|language| {
                items.get(*language).and_then(|tracks| {
                    tracks.first().map(|track| ResolvedBiliSubtitleTrack {
                        language: (*language).to_string(),
                        is_auto,
                        track,
                    })
                })
            })
            .or_else(|| {
                let mut keys = items.keys().cloned().collect::<Vec<_>>();
                keys.sort();
                keys.into_iter().find_map(|language| {
                    items.get(&language).and_then(|tracks| {
                        tracks.first().map(|track| ResolvedBiliSubtitleTrack {
                            language,
                            is_auto,
                            track,
                        })
                    })
                })
            })
    };

    pick_from_map(subtitles, false).or_else(|| pick_from_map(automatic_captions, true))
}

/// 按语言代码在字幕映射中查找匹配轨道，兼容 `-` 与 `_` 两种写法。
fn find_bilibili_subtitle_track<'a>(
    tracks_map: &'a HashMap<String, Vec<SubtitleTrack>>,
    language: &str,
) -> Option<(&'a str, &'a SubtitleTrack)> {
    let manual = language.strip_prefix("manual:").unwrap_or(language);
    let auto = language.strip_prefix("auto:").unwrap_or(language);
    let candidates = [language, manual, auto];

    for candidate in candidates {
        let normalized = candidate.trim();
        if normalized.is_empty() {
            continue;
        }

        if let Some((resolved_language, tracks)) = tracks_map.get_key_value(normalized) {
            if let Some(track) = tracks.first() {
                return Some((resolved_language.as_str(), track));
            }
        }

        let swapped = if normalized.contains('_') {
            normalized.replace('_', "-")
        } else if normalized.contains('-') {
            normalized.replace('-', "_")
        } else {
            String::new()
        };
        if !swapped.is_empty() {
            if let Some(track) = tracks_map.get(&swapped).and_then(|tracks| tracks.first()) {
                return Some((tracks_map.get_key_value(&swapped)?.0.as_str(), track));
            }
        }
    }

    None
}

/// 根据用户选择的字幕语言，从手动字幕和自动字幕中解析出需要下载的字幕轨道列表。
fn resolve_selected_bilibili_subtitle_tracks<'a>(
    request: &DownloadRequest,
    subtitles: &'a HashMap<String, Vec<SubtitleTrack>>,
    automatic_captions: &'a HashMap<String, Vec<SubtitleTrack>>,
) -> Vec<ResolvedBiliSubtitleTrack<'a>> {
    let mut resolved = Vec::new();
    let mut seen_urls = HashSet::<String>::new();
    let selected_subtitles = request.selected_subtitles.clone().unwrap_or_default();

    let mut push_track = |language: String, is_auto: bool, track: &'a SubtitleTrack| {
        let key = track
            .url
            .as_deref()
            .map(str::trim)
            .filter(|value| !value.is_empty())
            .map(ToString::to_string)
            .unwrap_or_else(|| {
                format!(
                    "{}:{language}:{}",
                    if is_auto { "auto" } else { "manual" },
                    track.ext.clone().unwrap_or_default()
                )
            });
        if seen_urls.insert(key) {
            resolved.push(ResolvedBiliSubtitleTrack {
                language,
                is_auto,
                track,
            });
        }
    };

    if selected_subtitles
        .iter()
        .any(|value| value == "__default__")
    {
        if let Some(track) = resolve_default_bilibili_subtitle_track(subtitles, automatic_captions)
        {
            push_track(track.language, track.is_auto, track.track);
        }
    }

    for value in selected_subtitles {
        if let Some(language) = value.strip_prefix("manual:") {
            if let Some((resolved_language, track)) =
                find_bilibili_subtitle_track(subtitles, language)
            {
                push_track(resolved_language.to_string(), false, track);
            }
        } else if let Some(language) = value.strip_prefix("auto:") {
            if let Some((resolved_language, track)) =
                find_bilibili_subtitle_track(automatic_captions, language)
            {
                push_track(resolved_language.to_string(), true, track);
            }
        }
    }

    resolved
}

/// 清洗 `sanitize_subtitle_language_suffix` 对应输入中的非法或不安全内容。
fn sanitize_subtitle_language_suffix(language: &str) -> String {
    let sanitized = language
        .chars()
        .map(|ch| {
            if ch.is_ascii_alphanumeric() || matches!(ch, '-' | '_') {
                ch
            } else {
                '_'
            }
        })
        .collect::<String>()
        .trim_matches('_')
        .to_string();
    if sanitized.is_empty() {
        "subtitle".to_string()
    } else {
        sanitized
    }
}

/// 把秒数格式化为 SRT 字幕使用的时间戳文本。
fn format_srt_timestamp(seconds: f64) -> String {
    let safe_seconds = if seconds.is_finite() {
        seconds.max(0.0)
    } else {
        0.0
    };
    let total_millis = (safe_seconds * 1000.0).round() as u64;
    let hours = total_millis / 3_600_000;
    let minutes = (total_millis % 3_600_000) / 60_000;
    let secs = (total_millis % 60_000) / 1000;
    let millis = total_millis % 1000;
    format!("{hours:02}:{minutes:02}:{secs:02},{millis:03}")
}

/// 把秒数格式化为 WebVTT 字幕使用的时间戳文本。
fn format_vtt_timestamp(seconds: f64) -> String {
    let safe_seconds = if seconds.is_finite() {
        seconds.max(0.0)
    } else {
        0.0
    };
    let total_millis = (safe_seconds * 1000.0).round() as u64;
    let hours = total_millis / 3_600_000;
    let minutes = (total_millis % 3_600_000) / 60_000;
    let secs = (total_millis % 60_000) / 1000;
    let millis = total_millis % 1000;
    format!("{hours:02}:{minutes:02}:{secs:02}.{millis:03}")
}

/// 规范化字幕格式参数：将用户选择的格式统一为 srt/vtt/original，默认 srt。
fn normalize_subtitle_format(value: Option<&str>) -> &'static str {
    match value.map(str::trim).filter(|value| !value.is_empty()) {
        Some("vtt") => "vtt",
        Some("original") => "original",
        _ => "srt",
    }
}

/// 将 B 站字幕 JSON 格式转换为 SRT 格式，包含序号、时间轴和文本。
fn convert_bili_subtitle_json_to_srt(content: &str) -> Result<String, String> {
    let subtitle = serde_json::from_str::<BiliSubtitleFile>(content)
        .map_err(|err| format!("解析 B 站字幕内容失败 {err}"))?;
    let mut output = String::new();
    let mut index = 1usize;

    for cue in subtitle.body.unwrap_or_default() {
        let text = cue
            .content
            .as_deref()
            .map(str::trim)
            .filter(|value| !value.is_empty())
            .unwrap_or("");
        let Some(from) = cue.from else {
            continue;
        };
        let Some(to) = cue.to else {
            continue;
        };
        if text.is_empty() || to < from {
            continue;
        }

        output.push_str(&index.to_string());
        output.push('\n');
        output.push_str(&format!(
            "{} --> {}\n",
            format_srt_timestamp(from),
            format_srt_timestamp(to)
        ));
        output.push_str(text);
        output.push_str("\n\n");
        index += 1;
    }

    if output.is_empty() {
        return Err("B 站字幕内容为空".to_string());
    }

    Ok(output)
}

/// 将 B 站字幕 JSON 格式转换为 WebVTT 格式，包含 WEBVTT 头部和时间轴。
fn convert_bili_subtitle_json_to_vtt(content: &str) -> Result<String, String> {
    let subtitle = serde_json::from_str::<BiliSubtitleFile>(content)
        .map_err(|err| format!("解析 B 站字幕内容失败 {err}"))?;
    let mut output = String::from("WEBVTT\n\n");

    for cue in subtitle.body.unwrap_or_default() {
        let text = cue
            .content
            .as_deref()
            .map(str::trim)
            .filter(|value| !value.is_empty())
            .unwrap_or("");
        let Some(from) = cue.from else {
            continue;
        };
        let Some(to) = cue.to else {
            continue;
        };
        if text.is_empty() || to < from {
            continue;
        }

        output.push_str(&format!(
            "{} --> {}\n",
            format_vtt_timestamp(from),
            format_vtt_timestamp(to)
        ));
        output.push_str(text);
        output.push_str("\n\n");
    }

    if output.trim() == "WEBVTT" {
        return Err("B 站字幕内容为空".to_string());
    }

    Ok(output)
}

/// 向目标命令或参数列表追加 `append_subtitle_output_args` 相关配置。
fn append_subtitle_output_args(command: &mut Command, request: &DownloadRequest) {
    command.args(["--sub-format", "best"]);
    match normalize_subtitle_format(request.subtitle_format.as_deref()) {
        "srt" => {
            command.args(["--convert-subs", "srt"]);
        }
        "vtt" => {
            command.args(["--convert-subs", "vtt"]);
        }
        _ => {}
    }
}

/// 向目标命令或参数列表追加 `append_subtitle_download_args` 相关配置。
fn append_subtitle_download_args(command: &mut Command, request: &DownloadRequest) {
    let selected_subtitles = request.selected_subtitles.clone().unwrap_or_default();
    let use_default_subtitles = request.download_subtitles
        && selected_subtitles
            .iter()
            .any(|value| value == "__default__");
    let manual_languages: Vec<String> = selected_subtitles
        .iter()
        .filter_map(|value| value.strip_prefix("manual:").map(ToString::to_string))
        .collect();
    let auto_languages: Vec<String> = selected_subtitles
        .iter()
        .filter_map(|value| value.strip_prefix("auto:").map(ToString::to_string))
        .collect();

    if is_youtube_url(&request.url) {
        let mut subtitle_languages = manual_languages
            .iter()
            .chain(auto_languages.iter())
            .map(|language| language.trim().to_string())
            .filter(|language| !language.is_empty())
            .collect::<Vec<_>>();
        subtitle_languages.sort();
        subtitle_languages.dedup();

        if use_default_subtitles || !manual_languages.is_empty() {
            command.arg("--write-subs");
        }
        if use_default_subtitles || !auto_languages.is_empty() {
            command.arg("--write-auto-subs");
        }

        if use_default_subtitles {
            command.args(["--sub-langs", "all,-live_chat"]);
        } else if !subtitle_languages.is_empty() {
            command.args(["--sub-langs", &subtitle_languages.join(",")]);
        }

        append_subtitle_output_args(command, request);
        return;
    }

    if use_default_subtitles || !manual_languages.is_empty() {
        command.arg("--write-subs");
    }
    if use_default_subtitles || !auto_languages.is_empty() {
        command.arg("--write-auto-subs");
    }

    if use_default_subtitles {
        command.args(["--sub-langs", "all,-danmaku"]);
    } else {
        let subtitle_languages = manual_languages
            .into_iter()
            .chain(auto_languages)
            .collect::<Vec<_>>();
        if !subtitle_languages.is_empty() {
            command.args(["--sub-langs", &subtitle_languages.join(",")]);
        }
    }

    append_subtitle_output_args(command, request);
}

/// 为 YouTube 字幕下载追加更稳妥的重试与等待参数。
fn append_youtube_subtitle_retry_args(command: &mut Command, url: &str) {
    if !is_youtube_url(url) {
        return;
    }

    command.args(["--sleep-subtitles", "2"]);
    command.args(["--retries", "3"]);
    command.args(["--extractor-retries", "3"]);
}

/// 对 yt-dlp 字幕下载失败日志做摘要，生成更短的错误提示。
fn summarize_yt_dlp_subtitle_failure(output: &std::process::Output) -> Option<String> {
    let stdout = String::from_utf8_lossy(&output.stdout);
    let stderr = String::from_utf8_lossy(&output.stderr);
    let combined = format!("{stdout}\n{stderr}");
    let normalized = combined.to_ascii_lowercase();

    if normalized.contains("subtitles are only available when logged in")
        || normalized.contains("use --cookies-from-browser or --cookies for the authentication")
        || normalized.contains("need_login_subtitle")
    {
        return Some(
            "该视频字幕需要登录B 站后下载，请在设置中选择已登录浏览器 Cookie，或先在应用内登录B 站"
                .to_string(),
        );
    }

    combined
        .lines()
        .map(str::trim)
        .find(|line| !line.is_empty() && (line.contains("ERROR") || line.contains("WARNING")))
        .map(ToString::to_string)
}

/// 判断 yt-dlp 字幕下载输出是否表现为被限流或请求过多。
fn is_yt_dlp_subtitle_rate_limited(output: &std::process::Output) -> bool {
    let stdout = String::from_utf8_lossy(&output.stdout);
    let stderr = String::from_utf8_lossy(&output.stderr);
    let combined = format!("{stdout}\n{stderr}").to_ascii_lowercase();
    combined.contains("http error 429")
        || combined.contains("too many requests")
        || combined.contains("rate limit")
}

/// yt-dlp 补下载单次超时时间（45 秒），避免字幕请求异常导致任务永久卡在 99.8%。
const YT_DLP_SUBTITLE_DOWNLOAD_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(45);

/// 执行一次基于 yt-dlp 的字幕补下载命令。
async fn run_subtitle_download_with_yt_dlp_async(
    task: &DownloadTask,
    request: &DownloadRequest,
    include_cookie_args: bool,
) -> Result<std::process::Output, String> {
    let mut command = Command::new(resolve_yt_dlp_command());
    configure_background_command(&mut command);
    configure_yt_dlp_command(&mut command);
    command
        .arg("--skip-download")
        .arg("--no-playlist")
        .arg("--no-part")
        .arg("--windows-filenames")
        .arg("--encoding")
        .arg("utf-8")
        .arg("-P")
        .arg(&task.output_dir)
        .arg("-o")
        .arg(build_output_template(task));

    append_subtitle_download_args(&mut command, request);
    append_youtube_subtitle_retry_args(&mut command, &request.url);
    append_proxy_args(&mut command, request, "--proxy");

    if include_cookie_args {
        append_yt_dlp_cookie_args(&mut command, request).await;
    }

    command.arg(&task.url);

    let mut tokio_command = tokio::process::Command::from(command);
    tokio_command.kill_on_drop(true);
    match tokio::time::timeout(YT_DLP_SUBTITLE_DOWNLOAD_TIMEOUT, tokio_command.output()).await {
        Ok(result) => result.map_err(|err| format!("启动字幕补下载失败: {err}")),
        Err(_) => Err("字幕下载超时（45秒），已跳过并保留主视频".to_string()),
    }
}

/// 尝试使用 yt-dlp 为任务补下载字幕文件。
async fn try_download_subtitles_with_yt_dlp_async(
    task: &DownloadTask,
    request: &DownloadRequest,
) -> Result<bool, String> {
    if !request.download_subtitles || has_existing_downloaded_subtitle_files_async(task).await {
        return Ok(false);
    }

    let mut output = run_subtitle_download_with_yt_dlp_async(task, request, true).await?;
    if !output.status.success()
        && is_youtube_url(&request.url)
        && is_yt_dlp_subtitle_rate_limited(&output)
    {
        tokio::time::sleep(std::time::Duration::from_secs(2)).await;
        let retry_output = run_subtitle_download_with_yt_dlp_async(task, request, false).await?;
        if retry_output.status.success() || has_existing_downloaded_subtitle_files_async(task).await
        {
            return Ok(true);
        }
        output = retry_output;
    }

    if !output.status.success() {
        if let Some(message) = summarize_yt_dlp_subtitle_failure(&output) {
            return Err(message);
        }
        return Ok(false);
    }

    if has_existing_downloaded_subtitle_files_async(task).await {
        return Ok(true);
    }

    if let Some(message) = summarize_yt_dlp_subtitle_failure(&output) {
        return Err(message);
    }

    Ok(false)
}

/// 尝试借助 yt-dlp 下载 B 站弹幕文件，并检测是否实际生成成功。
pub(super) async fn try_download_bilibili_danmaku_with_yt_dlp_async(
    task: &DownloadTask,
    request: &DownloadRequest,
) -> Result<bool, String> {
    if !request.download_danmaku
        || !is_bilibili_url(&request.url)
        || has_existing_downloaded_danmaku_files_async(task).await
    {
        return Ok(false);
    }

    let mut command = Command::new(resolve_yt_dlp_command());
    configure_background_command(&mut command);
    configure_yt_dlp_command(&mut command);
    command
        .arg("--skip-download")
        .arg("--no-playlist")
        .arg("--no-part")
        .arg("--windows-filenames")
        .arg("--encoding")
        .arg("utf-8")
        .arg("-P")
        .arg(&task.output_dir)
        .arg("-o")
        .arg(build_output_template(task))
        .arg("--write-subs")
        .args(["--sub-langs", "danmaku"]);

    append_proxy_args(&mut command, request, "--proxy");

    append_yt_dlp_cookie_args(&mut command, &request).await;

    command.arg(&task.url);

    let output = tokio::time::timeout(
        std::time::Duration::from_secs(45),
        tokio::process::Command::from(command)
            .kill_on_drop(true)
            .output(),
    )
    .await
    .map_err(|_| "弹幕补下载超时（45秒）".to_string())?
    .map_err(|err| format!("启动弹幕补下载失败 {err}"))?;
    if !output.status.success() {
        return Ok(false);
    }

    Ok(has_existing_downloaded_danmaku_files_async(task).await)
}

/// 在下载完成后补齐字幕文件；优先走 yt-dlp，失败时对 B 站回退到官方接口。
pub(super) async fn ensure_subtitles_downloaded(
    task: &DownloadTask,
    request: &DownloadRequest,
) -> Result<(), String> {
    if !request.download_subtitles || has_existing_downloaded_subtitle_files_async(task).await {
        return Ok(());
    }

    if try_download_subtitles_with_yt_dlp_async(task, request).await? {
        return Ok(());
    }

    if !is_bilibili_url(&request.url) {
        return Ok(());
    }

    let Some(video_info) = fetch_bilibili_video_info_official_async(request).await? else {
        return Ok(());
    };
    let subtitles = video_info.subtitles.as_ref().cloned().unwrap_or_default();
    let automatic_captions = video_info
        .automatic_captions
        .as_ref()
        .cloned()
        .unwrap_or_default();
    let resolved_tracks =
        resolve_selected_bilibili_subtitle_tracks(request, &subtitles, &automatic_captions);
    if resolved_tracks.is_empty() {
        if request
            .cookies_from_browser
            .as_deref()
            .map(str::trim)
            .unwrap_or_default()
            .is_empty()
            && resolve_bili_cookie_header_async(None).await.is_none()
        {
            return Err("该视频字幕需要登录B 站后下载，请在设置中选择已登录浏览器 Cookie，或先在应用内登录B 站".to_string());
        }
        return Err("未找到可下载的B 站字幕".to_string());
    }

    let stem = task_output_title_stem(task).unwrap_or_else(|| "video".to_string());
    let mut default_headers = reqwest::header::HeaderMap::new();
    default_headers.insert(
        reqwest::header::ACCEPT_ENCODING,
        reqwest::header::HeaderValue::from_static("identity"),
    );

    let client = configure_bilibili_http_client_builder(
        reqwest::Client::builder()
            .default_headers(default_headers)
            .user_agent(BILI_USER_AGENT)
            .timeout(std::time::Duration::from_secs(30)),
        request,
    )?
    .build()
    .map_err(|err| format!("创建 B 站字幕下载客户端失败: {err}"))?;

    let subtitle_format = normalize_subtitle_format(request.subtitle_format.as_deref());

    for track in resolved_tracks {
        let subtitle_url = track
            .track
            .url
            .as_deref()
            .map(str::trim)
            .filter(|value| !value.is_empty())
            .ok_or_else(|| "B 站字幕缺少下载地址".to_string())?;
        // 静态字幕 CDN 链接优先不带主站 Cookie 请求（降低 403 风险），若返回 401/403 再带 Cookie 兜底重试。
        let first_response = client
            .get(subtitle_url)
            .header("Referer", "https://www.bilibili.com/")
            .header("User-Agent", BILI_USER_AGENT)
            .send()
            .await
            .map_err(|err| format!("请求 B 站字幕失败 {err}"))?;
        let response = if matches!(
            first_response.status(),
            reqwest::StatusCode::UNAUTHORIZED | reqwest::StatusCode::FORBIDDEN
        ) {
            if let Some(cookie_header) = resolve_bili_cookie_header_async(None).await {
                client
                    .get(subtitle_url)
                    .header("Referer", "https://www.bilibili.com/")
                    .header("User-Agent", BILI_USER_AGENT)
                    .header(reqwest::header::COOKIE, cookie_header)
                    .send()
                    .await
                    .map_err(|err| format!("请求 B 站字幕失败 {err}"))?
            } else {
                first_response
            }
        } else {
            first_response
        };
        let content = response
            .error_for_status()
            .map_err(|err| format!("B 站字幕接口返回错误 {err}"))?
            .text()
            .await
            .map_err(|err| format!("读取 B 站字幕内容失败 {err}"))?;
        let (subtitle_content, extension) = match subtitle_format {
            "vtt" => (convert_bili_subtitle_json_to_vtt(&content)?, "vtt"),
            "original" => (content, "json"),
            _ => (convert_bili_subtitle_json_to_srt(&content)?, "srt"),
        };
        let language = sanitize_subtitle_language_suffix(&track.language);
        let auto_suffix = if track.is_auto { ".auto" } else { "" };
        let path = PathBuf::from(&task.output_dir)
            .join(format!("{stem}.{language}{auto_suffix}.{extension}"));
        tokio_fs::write(path, subtitle_content)
            .await
            .map_err(|err| format!("写入 B 站字幕文件失败 {err}"))?;
    }

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn subtitle_timestamps_and_format_normalization() {
        assert_eq!(format_srt_timestamp(0.0), "00:00:00,000");
        assert_eq!(format_srt_timestamp(-5.0), "00:00:00,000");
        assert_eq!(format_srt_timestamp(3661.25), "01:01:01,250");
        assert_eq!(format_vtt_timestamp(65.5), "00:01:05.500");

        assert_eq!(normalize_subtitle_format(None), "srt");
        assert_eq!(normalize_subtitle_format(Some("vtt")), "vtt");
        assert_eq!(normalize_subtitle_format(Some("original")), "original");
        assert_eq!(normalize_subtitle_format(Some("unknown")), "srt");

        assert_eq!(sanitize_subtitle_language_suffix("zh-CN"), "zh-CN");
        assert_eq!(sanitize_subtitle_language_suffix("zh/CN?"), "zh_CN");
        assert_eq!(sanitize_subtitle_language_suffix("///"), "subtitle");

        // Subtitles reuse post_assets::matches_task_output_file_name, avoiding numeric suffix collision
        let ep1 = DownloadTask {
            id: "ep1-id".to_string(),
            title: Some("Episode 1".to_string()),
            ..Default::default()
        };
        assert!(matches_task_output_file_name(&ep1, "Episode 1.zh-CN.srt"));
        assert!(!matches_task_output_file_name(&ep1, "Episode 1.5.srt"));
    }

    #[test]
    fn convert_bili_subtitle_json_to_srt_and_vtt_filters_invalid_cues() {
        let json = r#"{
            "body": [
                {"from": 0.5, "to": 2.25, "content": "  第一句  "},
                {"from": 3.0, "to": 2.0, "content": "时间倒挂应跳过"},
                {"from": 4.0, "to": 5.0, "content": "   "},
                {"from": 5.5, "to": 7.0, "content": "Second line"}
            ]
        }"#;
        let srt = convert_bili_subtitle_json_to_srt(json).expect("convert to srt");
        assert!(srt.contains("1\n00:00:00,500 --> 00:00:02,250\n第一句\n\n"));
        assert!(srt.contains("2\n00:00:05,500 --> 00:00:07,000\nSecond line\n\n"));
        assert!(!srt.contains("时间倒挂"));

        let vtt = convert_bili_subtitle_json_to_vtt(json).expect("convert to vtt");
        assert!(vtt.starts_with("WEBVTT\n\n"));
        assert!(vtt.contains("00:00:00.500 --> 00:00:02.250\n第一句\n\n"));
        assert!(vtt.contains("00:00:05.500 --> 00:00:07.000\nSecond line\n\n"));

        assert!(convert_bili_subtitle_json_to_srt(r#"{"body":[]}"#).is_err());
        assert!(convert_bili_subtitle_json_to_vtt("not-json").is_err());
    }

    #[test]
    fn resolve_bilibili_subtitle_tracks_handles_priority_swapped_separators_and_dedup() {
        let mut manual = HashMap::new();
        manual.insert(
            "zh_CN".to_string(),
            vec![SubtitleTrack {
                ext: Some("json".to_string()),
                url: Some("https://sub.example/zh.json".to_string()),
            }],
        );
        let mut auto = HashMap::new();
        auto.insert(
            "en".to_string(),
            vec![SubtitleTrack {
                ext: Some("json".to_string()),
                url: Some("https://sub.example/en.json".to_string()),
            }],
        );

        let found = find_bilibili_subtitle_track(&manual, "zh-CN");
        assert_eq!(found.map(|(lang, _)| lang), Some("zh_CN"));

        let req = DownloadRequest {
            url: "https://www.bilibili.com/video/BV1xx".to_string(),
            selected_subtitles: Some(vec![
                "__default__".to_string(),
                "manual:zh-CN".to_string(),
                "auto:en".to_string(),
            ]),
            ..Default::default()
        };
        let resolved = resolve_selected_bilibili_subtitle_tracks(&req, &manual, &auto);
        // __default__ picks zh_CN (from alphabetical fallback since manual has zh_CN, not zh-CN)
        // manual:zh-CN resolves to same URL and must be deduplicated
        assert_eq!(resolved.len(), 2);
        assert_eq!(resolved[0].language, "zh_CN");
        assert!(!resolved[0].is_auto);
        assert_eq!(resolved[1].language, "en");
        assert!(resolved[1].is_auto);
    }

    #[test]
    fn subtitle_command_args_and_failure_summary_helpers() {
        let mut yt_cmd = Command::new("yt-dlp");
        let yt_req = DownloadRequest {
            url: "https://www.youtube.com/watch?v=abc12345678".to_string(),
            download_subtitles: true,
            selected_subtitles: Some(vec!["__default__".to_string()]),
            subtitle_format: Some("vtt".to_string()),
            ..Default::default()
        };
        append_subtitle_download_args(&mut yt_cmd, &yt_req);
        append_youtube_subtitle_retry_args(&mut yt_cmd, &yt_req.url);
        let yt_args: Vec<String> = yt_cmd
            .get_args()
            .map(|a| a.to_string_lossy().to_string())
            .collect();
        assert!(yt_args.contains(&"--write-subs".to_string()));
        assert!(yt_args.contains(&"--write-auto-subs".to_string()));
        assert!(yt_args.contains(&"all,-live_chat".to_string()));
        assert!(yt_args.contains(&"vtt".to_string()));
        assert!(yt_args.contains(&"--sleep-subtitles".to_string()));

        let mut bili_cmd = Command::new("yt-dlp");
        let bili_req = DownloadRequest {
            url: "https://www.bilibili.com/video/BV1xx411c7mD".to_string(),
            download_subtitles: true,
            selected_subtitles: Some(vec!["__default__".to_string()]),
            subtitle_format: Some("srt".to_string()),
            ..Default::default()
        };
        append_subtitle_download_args(&mut bili_cmd, &bili_req);
        append_youtube_subtitle_retry_args(&mut bili_cmd, &bili_req.url);
        let bili_args: Vec<String> = bili_cmd
            .get_args()
            .map(|a| a.to_string_lossy().to_string())
            .collect();
        assert!(bili_args.contains(&"all,-danmaku".to_string()));
        assert!(!bili_args.contains(&"--sleep-subtitles".to_string()));

        #[cfg(unix)]
        {
            use std::os::unix::process::ExitStatusExt;
            let login_out = std::process::Output {
                status: std::process::ExitStatus::from_raw(256),
                stdout: Vec::new(),
                stderr: b"WARNING: Subtitles are only available when logged in".to_vec(),
            };
            assert!(summarize_yt_dlp_subtitle_failure(&login_out)
                .expect("summary")
                .contains("需要登录"));

            let rate_out = std::process::Output {
                status: std::process::ExitStatus::from_raw(256),
                stdout: Vec::new(),
                stderr: b"ERROR: HTTP Error 429: Too Many Requests".to_vec(),
            };
            assert!(is_yt_dlp_subtitle_rate_limited(&rate_out));
        }
    }
}
