use std::env;
use std::path::PathBuf;
use std::process::Command;

use super::dedupe_paths;
use crate::app::models::DownloadRequest;
use crate::app::preview::is_bilibili_url;
use crate::app::{audio_codec_matcher, audio_quality_matcher};

/// 枚举 Deno 可执行文件的候选路径列表。
pub(super) fn deno_candidates() -> Vec<PathBuf> {
    let mut candidates = Vec::new();
    #[cfg(target_os = "macos")]
    if let Ok(root) = super::yb_root_dir() {
        candidates.push(
            root.join("tools")
                .join("deno")
                .join(executable_name("deno")),
        );
    }
    let current_dir = std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."));
    let bases = if current_dir.file_name().and_then(|name| name.to_str()) == Some("src-tauri") {
        vec![
            current_dir.parent().unwrap_or(&current_dir).to_path_buf(),
            current_dir,
        ]
    } else {
        vec![current_dir]
    };

    let platform_sub = platform_tools_subpath();
    for base in bases {
        if !platform_sub.as_os_str().is_empty() {
            candidates.push(
                base.join("tools")
                    .join(&platform_sub)
                    .join("deno")
                    .join(executable_name("deno")),
            );
        }
        candidates.push(
            base.join("tools")
                .join("deno")
                .join(executable_name("deno")),
        );
        candidates.push(
            base.join("resources")
                .join("tools")
                .join("deno")
                .join(executable_name("deno")),
        );
        candidates.push(
            base.join("resources")
                .join("_up_")
                .join("tools")
                .join("deno")
                .join(executable_name("deno")),
        );
        candidates.push(base.join("tools").join(executable_name("deno")));
    }

    if let Ok(current_exe) = env::current_exe() {
        if let Some(exe_dir) = current_exe.parent() {
            // 用户更新后的 tools/deno 必须优先于安装包内置的 resources/tools/deno。
            candidates.push(
                exe_dir
                    .join("tools")
                    .join("deno")
                    .join(executable_name("deno")),
            );
            candidates.push(
                exe_dir
                    .join("resources")
                    .join("tools")
                    .join("deno")
                    .join(executable_name("deno")),
            );
            candidates.push(
                exe_dir
                    .join("resources")
                    .join("_up_")
                    .join("tools")
                    .join("deno")
                    .join(executable_name("deno")),
            );

            if let Some(parent) = exe_dir.parent() {
                candidates.push(
                    parent
                        .join("tools")
                        .join("deno")
                        .join(executable_name("deno")),
                );
                candidates.push(
                    parent
                        .join("resources")
                        .join("tools")
                        .join("deno")
                        .join(executable_name("deno")),
                );
                candidates.push(
                    parent
                        .join("resources")
                        .join("_up_")
                        .join("tools")
                        .join("deno")
                        .join(executable_name("deno")),
                );
                #[cfg(target_os = "macos")]
                candidates.push(
                    parent
                        .join("Resources")
                        .join("tools")
                        .join("deno")
                        .join(executable_name("deno")),
                );
            }
        }
    }

    #[cfg(target_os = "macos")]
    {
        candidates.push(PathBuf::from("/opt/homebrew/bin/deno"));
        candidates.push(PathBuf::from("/usr/local/bin/deno"));
    }

    dedupe_paths(candidates)
}

/// 返回开发模式下 `tools/` 目录内的平台专属子路径（Windows: `windows`，macOS: `mac/arm64` 或 `mac/x64`）。
pub(in crate::app) fn platform_tools_subpath() -> PathBuf {
    #[cfg(target_os = "windows")]
    {
        PathBuf::from("windows")
    }
    #[cfg(all(target_os = "macos", target_arch = "aarch64"))]
    {
        PathBuf::from("mac").join("arm64")
    }
    #[cfg(all(target_os = "macos", not(target_arch = "aarch64")))]
    {
        PathBuf::from("mac").join("x64")
    }
    #[cfg(all(not(target_os = "windows"), not(target_os = "macos")))]
    {
        PathBuf::new()
    }
}

/// 根据当前平台为可执行文件名补齐扩展名。
pub(in crate::app) fn executable_name(base: &str) -> String {
    if cfg!(target_os = "windows") {
        format!("{base}.exe")
    } else {
        base.to_string()
    }
}

/// 为 yt-dlp 命令追加 B 站兼容性参数。
///
/// - `command`: 需要配置的 `std::process::Command` 可变引用。
/// - `url`: 目标下载 URL 字符串。
///
/// 仅当 URL 为 B 站链接时才追加参数：
/// - `--user-agent`: 设置为 Chrome 134 的 User-Agent，模拟浏览器访问。
/// - `--referer`: 设置为 `https://www.bilibili.com/`，绕过 B 站的来源检查。
///
/// 非 B 站 URL 不做任何操作。
pub(in crate::app) fn append_bilibili_yt_dlp_compat_args(command: &mut Command, url: &str) {
    if !is_bilibili_url(url) {
        return;
    }

    let referer = if url.starts_with("https://www.bilibili.com/")
        || url.starts_with("https://m.bilibili.com/")
    {
        url
    } else {
        "https://www.bilibili.com/"
    };
    command.args([
        "--user-agent",
        "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/134.0.0.0 Safari/537.36",
    ]);
    command.args(["--referer", referer]);
}

