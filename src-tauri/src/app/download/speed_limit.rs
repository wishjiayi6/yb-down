use std::process::Command;

use crate::app::models::DownloadRequest;
use crate::app::preview::{is_bilibili_url, is_youtube_url};
use crate::app::state::DownloadStore;

pub(super) const SPEED_LIMIT_PRESETS: [(&str, u64); 9] = [
    ("limit_1000mbps", 125_000_000),
    ("limit_500mbps", 62_500_000),
    ("limit_200mbps", 25_000_000),
    ("limit_100mbps", 12_500_000),
    ("limit_50mbps", 6_250_000),
    ("limit_20mbps", 2_500_000),
    ("limit_10mbps", 1_250_000),
    ("limit_5mbps", 625_000),
    ("limit_1mbps", 125_000),
];

pub(super) fn speed_limit_preset_bytes(key: &str) -> Option<u64> {
    SPEED_LIMIT_PRESETS
        .iter()
        .find(|(preset_key, _)| *preset_key == key)
        .map(|(_, bytes)| *bytes)
}

pub(super) fn speed_limit_key_from_numeric_mbps(value: f64) -> Option<&'static str> {
    if (value - 1000.0).abs() < f64::EPSILON {
        return Some("limit_1000mbps");
    }
    if (value - 500.0).abs() < f64::EPSILON {
        return Some("limit_500mbps");
    }
    if (value - 200.0).abs() < f64::EPSILON {
        return Some("limit_200mbps");
    }
    if (value - 100.0).abs() < f64::EPSILON {
        return Some("limit_100mbps");
    }
    if (value - 50.0).abs() < f64::EPSILON {
        return Some("limit_50mbps");
    }
    if (value - 20.0).abs() < f64::EPSILON {
        return Some("limit_20mbps");
    }
    if (value - 10.0).abs() < f64::EPSILON {
        return Some("limit_10mbps");
    }
    if (value - 5.0).abs() < f64::EPSILON {
        return Some("limit_5mbps");
    }
    if (value - 1.0).abs() < f64::EPSILON {
        return Some("limit_1mbps");
    }
    None
}

/// 将限速字符串规范为运行时使用的稳定 key。
pub(in crate::app) fn canonicalize_speed_limit_value(value: &str) -> Option<String> {
    let trimmed = value.trim();
    if trimmed.is_empty() || trimmed.eq_ignore_ascii_case("unlimited") {
        return Some("unlimited".to_string());
    }

    let normalized_key = trimmed.to_ascii_lowercase();
    if speed_limit_preset_bytes(&normalized_key).is_some() {
        return Some(normalized_key);
    }

    if let Some(value) = normalized_key.strip_suffix("mbps") {
        let number = value.trim().parse::<f64>().ok()?;
        if number.is_finite() && number > 0.0 {
            return speed_limit_key_from_numeric_mbps(number).map(str::to_string);
        }
    }

    if let Some(value) = normalized_key.strip_suffix('m') {
        let number = value.trim().parse::<f64>().ok()?;
        if number.is_finite() && number > 0.0 {
            return speed_limit_key_from_numeric_mbps(number).map(str::to_string);
        }
    }

    None
}

/// 把限速字符串解析为每秒字节数，便于运行时计算与展示。
pub(super) fn parse_speed_limit_bytes_per_second(value: &str) -> Option<u64> {
    let canonical = canonicalize_speed_limit_value(value)?;
    if canonical == "unlimited" {
        return None;
    }
    speed_limit_preset_bytes(&canonical)
}

/// 解析 yt-dlp 进度行中的总大小文本，例如 `198.00MiB`。
pub(super) fn parse_progress_total_bytes(line: &str) -> Option<u64> {
    let after_of = line.split_once(" of ")?.1.trim_start();
    let after_approx = after_of
        .strip_prefix('~')
        .unwrap_or(after_of)
        .trim_start();
    let candidate = after_approx.split_whitespace().next()?;
    let trimmed = candidate.trim().trim_end_matches(',');
    let split_at = trimmed
        .find(|ch: char| !(ch.is_ascii_digit() || ch == '.'))
        .unwrap_or(trimmed.len());
    let (value_text, unit_text) = trimmed.split_at(split_at);
    if value_text.is_empty() || unit_text.is_empty() {
        return None;
    }

    let value = value_text.parse::<f64>().ok()?;
    if !value.is_finite() || value <= 0.0 {
        return None;
    }

    let multiplier = match unit_text.to_ascii_uppercase().as_str() {
        "B" => 1_f64,
        "KB" => 1000_f64,
        "KIB" => 1024_f64,
        "MB" => 1000_f64.powi(2),
        "MIB" => 1024_f64.powi(2),
        "GB" => 1000_f64.powi(3),
        "GIB" => 1024_f64.powi(3),
        "TB" => 1000_f64.powi(4),
        "TIB" => 1024_f64.powi(4),
        _ => return None,
    };

    Some((value * multiplier).round() as u64)
}

