use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use chrono::Local;
use serde::Serialize;
use serde_json::Value as JsonValue;

use crate::app::runtime::sanitize_command_for_log;
use crate::app::yb_root_dir;

const MAX_CRASH_LOGS_TO_KEEP: usize = 20;
const MAX_DIAGNOSTIC_DAILY_LOGS: usize = 7;
const MAX_DIAGNOSTIC_CRASH_LOGS: usize = 10;
const MAX_DAILY_LOG_BYTES_PER_FILE: usize = 2 * 1024 * 1024;
const MAX_CRASH_LOG_BYTES_PER_FILE: usize = 512 * 1024;
const REDACTED_PLACEHOLDER: &str = "***REDACTED***";

static PANIC_HOOK_GUARD: AtomicBool = AtomicBool::new(false);
static PANIC_HOOK_INSTALLED: AtomicBool = AtomicBool::new(false);

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub(in crate::app) struct DiagnosticBundleResult {
    pub path: String,
    pub file_count: usize,
    pub crash_log_count: usize,
    pub size_bytes: u64,
}

/// 返回崩溃日志目录路径（`<yb_root_dir>/logs/crashes`）。
pub(in crate::app) fn crash_logs_dir() -> Result<PathBuf, String> {
    Ok(yb_root_dir()?.join("logs").join("crashes"))
}

/// 将单次崩溃报告写入指定目录，并清理超出保留上限的历史 `.log` 文件。
pub(super) fn write_crash_report_to_dir(
    crashes_dir: &Path,
    report: &str,
    max_keep: usize,
) -> Result<PathBuf, String> {
    std::fs::create_dir_all(crashes_dir)
        .map_err(|err| format!("创建崩溃日志目录失败: {err}"))?;

    let now = Local::now();
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.subsec_nanos())
        .unwrap_or(0);
    let file_path = crashes_dir.join(format!(
        "crash-{}-{nanos:09}.log",
        now.format("%Y%m%d-%H%M%S")
    ));
    std::fs::write(&file_path, report.as_bytes())
        .map_err(|err| format!("写入崩溃日志失败: {err}"))?;

    if max_keep > 0 {
        let mut crash_files = list_sorted_log_files(crashes_dir);
        // list_sorted_log_files returns newest-first; remove everything after max_keep.
        if crash_files.len() > max_keep {
            for old_path in crash_files.drain(max_keep..) {
                let _ = std::fs::remove_file(old_path);
            }
        }
    }

    Ok(file_path)
}

/// 安装轻量全局 panic hook，将未捕获异常与回溯栈落盘到崩溃日志目录（幂等且防重入）。
pub(in crate::app) fn install_panic_hook() {
    if PANIC_HOOK_INSTALLED
        .compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst)
        .is_err()
    {
        return;
    }

    let previous_hook = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        if PANIC_HOOK_GUARD
            .compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst)
            .is_ok()
        {
            let thread_name = std::thread::current()
                .name()
                .unwrap_or("unnamed")
                .to_string();
            let payload = if let Some(s) = info.payload().downcast_ref::<&str>() {
                (*s).to_string()
            } else if let Some(s) = info.payload().downcast_ref::<String>() {
                s.clone()
            } else {
                "<non-string panic payload>".to_string()
            };
            let location = info
                .location()
                .map(|loc| format!("{}:{}:{}", loc.file(), loc.line(), loc.column()))
                .unwrap_or_else(|| "<unknown>".to_string());
            let backtrace = std::backtrace::Backtrace::force_capture();
            let report = format!(
                "timestamp: {}\napp_version: {}\nos: {}\narch: {}\nthread: {}\nlocation: {}\npayload: {}\n\nbacktrace:\n{}\n",
                Local::now().format("%Y-%m-%d %H:%M:%S%.3f %z"),
                env!("CARGO_PKG_VERSION"),
                std::env::consts::OS,
                std::env::consts::ARCH,
                thread_name,
                location,
                sanitize_log_text_for_diagnostics(&payload),
                backtrace
            );

            if let Ok(dir) = crash_logs_dir() {
                let _ = write_crash_report_to_dir(&dir, &report, MAX_CRASH_LOGS_TO_KEEP);
            }
            PANIC_HOOK_GUARD.store(false, Ordering::SeqCst);
        }

        previous_hook(info);
    }));
}