/// 将命令及其参数渲染为可读的调试字符串。
///
/// - `command`: 需要渲染的 `std::process::Command` 引用。
///
/// 将程序名和所有参数拼接为一行字符串。如果参数中包含空格或双引号，
/// 则用双引号包裹该参数，并对内部双引号进行转义。
/// 如果命令没有参数则仅返回程序名。
pub(in crate::app) fn render_command_for_debug(command: &Command) -> String {
    let program = command.get_program().to_string_lossy().to_string();
    let args = command
        .get_args()
        .map(|arg| {
            let text = arg.to_string_lossy();
            if text.contains(' ') || text.contains('"') {
                format!("\"{}\"", text.replace('"', "\\\""))
            } else {
                text.to_string()
            }
        })
        .collect::<Vec<_>>();

    if args.is_empty() {
        program
    } else {
        format!("{program} {}", args.join(" "))
    }
}

/// 验证 `sanitize_command_for_log` 的行为是否符合预期。
pub(in crate::app) fn sanitize_command_for_log(command_line: &str) -> String {
    let mut sanitized = String::with_capacity(command_line.len());
    let mut index = 0usize;

    while index < command_line.len() {
        let remaining = &command_line[index..];
        let scheme = if remaining.starts_with("http://") {
            Some("http://")
        } else if remaining.starts_with("https://") {
            Some("https://")
        } else if remaining.starts_with("socks5://") {
            Some("socks5://")
        } else if remaining.starts_with("socks5h://") {
            Some("socks5h://")
        } else {
            None
        };

        let Some(scheme) = scheme else {
            if let Some(ch) = remaining.chars().next() {
                sanitized.push(ch);
                index += ch.len_utf8();
            } else {
                break;
            }
            continue;
        };

        let scheme_end = index + scheme.len();
        let remainder = &command_line[scheme_end..];
        let authority_end = remainder
            .find(|ch: char| ch.is_whitespace() || matches!(ch, '/' | '?' | '#' | '"' | '\''))
            .unwrap_or(remainder.len());
        let authority = &remainder[..authority_end];
        let Some(at_offset) = authority.rfind('@') else {
            sanitized.push_str(scheme);
            index = scheme_end;
            continue;
        };
        let credentials = &authority[..at_offset];
        let Some(colon_offset) = credentials.find(':') else {
            sanitized.push_str(&command_line[index..scheme_end + at_offset + 1]);
            index = scheme_end + at_offset + 1;
            continue;
        };

        sanitized.push_str(&command_line[index..scheme_end + colon_offset + 1]);
        sanitized.push_str("***");
        sanitized.push('@');
        index = scheme_end + at_offset + 1;
    }

    sanitized
}

/// 规范化硬件加速选项值为内部支持的常量。
///
/// - `value`: 可选的硬件加速字符串，如 `"auto"`、`"cuda"`、`"qsv"`、`"d3d11va"`、`"dxva2"`。
///
/// 对输入去除空白后，匹配以下合法值：
/// - `"auto"` -> `"auto"`
/// - `"cuda"` -> `"cuda"`（NVIDIA CUDA 加速）
/// - `"qsv"` -> `"qsv"`（Intel Quick Sync Video 加速）
/// - `"d3d11va"` -> `"d3d11va"`（Direct3D 11 加速，Windows 平台）
/// - `"dxva2"` -> `"dxva2"`（DirectX Video Acceleration 2，Windows 平台）
///
/// 如果输入为 `None`、空白或不属于合法值，则返回 `None`。
pub(in crate::app) fn normalize_hardware_accel(value: Option<&str>) -> Option<&'static str> {
    match value.map(str::trim).filter(|value| !value.is_empty()) {
        Some("auto") => Some("auto"),
        Some("cuda") => Some("cuda"),
        Some("qsv") => Some("qsv"),
        Some("d3d11va") => Some("d3d11va"),
        Some("dxva2") => Some("dxva2"),
        Some("videotoolbox") => Some("videotoolbox"),
        _ => None,
    }
}

/// 当配置了硬件加速时，向 yt-dlp 命令追加 FFmpeg 硬件加速参数。
///
/// - `command`: 需要配置的 `std::process::Command` 可变引用。
/// - `request`: 下载请求引用，包含 `hardware_accel` 配置。
///
/// 如果 `request.hardware_accel` 经过规范化后为有效值（如 `"auto"`、`"cuda"` 等），
/// 则追加 `--postprocessor-args ffmpeg_i1:-hwaccel <accel>` 参数，
/// 指示 FFmpeg 在后处理时使用指定的硬件加速方式。
/// 如果未配置或值无效则不做任何操作。
pub(in crate::app) fn append_ffmpeg_hardware_accel_args(command: &mut Command, request: &DownloadRequest) {
    if request.media_mode == "audio" {
        return;
    }
    let Some(hardware_accel) = normalize_hardware_accel(request.hardware_accel.as_deref()) else {
        return;
    };

    command
        .arg("--postprocessor-args")
        .arg(format!("ffmpeg_i1:-hwaccel {hardware_accel}"));
}

