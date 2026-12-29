use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::Duration;

use serde::Deserialize;

use crate::app::runtime::{configure_background_command, resolve_ffmpeg_command};

const FFPROBE_TIMEOUT: Duration = Duration::from_secs(10);

/// 通过 `ffprobe` 解析得到的统一媒体元数据快照。
#[derive(Debug, Clone, Default, PartialEq)]
pub(in crate::app) struct MediaProbeInfo {
    /// 容器起始时间（秒）
    pub(in crate::app) start_time: Option<f64>,
    /// 容器总时长（秒）
    pub(in crate::app) duration: Option<f64>,
    /// 主视频流编码器名称（如 `h264`、`hevc`、`av1`、`vp9`）
    pub(in crate::app) video_codec: Option<String>,
    /// 主视频流像素格式（如 `yuv420p`、`yuv420p10le`）
    pub(in crate::app) pix_fmt: Option<String>,
    /// 色彩三元组：原色（如 `bt2020`、`bt709`）
    pub(in crate::app) color_primaries: Option<String>,
    /// 色彩三元组：传输特性（如 `smpte2084`、`arib-std-b67`、`bt709`）
    pub(in crate::app) color_transfer: Option<String>,
    /// 色彩三元组：色彩空间（如 `bt2020nc`、`bt709`）
    pub(in crate::app) color_space: Option<String>,
    /// 是否为杜比视界（DOVI），重编码会变绿/紫，需强制无损保护
    pub(in crate::app) is_dolby_vision: bool,
    /// 是否为 HDR10 / HLG 高动态范围视频，重编码时需透传色彩三元组防发灰
    pub(in crate::app) is_hdr: bool,
    /// 主音频流编码器名称（如 `aac`、`flac`、`eac3`、`opus`）
    pub(in crate::app) audio_codec: Option<String>,
    /// 是否为高规格/无损音轨（FLAC / ALAC / EAC3 / TrueHD / DTS / PCM）
    pub(in crate::app) is_high_res_audio: bool,
}

#[derive(Debug, Deserialize)]
struct FfprobeRawOutput {
    #[serde(default)]
    format: Option<FfprobeRawFormat>,
    #[serde(default)]
    streams: Vec<FfprobeRawStream>,
}

#[derive(Debug, Deserialize)]
struct FfprobeRawFormat {
    #[serde(default)]
    start_time: Option<String>,
    #[serde(default)]
    duration: Option<String>,
}

#[derive(Debug, Deserialize)]
struct FfprobeRawStream {
    #[serde(default)]
    codec_type: Option<String>,
    #[serde(default)]
    codec_name: Option<String>,
    #[serde(default)]
    codec_tag_string: Option<String>,
    #[serde(default)]
    pix_fmt: Option<String>,
    #[serde(default)]
    color_primaries: Option<String>,
    #[serde(default)]
    color_transfer: Option<String>,
    #[serde(default)]
    color_space: Option<String>,
    #[serde(default)]
    start_time: Option<String>,
    #[serde(default)]
    duration: Option<String>,
    #[serde(default)]
    side_data_list: Vec<FfprobeRawSideData>,
}

#[derive(Debug, Deserialize)]
struct FfprobeRawSideData {
    #[serde(default)]
    side_data_type: Option<String>,
}

fn parse_optional_f64(value: Option<&str>) -> Option<f64> {
    value
        .map(str::trim)
        .filter(|v| !v.is_empty() && !v.eq_ignore_ascii_case("N/A"))
        .and_then(|v| v.parse::<f64>().ok())
        .filter(|v| v.is_finite())
}

fn normalize_color_token(value: Option<&str>) -> Option<String> {
    value
        .map(str::trim)
        .filter(|v| !v.is_empty() && !v.eq_ignore_ascii_case("unknown") && !v.eq_ignore_ascii_case("reserved"))
        .map(|v| v.to_ascii_lowercase())
}