fn should_redact_settings_key(key: &str, value: &JsonValue) -> bool {
    if !matches!(value, JsonValue::String(s) if !s.trim().is_empty()) {
        return false;
    }
    let lower = key.to_ascii_lowercase();
    if lower.contains("password")
        || lower.contains("secret")
        || lower.contains("credential")
        || lower.contains("sessdata")
        || lower.contains("bili_jct")
        || lower.contains("authorization")
    {
        return true;
    }
    if lower.contains("token") {
        return true;
    }
    if lower.contains("cookie")
        && !(lower.ends_with("mode")
            || lower.ends_with("frombrowser")
            || lower.ends_with("frombrowserprofile"))
    {
        return true;
    }
    false
}

fn sanitize_json_value(value: &mut JsonValue) {
    match value {
        JsonValue::Object(map) => {
            for (key, child) in map.iter_mut() {
                if should_redact_settings_key(key, child) {
                    *child = JsonValue::String(REDACTED_PLACEHOLDER.to_string());
                } else {
                    sanitize_json_value(child);
                }
            }
        }
        JsonValue::Array(items) => {
            for item in items.iter_mut() {
                sanitize_json_value(item);
            }
        }
        JsonValue::String(text) => {
            let lower = text.to_ascii_lowercase();
            if text.contains("://")
                || lower.contains("cookie:")
                || lower.contains("authorization:")
                || lower.contains("sessdata=")
                || lower.contains("refresh_token")
            {
                *text = sanitize_log_text_for_diagnostics(text);
            }
        }
        _ => {}
    }
}

/// 对 `settings.json` 内容脱敏（隐藏密码、密钥、Token、Cookie 文件路径及代理凭证，保留模式开关）。
pub(super) fn sanitize_settings_json_for_diagnostics(raw: &str) -> String {
    let Ok(mut parsed) = serde_json::from_str::<JsonValue>(raw) else {
        return sanitize_log_text_for_diagnostics(raw);
    };
    sanitize_json_value(&mut parsed);
    serde_json::to_string_pretty(&parsed).unwrap_or_else(|_| "{}".to_string())
}

fn mask_header_like_secret(line: &str, header_prefix: &str) -> String {
    let lower = line.to_ascii_lowercase();
    let prefix_lower = header_prefix.to_ascii_lowercase();
    if let Some(pos) = lower.find(&prefix_lower) {
        let end = pos + header_prefix.len();
        return format!("{}{}", &line[..end], REDACTED_PLACEHOLDER);
    }
    line.to_string()
}

fn mask_key_value_secret(line: &str, key_name: &str) -> String {
    let lower = line.to_ascii_lowercase();
    let needle = format!("{}=", key_name.to_ascii_lowercase());
    let mut output = String::with_capacity(line.len());
    let mut cursor = 0usize;
    while cursor < line.len() {
        let Some(rel) = lower[cursor..].find(&needle) else {
            output.push_str(&line[cursor..]);
            break;
        };
        let value_start = cursor + rel + needle.len();
        output.push_str(&line[cursor..value_start]);
        let rest = &line[value_start..];
        let value_len = rest
            .find(|ch: char| ch.is_whitespace() || ch == ';' || ch == '&' || ch == ',' || ch == '"' || ch == '\'')
            .unwrap_or(rest.len());
        output.push_str(REDACTED_PLACEHOLDER);
        cursor = value_start + value_len;
    }
    output
}