/// 根据下载请求构建 yt-dlp 的格式选择器字符串。
///
/// - `request`: 下载请求引用，包含媒体模式、编码、分辨率、容器等配置。
///
/// 构建逻辑根据 `media_mode` 分为三种情况：
/// - `"audio"` 模式：构建纯音频选择器，格式为 `bestaudio[音频编码过滤][音质过滤]/best`。
/// - `"video"` 模式：构建纯视频选择器，委托给 `build_video_selector`，
///   根据分辨率、编码和容器生成选择表达式。
/// - 其他模式（音视频合并）：构建音视频组合选择器，委托给 `build_av_selector`，
///   同时考虑视频编码、音频编码、音质、分辨率和容器格式。
///
/// 对于 B 站链接且解析模式为 `yt-dlp` 时，不限定容器格式。
/// 返回完整的 yt-dlp 格式选择器字符串。
pub(in crate::app) fn build_format_selector(request: &DownloadRequest) -> String {
    let is_bilibili_yt_dlp = is_bilibili_url(&request.url)
        && matches!(request.bili_parse_mode.as_deref(), Some("yt-dlp"));
    let selected_audio_track = request.selected_audio_track.as_ref();
    let selected_audio_language = selected_audio_track
        .and_then(|track| sanitize_audio_track_language(track.language.as_str()));
    let audio_quality_filter = request
        .audio_quality
        .as_deref()
        .and_then(audio_quality_matcher)
        .unwrap_or_default();
    let audio_language_filter = selected_audio_language
        .as_deref()
        .map(|language| format!("[language^='{language}']"))
        .unwrap_or_default();
    let audio_codec_filter = request
        .audio_codec
        .as_deref()
        .and_then(audio_codec_matcher)
        .map(|matcher| format!("[acodec~='(?i){matcher}']"))
        .unwrap_or_default();
    let audio_container_filter = request
        .selected_container
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .and_then(|value| match value.to_ascii_lowercase().as_str() {
            "m4a" | "mp4" | "mov" => Some("[ext=m4a]"),
            "opus" | "webm" => Some("[ext=webm]"),
            _ => None,
        })
        .unwrap_or_default();

    if request.media_mode == "audio" {
        if audio_language_filter.is_empty() {
            return format!(
                "bestaudio{audio_container_filter}{audio_codec_filter}{audio_quality_filter}/bestaudio{audio_codec_filter}{audio_quality_filter}/bestaudio/best"
            );
        }
        return format!(
            "bestaudio{audio_container_filter}{audio_language_filter}{audio_codec_filter}{audio_quality_filter}/bestaudio{audio_container_filter}{audio_language_filter}/bestaudio{audio_language_filter}{audio_codec_filter}{audio_quality_filter}/bestaudio{audio_language_filter}/bestaudio{audio_container_filter}{audio_codec_filter}{audio_quality_filter}/bestaudio{audio_codec_filter}{audio_quality_filter}/best"
        );
    }

    let codec_filter = request
        .codec
        .as_deref()
        .and_then(codec_matcher)
        .map(|matcher| format!("[vcodec~='(?i){matcher}']"))
        .unwrap_or_default();
    let container = if is_bilibili_yt_dlp {
        None
    } else {
        request
            .selected_container
            .as_deref()
            .map(str::trim)
            .filter(|value| !value.is_empty())
    };

    if request.media_mode == "video" {
        if let Some(resolution) = request
            .selected_resolution
            .as_deref()
            .map(str::trim)
            .filter(|value| !value.is_empty())
        {
            if is_bilibili_yt_dlp {
                return build_bilibili_video_selector(resolution, &codec_filter);
            }
            return build_video_selector(resolution, &codec_filter, container);
        }
        return build_video_selector("", &codec_filter, container);
    }

    if let Some(resolution) = request
        .selected_resolution
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
    {
        if is_bilibili_yt_dlp {
            return build_bilibili_av_selector(
                resolution,
                &codec_filter,
                &audio_codec_filter,
                &audio_quality_filter,
                &audio_language_filter,
            );
        }
        return build_av_selector(
            resolution,
            &codec_filter,
            &audio_codec_filter,
            &audio_quality_filter,
            &audio_language_filter,
            container,
        );
    }

    build_av_selector(
        "",
        &codec_filter,
        &audio_codec_filter,
        &audio_quality_filter,
        &audio_language_filter,
        container,
    )
}

pub(super) fn resolution_height_variants(resolution: &str) -> Vec<String> {
    let trimmed = resolution.trim();
    let normalized = trimmed
        .strip_suffix('p')
        .or_else(|| trimmed.strip_suffix('P'))
        .unwrap_or(trimmed)
        .trim();
    if normalized.is_empty() {
        return Vec::new();
    }

    let mut variants = vec![normalized.to_string()];
    if let Ok(height) = normalized.parse::<u32>() {
        const COMMON_HEIGHTS: [u32; 8] = [240, 360, 480, 540, 720, 1080, 1440, 2160];
        if let Some(common) = COMMON_HEIGHTS
            .into_iter()
            .find(|candidate| (*candidate as i32 - height as i32).abs() <= 2)
        {
            if common.to_string() != normalized {
                variants.push(common.to_string());
            }
        }
    }
    variants
}

