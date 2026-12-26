use std::env;
use std::path::{Path, PathBuf};

use super::{dedupe_paths, executable_name, platform_tools_subpath};

/// 将音频质量偏好映射为 yt-dlp 格式过滤表达式。
///
/// - `quality`: 音频质量字符串，如 `"320"`（kbps）或 `"48kHz"`。
///
/// 解析规则：
/// - 如果字符串包含 `"khz"`（不区分大小写），则提取数字并生成采样率过滤
///   `[asr<=<值*1000>]`，如 `"48kHz"` -> `[asr<=48000]`。
/// - 否则提取数字并生成比特率过滤 `[abr<=<值>]`，如 `"320"` -> `[abr<=320]`。
/// - 如果字符串为空白或无法提取有效数字则返回 `None`。
pub(in crate::app) fn audio_quality_matcher(quality: &str) -> Option<String> {
    let normalized = quality.trim();
    if normalized.is_empty() {
        return None;
    }

    if normalized.to_ascii_lowercase().contains("khz") {
        let mut seen_dot = false;
        let numeric = normalized
            .chars()
            .filter(|ch| {
                if ch.is_ascii_digit() {
                    true
                } else if *ch == '.' && !seen_dot {
                    seen_dot = true;
                    true
                } else {
                    false
                }
            })
            .collect::<String>();
        let value = numeric.parse::<f64>().ok()?;
        if !value.is_finite() || value <= 0.0 {
            return None;
        }
        let hz = (value * 1000.0).round() as u64;
        return Some(format!("[asr<={hz}]"));
    }

    let value = normalized
        .chars()
        .filter(|ch| ch.is_ascii_digit())
        .collect::<String>()
        .parse::<u64>()
        .ok()?;
    Some(format!("[abr<={value}]"))
}

/// 解析 `ffmpeg -hwaccels` 命令的输出，提取可用的硬件加速类型。
///
/// - `output`: `ffmpeg -hwaccels` 的标准输出字符串。
///
/// 逐行解析输出，仅保留以下支持的硬件加速类型：
/// - `cuda`（NVIDIA CUDA）
/// - `qsv`（Intel Quick Sync Video）
/// - `d3d11va`（Direct3D 11，Windows 平台）
/// - `dxva2`（DirectX Video Acceleration 2，Windows 平台）
///
/// 自动去除重复项。如果找到至少一个有效类型，
/// 则在列表首位插入 `"auto"` 选项表示自动选择。
/// 返回去重后的硬件加速类型字符串向量。
pub(in crate::app) fn parse_hardware_accels_output(output: &str) -> Vec<String> {
    let mut values = Vec::new();

    for line in output.lines() {
        let value = line.trim().to_ascii_lowercase();
        if matches!(
            value.as_str(),
            "cuda" | "qsv" | "d3d11va" | "dxva2" | "videotoolbox"
        ) && !values.contains(&value)
        {
            values.push(value);
        }
    }

    if !values.is_empty() && !values.iter().any(|value| value == "auto") {
        values.insert(0, "auto".to_string());
    }

    values
}

