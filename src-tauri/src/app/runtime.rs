use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Mutex;

use tokio::sync::Mutex as AsyncMutex;

use crate::app::models::DownloadTask;
use crate::app::state::DownloadStore;

#[path = "pot_provider.rs"]
mod pot_provider;
#[path = "proxy.rs"]
mod proxy;
#[path = "task_db.rs"]
pub(in crate::app) mod task_db;
#[path = "stats_db.rs"]
pub(in crate::app) mod stats_db;
#[path = "runtime/output_parse.rs"]
mod output_parse;
#[path = "runtime/format_selector.rs"]
mod format_selector;
#[path = "runtime/task_timing.rs"]
mod task_timing;
#[path = "runtime/tool_paths.rs"]
mod tool_paths;
#[path = "runtime/history_store.rs"]
mod history_store;
pub(super) use output_parse::*;
pub(super) use format_selector::*;
pub(super) use task_timing::*;
pub(super) use tool_paths::*;
pub(super) use history_store::*;
pub(super) use pot_provider::*;
pub(super) use proxy::*;
pub(super) use stats_db::*;
pub(super) use task_db::*;

static ACTIVE_YT_DLP_CHANNEL_CACHE: std::sync::OnceLock<Mutex<String>> = std::sync::OnceLock::new();
const TASK_STATE_DB_FILE_NAME: &str = "task_state.db";
pub(super) const TASK_SCOPE_HISTORY: &str = "history";
pub(super) const TASK_SCOPE_COMPLETED: &str = "completed";
const TASK_STATE_DB_BUSY_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(10);

/// 返回存储当前激活的 yt-dlp 频道缓存的全局互斥锁。
///
/// 使用 `OnceLock` 实现延迟初始化，首次调用时将缓存值初始化为 `"stable"`。
/// 后续调用直接返回同一互斥锁的静态引用。
fn active_yt_dlp_channel_cache() -> &'static Mutex<String> {
    ACTIVE_YT_DLP_CHANNEL_CACHE.get_or_init(|| Mutex::new("stable".to_string()))
}

/// 尝试以重试方式获取异步互斥锁，避免因锁繁忙导致立刻失败。
///
/// - `mutex`: 需要加锁的异步互斥锁引用。
/// - `busy_message`: 当重试次数耗尽仍无法获取锁时返回的错误信息。
///
/// 内部会最多尝试 `MAX_ATTEMPTS`（20）次，每次间隔 `RETRY_DELAY_MS`（5ms）。
/// 如果在重试范围内成功获取锁则返回 `MutexGuard`，否则返回包含 `busy_message` 的错误。
async fn try_lock_with_retry<'a, T>(
    mutex: &'a AsyncMutex<T>,
    busy_message: &str,
) -> Result<tokio::sync::MutexGuard<'a, T>, String> {
    tokio::time::timeout(std::time::Duration::from_millis(500), mutex.lock())
        .await
        .map_err(|_| busy_message.to_string())
}

/// 规范化 yt-dlp 频道值，确保其为合法值。
///
/// - `value`: 可选的频道字符串引用，如 `"stable"` 或 `"nightly"`。
///
/// 对输入值进行去除空白后，只接受 `"stable"` 和 `"nightly"` 两个合法值。
/// 如果输入为 `None`、空白或不属于合法值，则默认返回 `"stable"`。
fn normalize_active_yt_dlp_channel(value: Option<&str>) -> String {
    value
        .map(str::trim)
        .filter(|value| matches!(*value, "stable" | "nightly"))
        .unwrap_or("stable")
        .to_string()
}

/// 更新全局缓存中的 yt-dlp 激活频道值，并返回规范化后的频道字符串。
///
/// - `value`: 可选的频道字符串，如 `"stable"` 或 `"nightly"`。
///
/// 先通过 `normalize_active_yt_dlp_channel` 规范化输入值，
/// 然后将规范化后的值写入全局缓存 `ACTIVE_YT_DLP_CHANNEL_CACHE`。
/// 如果缓存锁获取失败则仅返回规范化值而不更新缓存。
pub(in crate::app) fn cache_active_yt_dlp_channel(value: Option<&str>) -> String {
    let channel = normalize_active_yt_dlp_channel(value);
    if let Ok(mut cached) = active_yt_dlp_channel_cache().lock() {
        *cached = channel.clone();
    }
    channel
}