/// 根据已解析的 `ffmpeg` 路径推导同目录下的 `ffprobe` 路径，不存在时回退到 PATH 中的 `ffprobe`。
pub(in crate::app) fn resolve_ffprobe_command() -> PathBuf {
    let ffmpeg_path = resolve_ffmpeg_command();
    let ffprobe_name = if cfg!(target_os = "windows") {
        "ffprobe.exe"
    } else {
        "ffprobe"
    };
    if let Some(parent) = ffmpeg_path.parent().filter(|p| !p.as_os_str().is_empty()) {
        let sibling = parent.join(ffprobe_name);
        if sibling.is_file() {
            return sibling;
        }
    }
    PathBuf::from(ffprobe_name)
}

/// 解析 `ffprobe -v quiet -print_format json -show_format -show_streams` 输出的 JSON。
pub(in crate::app) fn parse_ffprobe_json(json_text: &str) -> Option<MediaProbeInfo> {
    let parsed: FfprobeRawOutput = serde_json::from_str(json_text).ok()?;
    let mut info = MediaProbeInfo::default();

    if let Some(fmt) = parsed.format.as_ref() {
        info.start_time = parse_optional_f64(fmt.start_time.as_deref());
        info.duration = parse_optional_f64(fmt.duration.as_deref());
    }

    for stream in &parsed.streams {
        let codec_type = stream
            .codec_type
            .as_deref()
            .map(str::trim)
            .map(str::to_ascii_lowercase);
        match codec_type.as_deref() {
            Some("video") if info.video_codec.is_none() => {
                info.video_codec = stream
                    .codec_name
                    .as_deref()
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .map(str::to_ascii_lowercase);
                info.pix_fmt = stream
                    .pix_fmt
                    .as_deref()
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .map(str::to_ascii_lowercase);
                info.color_primaries = normalize_color_token(stream.color_primaries.as_deref());
                info.color_transfer = normalize_color_token(stream.color_transfer.as_deref());
                info.color_space = normalize_color_token(stream.color_space.as_deref());

                if info.start_time.is_none() {
                    info.start_time = parse_optional_f64(stream.start_time.as_deref());
                }
                if info.duration.is_none() {
                    info.duration = parse_optional_f64(stream.duration.as_deref());
                }

                let tag_lower = stream
                    .codec_tag_string
                    .as_deref()
                    .map(str::trim)
                    .map(str::to_ascii_lowercase)
                    .unwrap_or_default();
                let has_dovi_side_data = stream.side_data_list.iter().any(|sd| {
                    sd.side_data_type
                        .as_deref()
                        .map(str::to_ascii_lowercase)
                        .is_some_and(|t| t.contains("dovi") || t.contains("dolby vision"))
                });
                info.is_dolby_vision = has_dovi_side_data
                    || matches!(tag_lower.as_str(), "dvh1" | "dvhe" | "dvav" | "dva1");

                let is_hdr_transfer = matches!(
                    info.color_transfer.as_deref(),
                    Some("smpte2084") | Some("arib-std-b67")
                );
                let is_bt2020 = info.color_primaries.as_deref() == Some("bt2020");
                info.is_hdr = is_hdr_transfer || is_bt2020 || info.is_dolby_vision;
            }
            Some("audio") if info.audio_codec.is_none() => {
                let codec = stream
                    .codec_name
                    .as_deref()
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .map(str::to_ascii_lowercase);
                info.is_high_res_audio = codec.as_deref().is_some_and(|c| {
                    matches!(c, "flac" | "alac" | "eac3" | "ac3" | "dts" | "truehd")
                        || c.starts_with("pcm_")
                });
                info.audio_codec = codec;
                if info.start_time.is_none() {
                    info.start_time = parse_optional_f64(stream.start_time.as_deref());
                }
                if info.duration.is_none() {
                    info.duration = parse_optional_f64(stream.duration.as_deref());
                }
            }
            _ => {}
        }
    }

    Some(info)
}

