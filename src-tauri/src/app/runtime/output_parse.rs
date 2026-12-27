#[cfg(target_os = "windows")]
use std::os::windows::process::CommandExt;
use std::path::Path;
use std::process::Command;
#[cfg(target_os = "windows")]
use windows_sys::Win32::System::Threading::CREATE_NO_WINDOW;

use crate::app::builders::is_windows_reserved_device_name;
use crate::app::models::{DownloadRequest, DownloadTask};

/// 从 yt-dlp 的日志行中解析输出文件路径。
///
/// - `line`: yt-dlp 的一行标准输出文本。
///
/// 依次尝试以下前缀进行匹配，返回首个成功匹配的路径：
/// - `[download] Destination: `
/// - `[ExtractAudio] Destination: `
/// - `[Merger] Merging formats into "`
/// - `[EmbedThumbnail] Adding thumbnail to "`
/// - `[Metadata] Adding metadata to "`
/// - `FILE: `
/// - `[VideoRemuxer] Remuxing video from ... to ...`（取 `to` 之后的部分）
///
/// 匹配到的片段会通过 `parse_output_path_fragment` 做进一步清洗。
/// 如果所有前缀均不匹配则返回 `None`。
pub(in crate::app) fn parse_output_path(line: &str) -> Option<String> {
    [
        line.strip_prefix("[download] Destination: "),
        line.strip_prefix("[ExtractAudio] Destination: "),
        line.strip_prefix("[Merger] Merging formats into \""),
        line.strip_prefix("[EmbedThumbnail] Adding thumbnail to \""),
        line.strip_prefix("[Metadata] Adding metadata to \""),
        line.strip_prefix("FILE: "),
    ]
    .into_iter()
    .flatten()
    .find_map(parse_output_path_fragment)
    .or_else(|| {
        line.strip_prefix("[VideoRemuxer] Remuxing video from ")
            .and_then(|value| value.split_once(" to "))
            .map(|(_, target)| target)
            .and_then(parse_output_path_fragment)
    })
}

/// 清洗从 yt-dlp 输出中提取的文件路径片段。
///
/// - `value`: 原始路径片段字符串。
///
/// 执行以下清洗步骤：
/// 1. 去除两端空白、引号和尾部点号。
/// 2. 如果路径以 `"already exists; "` 开头，则去掉该前缀并重新清洗。
/// 3. 如果路径以 `"file is already present "` 开头，则去掉该前缀并重新清洗。
/// 4. 如果路径以 `"at "` 开头，则去掉该前缀并重新清洗。
///
/// 清洗后如果结果为空字符串则返回 `None`，否则返回清洗后的路径。
pub(in crate::app) fn parse_output_path_fragment(value: &str) -> Option<String> {
    let mut path = value.trim().trim_matches('"').trim_end_matches('.').trim();

    if let Some(stripped) = path.strip_prefix("already exists; ") {
        path = stripped
            .trim()
            .trim_matches('"')
            .trim_end_matches('.')
            .trim();
    }
    if let Some(stripped) = path.strip_prefix("file is already present ") {
        path = stripped
            .trim()
            .trim_matches('"')
            .trim_end_matches('.')
            .trim();
    }
    if let Some(stripped) = path.strip_prefix("at ") {
        path = stripped
            .trim()
            .trim_matches('"')
            .trim_end_matches('.')
            .trim();
    }

    if path.is_empty() {
        None
    } else {
        Some(path.to_string())
    }
}

/// 为 B 站下载请求配置 HTTP 客户端构建器。
///
/// - `builder`: reqwest 客户端构建器实例。
/// - `request`: 下载请求引用，包含代理配置信息。
///
/// 根据代理模式决定配置方式：
/// - 当代理模式为 `http`/`https`/`socket` 时，委托给 `configure_http_client_builder` 处理。
/// - 其他情况（包括 `none` 和 `system`），禁用代理（`no_proxy`）。
///
/// 返回配置后的构建器或在代理配置失败时返回错误字符串。
/// 为 B 站官方接口与直连下载配置 HTTP 客户端：B 站始终直连，不走任何代理。
pub(in crate::app) fn configure_bilibili_http_client_builder(
    builder: reqwest::ClientBuilder,
    _request: &DownloadRequest,
) -> Result<reqwest::ClientBuilder, String> {
    Ok(builder.no_proxy())
}