/// 枚举指定频道的 yt-dlp 可执行文件候选路径列表。
///
/// - `channel`: 频道名称，`"nightly"` 对应 `nightly` 子目录，其他值对应 `stable` 子目录。
///
/// 搜索路径基于以下位置（优先级从高到低）：
/// 1. 当前工作目录及其父目录下的 `tools/yt-dlp/<channel>/yt-dlp.exe` 等子路径，
///    如果当前目录名为 `src-tauri` 则优先搜索父目录。
/// 2. 当前可执行文件所在目录及其父目录下的类似子路径。
/// 3. 相对路径 `tools/yt-dlp-<channel>.exe` 或 `tools/yt-dlp.exe`（兜底）。
///
/// 每个基础路径下会搜索以下子路径组合：
/// - `tools/yt-dlp/<channel>/yt-dlp.exe`
/// - `_up_/tools/yt-dlp/<channel>/yt-dlp.exe`
/// - `resources/tools/yt-dlp/<channel>/yt-dlp.exe`
/// - `resources/_up_/tools/yt-dlp/<channel>/yt-dlp.exe`
///
/// 最终通过 `dedupe_paths` 去重后返回候选路径列表。
pub(in crate::app) fn yt_dlp_candidates_for_channel(channel: &str) -> Vec<PathBuf> {
    let channel_dir = match channel {
        "nightly" => "nightly",
        _ => "stable",
    };
    let yt_dlp_bin = executable_name("yt-dlp");
    let platform_sub = platform_tools_subpath();
    let mut candidates = Vec::new();
    #[cfg(target_os = "macos")]
    if let Ok(root) = super::yb_root_dir() {
        candidates.push(
            root.join("tools")
                .join("yt-dlp")
                .join(channel_dir)
                .join(&yt_dlp_bin),
        );
    }
    let mut push_channel_candidates = |base: &Path| {
        #[cfg(target_os = "macos")]
        candidates.push(
            base.join("tools")
                .join("mac")
                .join("yt-dlp")
                .join(channel_dir)
                .join(&yt_dlp_bin),
        );
        if !platform_sub.as_os_str().is_empty() {
            candidates.push(
                base.join("tools")
                    .join(&platform_sub)
                    .join("yt-dlp")
                    .join(channel_dir)
                    .join(&yt_dlp_bin),
            );
        }
        candidates.push(
            base.join("tools")
                .join("yt-dlp")
                .join(channel_dir)
                .join(&yt_dlp_bin),
        );
        candidates.push(
            base.join("_up_")
                .join("tools")
                .join("yt-dlp")
                .join(channel_dir)
                .join(&yt_dlp_bin),
        );
        candidates.push(
            base.join("resources")
                .join("tools")
                .join("yt-dlp")
                .join(channel_dir)
                .join(&yt_dlp_bin),
        );
        candidates.push(
            base.join("resources")
                .join("_up_")
                .join("tools")
                .join("yt-dlp")
                .join(channel_dir)
                .join(&yt_dlp_bin),
        );
    };

    if let Ok(current_dir) = env::current_dir() {
        let prefer_parent = current_dir
            .file_name()
            .and_then(|value| value.to_str())
            .map(|value| value.eq_ignore_ascii_case("src-tauri"))
            .unwrap_or(false);

        if let Some(parent) = current_dir.parent() {
            if prefer_parent {
                push_channel_candidates(parent);
                push_channel_candidates(&current_dir);
            } else {
                push_channel_candidates(&current_dir);
                push_channel_candidates(parent);
            }
        } else {
            push_channel_candidates(&current_dir);
        }
    }

    if let Ok(current_exe) = env::current_exe() {
        if let Some(exe_dir) = current_exe.parent() {
            push_channel_candidates(exe_dir);

            if let Some(parent) = exe_dir.parent() {
                push_channel_candidates(parent);
                // macOS .app bundle: Contents/MacOS/ -> Contents/Resources/
                #[cfg(target_os = "macos")]
                push_channel_candidates(&parent.join("Resources"));
            }
        }
    }

    if channel == "nightly" {
        candidates.push(PathBuf::from("tools").join(executable_name("yt-dlp-nightly")));
    } else {
        candidates.push(PathBuf::from("tools").join(executable_name("yt-dlp-stable")));
        candidates.push(PathBuf::from("tools").join(&yt_dlp_bin));
    }

    #[cfg(target_os = "macos")]
    {
        candidates.push(PathBuf::from("/opt/homebrew/bin/yt-dlp"));
        candidates.push(PathBuf::from("/usr/local/bin/yt-dlp"));
    }

    dedupe_paths(candidates)
}