/// 异步探测本地媒体文件（带 10s 超时与 `kill_on_drop`，防损坏文件挂死 `ffprobe`）。
pub(in crate::app) async fn probe_media_file_async(path: &Path) -> Option<MediaProbeInfo> {
    if !tokio::fs::metadata(path).await.ok()?.is_file() {
        return None;
    }
    let mut std_cmd = Command::new(resolve_ffprobe_command());
    configure_background_command(&mut std_cmd);
    std_cmd
        .args([
            "-v",
            "quiet",
            "-print_format",
            "json",
            "-show_format",
            "-show_streams",
        ])
        .arg(path)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());

    let output = tokio::time::timeout(
        FFPROBE_TIMEOUT,
        tokio::process::Command::from(std_cmd)
            .kill_on_drop(true)
            .output(),
    )
    .await
    .ok()?
    .ok()?;
    if !output.status.success() {
        return None;
    }
    let stdout = String::from_utf8_lossy(&output.stdout);
    parse_ffprobe_json(&stdout)
}

/// 合并音视频双轨的探测结果（常用于 DASH 分离流场景）。
pub(in crate::app) fn merge_probe_info(
    video: Option<MediaProbeInfo>,
    audio: Option<MediaProbeInfo>,
) -> Option<MediaProbeInfo> {
    match (video, audio) {
        (None, None) => None,
        (Some(v), None) => Some(v),
        (None, Some(a)) => Some(a),
        (Some(mut v), Some(a)) => {
            if v.audio_codec.is_none() {
                v.audio_codec = a.audio_codec;
                v.is_high_res_audio = a.is_high_res_audio;
            }
            if v.duration.is_none() {
                v.duration = a.duration;
            }
            if v.start_time.is_none() {
                v.start_time = a.start_time;
            }
            Some(v)
        }
    }
}

/// 解析 `ffprobe -show_packets -show_entries packet=pts_time,flags -of csv=p=0` 输出，
/// 找出 `<= target_rel_time` 且 `flags` 以 `K` 开头（关键帧）的最大 `pts_time`。
pub(in crate::app) fn parse_nearest_keyframe_pts_before(
    csv_output: &str,
    target_rel_time: f64,
) -> Option<f64> {
    let mut best_kf: Option<f64> = None;
    for line in csv_output.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        let mut parts = trimmed.split(',');
        let pts_str = parts.next()?.trim();
        let flags_str = parts.next().unwrap_or("").trim();
        if !flags_str.starts_with('K') {
            continue;
        }
        let Ok(pts) = pts_str.parse::<f64>() else {
            continue;
        };
        if !pts.is_finite() {
            continue;
        }
        // 允许 1ms 浮点容差
        if pts <= target_rel_time + 0.001 {
            match best_kf {
                Some(cur) if cur >= pts => {}
                _ => best_kf = Some(pts),
            }
        }
    }
    best_kf
}

/// 异步探测本地视频在 `target_pts`（绝对或文件内时间，秒）之前最近一个关键帧的 `pts_time`。
/// 只读取包头索引（`-show_packets` 不解码像素），带 10s 超时与 `kill_on_drop` 防挂死。
pub(in crate::app) async fn probe_nearest_keyframe_pts_before_async(
    path: &Path,
    target_pts: f64,
) -> Option<f64> {
    if !tokio::fs::metadata(path).await.ok()?.is_file() {
        return None;
    }
    let window_start = (target_pts - 20.0).max(0.0);
    let read_interval = format!("{window_start:.3}%+25");
    let mut std_cmd = Command::new(resolve_ffprobe_command());
    configure_background_command(&mut std_cmd);
    std_cmd
        .args([
            "-v",
            "quiet",
            "-select_streams",
            "v:0",
            "-read_intervals",
            &read_interval,
            "-show_entries",
            "packet=pts_time,flags",
            "-of",
            "csv=p=0",
        ])
        .arg(path)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());

    let output = tokio::time::timeout(
        FFPROBE_TIMEOUT,
        tokio::process::Command::from(std_cmd)
            .kill_on_drop(true)
            .output(),
    )
    .await
    .ok()?
    .ok()?;
    if !output.status.success() {
        return None;
    }
    let stdout = String::from_utf8_lossy(&output.stdout);
    parse_nearest_keyframe_pts_before(&stdout, target_pts)
}

