use std::collections::{HashMap, HashSet, VecDeque};
use std::sync::{atomic::AtomicBool, Arc};
use std::time::Instant;

use tokio::process::Child;
use tokio::sync::Mutex as AsyncMutex;

use super::constants::{DEFAULT_MAX_CONCURRENT_DOWNLOADS, MAX_CONCURRENT_MERGES};
use super::models::{DownloadRequest, DownloadTask};

#[derive(Clone)]
pub(super) struct PreviewProcessHandle {
    pub(super) child: Arc<AsyncMutex<Child>>,
    pub(super) pid: Option<u32>,
}

pub(super) struct ProgressEmitState {
    pub(super) last_progress: f64,
    pub(super) last_speed: Option<String>,
    pub(super) last_eta: Option<String>,
    pub(super) last_emitted_at: Instant,
}

#[derive(Clone)]
pub(super) struct PendingDownloadJob {
    pub(super) task: DownloadTask,
    pub(super) request: DownloadRequest,
}

#[derive(Debug, Clone)]
pub(super) struct BiliFailedRetryConfig {
    pub(super) enabled: bool,
    pub(super) error_types: Vec<String>,
    pub(super) retry_count: u32,
}

impl Default for BiliFailedRetryConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            error_types: vec![
                "chunk-read-failed".to_string(),
                "chunk-request-failed".to_string(),
                "chunk-response-status".to_string(),
                "direct-response-status".to_string(),
                "merge-invalid-input".to_string(),
                "task-db-locked".to_string(),
            ],
            retry_count: 3,
        }
    }
}

#[derive(Debug, Clone)]
pub(super) struct YoutubeFailedRetryConfig {
    pub(super) enabled: bool,
    pub(super) error_types: Vec<String>,
    pub(super) retry_count: u32,
}

impl Default for YoutubeFailedRetryConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            error_types: vec!["http-429".to_string(), "http-403".to_string()],
            retry_count: 3,
        }
    }
}

/// 任务队列、历史记录与进度节流状态仓储。
#[derive(Clone)]
pub(super) struct TaskRepository {
    pub(super) active_tasks: Arc<AsyncMutex<Vec<DownloadTask>>>,
    pub(super) history: Arc<AsyncMutex<Vec<DownloadTask>>>,
    pub(super) completed_history: Arc<AsyncMutex<Vec<DownloadTask>>>,
    pub(super) pending_downloads: Arc<AsyncMutex<VecDeque<PendingDownloadJob>>>,
    pub(super) active_parse_jobs: Arc<AsyncMutex<HashSet<String>>>,
    /// 已完成解析、正在等待网络下载槽位的任务集合（防止暂停/恢复竞态误判已停止）。
    pub(super) waiting_download_jobs: Arc<AsyncMutex<HashSet<String>>>,
    pub(super) active_download_jobs: Arc<AsyncMutex<HashSet<String>>>,
    /// 正在占用网络下载并发槽位的任务集合（进入本地 FFmpeg 合并/后处理前提前释放，让排队任务立刻开始下载）。
    pub(super) active_network_transfer_jobs: Arc<AsyncMutex<HashSet<String>>>,
    /// 槽位释放或并发上限变更时唤醒等待中的任务，替代高频轮询。
    pub(super) slot_notify: Arc<tokio::sync::Notify>,
    /// 本地 FFmpeg 合并/转码并发信号量（上限 3），防止过多大文件同时合并打满磁盘 I/O。
    pub(super) merge_semaphore: Arc<tokio::sync::Semaphore>,
    pub(super) progress_emits: Arc<AsyncMutex<HashMap<String, ProgressEmitState>>>,
    pub(super) history_save_scheduled: Arc<AtomicBool>,
    pub(super) history_dirty_ids: Arc<AsyncMutex<HashSet<String>>>,
}

impl Default for TaskRepository {
    fn default() -> Self {
        Self {
            active_tasks: Arc::new(AsyncMutex::new(Vec::new())),
            history: Arc::new(AsyncMutex::new(Vec::new())),
            completed_history: Arc::new(AsyncMutex::new(Vec::new())),
            pending_downloads: Arc::new(AsyncMutex::new(VecDeque::new())),
            active_parse_jobs: Arc::new(AsyncMutex::new(HashSet::new())),
            waiting_download_jobs: Arc::new(AsyncMutex::new(HashSet::new())),
            active_download_jobs: Arc::new(AsyncMutex::new(HashSet::new())),
            active_network_transfer_jobs: Arc::new(AsyncMutex::new(HashSet::new())),
            slot_notify: Arc::new(tokio::sync::Notify::new()),
            merge_semaphore: Arc::new(tokio::sync::Semaphore::new(MAX_CONCURRENT_MERGES)),
            progress_emits: Arc::new(AsyncMutex::new(HashMap::new())),
            history_save_scheduled: Arc::new(AtomicBool::new(false)),
            history_dirty_ids: Arc::new(AsyncMutex::new(HashSet::new())),
        }
    }
}