/// 从 yt-dlp 的输出行中解析视频标题。
///
/// - `line`: yt-dlp 的一行标准输出文本。
///
/// 支持以下两种前缀格式：
/// - `[download] Destination: ` —— 下载目标路径行，提取文件名并清洗。
/// - `[Merger] Merging formats into "` —— 合并输出行，提取引号内的标题并清洗。
///
/// 如果行不匹配任何已知前缀则返回 `None`。
pub(super) fn parse_title(line: &str) -> Option<String> {
    line.strip_prefix("[download] Destination: ")
        .map(clean_title)
        .or_else(|| {
            line.strip_prefix("[Merger] Merging formats into \"")
                .map(|value| clean_title(value.trim_end_matches('"')))
        })
}

/// 为 yt-dlp 命令配置共享的命令行参数标志。
///
/// - `command`: 需要配置的 `std::process::Command` 可变引用。
///
/// 当前固定添加 `--js-runtimes deno:<path>` 参数，指定 yt-dlp 使用项目内置
/// Deno 作为 JS 运行时，并同时注入插件目录与 Deno 所在目录到环境变量。
/// 为 yt-dlp 命令配置外部运行环境（按需加载插件目录、ffmpeg、Deno）。
pub(super) fn configure_yt_dlp_command(command: &mut Command) {
    configure_yt_dlp_command_with_plugins(command, is_youtube_po_token_provider_enabled_cached());
}

/// 为 yt-dlp 命令配置外部运行环境，并由调用方显式控制是否加载插件目录。
pub(super) fn configure_yt_dlp_command_with_plugins(command: &mut Command, enable_plugins: bool) {
    if enable_plugins {
        let plugin_dir = yt_dlp_plugin_dir_for_channel(&active_yt_dlp_channel());
        let _ = std::fs::create_dir_all(&plugin_dir);
        command.arg("--plugin-dirs").arg(&plugin_dir);
        command
            .env("NO_PROXY", "127.0.0.1,localhost,::1")
            .env("no_proxy", "127.0.0.1,localhost,::1");
    }
    if let Some(ffmpeg_location) = resolve_ffmpeg_location() {
        command.arg("--ffmpeg-location").arg(ffmpeg_location);
    }
    if let Some(deno_path) = resolve_deno_command() {
        if let Some(deno_dir) = deno_path.parent() {
            prepend_command_env_path(command, deno_dir);
        }
        command
            .arg("--js-runtimes")
            .arg(format!("deno:{}", deno_path.to_string_lossy()));
    }
}

/// 把指定目录插入到命令环境变量 `PATH` 的最前面。
fn prepend_command_env_path(command: &mut Command, path: &Path) {
    let mut entries = vec![path.to_path_buf()];
    if let Some(existing) = std::env::var_os("PATH") {
        entries.extend(std::env::split_paths(&existing));
    }
    if let Ok(joined) = std::env::join_paths(entries) {
        command.env("PATH", joined);
    }
}

/// 解析当前环境中可用的 Deno 可执行文件路径（优先内置目录，其次系统 PATH）。
pub(super) fn resolve_deno_command() -> Option<PathBuf> {
    if let Some(found) = deno_candidates()
        .into_iter()
        .find(|candidate| candidate.is_file())
    {
        return Some(found);
    }
    find_executable_in_system_path(&executable_name("deno"))
}

/// 在系统 `PATH` 环境变量中查找指定可执行文件。
fn find_executable_in_system_path(executable: &str) -> Option<PathBuf> {
    let path_env = std::env::var_os("PATH")?;
    std::env::split_paths(&path_env)
        .map(|dir| dir.join(executable))
        .find(|candidate| candidate.is_file())
}

/// 返回当前 Unix 时间戳的字符串表示。
///
/// 调用 `now_seconds()` 获取当前 Unix 时间戳秒数，并转换为字符串。
/// 用于记录任务的时间戳字段（如 `started_at`、`finished_at`）。
pub(super) fn now_string() -> String {
    now_seconds().to_string()
}

