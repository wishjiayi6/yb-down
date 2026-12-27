use std::path::PathBuf;

use tokio::fs as tokio_fs;

use crate::app::app_state_dir;

/// 为 `yt-dlp` 预处理 B 站 `cookies.txt` 文件。
pub(in crate::app) async fn prepare_bilibili_cookies_file_for_yt_dlp(
    cookie_path: &str,
) -> Result<String, String> {
    prepare_site_cookies_file_for_yt_dlp(
        cookie_path,
        sanitize_bilibili_cookies_file_for_yt_dlp_with_count,
    )
    .await
}

/// 为 `yt-dlp` 预处理 YouTube `cookies.txt` 文件。
pub(in crate::app) async fn prepare_youtube_cookies_file_for_yt_dlp(
    cookie_path: &str,
) -> Result<String, String> {
    prepare_site_cookies_file_for_yt_dlp(
        cookie_path,
        sanitize_youtube_cookies_file_for_yt_dlp_with_count,
    )
    .await
}

/// 检查已缓存的 Netscape cookies 文件是否仍然有效（拒绝 BOM、缺失文件头或无有效 Cookie 行）。
fn is_valid_cached_netscape_cookies_file(
    content: &str,
    sanitizer: fn(&str) -> (String, usize),
) -> bool {
    if content.starts_with('\u{feff}') {
        return false;
    }
    let Some(first_line) = content.lines().next() else {
        return false;
    };
    let header = first_line.trim_end_matches('\r');
    let has_valid_header =
        header.starts_with("# Netscape HTTP Cookie File") || header.starts_with("# HTTP Cookie File");
    if !has_valid_header {
        return false;
    }
    sanitizer(content).1 > 0
}

/// 原子写入文本文件（同目录临时文件 + rename），避免并发读取到半写入或损坏的 cookies 副本。
async fn write_file_atomically(path: &std::path::Path, content: &str) -> Result<(), String> {
    let parent = path
        .parent()
        .ok_or_else(|| "无法确定 cookies 副本目录".to_string())?;
    let file_name = path
        .file_name()
        .and_then(|v| v.to_str())
        .unwrap_or("yt-dlp-cookies.txt");
    let temp_path = parent.join(format!(".{file_name}.{}.tmp", uuid::Uuid::new_v4()));
    tokio_fs::write(&temp_path, content)
        .await
        .map_err(|err| format!("写入 yt-dlp 临时 cookies.txt 失败: {err}"))?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(&temp_path, std::fs::Permissions::from_mode(0o600));
    }
    if let Err(_first_err) = tokio_fs::rename(&temp_path, path).await {
        // Windows 上目标文件可能被杀软或刚退出的 yt-dlp 短暂占用，短暂退避后重试一次，
        // 若仍失败则清理临时文件并降级直接覆盖写，避免偶发失败中断解析/下载。
        tokio::time::sleep(std::time::Duration::from_millis(80)).await;
        if tokio_fs::rename(&temp_path, path).await.is_err() {
            let _ = tokio_fs::remove_file(&temp_path).await;
            tokio_fs::write(path, content)
                .await
                .map_err(|err| format!("写入 yt-dlp 清洗 cookies.txt 失败: {err}"))?;
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                let _ = std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o600));
            }
        }
    }
    Ok(())
}