fn mask_json_key_secret(line: &str, key_name: &str) -> String {
    let lower = line.to_ascii_lowercase();
    let needle = format!("\"{}\"", key_name.to_ascii_lowercase());
    let mut output = String::with_capacity(line.len());
    let mut cursor = 0usize;
    while cursor < line.len() {
        let Some(rel) = lower[cursor..].find(&needle) else {
            output.push_str(&line[cursor..]);
            break;
        };
        let after_key = cursor + rel + needle.len();
        let rest_after_key = &line[after_key..];
        let Some(colon_rel) = rest_after_key.find(':') else {
            output.push_str(&line[cursor..after_key]);
            cursor = after_key;
            continue;
        };
        if !rest_after_key[..colon_rel].trim().is_empty() {
            output.push_str(&line[cursor..after_key]);
            cursor = after_key;
            continue;
        }
        let after_colon = after_key + colon_rel + 1;
        let ws_len = line[after_colon..]
            .len()
            .saturating_sub(line[after_colon..].trim_start().len());
        let val_start = after_colon + ws_len;
        if !line[val_start..].starts_with('"') {
            output.push_str(&line[cursor..val_start]);
            cursor = val_start;
            continue;
        }
        let inner_start = val_start + 1;
        let inner_len = line[inner_start..]
            .find('"')
            .unwrap_or(line.len() - inner_start);
        output.push_str(&line[cursor..inner_start]);
        output.push_str(REDACTED_PLACEHOLDER);
        cursor = inner_start + inner_len;
    }
    output
}

/// 对日志文本脱敏，隐藏代理 URL 中的密码以及常见 Cookie / Authorization 字段。
pub(super) fn sanitize_log_text_for_diagnostics(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    for (index, line) in raw.lines().enumerate() {
        if index > 0 {
            out.push('\n');
        }
        let mut sanitized = sanitize_command_for_log(line);
        sanitized = mask_header_like_secret(&sanitized, "Authorization:");
        sanitized = mask_header_like_secret(&sanitized, "Cookie:");
        sanitized = mask_header_like_secret(&sanitized, "Set-Cookie:");
        sanitized = mask_key_value_secret(&sanitized, "SESSDATA");
        sanitized = mask_key_value_secret(&sanitized, "bili_jct");
        sanitized = mask_key_value_secret(&sanitized, "DedeUserID");
        sanitized = mask_key_value_secret(&sanitized, "DedeUserID__ckMd5");
        sanitized = mask_key_value_secret(&sanitized, "refresh_token");
        sanitized = mask_key_value_secret(&sanitized, "SAPISID");
        sanitized = mask_key_value_secret(&sanitized, "__Secure-1PSID");
        sanitized = mask_key_value_secret(&sanitized, "__Secure-3PSID");
        sanitized = mask_key_value_secret(&sanitized, "__Secure-1PSIDTS");
        sanitized = mask_key_value_secret(&sanitized, "__Secure-3PSIDTS");
        sanitized = mask_key_value_secret(&sanitized, "LOGIN_INFO");
        sanitized = mask_key_value_secret(&sanitized, "HSID");
        sanitized = mask_key_value_secret(&sanitized, "SSID");
        sanitized = mask_key_value_secret(&sanitized, "APISID");
        sanitized = mask_key_value_secret(&sanitized, "SID");
        sanitized = mask_json_key_secret(&sanitized, "refresh_token");
        out.push_str(&sanitized);
    }
    out
}

/// 计算 IEEE 802.3 CRC-32 校验值（用于标准 ZIP 归档）。
fn crc32_ieee(bytes: &[u8]) -> u32 {
    let mut crc: u32 = 0xFFFF_FFFF;
    for &byte in bytes {
        crc ^= u32::from(byte);
        for _ in 0..8 {
            if (crc & 1) != 0 {
                crc = (crc >> 1) ^ 0xEDB8_8320;
            } else {
                crc >>= 1;
            }
        }
    }
    !crc
}

