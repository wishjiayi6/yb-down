use crate::app::runtime::{
    app_data_dir_async, query_download_stats_sync, reset_download_stats_sync,
    set_download_stats_recording_enabled_sync, task_state_db_path, DownloadStatsRequest,
    DownloadStatsResponse,
};

#[tauri::command]
/// 按时间范围返回下载统计汇总与图表数据。
pub(super) async fn get_download_stats(
    request: Option<DownloadStatsRequest>,
) -> Result<DownloadStatsResponse, String> {
    let base_dir = app_data_dir_async().await?;
    let db_path = task_state_db_path(&base_dir);
    let range = request.as_ref().and_then(|req| req.range.clone());
    let platform = request.and_then(|req| req.platform);
    tauri::async_runtime::spawn_blocking(move || {
        query_download_stats_sync(&db_path, range.as_deref(), platform.as_deref())
    })
    .await
    .map_err(|err| format!("查询下载统计线程失败: {err}"))?
}

#[tauri::command]
/// 开启或暂停下载统计记录。
pub(super) async fn set_download_stats_recording_enabled(enabled: bool) -> Result<bool, String> {
    let base_dir = app_data_dir_async().await?;
    let db_path = task_state_db_path(&base_dir);
    tauri::async_runtime::spawn_blocking(move || {
        set_download_stats_recording_enabled_sync(&db_path, enabled)
    })
    .await
    .map_err(|err| format!("更新下载统计开关线程失败: {err}"))?
}

#[tauri::command]
/// 重置所有已累计的下载统计数据（不影响历史记录）。
pub(super) async fn reset_download_stats() -> Result<u64, String> {
    let base_dir = app_data_dir_async().await?;
    let db_path = task_state_db_path(&base_dir);
    tauri::async_runtime::spawn_blocking(move || reset_download_stats_sync(&db_path))
        .await
        .map_err(|err| format!("重置下载统计线程失败: {err}"))?
}
