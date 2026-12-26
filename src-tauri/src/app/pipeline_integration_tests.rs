use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};

use super::builders::apply_download_naming;
use super::download::native_merge::{
    native_merge_plan_to_snapshot, native_merge_snapshot_to_plan, YtDlpNativeMergePlan,
};
use super::download::emit_download_progress;
use super::event_sink::RecordingEventSink;
use super::jobs::{
    emit_preview_error, release_active_download_job, release_network_download_slot,
    try_reserve_download_slot,
};
use super::models::{
    BiliNamingRuleSet, BiliNamingTemplateSet, DownloadNamingTemplates, DownloadRequest,
    PreviewSeed, ProgressPayload,
};
use super::preview::build_task_from_preview;
use super::runtime::task_db::{
    load_task_records_from_db_sync, prepend_task_record_to_db_sync, save_task_records_to_db_sync,
};
use super::runtime::{
    set_control_action, take_control_action, update_history_progress, update_history_status,
    TASK_SCOPE_COMPLETED, TASK_SCOPE_HISTORY,
};
use super::state::DownloadStore;

fn make_temp_db_path(prefix: &str) -> PathBuf {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let dir = std::env::temp_dir().join(format!("{prefix}-{}-{nanos}", std::process::id()));
    std::fs::create_dir_all(&dir).expect("create temp dir");
    dir.join("tasks.sqlite3")
}

#[test]
fn full_download_lifecycle_parse_download_pause_resume_merge_and_persist() {
    let rt = tokio::runtime::Runtime::new().expect("tokio runtime");
    let db_path = make_temp_db_path("yb-down-pipeline-full");

    rt.block_on(async {
        let store = DownloadStore::default();
        *store.runtime_config.runtime_max_concurrent_downloads.lock().await = 1;
        let sink = RecordingEventSink::new();

        // 1. Parse / preview seed -> build & name task
        let req = DownloadRequest {
            url: "https://www.bilibili.com/video/BV1xx411c7mD".to_string(),
            media_mode: "av".to_string(),
            naming_templates: DownloadNamingTemplates {
                bili: BiliNamingTemplateSet {
                    file_name: BiliNamingRuleSet {
                        single: vec!["视频标题".to_string(), "BV号".to_string()],
                        collection: Vec::new(),
                        single_auto_truncate: Some(true),
                        collection_auto_truncate: Some(true),
                    },
                    ..Default::default()
                },
                ..Default::default()
            },
            ..Default::default()
        };
        let preview = PreviewSeed {
            title: Some("Integration Demo Video".to_string()),
            bv_id: Some("BV1xx411c7mD".to_string()),
            uploader: Some("DemoUP".to_string()),
            resolution: Some("1080P".to_string()),
            container: Some("mp4".to_string()),
            total_bytes: Some(100_000_000),
            ..Default::default()
        };
        let raw_task = build_task_from_preview(&req.url, "/tmp/yb-out", Some(&preview));
        let task = apply_download_naming(&req, raw_task, "/tmp/yb-out", 1_700_000_000);
        let task_id = task.id.clone();
        assert_eq!(task.status, "running");
        let file_name = task.file_name.as_deref().expect("named file_name");
        assert!(file_name.contains("Integration Demo Video"));
        assert!(file_name.contains("BV1xx411c7mD"));

        // Seed store history & active_tasks
        store.tasks.history.lock().await.push(task.clone());
        store.tasks.active_tasks.lock().await.push(task.clone());

        // 2. Reserve download slot (concurrency = 1 blocks a second task)
        assert!(try_reserve_download_slot(&store, &task_id, &req).await);
        let second_req = DownloadRequest {
            url: "https://www.bilibili.com/video/BV1yy411c7mE".to_string(),
            ..Default::default()
        };
        assert!(!try_reserve_download_slot(&store, "task-2", &second_req).await);

        // 3. Emit running progress
        update_history_progress(
            &store,
            &task_id,
            45.0,
            Some(45_000_000),
            Some(45_000_000),
            Some("12.0MiB/s".to_string()),
            Some("00:05".to_string()),
            Some("正在下载".to_string()),
            Some(12),
        )
        .expect("update progress");
        assert!(emit_download_progress(
            &sink,
            &store,
            ProgressPayload {
                id: task_id.clone(),
                progress: Some(45.0),
                downloaded_bytes: Some(45_000_000),
                total_bytes: Some(100_000_000),
                speed: Some("12.0MiB/s".to_string()),
                eta: Some("00:05".to_string()),
                status: Some("running".to_string()),
                message: Some("正在下载".to_string()),
                elapsed_seconds: Some(12),
                download_elapsed_seconds: Some(12),
                ..Default::default()
            },
            "test-download",
        ));

        // 4. Pause task -> stale running events suppressed + persisted to SQLite
        set_control_action(&store, &task_id, "paused")
            .await
            .expect("set pause action");
        assert!(!emit_download_progress(
            &sink,
            &store,
            ProgressPayload {
                id: task_id.clone(),
                progress: Some(46.0),
                downloaded_bytes: Some(46_000_000),
                total_bytes: Some(100_000_000),
                speed: Some("12.0MiB/s".to_string()),
                eta: Some("00:04".to_string()),
                status: Some("running".to_string()),
                message: Some("stale".to_string()),
                elapsed_seconds: Some(13),
                download_elapsed_seconds: Some(13),
                ..Default::default()
            },
            "test-stale",
        ));
        assert_eq!(
            take_control_action(&store, &task_id).await.expect("take action"),
            Some("paused".to_string())
        );
        update_history_status(
            &store,
            &task_id,
            "paused",
            Some("已暂停".to_string()),
            Some(45.0),
            Some(12),
            None,
        )
        .await
        .expect("mark paused");

        // Persist paused state to SQLite and verify round-trip
        let history_snapshot = store.tasks.history.lock().await.clone();
        save_task_records_to_db_sync(&db_path, TASK_SCOPE_HISTORY, &history_snapshot)
            .expect("save paused history");
        let reloaded = load_task_records_from_db_sync(&db_path, TASK_SCOPE_HISTORY)
            .expect("load paused history");
        assert_eq!(reloaded.len(), 1);
        assert_eq!(reloaded[0].id, task_id);
        assert_eq!(reloaded[0].status, "paused");
        assert_eq!(reloaded[0].elapsed_seconds, 12);

        // 5. Resume download & advance to 95%
        update_history_status(
            &store,
            &task_id,
            "running",
            Some("继续下载".to_string()),
            Some(45.0),
            Some(12),
            None,
        )
        .await
        .expect("resume");
        update_history_progress(
            &store,
            &task_id,
            95.0,
            Some(95_000_000),
            Some(95_000_000),
            Some("15.0MiB/s".to_string()),
            Some("00:01".to_string()),
            Some("即将完成".to_string()),
            Some(20),
        )
        .expect("update resumed progress");

        // 6. Merge phase: release network slot so task-2 can start while task_id holds merge_semaphore & active_download_jobs
        let plan = YtDlpNativeMergePlan {
            video_format_id: "30080".to_string(),
            audio_format_id: "30280".to_string(),
            video_ext: "mp4".to_string(),
            audio_ext: "m4a".to_string(),
        };
        let snapshot = native_merge_plan_to_snapshot(&plan);
        let restored_plan = native_merge_snapshot_to_plan(&snapshot);
        assert_eq!(restored_plan.video_format_id, "30080");
        assert_eq!(restored_plan.audio_format_id, "30280");

        assert!(release_network_download_slot(&store, &task_id).await);
        assert!(store.tasks.active_download_jobs.lock().await.contains(&task_id));
        let merge_permit = store
            .tasks
            .merge_semaphore
            .clone()
            .try_acquire_owned()
            .expect("acquire merge semaphore");
        assert!(try_reserve_download_slot(&store, "task-2", &second_req).await);
        drop(merge_permit);

        // 7. Finish task, release lifecycle job, persist to completed scope in SQLite
        update_history_status(
            &store,
            &task_id,
            "finished",
            Some("下载完成".to_string()),
            Some(100.0),
            Some(22),
            Some("2026-12-26 12:00:00".to_string()),
        )
        .await
        .expect("finish");
        release_active_download_job(&store, &task_id).await;
        assert!(!store.tasks.active_download_jobs.lock().await.contains(&task_id));

        let final_task = store
            .tasks
            .history
            .lock()
            .await
            .iter()
            .find(|item| item.id == task_id)
            .cloned()
            .expect("final task in history");
        assert_eq!(final_task.status, "finished");
        assert_eq!(final_task.progress, 100.0);

        prepend_task_record_to_db_sync(&db_path, TASK_SCOPE_COMPLETED, &final_task)
            .expect("archive completed task");
        let completed = load_task_records_from_db_sync(&db_path, TASK_SCOPE_COMPLETED)
            .expect("load completed");
        assert_eq!(completed.len(), 1);
        assert_eq!(completed[0].id, task_id);
        assert_eq!(completed[0].status, "finished");

        // Verify only non-stale progress event was emitted
        let events = sink.snapshot();
        assert_eq!(events.len(), 1);
        assert_eq!(events[0].0, "download://progress");
        assert_eq!(events[0].1["progress"], 45.0);

        // Clean up task-2 slot
        release_active_download_job(&store, "task-2").await;
    });

    if let Some(parent) = db_path.parent() {
        let _ = std::fs::remove_dir_all(parent);
    }
}