/// 返回当前 Unix 时间戳的秒数。
///
/// 使用 `SystemTime::now()` 获取当前时间，计算与 `UNIX_EPOCH` 的差值，
/// 返回差值的秒数部分。如果系统时间早于 Unix 纪元（极端情况）则返回 0。
pub(in crate::app) fn now_seconds() -> u64 {
    use std::time::{SystemTime, UNIX_EPOCH};

    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_secs())
        .unwrap_or_default()
}

pub(super) fn append_debug_log_line(tag: &str, detail: &str) {
    let _ = (tag, detail);
}

pub(super) fn timing_debug_log(stage: &str, detail: &str) {
    let _ = (stage, detail);
}

/// 计算下载任务的总耗时秒数，包括之前已记录的时间和当前运行时间。
///
/// - `task`: 下载任务引用，包含 `elapsed_seconds`（之前累计的秒数）和 `started_at`（本次开始时间戳）。
///
/// 计算方式：`elapsed_seconds + (当前时间 - started_at)`。
/// 使用饱和加法（`saturating_add`）和饱和减法（`saturating_sub`）防止溢出。
/// 如果 `started_at` 为 `None`（任务未开始），则仅返回已累计的秒数。
pub(super) fn normalize_elapsed_seconds_value(value: u64) -> u64 {
    const MAX_REASONABLE_ELAPSED_SECONDS: u64 = 30 * 86_400;
    if value <= MAX_REASONABLE_ELAPSED_SECONDS {
        return value;
    }
    // 过滤误写入的 Unix 秒级/毫秒级时间戳
    if value >= 1_000_000_000 {
        return 0;
    }
    // 兼容历史遗留的毫秒/厘秒异常数值
    for divisor in [1000_u64, 100_u64] {
        let candidate = value / divisor;
        if candidate > 0 && candidate <= MAX_REASONABLE_ELAPSED_SECONDS {
            return candidate;
        }
    }
    0
}

/// 计算任务从启动到当前时刻的累计耗时秒数。
pub(super) fn compute_task_elapsed_seconds(task: &DownloadTask) -> u64 {
    normalize_elapsed_seconds_value(task.elapsed_seconds).saturating_add(
        task.started_at
            .map(|started_at| now_seconds().saturating_sub(started_at))
            .unwrap_or(0),
    )
}

/// 计算任务下载阶段的累计耗时秒数。
pub(super) fn compute_task_download_elapsed_seconds(task: &DownloadTask) -> u64 {
    task.download_elapsed_seconds
        .map(normalize_elapsed_seconds_value)
        .unwrap_or_else(|| compute_task_elapsed_seconds(task))
}

/// 计算任务视频下载阶段的累计耗时秒数。
pub(super) fn compute_task_video_download_elapsed_seconds(task: &DownloadTask) -> u64 {
    task.video_download_elapsed_seconds
        .map(normalize_elapsed_seconds_value)
        .unwrap_or_else(|| compute_task_download_elapsed_seconds(task))
}

/// 将历史任务当前的视频下载耗时固化到任务字段中。
pub(super) fn freeze_history_task_video_download_elapsed_seconds(
    store: &DownloadStore,
    id: &str,
    fallback_task: &DownloadTask,
    computed: u64,
) -> u64 {
    if let Ok(mut history) = store.tasks.history.try_lock() {
        if let Some(item) = history.iter_mut().find(|item| item.id == id) {
            if item.video_download_elapsed_seconds.is_none() {
                item.video_download_elapsed_seconds = Some(computed);
                schedule_history_save(store, id);
            }
            return item.video_download_elapsed_seconds.unwrap_or(computed);
        }
    }
    fallback_task
        .video_download_elapsed_seconds
        .unwrap_or(computed)
}

/// 解析当前激活频道对应的 yt-dlp 可执行文件路径。
///
/// 通过 `active_yt_dlp_channel()` 获取当前频道（`"stable"` 或 `"nightly"`），
/// 然后遍历 `yt_dlp_candidates_for_channel` 返回的候选路径列表，
/// 返回第一个实际存在的文件路径。
/// 如果所有候选路径均不存在，则回退到系统 PATH 中的 `"yt-dlp"`。
pub(super) fn resolve_yt_dlp_command() -> PathBuf {
    let channel = active_yt_dlp_channel();
    for candidate in yt_dlp_candidates_for_channel(&channel) {
        if candidate.is_file() {
            return candidate;
        }
    }

    PathBuf::from("yt-dlp")
}