/// 生成零依赖的标准 PKZIP（STORE 方法 + UTF-8 标志）字节流。
pub(super) fn build_stored_zip_archive(entries: &[(&str, &[u8])]) -> Vec<u8> {
    let mut archive = Vec::new();
    let mut central_dir = Vec::new();
    const UTF8_FLAG: u16 = 0x0800;

    for &(name, data) in entries {
        let name_bytes = name.as_bytes();
        let crc = crc32_ieee(data);
        let size = u32::try_from(data.len()).unwrap_or(u32::MAX);
        let local_header_offset = u32::try_from(archive.len()).unwrap_or(u32::MAX);

        // Local file header (30 bytes + file name)
        archive.extend_from_slice(&0x0403_4b50u32.to_le_bytes());
        archive.extend_from_slice(&20u16.to_le_bytes()); // version needed
        archive.extend_from_slice(&UTF8_FLAG.to_le_bytes());
        archive.extend_from_slice(&0u16.to_le_bytes()); // compression method: STORE
        archive.extend_from_slice(&0u16.to_le_bytes()); // mod time
        archive.extend_from_slice(&0u16.to_le_bytes()); // mod date
        archive.extend_from_slice(&crc.to_le_bytes());
        archive.extend_from_slice(&size.to_le_bytes());
        archive.extend_from_slice(&size.to_le_bytes());
        archive.extend_from_slice(&(name_bytes.len() as u16).to_le_bytes());
        archive.extend_from_slice(&0u16.to_le_bytes()); // extra len
        archive.extend_from_slice(name_bytes);
        archive.extend_from_slice(data);

        // Central directory header (46 bytes + file name)
        central_dir.extend_from_slice(&0x0201_4b50u32.to_le_bytes());
        central_dir.extend_from_slice(&20u16.to_le_bytes()); // version made by
        central_dir.extend_from_slice(&20u16.to_le_bytes()); // version needed
        central_dir.extend_from_slice(&UTF8_FLAG.to_le_bytes());
        central_dir.extend_from_slice(&0u16.to_le_bytes()); // method: STORE
        central_dir.extend_from_slice(&0u16.to_le_bytes()); // mod time
        central_dir.extend_from_slice(&0u16.to_le_bytes()); // mod date
        central_dir.extend_from_slice(&crc.to_le_bytes());
        central_dir.extend_from_slice(&size.to_le_bytes());
        central_dir.extend_from_slice(&size.to_le_bytes());
        central_dir.extend_from_slice(&(name_bytes.len() as u16).to_le_bytes());
        central_dir.extend_from_slice(&0u16.to_le_bytes()); // extra len
        central_dir.extend_from_slice(&0u16.to_le_bytes()); // comment len
        central_dir.extend_from_slice(&0u16.to_le_bytes()); // disk number
        central_dir.extend_from_slice(&0u16.to_le_bytes()); // internal attrs
        central_dir.extend_from_slice(&0u32.to_le_bytes()); // external attrs
        central_dir.extend_from_slice(&local_header_offset.to_le_bytes());
        central_dir.extend_from_slice(name_bytes);
    }

    let cd_offset = u32::try_from(archive.len()).unwrap_or(u32::MAX);
    let cd_size = u32::try_from(central_dir.len()).unwrap_or(u32::MAX);
    let entry_count = u16::try_from(entries.len()).unwrap_or(u16::MAX);

    archive.extend_from_slice(&central_dir);
    // End of central directory record (22 bytes)
    archive.extend_from_slice(&0x0605_4b50u32.to_le_bytes());
    archive.extend_from_slice(&0u16.to_le_bytes()); // disk number
    archive.extend_from_slice(&0u16.to_le_bytes()); // cd start disk
    archive.extend_from_slice(&entry_count.to_le_bytes());
    archive.extend_from_slice(&entry_count.to_le_bytes());
    archive.extend_from_slice(&cd_size.to_le_bytes());
    archive.extend_from_slice(&cd_offset.to_le_bytes());
    archive.extend_from_slice(&0u16.to_le_bytes()); // comment len

    archive
}