/// 清洗并缓存用于 `yt-dlp` 的站点 `cookies.txt` 副本。
async fn prepare_site_cookies_file_for_yt_dlp(
    cookie_path: &str,
    sanitizer: fn(&str) -> (String, usize),
) -> Result<String, String> {
    let trimmed = cookie_path.trim();
    if trimmed.is_empty() {
        return Ok(String::new());
    }

    let source_path = PathBuf::from(trimmed);
    if !tokio_fs::try_exists(&source_path)
        .await
        .map_err(|err| format!("检查 cookies.txt 失败: {err}"))?
    {
        return Ok(trimmed.to_string());
    }

    let content = tokio_fs::read_to_string(&source_path)
        .await
        .map_err(|err| format!("读取 cookies.txt 失败: {err}"))?;
    let (sanitized, valid_count) = sanitizer(&content);
    if valid_count == 0 {
        return Err("cookies.txt 不是有效的 Netscape 格式，无法用于 yt-dlp".to_string());
    }
    if sanitized == content {
        return Ok(trimmed.to_string());
    }

    tokio_fs::create_dir_all(app_state_dir())
        .await
        .map_err(|err| format!("创建应用目录失败: {err}"))?;
    let digest = format!("{:x}", md5::compute(trimmed.as_bytes()));
    let sanitized_path = app_state_dir().join(format!("yt-dlp-cookies-{digest}.txt"));
    // 若清洗后的副本已存在、修改时间不早于源文件且内容仍是有效的 Netscape 格式，则复用副本，
    // 避免覆盖 yt-dlp 在上一次运行中自动续期写回的最新 Cookie；
    // 若副本已损坏（如缺文件头、含 BOM 或并发写坏），则自动重新生成。
    if let (Ok(source_meta), Ok(sanitized_meta)) = (
        tokio_fs::metadata(&source_path).await,
        tokio_fs::metadata(&sanitized_path).await,
    ) {
        if let (Ok(source_mtime), Ok(sanitized_mtime)) =
            (source_meta.modified(), sanitized_meta.modified())
        {
            if sanitized_meta.len() > 0 && sanitized_mtime >= source_mtime {
                if let Ok(cached_content) = tokio_fs::read_to_string(&sanitized_path).await {
                    if is_valid_cached_netscape_cookies_file(&cached_content, sanitizer) {
                        return Ok(sanitized_path.to_string_lossy().to_string());
                    }
                }
            }
        }
    }
    write_file_atomically(&sanitized_path, &sanitized).await?;
    Ok(sanitized_path.to_string_lossy().to_string())
}

#[derive(Clone)]
struct SanitizedCookieRow {
    domain: String,
    include_subdomains: String,
    path: String,
    secure: String,
    expires: String,
    name: String,
    value: String,
}

enum SanitizedCookieLine {
    Cookie(SanitizedCookieRow),
}

#[cfg(test)]
pub(super) fn sanitize_youtube_cookies_file_for_yt_dlp(content: &str) -> String {
    sanitize_youtube_cookies_file_for_yt_dlp_with_count(content).0
}

#[cfg(test)]
pub(super) fn sanitize_bilibili_cookies_file_for_yt_dlp(content: &str) -> String {
    sanitize_bilibili_cookies_file_for_yt_dlp_with_count(content).0
}

/// 清洗 B 站 `cookies.txt` 并返回清洗结果与有效行数。
pub(in crate::app) fn sanitize_bilibili_cookies_file_for_yt_dlp_with_count(
    content: &str,
) -> (String, usize) {
    sanitize_cookies_file_for_yt_dlp_with_count(content, false)
}

/// 清洗 YouTube `cookies.txt` 并返回清洗结果与有效行数。
pub(in crate::app) fn sanitize_youtube_cookies_file_for_yt_dlp_with_count(
    content: &str,
) -> (String, usize) {
    sanitize_cookies_file_for_yt_dlp_with_count(content, true)
}

fn sanitize_cookies_file_for_yt_dlp_with_count(
    content: &str,
    normalize_youtube_rows: bool,
) -> (String, usize) {
    let mut lines = content
        .lines()
        .filter_map(parse_netscape_cookie_line_for_yt_dlp)
        .map(SanitizedCookieLine::Cookie)
        .collect::<Vec<_>>();

    if normalize_youtube_rows {
        normalize_youtube_cookie_rows_for_yt_dlp(&mut lines);
    }

    let valid_count = lines.len();
    let mut sanitized = String::from("# Netscape HTTP Cookie File\n");
    for line in lines {
        let SanitizedCookieLine::Cookie(row) = line;
        sanitized.push_str(
            &[
                row.domain,
                row.include_subdomains,
                row.path,
                row.secure,
                row.expires,
                row.name,
                row.value,
            ]
            .join("\t"),
        );
        sanitized.push('\n');
    }

    (sanitized, valid_count)
}