/// 解析指定频道对应的 yt-dlp 可执行文件路径。
///
/// - `channel`: 频道名称字符串，如 `"stable"` 或 `"nightly"`。
///
/// 遍历 `yt_dlp_candidates_for_channel` 返回的候选路径列表，
/// 返回第一个实际存在的文件路径。
/// 如果所有候选路径均不存在，则返回候选列表中的第一个路径
/// （作为预期安装位置），若列表为空则回退到 `"yt-dlp"`。
pub(super) fn resolve_yt_dlp_command_for_channel(channel: &str) -> PathBuf {
    for candidate in yt_dlp_candidates_for_channel(channel) {
        if candidate.is_file() {
            return candidate;
        }
    }

    yt_dlp_candidates_for_channel(channel)
        .into_iter()
        .next()
        .unwrap_or_else(|| PathBuf::from("yt-dlp"))
}

/// 返回指定 yt-dlp 通道对应的插件目录路径（优先通道专属非空目录，其次共用 `tools/yt-dlp-plugins`）。
pub(super) fn yt_dlp_plugin_dir_for_channel(channel: &str) -> PathBuf {
    let command = resolve_yt_dlp_command_for_channel(channel);
    let sibling_dir = command
        .parent()
        .map(Path::to_path_buf)
        .unwrap_or_else(|| PathBuf::from("tools"))
        .join("yt-dlp-plugins");
    let has_non_empty_plugins = |dir: &Path| -> bool {
        dir.is_dir()
            && std::fs::read_dir(dir)
                .ok()
                .and_then(|mut entries| entries.next())
                .is_some()
    };
    if has_non_empty_plugins(&sibling_dir) {
        return sibling_dir;
    }

    let mut shared_candidates = Vec::new();
    if let Ok(current_dir) = std::env::current_dir() {
        if current_dir.file_name().and_then(|n| n.to_str()) == Some("src-tauri") {
            if let Some(parent) = current_dir.parent() {
                shared_candidates.push(parent.join("tools").join("yt-dlp-plugins"));
            }
        }
        shared_candidates.push(current_dir.join("tools").join("yt-dlp-plugins"));
        if let Some(parent) = current_dir.parent() {
            shared_candidates.push(parent.join("tools").join("yt-dlp-plugins"));
        }
    }
    if let Ok(current_exe) = std::env::current_exe() {
        if let Some(exe_dir) = current_exe.parent() {
            shared_candidates.push(exe_dir.join("tools").join("yt-dlp-plugins"));
            shared_candidates.push(exe_dir.join("resources").join("tools").join("yt-dlp-plugins"));
            if let Some(parent) = exe_dir.parent() {
                shared_candidates.push(parent.join("tools").join("yt-dlp-plugins"));
                shared_candidates.push(parent.join("resources").join("tools").join("yt-dlp-plugins"));
                #[cfg(target_os = "macos")]
                shared_candidates.push(parent.join("Resources").join("tools").join("yt-dlp-plugins"));
            }
        }
    }

    if let Some(found) = shared_candidates
        .into_iter()
        .find(|dir| has_non_empty_plugins(dir))
    {
        return found;
    }

    sibling_dir
}

/// 解析 FFmpeg 可执行文件路径。
///
/// 遍历 `ffmpeg_candidates()` 返回的候选路径列表，
/// 返回第一个实际存在的文件路径。
/// 如果所有候选路径均不存在，则回退到系统 PATH 中的 `"ffmpeg"`。
pub(super) fn resolve_ffmpeg_command() -> PathBuf {
    for candidate in ffmpeg_candidates() {
        if candidate.is_file() {
            return candidate;
        }
    }

    PathBuf::from("ffmpeg")
}

