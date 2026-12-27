use std::path::{Path, PathBuf};

use tokio::fs as tokio_fs;

use super::post_assets::matches_task_output_file_name;
use crate::app::models::DownloadTask;
use crate::app::preview::decode_bilibili_xml_bytes;
use crate::app::runtime::sanitize_output_title;

/// 判断文件名是否属于 B 站弹幕 XML 文件。
pub(super) fn is_bilibili_danmaku_file_name(file_name: &str) -> bool {
    let lower = file_name.to_ascii_lowercase();
    lower.ends_with(".xml") || lower.contains(".danmaku")
}

/// 从任务标题或文件名中提取弹幕文件名使用的标题主干。
pub(super) async fn normalize_downloaded_danmaku_file_names_async(
    task: &DownloadTask,
) -> Result<(), String> {
    let stem = task
        .file_name
        .as_deref()
        .or(task.title.as_deref())
        .map(sanitize_output_title)
        .filter(|value| !value.is_empty())
        .unwrap_or_else(|| format!("video [{}]", task.id));
    let final_path = PathBuf::from(&task.output_dir).join(format!("{stem}.xml"));
    let mut entries = tokio_fs::read_dir(&task.output_dir)
        .await
        .map_err(|err| format!("读取下载目录失败: {err}"))?;
    let mut danmaku_paths = Vec::new();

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
        if !matches_task_output_file_name(task, &file_name)
            || !is_bilibili_danmaku_file_name(&file_name)
        {
            continue;
        }

        danmaku_paths.push(path);
    }

    let mut final_exists = tokio_fs::metadata(&final_path).await.is_ok();
    for path in danmaku_paths {
        if path == final_path {
            final_exists = true;
            continue;
        }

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

/// 把已下载的 B 站弹幕 XML 统一重写为 UTF-8 编码，修复旧版 ANSI/GBK 文件。
pub(super) async fn reformat_downloaded_danmaku_files_async(
    task: &DownloadTask,
) -> Result<(), String> {
    let output_dir = Path::new(&task.output_dir);
    let mut entries = tokio_fs::read_dir(output_dir)
        .await
        .map_err(|err| format!("读取下载目录失败: {err}"))?;

    while let Some(entry) = entries
        .next_entry()
        .await
        .map_err(|err| format!("读取下载目录失败: {err}"))?
    {
        let path = entry.path();
        let file_type = match entry.file_type().await {
            Ok(file_type) => file_type,
            Err(_) => continue,
        };
        if !file_type.is_file() {
            continue;
        }

        let Some(file_name) = path.file_name().map(|value| value.to_string_lossy()) else {
            continue;
        };
        if !matches_task_output_file_name(task, &file_name)
            || !is_bilibili_danmaku_file_name(&file_name)
        {
            continue;
        }

        let content = match tokio_fs::read(&path).await {
            Ok(content) => decode_bilibili_xml_bytes(&content),
            Err(_) => continue,
        };
        if !content.contains("<d p=") {
            continue;
        }

        // Always rewrite danmaku XML as UTF-8 to repair legacy ANSI/GBK files.
        let formatted = format_danmaku_xml(&content);
        {
            write_utf8_xml_file_async(&path, &formatted)
                .await
                .map_err(|err| format!("写入弹幕文件失败: {err}"))?;
        }
    }

    Ok(())
}

/// 重新整理弹幕 XML 的换行与声明头，保留弹幕正文内的空格并输出规范的 UTF-8 文本内容。
fn format_danmaku_xml(content: &str) -> String {
    let normalized = content.replace("\r\n", "\n").replace('\r', "\n");
    let mut formatted = String::with_capacity(normalized.len() + 64);
    let mut chars = normalized.chars().peekable();
    let mut inside_tag = false;
    let mut just_closed_tag = false;
    let mut pending_ws = String::new();

    while let Some(ch) = chars.next() {
        if ch == '<' {
            pending_ws.clear();
            if just_closed_tag && !formatted.ends_with('\n') {
                formatted.push('\n');
            }
            inside_tag = true;
            just_closed_tag = false;
            formatted.push(ch);
            continue;
        }

        if ch == '>' {
            inside_tag = false;
            just_closed_tag = true;
            formatted.push(ch);
            continue;
        }

        if !inside_tag && just_closed_tag && ch.is_whitespace() {
            pending_ws.push(ch);
            continue;
        }

        if !pending_ws.is_empty() {
            formatted.push_str(&pending_ws);
            pending_ws.clear();
        }
        just_closed_tag = false;
        formatted.push(ch);
    }

    let trimmed = formatted.trim();
    if trimmed.is_empty() {
        String::new()
    } else {
        let xml = if trimmed.starts_with("<?xml") {
            trimmed.to_string()
        } else {
            format!("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n{trimmed}")
        };
        format!("{xml}\n")
    }
}

/// 以 UTF-8 BOM 形式写回 XML 文件，兼容旧版工具的读取行为。
pub(super) async fn write_utf8_xml_file_async(
    path: &Path,
    content: &str,
) -> Result<(), std::io::Error> {
    let normalized = content.replace("\r\n", "\n").replace('\r', "\n");
    let xml = if normalized.trim_start().starts_with("<?xml") {
        normalized
    } else {
        format!(
            "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n{}",
            normalized.trim_start()
        )
    };

    let mut bytes = vec![0xEF, 0xBB, 0xBF];
    bytes.extend_from_slice(xml.as_bytes());
    tokio_fs::write(path, bytes).await
}

/// 检查任务输出目录中是否已存在已下载的弹幕文件。
pub(super) async fn has_existing_downloaded_danmaku_files_async(task: &DownloadTask) -> bool {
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn is_bilibili_danmaku_file_name_recognizes_xml_and_danmaku_marker() {
        assert!(is_bilibili_danmaku_file_name("video.xml"));
        assert!(is_bilibili_danmaku_file_name("video.XML"));
        assert!(is_bilibili_danmaku_file_name("video.danmaku.ass"));
        assert!(!is_bilibili_danmaku_file_name("video.mp4"));
        assert!(!is_bilibili_danmaku_file_name("video.srt"));
    }

    #[test]
    fn format_danmaku_xml_adds_header_normalizes_newlines_and_preserves_text_spaces() {
        let raw = "<i><d p=\"1,1,25,16777215\">  hello   world  </d><d p=\"2,1,25,16777215\">测试</d></i>";
        let formatted = format_danmaku_xml(raw);
        assert!(formatted.starts_with("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n"));
        assert!(formatted.contains("<d p=\"1,1,25,16777215\">  hello   world  </d>\n"));
        assert!(formatted.ends_with("</i>\n"));

        // Existing XML header is not duplicated
        let with_header = "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\r\n<i><d p=\"1\">ok</d></i>";
        let formatted2 = format_danmaku_xml(with_header);
        assert_eq!(formatted2.matches("<?xml").count(), 1);
        assert!(!formatted2.contains('\r'));

        assert_eq!(format_danmaku_xml("   \r\n  "), "");
    }

    #[test]
    fn write_utf8_xml_and_detect_existing_danmaku_in_temp_dir() {
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .expect("rt");
        rt.block_on(async {
            let dir = std::env::temp_dir().join(format!(
                "yb_danmaku_test_{}_{}",
                std::process::id(),
                std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .unwrap()
                    .as_nanos()
            ));
            let _ = tokio_fs::create_dir_all(&dir).await;
            let task = DownloadTask {
                id: "dm-1".to_string(),
                title: Some("DanmakuDemo".to_string()),
                output_dir: dir.to_string_lossy().to_string(),
                ..Default::default()
            };
            assert!(!has_existing_downloaded_danmaku_files_async(&task).await);

            let xml_path = dir.join("DanmakuDemo.xml");
            write_utf8_xml_file_async(&xml_path, "<i><d p=\"1\">hi</d></i>")
                .await
                .expect("write xml");
            assert!(has_existing_downloaded_danmaku_files_async(&task).await);

            let bytes = tokio_fs::read(&xml_path).await.expect("read xml");
            assert!(bytes.starts_with(&[0xEF, 0xBB, 0xBF]));

            let _ = tokio_fs::remove_dir_all(&dir).await;
        });
    }
}