#[test]
fn cancel_and_error_recovery_releases_slots_and_emits_preview_error() {
    let rt = tokio::runtime::Runtime::new().expect("tokio runtime");
    rt.block_on(async {
        let store = DownloadStore::default();
        *store.runtime_config.runtime_max_concurrent_downloads.lock().await = 1;
        let sink = RecordingEventSink::new();
        let req = DownloadRequest {
            url: "https://www.youtube.com/watch?v=dQw4w9WgXcQ".to_string(),
            ..Default::default()
        };

        // Preview error event emitted cleanly without Tauri runtime
        emit_preview_error(&sink, "sess-err", &req.url, "Sign in to confirm you're not a bot".to_string());
        let events = sink.snapshot();
        assert_eq!(events.len(), 1);
        assert_eq!(events[0].0, "preview://error");
        assert_eq!(events[0].1["sessionId"], "sess-err");

        // Cancelled task frees slot immediately for next task
        assert!(try_reserve_download_slot(&store, "cancel-me", &req).await);
        set_control_action(&store, "cancel-me", "cancelled")
            .await
            .expect("set cancel");
        assert_eq!(
            take_control_action(&store, "cancel-me").await.expect("take cancel"),
            Some("cancelled".to_string())
        );
        release_active_download_job(&store, "cancel-me").await;
        assert!(try_reserve_download_slot(&store, "replacement", &req).await);
        release_active_download_job(&store, "replacement").await;
        assert!(store.tasks.active_network_transfer_jobs.lock().await.is_empty());
        assert!(store.tasks.active_download_jobs.lock().await.is_empty());
    });
}