pub(super) fn build_bilibili_video_selector(resolution: &str, codec_filter: &str) -> String {
    let variants = resolution_height_variants(resolution);
    if variants.is_empty() {
        return format!("bestvideo{codec_filter}/best");
    }

    let mut selectors = variants
        .iter()
        .map(|height| format!("bestvideo[height={height}]{codec_filter}"))
        .collect::<Vec<_>>();
    if let Some(max_height) = variants.last() {
        selectors.push(format!("bestvideo[height<={max_height}]{codec_filter}"));
        selectors.push(format!("bestvideo[height<={max_height}]"));
        selectors.push(format!("best[height<={max_height}]"));
    }
    selectors.push("best".to_string());
    selectors.join("/")
}

pub(super) fn build_bilibili_av_selector(
    resolution: &str,
    codec_filter: &str,
    audio_codec_filter: &str,
    audio_quality_filter: &str,
    audio_language_filter: &str,
) -> String {
    let variants = resolution_height_variants(resolution);
    if variants.is_empty() {
        return format!(
            "bestvideo{codec_filter}+bestaudio{audio_language_filter}{audio_codec_filter}{audio_quality_filter}/best"
        );
    }

    let mut selectors = Vec::new();
    for height in &variants {
        selectors.push(format!(
            "bestvideo[height={height}]{codec_filter}+bestaudio{audio_language_filter}{audio_codec_filter}{audio_quality_filter}"
        ));
        selectors.push(format!("bestvideo[height={height}]+bestaudio"));
    }
    if let Some(max_height) = variants.last() {
        selectors.push(format!(
            "bestvideo[height<={max_height}]{codec_filter}+bestaudio{audio_language_filter}{audio_codec_filter}{audio_quality_filter}"
        ));
        selectors.push(format!("bestvideo[height<={max_height}]+bestaudio"));
        selectors.push(format!("best[height<={max_height}]"));
    }
    selectors.push("best".to_string());
    selectors.join("/")
}

/// 验证 `sanitize_audio_track_language` 的行为是否符合预期。
pub(super) fn sanitize_audio_track_language(language: &str) -> Option<String> {
    let trimmed = language.trim();
    if trimmed.is_empty() {
        return None;
    }

    let sanitized = trimmed
        .chars()
        .filter(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '-' | '_'))
        .collect::<String>();
    (!sanitized.is_empty()).then_some(sanitized)
}

/// 构建纯视频格式选择器部分的 yt-dlp 格式表达式。
///
/// - `resolution`: 目标分辨率字符串，如 `"1080"`；为空则不限定分辨率。
/// - `codec_filter`: 视频编码过滤表达式，如 `[vcodec~='(?i)avc1|h264']`；为空则不过滤。
/// - `container`: 可选的容器格式，如 `"mp4"`、`"webm"`、`"mov"`；为 `None` 则不限定。
///
/// 根据容器和分辨率组合生成优先级递减的格式回退链：
/// - 指定 `mp4`/`mov` 时：优先 `bestvideo[ext=mp4]` 格式链。
/// - 指定 `webm` 时：优先 `bestvideo[ext=webm]` 格式链。
/// - 不指定容器时：使用通用的 `bestvideo` 格式链。
///
/// 每条链都包含编码过滤和分辨率过滤，并设置多级回退以确保至少能下载到视频。
pub(in crate::app) fn build_video_selector(
    resolution: &str,
    codec_filter: &str,
    container: Option<&str>,
) -> String {
    let variants = resolution_height_variants(resolution);
    let fallback_height = variants.last().cloned();
    match container {
        Some("mp4") | Some("mov") if resolution.is_empty() => {
            format!("bestvideo[ext=mp4]{codec_filter}/bestvideo[ext=mp4]/best[ext=mp4]")
        }
        Some("mp4") | Some("mov") => {
            let mut selectors = variants
                .iter()
                .map(|height| format!("bestvideo[ext=mp4][height={height}]{codec_filter}"))
                .collect::<Vec<_>>();
            if let Some(max_height) = fallback_height.as_deref() {
                selectors.push(format!(
                    "bestvideo[ext=mp4][height<={max_height}]{codec_filter}"
                ));
                selectors.push(format!("bestvideo[ext=mp4][height<={max_height}]"));
                selectors.push(format!("best[ext=mp4][height<={max_height}]"));
                selectors.push(format!("bestvideo[height<={max_height}]{codec_filter}"));
                selectors.push(format!("bestvideo[height<={max_height}]"));
                selectors.push(format!("best[height<={max_height}]"));
            }
            selectors.push("best[ext=mp4]".to_string());
            selectors.push("best".to_string());
            selectors.join("/")
        }
        Some("webm") if resolution.is_empty() => {
            format!("bestvideo[ext=webm]{codec_filter}/bestvideo[ext=webm]/best[ext=webm]")
        }
        Some("webm") => {
            let mut selectors = variants
                .iter()
                .map(|height| format!("bestvideo[ext=webm][height={height}]{codec_filter}"))
                .collect::<Vec<_>>();
            if let Some(max_height) = fallback_height.as_deref() {
                selectors.push(format!(
                    "bestvideo[ext=webm][height<={max_height}]{codec_filter}"
                ));
                selectors.push(format!("bestvideo[ext=webm][height<={max_height}]"));
                selectors.push(format!("best[ext=webm][height<={max_height}]"));
                selectors.push(format!("bestvideo[height<={max_height}]{codec_filter}"));
                selectors.push(format!("bestvideo[height<={max_height}]"));
                selectors.push(format!("best[height<={max_height}]"));
            }
            selectors.push("best[ext=webm]".to_string());
            selectors.push("best".to_string());
            selectors.join("/")
        }
        _ if resolution.is_empty() => format!("bestvideo{codec_filter}/best"),
        _ => {
            let mut selectors = variants
                .iter()
                .map(|height| format!("bestvideo[height={height}]{codec_filter}"))
                .collect::<Vec<_>>();
            if let Some(max_height) = fallback_height.as_deref() {
                selectors.push(format!("bestvideo[height<={max_height}]{codec_filter}"));
                selectors.push(format!("bestvideo[height<={max_height}]"));
                selectors.push(format!("best[height<={max_height}]"));
            }
            selectors.push("best".to_string());
            selectors.join("/")
        }
    }
}