#[cfg(test)]
pub(super) fn list_zip_entry_names(archive: &[u8]) -> Result<Vec<String>, String> {
    if archive.len() < 22 {
        return Err("ZIP 数据过短".to_string());
    }
    let eocd_sig = 0x0605_4b50u32.to_le_bytes();
    let eocd_pos = archive
        .windows(4)
        .rposition(|w| w == eocd_sig)
        .ok_or_else(|| "未找到 EOCD".to_string())?;
    if eocd_pos + 22 > archive.len() {
        return Err("EOCD 结构不完整".to_string());
    }
    let entry_count = u16::from_le_bytes([archive[eocd_pos + 10], archive[eocd_pos + 11]]) as usize;
    let cd_offset = u32::from_le_bytes([
        archive[eocd_pos + 16],
        archive[eocd_pos + 17],
        archive[eocd_pos + 18],
        archive[eocd_pos + 19],
    ]) as usize;

    let mut pos = cd_offset;
    let mut names = Vec::with_capacity(entry_count);
    for _ in 0..entry_count {
        if pos + 46 > archive.len() {
            return Err("中央目录头越界".to_string());
        }
        let sig = u32::from_le_bytes([archive[pos], archive[pos + 1], archive[pos + 2], archive[pos + 3]]);
        if sig != 0x0201_4b50 {
            return Err("中央目录签名错误".to_string());
        }
        let name_len = u16::from_le_bytes([archive[pos + 28], archive[pos + 29]]) as usize;
        let extra_len = u16::from_le_bytes([archive[pos + 30], archive[pos + 31]]) as usize;
        let comment_len = u16::from_le_bytes([archive[pos + 32], archive[pos + 33]]) as usize;
        let name_start = pos + 46;
        let name_end = name_start + name_len;
        if name_end > archive.len() {
            return Err("文件名越界".to_string());
        }
        names.push(String::from_utf8_lossy(&archive[name_start..name_end]).to_string());
        pos = name_end + extra_len + comment_len;
    }
    Ok(names)
}

fn list_sorted_log_files(dir: &Path) -> Vec<PathBuf> {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut files: Vec<PathBuf> = entries
        .flatten()
        .map(|entry| entry.path())
        .filter(|path| path.is_file() && path.extension().and_then(|e| e.to_str()) == Some("log"))
        .collect();
    files.sort_by(|a, b| b.file_name().cmp(&a.file_name()));
    files
}

fn read_text_tail_capped(path: &Path, max_bytes: usize) -> Result<String, String> {
    use std::io::{Read, Seek, SeekFrom};
    let mut file = std::fs::File::open(path)
        .map_err(|err| format!("读取日志文件失败 [{}]: {err}", path.to_string_lossy()))?;
    let total_len = file
        .metadata()
        .map_err(|err| format!("读取日志元数据失败 [{}]: {err}", path.to_string_lossy()))?
        .len();
    if total_len <= max_bytes as u64 {
        let mut bytes = Vec::with_capacity(total_len as usize);
        file.read_to_end(&mut bytes)
            .map_err(|err| format!("读取日志文件失败 [{}]: {err}", path.to_string_lossy()))?;
        return Ok(String::from_utf8_lossy(&bytes).to_string());
    }
    let truncated_bytes = total_len - max_bytes as u64;
    file.seek(SeekFrom::End(-(max_bytes as i64)))
        .map_err(|err| format!("定位日志文件尾部失败 [{}]: {err}", path.to_string_lossy()))?;
    let mut slice = Vec::with_capacity(max_bytes);
    file.read_to_end(&mut slice)
        .map_err(|err| format!("读取日志文件尾部失败 [{}]: {err}", path.to_string_lossy()))?;
    // 跳过起始的 UTF-8 续字节，避免截断在多字节字符中间导致乱码。
    let mut start = 0usize;
    while start < slice.len() && (slice[start] & 0xC0) == 0x80 {
        start += 1;
    }
    Ok(format!(
        "...[已截断前 {truncated_bytes} 字节]...\n{}",
        String::from_utf8_lossy(&slice[start..])
    ))
}