fn parse_netscape_cookie_line_for_yt_dlp(line: &str) -> Option<SanitizedCookieRow> {
    let trimmed = line.trim();
    if trimmed.is_empty() {
        return None;
    }
    if trimmed.starts_with('#') && !trimmed.starts_with("#HttpOnly_") {
        return None;
    }

    let raw_parts = if line.contains('\t') {
        let parts = line.splitn(7, '\t').collect::<Vec<_>>();
        if parts.len() == 7 {
            parts
        } else {
            return None;
        }
    } else {
        // 按顺序跳过前 6 个空白分隔字段的字节偏移，避免 line.find(parts[6]) 在值为 "1"/"0"/"/"/"TRUE" 时命中前序字段
        let mut cursor = 0usize;
        let mut fields = Vec::with_capacity(7);
        for _ in 0..6 {
            let rest = &line[cursor..];
            let ws_len = rest.len() - rest.trim_start().len();
            let field_start = cursor + ws_len;
            let field_len = line[field_start..]
                .find(char::is_whitespace)
                .unwrap_or(line.len() - field_start);
            if field_len == 0 {
                return None;
            }
            fields.push(&line[field_start..field_start + field_len]);
            cursor = field_start + field_len;
        }
        let value_rest = line[cursor..].trim_start();
        if value_rest.is_empty() {
            return None;
        }
        fields.push(value_rest);
        fields
    };

    let domain_has_http_only_prefix = raw_parts[0].trim_start().starts_with("#HttpOnly_");
    let raw_domain = raw_parts[0].trim().trim_start_matches("#HttpOnly_");
    let domain = sanitize_cookie_domain(raw_domain)?;
    let include_subdomains = sanitize_netscape_bool_token(raw_parts[1])?;
    let path = sanitize_cookie_path(raw_parts[2])?;
    let secure = sanitize_netscape_bool_token(raw_parts[3])?;
    let expires = sanitize_netscape_expiry_token(raw_parts[4])?;
    let name = sanitize_cookie_token(raw_parts[5])?;
    let value = sanitize_cookie_value(raw_parts[6])?;

    let domain = if domain_has_http_only_prefix {
        format!("#HttpOnly_{domain}")
    } else {
        domain.to_string()
    };

    Some(SanitizedCookieRow {
        domain,
        include_subdomains,
        path: path.to_string(),
        secure,
        expires,
        name: name.to_string(),
        value,
    })
}

fn sanitize_netscape_bool_token(value: &str) -> Option<String> {
    match value.trim().to_ascii_uppercase().as_str() {
        "TRUE" => Some("TRUE".to_string()),
        "FALSE" => Some("FALSE".to_string()),
        _ => None,
    }
}

fn sanitize_netscape_expiry_token(value: &str) -> Option<String> {
    let trimmed = value.trim();
    if trimmed.is_empty() || contains_invalid_cookie_chars(trimmed) {
        return None;
    }
    let parsed = trimmed.parse::<i64>().ok()?;
    Some(parsed.max(0).to_string())
}

/// 判断被剥离的前缀是否像 Chromium 解密残留的噪声字节文本。
///
/// 正常 Google / YouTube Cookie 值仅由字母、数字及少量常见符号（`-_./=:+` 等）组成；
/// 只有当前缀中包含明显异常字符（如引号、尖括号、括号、空格等）时，才认为它是损坏前缀，
/// 避免把正常的同名 Cookie 值误截断。
fn looks_like_corrupted_cookie_prefix(prefix: &str) -> bool {
    prefix.chars().any(|ch| {
        !(ch.is_ascii_alphanumeric()
            || matches!(ch, '-' | '_' | '.' | '/' | '=' | ':' | '+' | ',' | ';'))
    })
}

/// 对同名的 YouTube Cookie 行做值归一化处理。
///
/// 某些 WebView/浏览器导出的同名 Cookie 会带有噪声前缀，但共享稳定后缀。
/// 这里仅在确认前缀包含异常噪声字符时，才通过共享后缀剥离前缀，避免误伤正常 Cookie。
fn normalize_youtube_cookie_rows_for_yt_dlp(lines: &mut [SanitizedCookieLine]) {
    use std::collections::HashMap;

    let mut grouped_values = HashMap::<String, Vec<String>>::new();
    for line in lines.iter() {
        let SanitizedCookieLine::Cookie(row) = line;
        grouped_values
            .entry(row.name.to_ascii_lowercase())
            .or_default()
            .push(row.value.clone());
    }

    let normalized_suffixes = grouped_values
        .into_iter()
        .filter_map(|(name, values)| {
            let suffix = longest_shared_cookie_suffix(&values);
            if suffix.len() >= 16 {
                Some((name, suffix))
            } else {
                None
            }
        })
        .collect::<HashMap<_, _>>();

    for line in lines.iter_mut() {
        let SanitizedCookieLine::Cookie(row) = line;
        let key = row.name.to_ascii_lowercase();
        let Some(shared_suffix) = normalized_suffixes.get(&key) else {
            continue;
        };
        if row.value.len() > shared_suffix.len() && row.value.ends_with(shared_suffix) {
            let prefix = &row.value[..row.value.len() - shared_suffix.len()];
            if looks_like_corrupted_cookie_prefix(prefix) {
                row.value = shared_suffix.clone();
            }
        }
    }
}