/// 构建音视频合并格式选择器的 yt-dlp 格式表达式。
///
/// - `resolution`: 目标分辨率字符串，如 `"1080"`；为空则不限定分辨率。
/// - `codec_filter`: 视频编码过滤表达式。
/// - `audio_codec_filter`: 音频编码过滤表达式。
/// - `audio_quality_filter`: 音质过滤表达式。
/// - `container`: 可选的容器格式，如 `"mp4"`、`"webm"`、`"mov"`。
///
/// 生成格式选择器的优先级递减回退链，以 `mp4` 容器为例：
/// 1. `bestvideo[ext=mp4]+bestaudio[ext=m4a]`（编码和音质均匹配）
/// 2. `bestvideo[ext=mp4]+bestaudio[ext=m4a]`（编码匹配，不限音质）
/// 3. `bestvideo[ext=mp4]+bestaudio[ext=m4a]`（不限编码）
/// 4. `bestvideo[ext=mp4]+bestaudio`（不限音频格式）
/// 5. 最终回退到 `best`
///
/// `webm` 容器和未指定容器时类似，但使用对应的扩展名。
/// 所有表达式都包含分辨率和编码过滤条件。
pub(in crate::app) fn build_av_selector(
    resolution: &str,
    codec_filter: &str,
    audio_codec_filter: &str,
    audio_quality_filter: &str,
    audio_language_filter: &str,
    container: Option<&str>,
) -> String {
    let variants = resolution_height_variants(resolution);
    let height_eq = variants
        .first()
        .map(|height| format!("[height={height}]"))
        .unwrap_or_default();
    let fallback_height = variants.last().cloned();
    match container {
        Some("mp4") | Some("mov") if resolution.is_empty() => format!(
            "bestvideo[ext=mp4]{codec_filter}+bestaudio[ext=m4a]{audio_language_filter}{audio_codec_filter}{audio_quality_filter}/bestvideo[ext=mp4]{codec_filter}+bestaudio[ext=m4a]/bestvideo[ext=mp4]+bestaudio[ext=m4a]/bestvideo[ext=mp4]{codec_filter}+bestaudio{audio_language_filter}{audio_codec_filter}{audio_quality_filter}/bestvideo[ext=mp4]{codec_filter}+bestaudio/bestvideo[ext=mp4]+bestaudio/best[ext=mp4]/bestvideo{codec_filter}+bestaudio{audio_language_filter}{audio_codec_filter}{audio_quality_filter}/best"
        ),
        Some("mp4") | Some("mov") => {
            let mut selectors = Vec::new();
            for height in &variants {
                selectors.push(format!(
                    "bestvideo[ext=mp4][height={height}]{codec_filter}+bestaudio[ext=m4a]{audio_language_filter}{audio_codec_filter}{audio_quality_filter}"
                ));
                if !audio_language_filter.is_empty() {
                    selectors.push(format!(
                        "bestvideo[ext=mp4][height={height}]{codec_filter}+bestaudio[ext=m4a]{audio_language_filter}"
                    ));
                    selectors.push(format!(
                        "bestvideo[ext=mp4][height={height}]+bestaudio[ext=m4a]{audio_language_filter}"
                    ));
                    selectors.push(format!(
                        "bestvideo[ext=mp4][height={height}]{codec_filter}+bestaudio{audio_language_filter}{audio_codec_filter}{audio_quality_filter}"
                    ));
                    selectors.push(format!(
                        "bestvideo[ext=mp4][height={height}]+bestaudio{audio_language_filter}"
                    ));
                }
                selectors.push(format!(
                    "bestvideo[ext=mp4][height={height}]{codec_filter}+bestaudio[ext=m4a]"
                ));
                selectors.push(format!(
                    "bestvideo[ext=mp4][height={height}]+bestaudio[ext=m4a]"
                ));
                selectors.push(format!(
                    "bestvideo[ext=mp4][height={height}]{codec_filter}+bestaudio{audio_language_filter}{audio_codec_filter}{audio_quality_filter}"
                ));
                selectors.push(format!("bestvideo[ext=mp4][height={height}]+bestaudio"));
            }
            if let Some(max_height) = fallback_height.as_deref() {
                selectors.push(format!(
                    "bestvideo[ext=mp4][height<={max_height}]{codec_filter}+bestaudio[ext=m4a]{audio_language_filter}{audio_codec_filter}{audio_quality_filter}"
                ));
                if !audio_language_filter.is_empty() {
                    selectors.push(format!(
                        "bestvideo[ext=mp4][height<={max_height}]+bestaudio{audio_language_filter}"
                    ));
                }
                selectors.push(format!(
                    "bestvideo[ext=mp4][height<={max_height}]+bestaudio"
                ));
                selectors.push(format!("best[ext=mp4][height<={max_height}]"));
            }
            selectors.push(format!(
                "bestvideo{height_eq}{codec_filter}+bestaudio{audio_language_filter}{audio_codec_filter}{audio_quality_filter}"
            ));
            if let Some(max_height) = fallback_height.as_deref() {
                selectors.push(format!(
                    "bestvideo[height<={max_height}]{codec_filter}+bestaudio{audio_language_filter}{audio_codec_filter}{audio_quality_filter}"
                ));
                selectors.push(format!("bestvideo[height<={max_height}]+bestaudio"));
                selectors.push(format!("best[height<={max_height}]"));
            }
            selectors.push("best".to_string());
            selectors.join("/")
        }
        Some("webm") if resolution.is_empty() => format!(
            "bestvideo[ext=webm]{codec_filter}+bestaudio[ext=webm]{audio_language_filter}{audio_codec_filter}{audio_quality_filter}/bestvideo[ext=webm]{codec_filter}+bestaudio[ext=webm]/bestvideo[ext=webm]+bestaudio[ext=webm]/bestvideo[ext=webm]{codec_filter}+bestaudio{audio_language_filter}{audio_codec_filter}{audio_quality_filter}/bestvideo[ext=webm]{codec_filter}+bestaudio/bestvideo[ext=webm]+bestaudio/best[ext=webm]/bestvideo{codec_filter}+bestaudio{audio_language_filter}{audio_codec_filter}{audio_quality_filter}/best"
        ),
        Some("webm") => {
            let mut selectors = Vec::new();
            for height in &variants {
                selectors.push(format!(
                    "bestvideo[ext=webm][height={height}]{codec_filter}+bestaudio[ext=webm]{audio_language_filter}{audio_codec_filter}{audio_quality_filter}"
                ));
                if !audio_language_filter.is_empty() {
                    selectors.push(format!(
                        "bestvideo[ext=webm][height={height}]{codec_filter}+bestaudio[ext=webm]{audio_language_filter}"
                    ));
                    selectors.push(format!(
                        "bestvideo[ext=webm][height={height}]+bestaudio[ext=webm]{audio_language_filter}"
                    ));
                    selectors.push(format!(
                        "bestvideo[ext=webm][height={height}]{codec_filter}+bestaudio{audio_language_filter}{audio_codec_filter}{audio_quality_filter}"
                    ));
                    selectors.push(format!(
                        "bestvideo[ext=webm][height={height}]+bestaudio{audio_language_filter}"
                    ));
                }
                selectors.push(format!(
                    "bestvideo[ext=webm][height={height}]{codec_filter}+bestaudio[ext=webm]"
                ));
                selectors.push(format!(
                    "bestvideo[ext=webm][height={height}]+bestaudio[ext=webm]"
                ));
                selectors.push(format!(
                    "bestvideo[ext=webm][height={height}]{codec_filter}+bestaudio{audio_language_filter}{audio_codec_filter}{audio_quality_filter}"
                ));
                selectors.push(format!("bestvideo[ext=webm][height={height}]+bestaudio"));
            }
            if let Some(max_height) = fallback_height.as_deref() {
                selectors.push(format!(
                    "bestvideo[ext=webm][height<={max_height}]{codec_filter}+bestaudio[ext=webm]{audio_language_filter}{audio_codec_filter}{audio_quality_filter}"
                ));
                if !audio_language_filter.is_empty() {
                    selectors.push(format!(
                        "bestvideo[ext=webm][height<={max_height}]+bestaudio{audio_language_filter}"
                    ));
                }
                selectors.push(format!(
                    "bestvideo[ext=webm][height<={max_height}]+bestaudio"
                ));
                selectors.push(format!("best[ext=webm][height<={max_height}]"));
            }
            selectors.push(format!(
                "bestvideo{height_eq}{codec_filter}+bestaudio{audio_language_filter}{audio_codec_filter}{audio_quality_filter}"
            ));
            if let Some(max_height) = fallback_height.as_deref() {
                selectors.push(format!(
                    "bestvideo[height<={max_height}]{codec_filter}+bestaudio{audio_language_filter}{audio_codec_filter}{audio_quality_filter}"
                ));
                selectors.push(format!("bestvideo[height<={max_height}]+bestaudio"));
                selectors.push(format!("best[height<={max_height}]"));
            }
            selectors.push("best".to_string());
            selectors.join("/")
        }
        _ if resolution.is_empty() => format!("bestvideo{codec_filter}+bestaudio{audio_language_filter}{audio_codec_filter}{audio_quality_filter}/best"),
        _ => {
            let mut selectors = Vec::new();
            for height in &variants {
                selectors.push(format!(
                    "bestvideo[height={height}]{codec_filter}+bestaudio{audio_language_filter}{audio_codec_filter}{audio_quality_filter}"
                ));
                if !audio_language_filter.is_empty() {
                    selectors.push(format!(
                        "bestvideo[height={height}]+bestaudio{audio_language_filter}"
                    ));
                }
                selectors.push(format!("bestvideo[height={height}]+bestaudio"));
            }
            if let Some(max_height) = fallback_height.as_deref() {
                selectors.push(format!(
                    "bestvideo[height<={max_height}]{codec_filter}+bestaudio{audio_language_filter}{audio_codec_filter}{audio_quality_filter}"
                ));
                selectors.push(format!("bestvideo[height<={max_height}]+bestaudio"));
                selectors.push(format!("best[height<={max_height}]"));
            }
            selectors.push("best".to_string());
            selectors.join("/")
        }
    }
}