/// 解析当前运行时生效的限速配置并返回每秒字节数。
/// 当运行时限速已被显式设置（包括 `"unlimited"`）时以运行时配置为准，不再回退到任务旧限速。
pub(super) async fn resolve_runtime_speed_limit_bytes_per_second(
    store: &DownloadStore,
    request: &DownloadRequest,
) -> Option<u64> {
    let runtime_value = store.runtime_config.runtime_speed_limit.lock().await.clone();
    match runtime_value {
        Some(value) => parse_speed_limit_bytes_per_second(&value),
        None => request
            .speed_limit
            .as_deref()
            .and_then(parse_speed_limit_bytes_per_second),
    }
}

/// 将限速参数追加到下载命令中（优先使用当前运行时限速，避免排队任务沿用旧值）。
pub(super) fn append_speed_limit_bytes_args(command: &mut Command, speed_limit_bytes: Option<u64>) {
    let Some(speed_limit) = speed_limit_bytes else {
        return;
    };

    command.args(["--limit-rate", &speed_limit.to_string()]);
}

/// 为 B 站 yt-dlp 下载追加网络超时与分段重试参数，减少 CDN 抖动导致的卡死或失败。
pub(super) fn append_bilibili_network_stability_args(command: &mut Command, url: &str) {
    if !is_bilibili_url(url) {
        return;
    }

    command.args(["--socket-timeout", "30"]);
    command.args(["--retries", "10"]);
    command.args(["--fragment-retries", "10"]);
    command.args(["--extractor-retries", "3"]);
    command.args(["--retry-sleep", "http:exp=1:6"]);
    command.args(["--retry-sleep", "fragment:exp=1:6"]);
}

/// 判断 B 站 yt-dlp 失败是否适合自动回退到官方直连下载（例如 Unsupported URL / 提取器异常 / 412 风控）。
pub(super) fn should_fallback_bilibili_yt_dlp_to_direct(
    request: &DownloadRequest,
    failure_message: &str,
    stderr_text: &str,
) -> bool {
    if !is_bilibili_url(&request.url)
        || !matches!(request.bili_parse_mode.as_deref(), Some("yt-dlp"))
    {
        return false;
    }
    let combined = format!("{failure_message}\n{stderr_text}").to_ascii_lowercase();
    combined.contains("unsupported url")
        || combined.contains("unable to extract")
        || combined.contains("http error 412")
        || combined.contains("no video formats found")
}