/// 在指定应用数据根目录与输出目录间打包生成脱敏后的诊断 ZIP 包。
pub(super) fn create_diagnostic_bundle_in_dir(
    root_dir: &Path,
    output_dir: &Path,
) -> Result<DiagnosticBundleResult, String> {
    std::fs::create_dir_all(output_dir)
        .map_err(|err| format!("创建诊断包输出目录失败: {err}"))?;

    let mut owned_entries: Vec<(String, Vec<u8>)> = Vec::new();

    let logs_dir = root_dir.join("logs");
    let crashes_dir = logs_dir.join("crashes");
    let daily_logs: Vec<PathBuf> = list_sorted_log_files(&logs_dir)
        .into_iter()
        .take(MAX_DIAGNOSTIC_DAILY_LOGS)
        .collect();
    let crash_logs: Vec<PathBuf> = list_sorted_log_files(&crashes_dir)
        .into_iter()
        .take(MAX_DIAGNOSTIC_CRASH_LOGS)
        .collect();

    let env_json = serde_json::to_string_pretty(&serde_json::json!({
        "appVersion": env!("CARGO_PKG_VERSION"),
        "os": std::env::consts::OS,
        "arch": std::env::consts::ARCH,
        "exportedAt": Local::now().format("%Y-%m-%d %H:%M:%S %z").to_string(),
        "dailyLogCount": daily_logs.len(),
        "crashLogCount": crash_logs.len(),
    }))
    .unwrap_or_else(|_| "{}".to_string());
    owned_entries.push(("environment.json".to_string(), env_json.into_bytes()));

    let settings_path = root_dir.join("settings.json");
    if let Ok(raw_settings) = std::fs::read_to_string(&settings_path) {
        let sanitized = sanitize_settings_json_for_diagnostics(&raw_settings);
        owned_entries.push(("settings.sanitized.json".to_string(), sanitized.into_bytes()));
    }

    let manifest_path = root_dir.join("history").join("tool_versions.json");
    if let Ok(raw_manifest) = std::fs::read_to_string(&manifest_path) {
        owned_entries.push(("tool_versions.json".to_string(), raw_manifest.into_bytes()));
    }

    for path in &daily_logs {
        if let (Some(name), Ok(content)) = (
            path.file_name().and_then(|n| n.to_str()),
            read_text_tail_capped(path, MAX_DAILY_LOG_BYTES_PER_FILE),
        ) {
            let sanitized = sanitize_log_text_for_diagnostics(&content);
            owned_entries.push((format!("logs/{name}"), sanitized.into_bytes()));
        }
    }

    for path in &crash_logs {
        if let (Some(name), Ok(content)) = (
            path.file_name().and_then(|n| n.to_str()),
            read_text_tail_capped(path, MAX_CRASH_LOG_BYTES_PER_FILE),
        ) {
            let sanitized = sanitize_log_text_for_diagnostics(&content);
            owned_entries.push((format!("crashes/{name}"), sanitized.into_bytes()));
        }
    }

    let borrowed: Vec<(&str, &[u8])> = owned_entries
        .iter()
        .map(|(name, bytes)| (name.as_str(), bytes.as_slice()))
        .collect();
    let archive = build_stored_zip_archive(&borrowed);

    let bundle_path = output_dir.join(format!(
        "yb-down-diagnostics-{}.zip",
        Local::now().format("%Y%m%d-%H%M%S")
    ));
    std::fs::write(&bundle_path, &archive)
        .map_err(|err| format!("写入诊断包失败: {err}"))?;

    Ok(DiagnosticBundleResult {
        path: bundle_path.to_string_lossy().to_string(),
        file_count: owned_entries.len(),
        crash_log_count: crash_logs.len(),
        size_bytes: archive.len() as u64,
    })
}