/// 从文件路径或文件名中提取纯净的标题文本。
///
/// - `value`: 可能包含路径和扩展名的原始字符串。
///
/// 通过 `Path::file_stem` 提取不含扩展名的文件名部分；
/// 如果无法提取文件主干则退而使用 `Path::file_name`；
/// 如果两者均失败则直接返回原始字符串。
pub(in crate::app) fn clean_title(value: &str) -> String {
    let path = Path::new(value);
    path.file_stem()
        .or_else(|| path.file_name())
        .map(|name| name.to_string_lossy().to_string())
        .unwrap_or_else(|| value.to_string())
}

/// 配置命令以在后台运行，不弹出控制台窗口。
///
/// - `command`: 需要配置的 `std::process::Command` 可变引用。
///
/// 仅在 Windows 平台生效：为命令设置 `CREATE_NO_WINDOW` 创建标志，
/// 防止子进程弹出一个可见的控制台窗口。其他平台无额外操作。
pub(in crate::app) fn configure_background_command(_command: &mut Command) {
    #[cfg(target_os = "windows")]
    _command.creation_flags(CREATE_NO_WINDOW);
}

/// 根据下载任务信息构建输出文件名模板。
///
/// - `task`: 下载任务引用，包含标题等元数据。
///
/// 如果任务有有效标题（去除空白后非空），则使用清洗后的标题加上 `%(ext)s` 占位符
/// 构建模板，例如 `"视频标题.%(ext)s"`。
/// 如果标题为空或不存在，则使用默认模板 `"%(title)s.%(ext)s"`。
pub(in crate::app) fn build_output_template(task: &DownloadTask) -> String {
    task.file_name
        .as_deref()
        .or(task.title.as_deref())
        .map(str::trim)
        .and_then(|title| {
            let sanitized = sanitize_output_title(title);
            if sanitized.is_empty() {
                None
            } else {
                Some(format!("{sanitized}.%(ext)s"))
            }
        })
        .unwrap_or_else(|| "%(title)s.%(ext)s".to_string())
}

/// 清洗输出标题，移除路径中的非法或不安全字符。
///
/// - `title`: 原始标题字符串。
///
/// 处理规则：
/// - `< > : " / \ | ? * ？` 等非法路径字符替换为空格（连续空格合并为一个）。
/// - `%` 替换为下划线 `_`（避免与 yt-dlp 模板占位符冲突）。
/// - 连续空白字符合并为一个空格。
/// - 去除首尾空白和点号。
/// - 去除首尾空白和点号。
///
/// 返回清洗后的安全标题字符串。
pub(in crate::app) fn sanitize_output_title(title: &str) -> String {
    let mut sanitized = String::with_capacity(title.len());
    let mut previous_was_space = false;

    for ch in title.chars() {
        if ch.is_control() && !ch.is_whitespace() {
            continue;
        }
        match ch {
            '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*' | '？' => {
                if !previous_was_space {
                    sanitized.push(' ');
                    previous_was_space = true;
                }
            }
            '%' => {
                sanitized.push('_');
                previous_was_space = false;
            }
            _ if ch.is_whitespace() => {
                if !previous_was_space {
                    sanitized.push(' ');
                    previous_was_space = true;
                }
            }
            _ => {
                sanitized.push(ch);
                previous_was_space = false;
            }
        }
    }

    let mut result = sanitized
        .trim_matches(|ch: char| ch.is_whitespace() || ch == '.')
        .to_string();
    if !result.is_empty() && is_windows_reserved_device_name(&result) {
        result = format!("_{result}");
    }
    result
}