/// 为 YouTube 下载追加更稳妥的网络重试参数。
pub(super) fn append_youtube_network_stability_args(
    command: &mut Command,
    url: &str,
    apply_rate_limit_mitigation: bool,
    youtube_collection_request_pacing_mode: Option<&str>,
    extra_args_tokens: &[String],
) {
    if !is_youtube_url(url) {
        return;
    }

    command.args(["--socket-timeout", "30"]);
    command.args(["--retries", "15"]);
    command.args(["--fragment-retries", "15"]);
    command.args(["--extractor-retries", "5"]);
    command.args(["--retry-sleep", "http:exp=1:8"]);
    command.args(["--retry-sleep", "fragment:exp=1:8"]);
    command.args(["--retry-sleep", "extractor:exp=1:5"]);
    command.arg("--force-ipv4");
    if apply_rate_limit_mitigation {
        let has_custom_sleep_requests = extra_args_tokens
            .iter()
            .any(|arg| arg == "--sleep-requests" || arg.starts_with("--sleep-requests="));
        let has_custom_sleep_interval = extra_args_tokens.iter().any(|arg| {
            arg == "--sleep-interval"
                || arg.starts_with("--sleep-interval=")
                || arg == "--min-sleep-interval"
                || arg.starts_with("--min-sleep-interval=")
        });
        let has_custom_max_sleep_interval = extra_args_tokens.iter().any(|arg| {
            arg == "--max-sleep-interval" || arg.starts_with("--max-sleep-interval=")
        });
        let pacing_mode = youtube_collection_request_pacing_mode.unwrap_or("steady");
        match pacing_mode {
            "burst" => {}
            "balanced" => {
                if !has_custom_sleep_requests {
                    command.args(["--sleep-requests", "1"]);
                }
                if !has_custom_sleep_interval {
                    command.args(["--sleep-interval", "1"]);
                }
                if !has_custom_max_sleep_interval {
                    command.args(["--max-sleep-interval", "3"]);
                }
            }
            _ => {
                if !has_custom_sleep_requests {
                    command.args(["--sleep-requests", "3"]);
                }
                if !has_custom_sleep_interval {
                    command.args(["--sleep-interval", "1"]);
                }
                if !has_custom_max_sleep_interval {
                    command.args(["--max-sleep-interval", "5"]);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn canonicalize_and_parse_speed_limit_handles_presets_and_invalid_inputs() {
        assert_eq!(canonicalize_speed_limit_value(""), Some("unlimited".to_string()));
        assert_eq!(canonicalize_speed_limit_value("UNLIMITED"), Some("unlimited".to_string()));
        assert_eq!(canonicalize_speed_limit_value("limit_20mbps"), Some("limit_20mbps".to_string()));
        assert_eq!(canonicalize_speed_limit_value("50M"), Some("limit_50mbps".to_string()));
        assert_eq!(canonicalize_speed_limit_value("50m"), Some("limit_50mbps".to_string()));
        assert_eq!(canonicalize_speed_limit_value("100Mbps"), Some("limit_100mbps".to_string()));
        assert_eq!(canonicalize_speed_limit_value("100mbps"), Some("limit_100mbps".to_string()));
        assert_eq!(canonicalize_speed_limit_value("77Mbps"), None);
        assert_eq!(canonicalize_speed_limit_value("abc"), None);

        assert_eq!(parse_speed_limit_bytes_per_second("unlimited"), None);
        assert_eq!(parse_speed_limit_bytes_per_second("limit_10mbps"), Some(1_250_000));
        assert_eq!(parse_speed_limit_bytes_per_second("1M"), Some(125_000));
    }

    #[test]
    fn parse_progress_total_bytes_parses_iec_and_si_units() {
        assert_eq!(
            parse_progress_total_bytes("[download]  42.5% of 10.00MiB at 2.00MiB/s ETA 00:03"),
            Some(10 * 1024 * 1024)
        );
        assert_eq!(
            parse_progress_total_bytes("[download] 100% of 500.00KB, in 00:01"),
            Some(500_000)
        );
        assert_eq!(
            parse_progress_total_bytes("[download] 10% of 1.50GiB at 5MiB/s"),
            Some((1.5 * 1024.0_f64.powi(3)).round() as u64)
        );
        assert_eq!(
            parse_progress_total_bytes("[download]  12.3% of ~10.00MiB at  1.00MiB/s ETA 00:08"),
            Some(10 * 1024 * 1024)
        );
        assert_eq!(parse_progress_total_bytes("[download] no size here"), None);
    }

    #[test]
    fn should_fallback_bilibili_yt_dlp_to_direct_matches_only_yt_dlp_mode_and_known_errors() {
        let mut req = DownloadRequest {
            url: "https://www.bilibili.com/video/BV1xx411c7mD".to_string(),
            bili_parse_mode: Some("yt-dlp".to_string()),
            ..Default::default()
        };
        assert!(should_fallback_bilibili_yt_dlp_to_direct(&req, "ERROR: HTTP Error 412", ""));
        assert!(should_fallback_bilibili_yt_dlp_to_direct(&req, "", "Unsupported URL"));
        assert!(!should_fallback_bilibili_yt_dlp_to_direct(&req, "network timeout", ""));

        req.bili_parse_mode = Some("official".to_string());
        assert!(!should_fallback_bilibili_yt_dlp_to_direct(&req, "HTTP Error 412", ""));
    }

    #[test]
    fn runtime_speed_limit_overrides_request_and_appends_limit_rate_args() {
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .expect("rt");
        rt.block_on(async {
            let store = DownloadStore::default();
            let req = DownloadRequest {
                url: "https://www.bilibili.com/video/BV1xx411c7mD".to_string(),
                speed_limit: Some("limit_20mbps".to_string()),
                ..Default::default()
            };

            // None runtime falls back to request (20Mbps = 2_500_000 bytes/s)
            assert_eq!(
                resolve_runtime_speed_limit_bytes_per_second(&store, &req).await,
                Some(2_500_000)
            );
            // Runtime "unlimited" overrides request limit
            *store.runtime_config.runtime_speed_limit.lock().await = Some("unlimited".to_string());
            assert_eq!(
                resolve_runtime_speed_limit_bytes_per_second(&store, &req).await,
                None
            );

            let mut cmd = Command::new("yt-dlp");
            append_speed_limit_bytes_args(&mut cmd, Some(1_250_000));
            append_bilibili_network_stability_args(&mut cmd, &req.url);
            let args: Vec<String> = cmd
                .get_args()
                .map(|a| a.to_string_lossy().to_string())
                .collect();
            assert!(args.contains(&"--limit-rate".to_string()));
            assert!(args.contains(&"1250000".to_string()));
        });
    }
}