/// 一键导出脱敏后的诊断包（含环境信息、脱敏配置、工具版本清单、近期日志与崩溃报告）。
#[tauri::command]
pub(in crate::app) async fn export_diagnostic_bundle() -> Result<DiagnosticBundleResult, String> {
    let root_dir = yb_root_dir()?;
    let output_dir = dirs::download_dir().unwrap_or_else(|| root_dir.join("diagnostics"));
    tokio::task::spawn_blocking(move || create_diagnostic_bundle_in_dir(&root_dir, &output_dir))
        .await
        .map_err(|err| format!("导出诊断包线程失败: {err}"))?
}

#[cfg(test)]
mod tests {
    use super::*;

    fn make_temp_dir(prefix: &str) -> PathBuf {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let dir = std::env::temp_dir().join(format!("{prefix}-{}-{nanos}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("create temp dir");
        dir
    }

    #[test]
    fn write_crash_report_to_dir_writes_and_prunes_oldest_reports() {
        let dir = make_temp_dir("yb-down-crash-prune");
        for i in 0..5 {
            write_crash_report_to_dir(&dir, &format!("panic #{i}"), 3).expect("write report");
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        let remaining = list_sorted_log_files(&dir);
        assert_eq!(remaining.len(), 3);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn sanitize_settings_and_logs_redacts_secrets_and_preserves_modes() {
        let settings_raw = r#"{
            "proxyMode": "https",
            "httpsProxyPassword": "my-secret-password",
            "biliCookieMode": "browser",
            "youtubeCookiesFile": "/Users/demo/cookies.txt",
            "youtubePoTokenProviderEnabled": true,
            "customUrl": "http://user:pass123@127.0.0.1:7890"
        }"#;
        let sanitized_settings = sanitize_settings_json_for_diagnostics(settings_raw);
        let parsed: JsonValue = serde_json::from_str(&sanitized_settings).expect("valid json");
        assert_eq!(parsed["proxyMode"], "https");
        assert_eq!(parsed["biliCookieMode"], "browser");
        assert_eq!(parsed["youtubePoTokenProviderEnabled"], true);
        assert_eq!(parsed["httpsProxyPassword"], REDACTED_PLACEHOLDER);
        assert_eq!(parsed["youtubeCookiesFile"], REDACTED_PLACEHOLDER);
        assert!(!sanitized_settings.contains("my-secret-password"));
        assert!(!sanitized_settings.contains("pass123"));

        let log_raw = "GET http://u:p999@127.0.0.1:7890/test\nAuthorization: Bearer secret-jwt\nCookie: SESSDATA=abc123; bili_jct=def456\n";
        let sanitized_log = sanitize_log_text_for_diagnostics(log_raw);
        assert!(!sanitized_log.contains("p999"));
        assert!(!sanitized_log.contains("secret-jwt"));
        assert!(!sanitized_log.contains("abc123"));
        assert!(!sanitized_log.contains("def456"));
    }

    #[test]
    fn build_stored_zip_archive_produces_valid_parseable_zip() {
        let entries = [
            ("environment.json", br#"{"ok":true}"#.as_slice()),
            ("logs/2026-12-26.log", b"hello world".as_slice()),
        ];
        let zip_bytes = build_stored_zip_archive(&entries);
        let names = list_zip_entry_names(&zip_bytes).expect("parse zip");
        assert_eq!(
            names,
            vec!["environment.json".to_string(), "logs/2026-12-26.log".to_string()]
        );
    }

    #[test]
    fn create_diagnostic_bundle_in_dir_packages_sanitized_files_and_crashes() {
        let root = make_temp_dir("yb-down-diag-root");
        let out = make_temp_dir("yb-down-diag-out");
        std::fs::create_dir_all(root.join("logs").join("crashes")).unwrap();
        std::fs::create_dir_all(root.join("history")).unwrap();

        std::fs::write(
            root.join("settings.json"),
            r#"{"proxyMode":"none","httpsProxyPassword":"top-secret-value"}"#,
        )
        .unwrap();
        std::fs::write(
            root.join("history").join("tool_versions.json"),
            r#"{"yt-dlp":"2026.01.01"}"#,
        )
        .unwrap();
        std::fs::write(
            root.join("logs").join("2026-12-26.log"),
            "info SESSDATA=sensitive_cookie_val",
        )
        .unwrap();
        std::fs::write(
            root.join("logs").join("crashes").join("crash-20261226-000000-000000001.log"),
            "payload: boom",
        )
        .unwrap();

        let result = create_diagnostic_bundle_in_dir(&root, &out).expect("bundle created");
        assert_eq!(result.crash_log_count, 1);
        assert_eq!(result.file_count, 5);
        assert!(result.size_bytes > 0);
        let archive = std::fs::read(&result.path).expect("read bundle");
        let archive_text = String::from_utf8_lossy(&archive);
        assert!(!archive_text.contains("top-secret-value"));
        assert!(!archive_text.contains("sensitive_cookie_val"));
        let names = list_zip_entry_names(&archive).expect("list entries");
        assert!(names.contains(&"environment.json".to_string()));
        assert!(names.contains(&"settings.sanitized.json".to_string()));
        assert!(names.contains(&"tool_versions.json".to_string()));
        assert!(names.contains(&"logs/2026-12-26.log".to_string()));
        assert!(names.contains(&"crashes/crash-20261226-000000-000000001.log".to_string()));

        let _ = std::fs::remove_dir_all(&root);
        let _ = std::fs::remove_dir_all(&out);
    }

    #[test]
    fn read_text_tail_capped_handles_multibyte_utf8_boundaries() {
        let dir = make_temp_dir("yb-down-tail-test");
        let file = dir.join("sample.log");
        let content = "头部中文内容".repeat(50);
        std::fs::write(&file, content.as_bytes()).expect("write");

        let tail = read_text_tail_capped(&file, 64).expect("read tail");
        assert!(tail.len() < content.len());
        assert!(tail.ends_with("头部中文内容"));
        assert!(!tail.is_empty());

        let exact = read_text_tail_capped(&file, 10_000).expect("read exact");
        assert_eq!(exact, content);

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn sanitize_log_and_settings_redacts_extra_cookies_json_tokens_and_inline_headers() {
        let log = concat!(
            "Authorization:Bearer tok_no_space\n",
            "SID=yt_sid_123; __Secure-1PSIDTS=ts_val_456; DedeUserID=998877; DedeUserID__ckMd5=md5val\n",
            "{\"refresh_token\": \"rt_secret_789\", \"other\": \"ok\"}"
        );
        let sanitized_log = sanitize_log_text_for_diagnostics(log);
        assert!(!sanitized_log.contains("tok_no_space"));
        assert!(!sanitized_log.contains("yt_sid_123"));
        assert!(!sanitized_log.contains("ts_val_456"));
        assert!(!sanitized_log.contains("998877"));
        assert!(!sanitized_log.contains("md5val"));
        assert!(!sanitized_log.contains("rt_secret_789"));
        assert!(sanitized_log.contains("\"other\": \"ok\""));

        let settings = r#"{"extraArgs":"--add-header \"Cookie: SESSDATA=secret_inline\""}"#;
        let sanitized_settings = sanitize_settings_json_for_diagnostics(settings);
        assert!(!sanitized_settings.contains("secret_inline"));
    }
}