/// 解析 FFmpeg 所在目录路径，供 yt-dlp 使用 `--ffmpeg-location` 参数。
///
/// 通过 `resolve_ffmpeg_command()` 获取 FFmpeg 可执行文件路径，
/// 如果该路径指向一个实际存在的文件，则返回其父目录。
/// 如果文件不存在（如回退到系统 PATH 中的 `"ffmpeg"`），则返回 `None`。
pub(super) fn resolve_ffmpeg_location() -> Option<PathBuf> {
    let command = resolve_ffmpeg_command();
    if command.is_file() {
        command.parent().map(Path::to_path_buf)
    } else {
        None
    }
}

/// 将音频编码偏好映射为 yt-dlp 正则匹配表达式。
///
/// - `codec`: 音频编码名称字符串。
///
/// 映射关系：
/// - `"AAC"` -> `"mp4a|aac"`
/// - `"Opus"` -> `"opus"`
/// - `"Vorbis"` -> `"vorbis"`
/// - `"MP3"` -> `"mp3"`
/// - `"FLAC"` -> `"flac"`
///
/// 对于未识别的编码名称返回 `None`。
pub(super) fn audio_codec_matcher(codec: &str) -> Option<&'static str> {
    match codec {
        "AAC" => Some("mp4a|aac"),
        "Opus" => Some("opus"),
        "Vorbis" => Some("vorbis"),
        "MP3" => Some("mp3"),
        "FLAC" => Some("flac"),
        _ => None,
    }
}

/// 对路径列表进行去重，保留首次出现的路径。
///
/// - `paths`: 待去重的路径向量。
///
/// 遍历路径列表，使用 `contains_path` 检查当前路径是否已经存在于结果中，
/// 仅将未出现过的路径添加到结果列表。保持原始顺序不变。
/// 返回去重后的路径向量。
pub(super) fn dedupe_paths(paths: Vec<PathBuf>) -> Vec<PathBuf> {
    let mut unique = Vec::new();

    for path in paths {
        if !contains_path(&unique, &path) {
            unique.push(path);
        }
    }

    unique
}

/// 检查路径列表中是否已包含目标路径。
///
/// - `paths`: 路径切片引用。
/// - `target`: 目标路径引用。
///
/// 使用 `==` 逐一比较路径列表中的每个元素与目标路径，
/// 如果找到相等的路径则返回 `true`，否则返回 `false`。
pub(super) fn contains_path(paths: &[PathBuf], target: &Path) -> bool {
    paths.iter().any(|path| path == target)
}

/// 异步获取应用本地数据目录路径，如果不存在则创建。
///
/// 依次尝试 `dirs::data_local_dir()` 和 `dirs::data_dir()` 获取本地数据目录，
/// 然后在其下创建 `yb-down` 子目录。
/// 如果无法确定本地数据目录则返回错误。
/// 如果目录创建失败则返回包含中文错误信息的错误。
/// 成功时返回目录的 `PathBuf`。
pub(super) fn yb_root_dir() -> Result<PathBuf, String> {
    Ok(dirs::data_local_dir()
        .or_else(dirs::data_dir)
        .ok_or_else(|| "无法确定本地数据目录".to_string())?
        .join("yb-down"))
}

pub(super) async fn app_data_dir_async() -> Result<PathBuf, String> {
    let dir = yb_root_dir()?.join("history");
    tokio::fs::create_dir_all(&dir)
        .await
        .map_err(|err| format!("创建历史数据目录失败: {err}"))?;
    Ok(dir)
}

pub(super) async fn log_data_dir_async() -> Result<PathBuf, String> {
    let dir = yb_root_dir()?.join("logs");
    tokio::fs::create_dir_all(&dir)
        .await
        .map_err(|err| format!("创建日志目录失败: {err}"))?;
    Ok(dir)
}

pub(in crate::app) fn app_settings_file_path_sync() -> Result<PathBuf, String> {
    Ok(yb_root_dir()?.join("settings.json"))
}

pub(in crate::app) fn tool_manifest_file_sync() -> Result<PathBuf, String> {
    Ok(yb_root_dir()?.join("history").join("tool_versions.json"))
}