/// 计算一组 Cookie 值之间最长的公共后缀。
fn longest_shared_cookie_suffix(values: &[String]) -> String {
    let mut best = String::new();
    for (index, left) in values.iter().enumerate() {
        for right in values.iter().skip(index + 1) {
            let suffix = shared_cookie_suffix(left, right);
            if suffix.len() > best.len() {
                best = suffix;
            }
        }
    }
    best
}

/// 计算两个字符串共享的最长后缀。
fn shared_cookie_suffix(left: &str, right: &str) -> String {
    let matched = left
        .chars()
        .rev()
        .zip(right.chars().rev())
        .take_while(|(a, b)| a == b)
        .map(|(ch, _)| ch)
        .collect::<Vec<_>>();
    matched.into_iter().rev().collect()
}

/// 对 `name=value` 形式的 YouTube Cookie 列表做归一化处理。
pub(super) fn normalize_youtube_cookie_pairs(
    pairs: Vec<(String, String)>,
) -> Vec<(String, String)> {
    use std::collections::HashMap;

    let mut grouped_values = HashMap::<String, Vec<String>>::new();
    for (name, value) in &pairs {
        grouped_values
            .entry(name.to_ascii_lowercase())
            .or_default()
            .push(value.clone());
    }

    let normalized_suffixes = grouped_values
        .into_iter()
        .filter_map(|(name, values)| {
            let suffix = longest_shared_cookie_suffix(&values);
            if suffix.len() >= 16 {
                Some((name, suffix))
            } else {
                None
            }
        })
        .collect::<HashMap<_, _>>();

    pairs
        .into_iter()
        .map(|(name, value)| {
            let lower_name = name.to_ascii_lowercase();
            let normalized_value = normalized_suffixes
                .get(&lower_name)
                .filter(|suffix| {
                    value.len() > suffix.len()
                        && value.ends_with(suffix.as_str())
                        && looks_like_corrupted_cookie_prefix(
                            &value[..value.len() - suffix.len()],
                        )
                })
                .cloned()
                .unwrap_or(value);
            (name, normalized_value)
        })
        .collect()
}

/// 判断某个 Cookie 域名是否属于 YouTube 登录同步允许的范围。
pub(super) fn is_supported_youtube_cookie_domain(domain: &str) -> bool {
    let domain = domain.trim().trim_start_matches('.').to_ascii_lowercase();
    domain == "youtube.com"
        || domain.ends_with(".youtube.com")
        || domain == "google.com"
        || domain.ends_with(".google.com")
        || domain == "googleapis.com"
        || domain.ends_with(".googleapis.com")
        || domain == "googlevideo.com"
        || domain.ends_with(".googlevideo.com")
        || domain == "ytimg.com"
        || domain.ends_with(".ytimg.com")
        || domain == "ggpht.com"
        || domain.ends_with(".ggpht.com")
}

/// 校验并清洗 Cookie 域名字段。
pub(super) fn sanitize_cookie_domain(value: &str) -> Option<&str> {
    let trimmed = value.trim();
    if trimmed.is_empty() || contains_invalid_cookie_chars(trimmed) {
        return None;
    }
    Some(trimmed)
}

/// 校验并清洗 Cookie 路径字段。
pub(super) fn sanitize_cookie_path(value: &str) -> Option<&str> {
    let trimmed = value.trim();
    if trimmed.is_empty() || contains_invalid_cookie_chars(trimmed) {
        return None;
    }
    Some(trimmed)
}

/// 校验并清洗 Cookie 名称等 token 字段。
pub(super) fn sanitize_cookie_token(value: &str) -> Option<&str> {
    let trimmed = value.trim();
    if trimmed.is_empty() || contains_invalid_cookie_chars(trimmed) {
        return None;
    }
    Some(trimmed)
}

/// 清洗 Cookie 值，去除控制字符和超出 Latin-1 的字符。
pub(super) fn sanitize_cookie_value(value: &str) -> Option<String> {
    let trimmed = value.trim();
    if trimmed.is_empty() {
        return None;
    }

    let filtered = trimmed
        .chars()
        .filter(|ch| !ch.is_control() && (*ch as u32) <= 0xFF)
        .collect::<String>();
    if filtered.is_empty() {
        return None;
    }
    Some(filtered)
}