/// 从下载器输出行中解析进度信息。
///
/// - `line`: 下载器的一行输出文本。
///
/// 尝试从包含 `%` 的行中提取：
/// - 下载百分比（`f64`）：匹配 `xx.x%` 或 `(xx.x%)` 格式。
/// - 下载速度（`Option<String>`）：匹配包含 `/s` 的词元，如 `1.25MiB/s`。
/// - 预计剩余时间 ETA（`Option<String>`）：匹配 `ETA` 关键字后的时间文本。
///
/// 如果成功解析到百分比则返回 `Some((百分比, 速度, ETA))`，否则返回 `None`。
pub(super) fn format_eta_text_from_seconds(total_seconds: u64) -> String {
    let hours = total_seconds / 3600;
    let minutes = (total_seconds % 3600) / 60;
    let seconds = total_seconds % 60;
    if hours > 0 {
        format!("{hours:02}:{minutes:02}:{seconds:02}")
    } else {
        format!("{minutes:02}:{seconds:02}")
    }
}

/// 规范化下载进度里的 ETA 文本，统一为易展示的时长格式。
pub(super) fn normalize_progress_eta(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }

    let token = trimmed.split_whitespace().next().unwrap_or(trimmed).trim();
    if token.is_empty() {
        return None;
    }

    let segments = token.split(':').map(str::trim).collect::<Vec<_>>();
    if segments.len() == 2 {
        if let Ok(left) = segments[0].parse::<u64>() {
            let right = segments[1];
            if right.len() <= 2 {
                if let Ok(seconds) = right.parse::<u64>() {
                    return Some(format_eta_text_from_seconds(left * 60 + seconds));
                }
            } else if let Ok(milliseconds) = right.parse::<u64>() {
                let composed = format!("{left}.{milliseconds}");
                if let Ok(seconds) = composed.parse::<f64>() {
                    return Some(format_eta_text_from_seconds(seconds.round() as u64));
                }
            }
        }
    } else if segments.len() == 3 {
        if let (Ok(hours), Ok(minutes), Ok(seconds)) = (
            segments[0].parse::<u64>(),
            segments[1].parse::<u64>(),
            segments[2].parse::<f64>(),
        ) {
            let total_seconds = hours * 3600 + minutes * 60 + seconds.round() as u64;
            return Some(format_eta_text_from_seconds(total_seconds));
        }
    }

    if let Ok(seconds) = token.trim_end_matches('s').parse::<f64>() {
        return Some(format_eta_text_from_seconds(seconds.round() as u64));
    }

    None
}
/// 验证 `parse_progress` 的行为是否符合预期。
pub(in crate::app) fn parse_progress(line: &str) -> Option<(f64, Option<String>, Option<String>)> {
    if !line.contains('%') {
        return None;
    }

    let mut percent = None;
    let mut speed = None;
    let mut eta = None;

    for token in line.split_whitespace() {
        if token.ends_with('%') {
            let normalized = token.trim_end_matches('%');
            if let Ok(value) = normalized.parse::<f64>() {
                percent = Some(value);
            }
        } else if token.ends_with("%)") {
            let normalized = token
                .rsplit_once('(')
                .map(|(_, value)| value.trim_end_matches("%)"));
            if let Some(normalized) = normalized {
                if let Ok(value) = normalized.parse::<f64>() {
                    percent = Some(value);
                }
            }
        } else if token.contains("/s") {
            speed = Some(token.to_string());
        }
    }

    if eta.is_none() && line.contains(" ETA ") {
        if let Some((_, value)) = line.split_once(" ETA ") {
            eta = normalize_progress_eta(value).or_else(|| Some(value.trim().to_string()));
        }
    }

    if eta.is_none() {
        let bytes = line.as_bytes();
        let mut search_from = 0;
        while let Some(rel) = line[search_from..].find("ETA") {
            let idx = search_from + rel;
            let before_ok = idx == 0 || !bytes[idx - 1].is_ascii_alphanumeric();
            let after_idx = idx + 3;
            let after_ok = after_idx >= bytes.len()
                || bytes[after_idx].is_ascii_whitespace()
                || bytes[after_idx] == b':';
            if before_ok && after_ok {
                let tail = line[after_idx..].trim_start_matches([':', ' ', '\t']);
                eta = normalize_progress_eta(tail).or_else(|| Some(tail.trim().to_string()));
                break;
            }
            search_from = after_idx;
        }
    }

    percent.map(|value| (value, speed, eta))
}