/// 异步获取工具版本清单文件路径。
///
/// 在应用数据目录下返回 `tool_versions.json` 文件的完整路径。
/// 如果获取数据目录失败则返回错误。
pub(super) async fn tool_manifest_file_async() -> Result<PathBuf, String> {
    Ok(app_data_dir_async().await?.join("tool_versions.json"))
}

/// 异步从本地文件加载工具版本清单。
///
/// 尝试读取 `tool_versions.json` 文件内容并反序列化为 `HashMap<String, String>`。
/// 如果文件路径获取失败、文件读取失败或 JSON 解析失败，均返回空的 `HashMap`。
pub(super) async fn load_tool_manifest_async() -> HashMap<String, String> {
    let path = match tool_manifest_file_async().await {
        Ok(path) => path,
        Err(_) => return HashMap::new(),
    };

    let content = match tokio::fs::read_to_string(&path).await {
        Ok(content) => content,
        Err(_) => return HashMap::new(),
    };

    serde_json::from_str(&content).unwrap_or_default()
}

/// 异步将工具版本清单保存到本地文件。
///
/// - `manifest`: 工具版本的键值对映射引用。
///
/// 将清单序列化为格式化的 JSON 字符串，写入 `tool_versions.json` 文件。
/// 序列化失败或写入失败时返回包含中文错误信息的错误。
pub(super) async fn save_tool_manifest_async(
    manifest: &HashMap<String, String>,
) -> Result<(), String> {
    let path = tool_manifest_file_async().await?;
    let content = serde_json::to_string_pretty(manifest)
        .map_err(|err| format!("序列化工具版本记录失败: {err}"))?;
    let temp_path = path.with_extension(format!("json.{}.tmp", uuid::Uuid::new_v4()));
    tokio::fs::write(&temp_path, content)
        .await
        .map_err(|err| format!("写入工具版本临时记录失败: {err}"))?;
    tokio::fs::rename(&temp_path, &path).await.map_err(|err| {
        let _ = std::fs::remove_file(&temp_path);
        format!("替换工具版本记录失败: {err}")
    })
}

/// 异步从本地工具版本清单中重新加载并更新 yt-dlp 激活频道缓存。
///
/// 加载 `tool_versions.json` 文件，读取键 `yt-dlp-active-channel` 的值，
/// 通过 `cache_active_yt_dlp_channel` 规范化并更新全局缓存。
/// 返回更新后的频道字符串。
pub(super) async fn refresh_active_yt_dlp_channel_async() -> String {
    let manifest = load_tool_manifest_async().await;
    cache_active_yt_dlp_channel(manifest.get("yt-dlp-active-channel").map(String::as_str))
}

/// 返回当前激活的 yt-dlp 频道名称。
///
/// 从全局缓存 `ACTIVE_YT_DLP_CHANNEL_CACHE` 中读取当前值，
/// 如果缓存锁获取失败（极端情况），则默认返回 `"stable"`。
pub(super) fn active_yt_dlp_channel() -> String {
    active_yt_dlp_channel_cache()
        .lock()
        .map(|channel| channel.clone())
        .unwrap_or_else(|_| "stable".to_string())
}

/// 异步从本地文件加载下载历史记录。
///
/// 读取应用数据目录下的 `history.json` 文件并反序列化为 `Vec<DownloadTask>`。
/// 加载后会自动修正中断的任务状态：
/// - 将状态为 `"running"` 或 `"idle"` 的任务标记为 `"failed"`。
/// - 清空速度和 ETA 信息。
/// - 设置 `finished_at` 为当前时间戳。
/// - 设置 `last_message` 为中断提示信息。
///
/// 如果有任务状态被修正，则将更新后的历史记录写回文件。
/// 文件路径获取失败、读取失败或 JSON 解析失败时均返回空列表。
static HISTORY_STORE_LOADED: std::sync::atomic::AtomicBool =
    std::sync::atomic::AtomicBool::new(false);

pub(super) fn mark_history_store_loaded() {
    HISTORY_STORE_LOADED.store(true, std::sync::atomic::Ordering::Release);
}

pub(super) fn is_history_store_loaded() -> bool {
    HISTORY_STORE_LOADED.load(std::sync::atomic::Ordering::Acquire)
}