/// 将视频编码偏好映射为 yt-dlp 正则匹配表达式。
///
/// - `codec`: 视频编码名称字符串。
///
/// 映射关系：
/// - `"H.264"` -> `"avc1|h264"`
/// - `"H.265 / HEVC"` -> `"hev1|hvc1|hevc"`
/// - `"AV1"` -> `"av01|av1"`
/// - `"VP9"` -> `"vp09|vp9"`
///
/// 对于未识别的编码名称返回 `None`。
pub(in crate::app) fn codec_matcher(codec: &str) -> Option<&'static str> {
    match codec {
        "H.264" => Some("avc1|h264"),
        "H.265 / HEVC" => Some("hev1|hvc1|hevc"),
        "AV1" => Some("av01|av1"),
        "VP9" => Some("vp09|vp9"),
        _ => None,
    }
}

/// 验证 URL 是否为支持的 B 站或 YouTube 链接。
///
/// - `url`: 待验证的 URL 字符串。
///
/// 首先去除首尾空白，如果为空则返回错误 `"请输入视频链接"`。
/// 支持的平台域名包括：
/// - B 站：`bilibili.com`、`b23.tv`
/// - YouTube：`youtube.com`、`youtu.be`、`m.youtube.com`、`music.youtube.com`
///
/// 如果 URL 包含以上任一域名则返回 `Ok(())`，否则返回错误 `"当前仅支持 B 站或 YouTube 链接"`。
pub(in crate::app) fn validate_url(url: &str) -> Result<(), String> {
    let normalized = url.trim();
    if normalized.is_empty() {
        return Err("请输入视频链接".to_string());
    }

    let candidate = if normalized.contains("://") {
        normalized.to_string()
    } else {
        format!("https://{normalized}")
    };
    let parsed = reqwest::Url::parse(&candidate)
        .map_err(|_| "请输入有效的视频链接".to_string())?;
    let host = parsed
        .host_str()
        .map(|h| h.to_ascii_lowercase())
        .unwrap_or_default();
    let is_supported = matches!(
        host.as_str(),
        "bilibili.com"
            | "www.bilibili.com"
            | "m.bilibili.com"
            | "space.bilibili.com"
            | "b23.tv"
            | "youtube.com"
            | "www.youtube.com"
            | "m.youtube.com"
            | "music.youtube.com"
            | "youtu.be"
    ) || host.ends_with(".bilibili.com")
        || host.ends_with(".youtube.com");

    if is_supported {
        Ok(())
    } else {
        Err("当前仅支持 B 站或 YouTube 链接".to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sanitize_command_for_log_masks_proxy_passwords_without_corrupting_youtube_handle_urls() {
        assert_eq!(
            sanitize_command_for_log("yt-dlp --proxy http://alice:s3cr3t@127.0.0.1:7890 https://example.com"),
            "yt-dlp --proxy http://alice:***@127.0.0.1:7890 https://example.com"
        );
        assert_eq!(
            sanitize_command_for_log("yt-dlp --proxy socks5h://user:pw@127.0.0.1:1080 https://youtu.be/abc"),
            "yt-dlp --proxy socks5h://user:***@127.0.0.1:1080 https://youtu.be/abc"
        );
        // Regression test: proxy with port + YouTube @handle URL must NOT be mangled!
        let cmd = "yt-dlp --proxy http://127.0.0.1:7890 https://www.youtube.com/@OpenAI";
        assert_eq!(sanitize_command_for_log(cmd), cmd);
    }

    #[test]
    fn normalize_hardware_accel_and_render_command_for_debug() {
        assert_eq!(normalize_hardware_accel(Some("cuda")), Some("cuda"));
        assert_eq!(normalize_hardware_accel(Some(" d3d11va ")), Some("d3d11va"));
        assert_eq!(normalize_hardware_accel(Some("disabled")), None);
        assert_eq!(normalize_hardware_accel(None), None);

        let mut cmd = Command::new("yt-dlp");
        cmd.args(["-o", "My Video \"1\".mp4"]);
        assert_eq!(
            render_command_for_debug(&cmd),
            "yt-dlp -o \"My Video \\\"1\\\".mp4\""
        );
    }

    #[test]
    fn build_format_selector_covers_audio_video_and_av_modes() {
        // Audio mode with codec, container, and quality
        let audio_req = DownloadRequest {
            url: "https://www.youtube.com/watch?v=dQw4w9WgXcQ".to_string(),
            media_mode: "audio".to_string(),
            selected_container: Some("m4a".to_string()),
            audio_codec: Some("AAC".to_string()),
            audio_quality: Some("192K".to_string()),
            ..Default::default()
        };
        let audio_sel = build_format_selector(&audio_req);
        assert!(audio_sel.contains("[ext=m4a]"));
        assert!(audio_sel.contains("[acodec~='(?i)mp4a|aac']"));
        assert!(audio_sel.contains("[abr<=192]"));

        // Audio mode with selected audio track language
        let lang_audio_req = DownloadRequest {
            url: "https://www.youtube.com/watch?v=dQw4w9WgXcQ".to_string(),
            media_mode: "audio".to_string(),
            selected_audio_track: Some(crate::app::models::AudioTrack {
                id: "en".to_string(),
                name: "English".to_string(),
                language: "en-US".to_string(),
                format_id: "140".to_string(),
            }),
            ..Default::default()
        };
        let lang_sel = build_format_selector(&lang_audio_req);
        assert!(lang_sel.contains("[language^='en-US']"));

        // Video-only mode with resolution, codec, and container
        let video_req = DownloadRequest {
            url: "https://www.youtube.com/watch?v=dQw4w9WgXcQ".to_string(),
            media_mode: "video".to_string(),
            selected_resolution: Some("1080p".to_string()),
            selected_container: Some("mp4".to_string()),
            codec: Some("H.264".to_string()),
            ..Default::default()
        };
        let video_sel = build_format_selector(&video_req);
        assert!(video_sel.contains("height<=1080") || video_sel.contains("1080"));
        assert!(video_sel.contains("avc1"));

        // Bilibili yt-dlp mode relaxes container restriction
        let bili_yt_dlp_req = DownloadRequest {
            url: "https://www.bilibili.com/video/BV1xx411c7mD".to_string(),
            media_mode: "video".to_string(),
            bili_parse_mode: Some("yt-dlp".to_string()),
            selected_resolution: Some("1080p".to_string()),
            selected_container: Some("mp4".to_string()),
            ..Default::default()
        };
        let bili_sel = build_format_selector(&bili_yt_dlp_req);
        assert!(!bili_sel.contains("[ext=mp4]"));
    }

    #[test]
    fn append_compat_and_hwaccel_args_respect_url_and_mode() {
        let mut bili_cmd = Command::new("yt-dlp");
        append_bilibili_yt_dlp_compat_args(&mut bili_cmd, "https://www.bilibili.com/video/BV1xx");
        let bili_args: Vec<_> = bili_cmd.get_args().map(|a| a.to_string_lossy().to_string()).collect();
        assert!(bili_args.contains(&"--user-agent".to_string()));
        assert!(bili_args.contains(&"--referer".to_string()));
        assert!(bili_args.contains(&"https://www.bilibili.com/video/BV1xx".to_string()));

        let mut yt_cmd = Command::new("yt-dlp");
        append_bilibili_yt_dlp_compat_args(&mut yt_cmd, "https://www.youtube.com/watch?v=abc");
        assert_eq!(yt_cmd.get_args().count(), 0);

        let mut hw_cmd = Command::new("yt-dlp");
        let av_req = DownloadRequest {
            media_mode: "av".to_string(),
            hardware_accel: Some("cuda".to_string()),
            ..Default::default()
        };
        append_ffmpeg_hardware_accel_args(&mut hw_cmd, &av_req);
        let hw_args: Vec<_> = hw_cmd.get_args().map(|a| a.to_string_lossy().to_string()).collect();
        assert_eq!(hw_args, vec!["--postprocessor-args", "ffmpeg_i1:-hwaccel cuda"]);

        let mut audio_hw_cmd = Command::new("yt-dlp");
        let audio_req = DownloadRequest {
            media_mode: "audio".to_string(),
            hardware_accel: Some("cuda".to_string()),
            ..Default::default()
        };
        append_ffmpeg_hardware_accel_args(&mut audio_hw_cmd, &audio_req);
        assert_eq!(audio_hw_cmd.get_args().count(), 0);

        assert_eq!(
            normalize_hardware_accel(Some("videotoolbox")),
            Some("videotoolbox")
        );
        let mut mac_hw_cmd = Command::new("yt-dlp");
        let mac_req = DownloadRequest {
            media_mode: "av".to_string(),
            hardware_accel: Some("videotoolbox".to_string()),
            ..Default::default()
        };
        append_ffmpeg_hardware_accel_args(&mut mac_hw_cmd, &mac_req);
        let mac_hw_args: Vec<_> = mac_hw_cmd
            .get_args()
            .map(|a| a.to_string_lossy().to_string())
            .collect();
        assert_eq!(
            mac_hw_args,
            vec!["--postprocessor-args", "ffmpeg_i1:-hwaccel videotoolbox"]
        );
    }

    #[test]
    fn resolution_height_variants_and_validate_url_regressions() {
        assert_eq!(resolution_height_variants("1080p"), vec!["1080"]);
        assert!(validate_url("https://www.youtube.com/watch?v=dQw4w9WgXcQ").is_ok());
        assert!(validate_url("https://evil.com/?q=youtube.com").is_err());
    }
}