/// 以类 Shell 方式拆分命令行参数字符串，保留引号内的完整片段。
///
/// - `input`: 原始命令行参数字符串。
///
/// 解析规则：
/// - 以空白字符分隔各个参数。
/// - 双引号 `"` 和单引号 `'` 内的内容作为一个整体，不按空白拆分。
/// - 引号成对匹配，遇到结束引号后恢复空白分隔逻辑。
/// - 结尾处未闭合的引号内容仍会作为最后一个参数保留。
///
/// 返回拆分后的参数字符串向量。
pub(in crate::app) fn split_shell_like(input: &str) -> Vec<String> {
    let mut args = Vec::new();
    let mut current = String::new();
    let mut quote: Option<char> = None;

    for ch in input.chars() {
        match (quote, ch) {
            (Some(q), c) if c == q => quote = None,
            (Some(_), c) => current.push(c),
            (None, '"' | '\'') => quote = Some(ch),
            (None, c) if c.is_whitespace() => {
                if !current.is_empty() {
                    args.push(std::mem::take(&mut current));
                }
            }
            (None, c) => current.push(c),
        }
    }

    if !current.is_empty() {
        args.push(current);
    }

    args
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_output_path_supports_remuxer_merger_and_existing_prefixes() {
        assert_eq!(
            parse_output_path("[Merger] Merging formats into \"D:/Videos/test.mp4\""),
            Some("D:/Videos/test.mp4".to_string())
        );
        assert_eq!(
            parse_output_path("[VideoRemuxer] Remuxing video from \"a.webm\" to \"a.mp4\""),
            Some("a.mp4".to_string())
        );
        assert_eq!(
            parse_output_path_fragment("already exists; \"D:/a.mp4\"."),
            Some("D:/a.mp4".to_string())
        );
        assert_eq!(
            parse_output_path_fragment("at \"D:/b.mkv\""),
            Some("D:/b.mkv".to_string())
        );
    }

    #[test]
    fn sanitize_output_title_handles_windows_reserved_names_and_control_chars() {
        assert_eq!(sanitize_output_title("CON"), "_CON");
        assert_eq!(sanitize_output_title("nul"), "_nul");
        assert_eq!(sanitize_output_title("a<b>c:d/e\\f|g?h*i%j\x07..."), "a b c d e f g h i_j");
    }

    #[test]
    fn normalize_progress_eta_and_split_shell_like() {
        assert_eq!(normalize_progress_eta("01:05"), Some("01:05".to_string()));
        assert_eq!(normalize_progress_eta("01:02:03"), Some("01:02:03".to_string()));
        assert_eq!(normalize_progress_eta("90s"), Some("01:30".to_string()));
        assert_eq!(normalize_progress_eta(""), None);

        assert_eq!(
            split_shell_like("--proxy \"http://127.0.0.1:7890\" --user-agent 'My Agent' --no-part"),
            vec!["--proxy", "http://127.0.0.1:7890", "--user-agent", "My Agent", "--no-part"]
        );
    }

    #[test]
    fn parse_progress_ignores_metadata_word_for_eta() {
        let parsed = parse_progress("[download]  50.0% of 10.00MiB METADATA").expect("progress");
        assert_eq!(parsed.2, None);
    }
}