/// 串行化历史作用域（`TASK_SCOPE_HISTORY`）的 SQLite 写盘、更新与删除操作，
/// 防止后台旧快照落盘把刚删除/清空或已进入终态的记录覆盖复活。
pub(super) fn history_db_write_lock() -> &'static AsyncMutex<()> {
    static LOCK: std::sync::OnceLock<AsyncMutex<()>> = std::sync::OnceLock::new();
    LOCK.get_or_init(|| AsyncMutex::new(()))
}

/// 判断下载日志消息是否属于良性（非错误）消息，不需要向用户展示为错误。
///
/// - `message`: 下载器输出的日志消息字符串。
///
/// 以下前缀的消息被视为良性操作日志，不属于错误：
/// - `"Deleting original file "` —— 删除临时文件的正常操作。
/// - `"[Merger] Merging formats into \""` —— 合并音视频流的正常操作。
/// - `"[EmbedThumbnail] Adding thumbnail to \""` —— 嵌入缩略图的正常操作。
/// - `"[Metadata] Adding metadata to \""` —— 嵌入元数据的正常操作。
///
/// 返回 `true` 表示良性消息，`false` 表示可能是错误消息。
pub(super) fn is_benign_download_log_message(message: &str) -> bool {
    let trimmed = message.trim();
    trimmed.starts_with("Deleting original file ")
        || trimmed.starts_with("[Merger] Merging formats into \"")
        || trimmed.starts_with("[EmbedThumbnail] Adding thumbnail to \"")
        || trimmed.starts_with("[Metadata] Adding metadata to \"")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    /// 验证可从 yt-dlp 进度行中解析百分比、速度和剩余时间。
    fn parse_progress_reads_percent_speed_and_eta_from_yt_dlp_line() {
        let line = "[download]  42.7% of 100.00MiB at 1.25MiB/s ETA 00:08";

        let parsed = parse_progress(line).expect("progress should parse");

        assert_eq!(parsed.0, 42.7);
        assert_eq!(parsed.1.as_deref(), Some("1.25MiB/s"));
        assert_eq!(parsed.2.as_deref(), Some("00:08"));
    }

    #[test]
    /// 验证输出标题清洗会去除非法路径字符和百分号占位符。
    fn sanitize_output_title_removes_path_separators_and_percent_tokens() {
        let sanitized = sanitize_output_title("  bad<title> 100% / name?.mp4  ");

        assert_eq!(sanitized, "bad title 100_ name .mp4");
    }

    #[test]
    /// 验证 `sanitize_output_title_keeps_long_custom_names_beyond_80_chars` 的行为是否符合预期。
    fn sanitize_output_title_keeps_long_custom_names_beyond_80_chars() {
        let input = "a".repeat(120);

        let sanitized = sanitize_output_title(&input);

        assert_eq!(sanitized.len(), 120);
        assert_eq!(sanitized, input);
    }

    #[test]
    /// 验证可以从“文件已存在”提示中提取输出路径。
    fn parse_output_path_handles_existing_file_messages() {
        let parsed =
            parse_output_path("[download] Destination: already exists; \"D:\\Videos\\demo.mp4\".")
                .expect("path should parse");

        assert_eq!(parsed, "D:\\Videos\\demo.mp4");
    }

    #[test]
    /// 验证仅接受受支持站点的链接并拒绝其他来源。
    fn validate_url_accepts_supported_hosts_and_rejects_others() {
        assert!(validate_url("https://www.bilibili.com/video/BV1xx").is_ok());
        assert!(validate_url("https://youtu.be/example").is_ok());
        assert!(validate_url("https://example.com/video").is_err());
    }

    #[test]
    /// 验证良性下载日志会被识别并过滤掉。
    fn benign_download_log_messages_are_filtered() {
        assert!(is_benign_download_log_message(
            "[Merger] Merging formats into \"demo.mp4\""
        ));
        assert!(!is_benign_download_log_message(
            "ERROR: requested format not available"
        ));
    }

    #[test]
    fn compute_task_elapsed_and_pause_resume_lifecycle() {
        let now = now_seconds();
        let running = DownloadTask {
            id: "t-time".to_string(),
            status: "running".to_string(),
            elapsed_seconds: 15,
            started_at: Some(now.saturating_sub(10)),
            ..Default::default()
        };
        let elapsed = compute_task_elapsed_seconds(&running);
        assert!(elapsed >= 25 && elapsed <= 26);

        let paused = DownloadTask {
            id: "t-time".to_string(),
            status: "paused".to_string(),
            elapsed_seconds: 25,
            started_at: None,
            ..Default::default()
        };
        assert_eq!(compute_task_elapsed_seconds(&paused), 25);

        let finished = DownloadTask {
            id: "t-time".to_string(),
            status: "finished".to_string(),
            elapsed_seconds: 35,
            download_elapsed_seconds: Some(28),
            video_download_elapsed_seconds: Some(22),
            ..Default::default()
        };
        assert_eq!(compute_task_download_elapsed_seconds(&finished), 28);
        assert_eq!(compute_task_video_download_elapsed_seconds(&finished), 22);

        // Long tasks >= 24h are preserved; Unix timestamps are rejected to 0
        assert_eq!(normalize_elapsed_seconds_value(86_400), 86_400);
        assert_eq!(normalize_elapsed_seconds_value(172_800), 172_800);
        assert_eq!(normalize_elapsed_seconds_value(1_700_000_000), 0);
        assert_eq!(normalize_elapsed_seconds_value(1_700_000_000_000), 0);
    }

    #[test]
    fn update_history_status_pause_and_finish_manage_active_tasks_and_timer() {
        let rt = tokio::runtime::Runtime::new().expect("rt");
        rt.block_on(async {
            let store = DownloadStore::default();
            let now = now_seconds();
            let task = DownloadTask {
                id: "t-ctrl".to_string(),
                url: "https://www.bilibili.com/video/BV1xx".to_string(),
                output_dir: "D:/Out".to_string(),
                status: "running".to_string(),
                elapsed_seconds: 10,
                started_at: Some(now.saturating_sub(5)),
                ..Default::default()
            };
            upsert_active_task(&store, &task).await;

            // Pause freezes elapsed_seconds and clears started_at while keeping task in active_tasks
            update_history_status(
                &store,
                "t-ctrl",
                "paused",
                Some("任务已暂停".to_string()),
                None,
                None,
                None,
            )
            .await
            .expect("pause");
            {
                let active = store.tasks.active_tasks.lock().await;
                assert_eq!(active.len(), 1);
                assert_eq!(active[0].status, "paused");
                assert!(active[0].started_at.is_none());
                assert!(active[0].elapsed_seconds >= 15);
            }

            // Finish removes task from active_tasks
            update_history_status(
                &store,
                "t-ctrl",
                "finished",
                Some("下载完成".to_string()),
                Some(100.0),
                Some(20),
                Some(now.to_string()),
            )
            .await
            .expect("finish");
            {
                let active = store.tasks.active_tasks.lock().await;
                assert!(active.is_empty());
            }
        });
    }

    #[test]
    fn configure_yt_dlp_command_with_plugins_sets_no_proxy_for_local_pot_provider() {
        let mut cmd = Command::new("yt-dlp");
        configure_yt_dlp_command_with_plugins(&mut cmd, true);
        let envs: Vec<_> = cmd.get_envs().collect();
        let has_no_proxy = envs.iter().any(|(k, v)| {
            k.eq_ignore_ascii_case("NO_PROXY")
                && *v == Some(std::ffi::OsStr::new("127.0.0.1,localhost,::1"))
        });
        assert!(has_no_proxy, "expected NO_PROXY to be set for local pot provider");
        #[cfg(not(target_os = "windows"))]
        {
            let env_map: std::collections::HashMap<_, _> = envs.into_iter().collect();
            assert_eq!(
                env_map.get(std::ffi::OsStr::new("NO_PROXY")).and_then(|v| *v),
                Some(std::ffi::OsStr::new("127.0.0.1,localhost,::1"))
            );
            assert_eq!(
                env_map.get(std::ffi::OsStr::new("no_proxy")).and_then(|v| *v),
                Some(std::ffi::OsStr::new("127.0.0.1,localhost,::1"))
            );
        }
    }
}