/// 枚举本地 FFmpeg 可执行文件的候选路径列表。
///
/// 搜索路径基于以下位置（优先级从高到低）：
/// 1. 当前工作目录及其父目录下的 `tools/ffmpeg.exe` 等子路径，
///    如果当前目录名为 `src-tauri` 则优先搜索父目录。
/// 2. 当前可执行文件所在目录及其父目录下的类似子路径。
///
/// 每个基础路径下会搜索以下子路径组合：
/// - `tools/ffmpeg.exe`
/// - `_up_/tools/ffmpeg.exe`
/// - `tools/ffmpeg/bin/ffmpeg.exe`
/// - `tools/ffmpeg/ffmpeg.exe`
/// - `resources/tools/ffmpeg.exe`
/// - `resources/_up_/tools/ffmpeg.exe`
/// - `resources/tools/ffmpeg/bin/ffmpeg.exe`
/// - `resources/tools/ffmpeg/ffmpeg.exe`
///
/// 最终通过 `dedupe_paths` 去重后返回候选路径列表。
pub(in crate::app) fn ffmpeg_candidates() -> Vec<PathBuf> {
    let ffmpeg_bin = executable_name("ffmpeg");
    let platform_sub = platform_tools_subpath();
    let mut candidates = Vec::new();
    #[cfg(target_os = "macos")]
    if let Ok(root) = super::yb_root_dir() {
        candidates.push(root.join("tools").join(&ffmpeg_bin));
        candidates.push(root.join("tools").join("ffmpeg").join("bin").join(&ffmpeg_bin));
        candidates.push(root.join("tools").join("ffmpeg").join(&ffmpeg_bin));
    }
    let mut push_ffmpeg_candidates = |base: &Path| {
        if !platform_sub.as_os_str().is_empty() {
            candidates.push(base.join("tools").join(&platform_sub).join(&ffmpeg_bin));
        }
        candidates.push(base.join("tools").join(&ffmpeg_bin));
        candidates.push(base.join("_up_").join("tools").join(&ffmpeg_bin));
        candidates.push(
            base.join("tools")
                .join("ffmpeg")
                .join("bin")
                .join(&ffmpeg_bin),
        );
        candidates.push(base.join("tools").join("ffmpeg").join(&ffmpeg_bin));
        candidates.push(base.join("resources").join("tools").join(&ffmpeg_bin));
        candidates.push(
            base.join("resources")
                .join("_up_")
                .join("tools")
                .join(&ffmpeg_bin),
        );
        candidates.push(
            base.join("resources")
                .join("tools")
                .join("ffmpeg")
                .join("bin")
                .join(&ffmpeg_bin),
        );
        candidates.push(
            base.join("resources")
                .join("tools")
                .join("ffmpeg")
                .join(&ffmpeg_bin),
        );
    };

    if let Ok(current_dir) = env::current_dir() {
        let prefer_parent = current_dir
            .file_name()
            .and_then(|value| value.to_str())
            .map(|value| value.eq_ignore_ascii_case("src-tauri"))
            .unwrap_or(false);

        if let Some(parent) = current_dir.parent() {
            if prefer_parent {
                push_ffmpeg_candidates(parent);
                push_ffmpeg_candidates(&current_dir);
            } else {
                push_ffmpeg_candidates(&current_dir);
                push_ffmpeg_candidates(parent);
            }
        } else {
            push_ffmpeg_candidates(&current_dir);
        }
    }

    if let Ok(current_exe) = env::current_exe() {
        if let Some(exe_dir) = current_exe.parent() {
            push_ffmpeg_candidates(exe_dir);

            if let Some(parent) = exe_dir.parent() {
                push_ffmpeg_candidates(parent);
                #[cfg(target_os = "macos")]
                push_ffmpeg_candidates(&parent.join("Resources"));
            }
        }
    }

    #[cfg(target_os = "macos")]
    {
        candidates.push(PathBuf::from("/opt/homebrew/bin/ffmpeg"));
        candidates.push(PathBuf::from("/usr/local/bin/ffmpeg"));
    }

    dedupe_paths(candidates)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn audio_quality_matcher_parses_bitrate_and_khz_values() {
        assert_eq!(audio_quality_matcher("320"), Some("[abr<=320]".to_string()));
        assert_eq!(audio_quality_matcher("192K"), Some("[abr<=192]".to_string()));
        assert_eq!(audio_quality_matcher("48kHz"), Some("[asr<=48000]".to_string()));
        assert_eq!(audio_quality_matcher("44.1kHz"), Some("[asr<=44100]".to_string()));
        assert_eq!(audio_quality_matcher("96 KHZ"), Some("[asr<=96000]".to_string()));
        assert_eq!(audio_quality_matcher(""), None);
        assert_eq!(audio_quality_matcher("   "), None);
        assert_eq!(audio_quality_matcher("best"), None);
    }

    #[test]
    fn parse_hardware_accels_output_filters_dedupes_and_prepends_auto() {
        let sample = "\
Hardware acceleration methods:
cuda
dxva2
d3d11va
videotoolbox
vulkan
opencl
CUDA
qsv
";
        assert_eq!(
            parse_hardware_accels_output(sample),
            vec![
                "auto".to_string(),
                "cuda".to_string(),
                "dxva2".to_string(),
                "d3d11va".to_string(),
                "videotoolbox".to_string(),
                "qsv".to_string()
            ]
        );
        assert!(parse_hardware_accels_output("Hardware acceleration methods:\nvulkan\n").is_empty());
        assert!(parse_hardware_accels_output("").is_empty());
    }

    #[test]
    fn tool_candidates_are_non_empty_and_deduplicated() {
        let stable = yt_dlp_candidates_for_channel("stable");
        let nightly = yt_dlp_candidates_for_channel("nightly");
        let ffmpeg = ffmpeg_candidates();

        assert!(!stable.is_empty());
        assert!(!nightly.is_empty());
        assert!(!ffmpeg.is_empty());

        let expected_yt_dlp = executable_name("yt-dlp");
        let expected_ffmpeg = executable_name("ffmpeg");
        assert!(stable.iter().any(|p| p.ends_with(&expected_yt_dlp)));
        assert!(nightly.iter().any(|p| p.to_string_lossy().contains("nightly")));
        assert!(ffmpeg.iter().any(|p| p.ends_with(&expected_ffmpeg)));

        // Verify no duplicates exist
        let stable_set: std::collections::HashSet<_> = stable.iter().collect();
        assert_eq!(stable_set.len(), stable.len());
        let ffmpeg_set: std::collections::HashSet<_> = ffmpeg.iter().collect();
        assert_eq!(ffmpeg_set.len(), ffmpeg.len());
    }
}