/// 根据极速无损裁剪后的成品实测时长，反推关键帧提前切入的真实起止区间（兜底方案）。
pub(in crate::app) fn calibrate_fast_clip_subtitle_window(
    requested_start: f64,
    requested_end: f64,
    probed_output_duration: Option<f64>,
) -> (f64, f64) {
    let requested_dur = (requested_end - requested_start).max(0.0);
    let Some(actual_dur) = probed_output_duration.filter(|d| d.is_finite() && *d > 0.0) else {
        return (requested_start, requested_end);
    };
    // 关键帧直切通常会提前 0~10 秒切入，使成片略长于 requested_dur
    let lead_in = (actual_dur - requested_dur).clamp(0.0, 10.0);
    if lead_in < 0.05 {
        return (requested_start, requested_end);
    }
    let effective_start = (requested_start - lead_in).max(0.0);
    let effective_end = effective_start + actual_dur;
    (effective_start, effective_end)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_ffprobe_json_detects_dolby_vision_hdr_and_high_res_audio() {
        let json = r#"{
            "format": { "start_time": "12.500000", "duration": "45.200000" },
            "streams": [
                {
                    "codec_type": "video",
                    "codec_name": "hevc",
                    "codec_tag_string": "dvh1",
                    "pix_fmt": "yuv420p10le",
                    "color_primaries": "bt2020",
                    "color_transfer": "smpte2084",
                    "color_space": "bt2020nc",
                    "side_data_list": [
                        { "side_data_type": "DOVI configuration record" }
                    ]
                },
                {
                    "codec_type": "audio",
                    "codec_name": "flac"
                }
            ]
        }"#;
        let info = parse_ffprobe_json(json).expect("parsed");
        assert!((info.start_time.unwrap() - 12.5).abs() < 1e-6);
        assert!((info.duration.unwrap() - 45.2).abs() < 1e-6);
        assert_eq!(info.video_codec.as_deref(), Some("hevc"));
        assert!(info.is_dolby_vision);
        assert!(info.is_hdr);
        assert_eq!(info.color_primaries.as_deref(), Some("bt2020"));
        assert_eq!(info.color_transfer.as_deref(), Some("smpte2084"));
        assert_eq!(info.color_space.as_deref(), Some("bt2020nc"));
        assert_eq!(info.audio_codec.as_deref(), Some("flac"));
        assert!(info.is_high_res_audio);
    }

    #[test]
    fn parse_ffprobe_json_handles_standard_sdr_stream() {
        let json = r#"{
            "format": { "start_time": "0.000000", "duration": "30.000000" },
            "streams": [
                {
                    "codec_type": "video",
                    "codec_name": "h264",
                    "pix_fmt": "yuv420p",
                    "color_primaries": "bt709",
                    "color_transfer": "bt709",
                    "color_space": "bt709"
                },
                {
                    "codec_type": "audio",
                    "codec_name": "aac"
                }
            ]
        }"#;
        let info = parse_ffprobe_json(json).expect("parsed");
        assert!(!info.is_dolby_vision);
        assert!(!info.is_hdr);
        assert!(!info.is_high_res_audio);
    }

    #[test]
    fn calibrate_fast_clip_subtitle_window_shifts_by_keyframe_lead_in() {
        // 请求 60s..90s（30s），关键帧提前 2.8s 切入导致成品 32.8s -> 校准为 57.2s..90.0s
        let (s, e) = calibrate_fast_clip_subtitle_window(60.0, 90.0, Some(32.8));
        assert!((s - 57.2).abs() < 1e-6);
        assert!((e - 90.0).abs() < 1e-6);

        // 误差小于 50ms 不调整
        let (s2, e2) = calibrate_fast_clip_subtitle_window(60.0, 90.0, Some(30.01));
        assert!((s2 - 60.0).abs() < 1e-6);
        assert!((e2 - 90.0).abs() < 1e-6);
    }

    #[test]
    fn parse_nearest_keyframe_pts_before_picks_latest_keyframe_at_or_before_target() {
        let csv = "\
52.000000,K__
52.040000,___
56.800000,K__
58.200000,___
60.500000,K__
";
        let kf = parse_nearest_keyframe_pts_before(csv, 60.0).expect("kf");
        assert!((kf - 56.8).abs() < 1e-6);

        // 若正好命中关键帧（含 1ms 容差）
        let exact = parse_nearest_keyframe_pts_before(csv, 60.5).expect("exact");
        assert!((exact - 60.5).abs() < 1e-6);
    }
}