/// 判断字符串中是否包含 Cookie 不应出现的控制字符。
pub(super) fn contains_invalid_cookie_chars(value: &str) -> bool {
    value.chars().any(|ch| ch.is_control())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn is_valid_cached_netscape_cookies_file_validates_header_bom_and_rows() {
        let valid = "# Netscape HTTP Cookie File\n.youtube.com\tTRUE\t/\tTRUE\t1893456000\tSID\tabc123\n";
        assert!(is_valid_cached_netscape_cookies_file(
            valid,
            sanitize_youtube_cookies_file_for_yt_dlp_with_count
        ));

        let valid_short_header =
            "# HTTP Cookie File\n.youtube.com\tTRUE\t/\tTRUE\t1893456000\tSID\tabc123\n";
        assert!(is_valid_cached_netscape_cookies_file(
            valid_short_header,
            sanitize_youtube_cookies_file_for_yt_dlp_with_count
        ));

        // UTF-8 BOM 会导致 yt-dlp 报 does not look like a Netscape format cookies file
        let with_bom = format!("\u{feff}{valid}");
        assert!(!is_valid_cached_netscape_cookies_file(
            &with_bom,
            sanitize_youtube_cookies_file_for_yt_dlp_with_count
        ));

        // 缺少 Netscape 文件头
        let no_header = ".youtube.com\tTRUE\t/\tTRUE\t1893456000\tSID\tabc123\n";
        assert!(!is_valid_cached_netscape_cookies_file(
            no_header,
            sanitize_youtube_cookies_file_for_yt_dlp_with_count
        ));

        // 非 Netscape 内容（如 HTML 或截断文件）
        assert!(!is_valid_cached_netscape_cookies_file(
            "<html>error</html>",
            sanitize_youtube_cookies_file_for_yt_dlp_with_count
        ));
        assert!(!is_valid_cached_netscape_cookies_file(
            "# Netscape HTTP Cookie File\n",
            sanitize_youtube_cookies_file_for_yt_dlp_with_count
        ));
    }

    #[tokio::test]
    async fn write_file_atomically_creates_and_replaces_existing_file() {
        let dir = std::env::temp_dir().join(format!(
            "yb_cookie_atomic_test_{}",
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        tokio_fs::create_dir_all(&dir).await.unwrap();
        let target = dir.join("yt-dlp-cookies-test.txt");
        write_file_atomically(&target, "# Netscape HTTP Cookie File\nfirst\n")
            .await
            .unwrap();
        assert_eq!(
            tokio_fs::read_to_string(&target).await.unwrap(),
            "# Netscape HTTP Cookie File\nfirst\n"
        );
        write_file_atomically(&target, "# Netscape HTTP Cookie File\nsecond\n")
            .await
            .unwrap();
        assert_eq!(
            tokio_fs::read_to_string(&target).await.unwrap(),
            "# Netscape HTTP Cookie File\nsecond\n"
        );
        let _ = tokio_fs::remove_dir_all(&dir).await;
    }

    #[test]
    fn parse_netscape_cookie_line_whitespace_preserves_value_matching_earlier_tokens() {
        let row_one = parse_netscape_cookie_line_for_yt_dlp(
            ".youtube.com TRUE / TRUE 1893456000 PREF 1",
        )
        .expect("should parse whitespace row with value '1'");
        assert_eq!(row_one.name, "PREF");
        assert_eq!(row_one.value, "1");

        let row_slash = parse_netscape_cookie_line_for_yt_dlp(
            ".youtube.com TRUE / TRUE 1893456000 PATH_TEST /",
        )
        .expect("should parse whitespace row with value '/'");
        assert_eq!(row_slash.name, "PATH_TEST");
        assert_eq!(row_slash.value, "/");
    }

    #[tokio::test]
    async fn write_file_atomically_handles_concurrent_writes_and_sets_unix_mode() {
        let dir = std::env::temp_dir().join(format!(
            "yb_cookie_atomic_concurrent_{}",
            uuid::Uuid::new_v4()
        ));
        tokio_fs::create_dir_all(&dir).await.unwrap();
        let target = dir.join("yt-dlp-cookies-concurrent.txt");

        let mut handles = Vec::new();
        for idx in 0..8usize {
            let path = target.clone();
            handles.push(tokio::spawn(async move {
                write_file_atomically(
                    &path,
                    &format!("# Netscape HTTP Cookie File\nwriter-{idx}\n"),
                )
                .await
            }));
        }
        for handle in handles {
            handle.await.unwrap().unwrap();
        }
        let content = tokio_fs::read_to_string(&target).await.unwrap();
        assert!(content.starts_with("# Netscape HTTP Cookie File\nwriter-"));

        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = std::fs::metadata(&target).unwrap().permissions().mode() & 0o777;
            assert_eq!(mode, 0o600);
        }

        let _ = tokio_fs::remove_dir_all(&dir).await;
    }
}