/// 子进程句柄、取消令牌与控制指令注册表。
#[derive(Clone)]
pub(super) struct ProcessRegistry {
    pub(super) processes: Arc<AsyncMutex<HashMap<String, Arc<AsyncMutex<Child>>>>>,
    pub(super) process_ids: Arc<AsyncMutex<HashMap<String, u32>>>,
    pub(super) preview_processes: Arc<AsyncMutex<HashMap<String, Vec<PreviewProcessHandle>>>>,
    pub(super) download_stop_guards: Arc<AsyncMutex<HashMap<String, Arc<AsyncMutex<Child>>>>>,
    pub(super) direct_download_cancellations:
        Arc<AsyncMutex<HashMap<String, tokio_util::sync::CancellationToken>>>,
    /// 当前正在执行可挂起本地 FFmpeg 剪辑的任务 ID 集合。
    pub(super) suspendable_ffmpeg_tasks: Arc<AsyncMutex<HashSet<String>>>,
    /// 已通过系统级挂起（Windows NtSuspendProcess / Unix SIGSTOP）暂停的 FFmpeg 进程 PID 映射。
    pub(super) suspended_ffmpeg_pids: Arc<AsyncMutex<HashMap<String, u32>>>,
    pub(super) control_actions: Arc<AsyncMutex<HashMap<String, String>>>,
}

impl Default for ProcessRegistry {
    fn default() -> Self {
        Self {
            processes: Arc::new(AsyncMutex::new(HashMap::new())),
            process_ids: Arc::new(AsyncMutex::new(HashMap::new())),
            preview_processes: Arc::new(AsyncMutex::new(HashMap::new())),
            download_stop_guards: Arc::new(AsyncMutex::new(HashMap::new())),
            direct_download_cancellations: Arc::new(AsyncMutex::new(HashMap::new())),
            suspendable_ffmpeg_tasks: Arc::new(AsyncMutex::new(HashSet::new())),
            suspended_ffmpeg_pids: Arc::new(AsyncMutex::new(HashMap::new())),
            control_actions: Arc::new(AsyncMutex::new(HashMap::new())),
        }
    }
}

/// 运行时限速、并发与失败重试策略配置。
#[derive(Clone)]
pub(super) struct RuntimeConfig {
    pub(super) runtime_speed_limit: Arc<AsyncMutex<Option<String>>>,
    pub(super) runtime_max_concurrent_downloads: Arc<AsyncMutex<usize>>,
    pub(super) runtime_write_history_enabled: Arc<AsyncMutex<bool>>,
    pub(super) bili_failed_retry_config: Arc<AsyncMutex<BiliFailedRetryConfig>>,
    pub(super) youtube_failed_retry_config: Arc<AsyncMutex<YoutubeFailedRetryConfig>>,
}

impl Default for RuntimeConfig {
    fn default() -> Self {
        Self {
            runtime_speed_limit: Arc::new(AsyncMutex::new(None)),
            runtime_max_concurrent_downloads: Arc::new(AsyncMutex::new(
                DEFAULT_MAX_CONCURRENT_DOWNLOADS,
            )),
            runtime_write_history_enabled: Arc::new(AsyncMutex::new(true)),
            bili_failed_retry_config: Arc::new(AsyncMutex::new(BiliFailedRetryConfig::default())),
            youtube_failed_retry_config: Arc::new(AsyncMutex::new(
                YoutubeFailedRetryConfig::default(),
            )),
        }
    }
}

/// 应用全局下载状态容器，按职责拆分为任务仓储、进程注册表与运行时配置三个子域。
#[derive(Clone, Default)]
pub(super) struct DownloadStore {
    pub(super) tasks: TaskRepository,
    pub(super) proc_registry: ProcessRegistry,
    pub(super) runtime_config: RuntimeConfig,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn download_store_default_invariants_hold() {
        let store = DownloadStore::default();
        assert_eq!(
            store.tasks.merge_semaphore.available_permits(),
            MAX_CONCURRENT_MERGES
        );

        let rt = tokio::runtime::Runtime::new().expect("tokio runtime");
        rt.block_on(async {
            assert_eq!(
                *store.runtime_config.runtime_max_concurrent_downloads.lock().await,
                DEFAULT_MAX_CONCURRENT_DOWNLOADS
            );
            assert!(*store.runtime_config.runtime_write_history_enabled.lock().await);
            assert!(store.runtime_config.runtime_speed_limit.lock().await.is_none());

            let bili_retry = store.runtime_config.bili_failed_retry_config.lock().await;
            assert!(!bili_retry.enabled);
            assert_eq!(bili_retry.retry_count, 3);
            assert!(bili_retry.error_types.contains(&"chunk-read-failed".to_string()));

            let yt_retry = store.runtime_config.youtube_failed_retry_config.lock().await;
            assert!(!yt_retry.enabled);
            assert_eq!(yt_retry.retry_count, 3);
            assert!(yt_retry.error_types.contains(&"http-429".to_string()));
        });
    }
}
