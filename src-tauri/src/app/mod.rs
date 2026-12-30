#[cfg(target_os = "windows")]
use std::ffi::OsStr;
#[cfg(target_os = "windows")]
use std::os::windows::ffi::OsStrExt;
use std::{
    collections::HashSet,
    env,
    path::PathBuf,
    sync::{
        atomic::{AtomicBool, AtomicU64, Ordering},
        Arc, Condvar, Mutex, OnceLock,
    },
};

use serde::{Deserialize, Serialize};
use serde_json::{Map as JsonMap, Value as JsonValue};
use tauri::{
    async_runtime,
    menu::{MenuBuilder, MenuEvent},
    tray::{MouseButton, MouseButtonState, TrayIcon, TrayIconBuilder, TrayIconEvent},
    AppHandle, Emitter, LogicalSize, Manager, PhysicalPosition, RunEvent, WindowEvent,
};
use tokio::process::Child;
use tokio::sync::Mutex as AsyncMutex;
#[cfg(target_os = "windows")]
use windows_sys::Win32::{
    Foundation::{
        CloseHandle, GetLastError, ERROR_ALREADY_EXISTS, HANDLE, HWND, LPARAM, LRESULT, WPARAM,
    },
    System::DataExchange::{AddClipboardFormatListener, RemoveClipboardFormatListener},
    System::LibraryLoader::GetModuleHandleW,
    System::Threading::CreateMutexW,
    UI::WindowsAndMessaging::{
        CreateWindowExW, DefWindowProcW, DispatchMessageW, FindWindowW, GetMessageW,
        PostMessageW, PostQuitMessage, RegisterClassW, TranslateMessage, MSG,
        WM_CLIPBOARDUPDATE, WM_CREATE, WM_DESTROY, WM_USER, WNDCLASSW,
    },
};

mod auth;
mod builders;
mod command_registry;
mod commands;
mod toolchain_commands;
mod constants;
mod download;
mod event_sink;
#[path = "jobs_impl.rs"]
mod jobs;
mod models;
mod preview;
mod runtime;
mod state;

use self::{
    auth::*, builders::*, constants::*, download::*, jobs::*, models::*, preview::*, runtime::*,
    state::*,
};

const MAIN_WINDOW_LABEL: &str = "main";
const TRAY_ICON_ID: &str = "main-tray";
const TRAY_MENU_SHOW_ID: &str = "tray_show";
const TRAY_MENU_QUIT_ID: &str = "tray_quit";
const HISTORY_LOADED_EVENT: &str = "history://loaded";
const CLIPBOARD_CHANGED_EVENT: &str = "clipboard://changed";
#[cfg(target_os = "windows")]
const SINGLE_INSTANCE_MUTEX_NAME: &str = "Local\\YbDown.SingleInstance";
#[cfg(target_os = "windows")]
const CLIPBOARD_LISTENER_CLASS_NAME: &str = "YbDownClipboardListener";
#[cfg(target_os = "windows")]
const SHOW_MAIN_WINDOW_MESSAGE: u32 = WM_USER + 1;
#[cfg(target_os = "windows")]
static SINGLE_INSTANCE_MUTEX: OnceLock<SingleInstanceGuard> = OnceLock::new();
#[cfg(target_os = "windows")]
static CLIPBOARD_LISTENER_APP: OnceLock<AppHandle> = OnceLock::new();
#[cfg(target_os = "windows")]
static LAST_CLIPBOARD_TEXT: OnceLock<Mutex<Option<String>>> = OnceLock::new();
const WINDOW_STATE_SETTINGS_KEY: &str = "windowState";
const MAIN_WINDOW_STATE_KEY: &str = "main";
static APP_SETTINGS_WRITE_LOCK: OnceLock<AsyncMutex<()>> = OnceLock::new();
static WINDOW_STATE_SAVE_DEBOUNCE_SEQ: AtomicU64 = AtomicU64::new(0);
static APP_EXIT_AFTER_WINDOW_STATE_SAVE: AtomicBool = AtomicBool::new(false);
const MAIN_WINDOW_DEFAULT_WIDTH: f64 = 1320.0;
const MAIN_WINDOW_DEFAULT_HEIGHT: f64 = 900.0;
const MAIN_WINDOW_MIN_DIMENSION: f64 = 200.0;
const MAIN_WINDOW_HIDDEN_POSITION_THRESHOLD: f64 = -32000.0;

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
struct PersistedWindowState {
    #[serde(default)]
    width: Option<f64>,
    #[serde(default)]
    height: Option<f64>,
    #[serde(default)]
    x: Option<f64>,
    #[serde(default)]
    y: Option<f64>,
    #[serde(default)]
    maximized: bool,
}

pub(super) fn app_settings_write_lock() -> &'static AsyncMutex<()> {
    APP_SETTINGS_WRITE_LOCK.get_or_init(|| AsyncMutex::new(()))
}

#[cfg(target_os = "windows")]
struct SingleInstanceGuard(isize);

#[cfg(target_os = "windows")]
impl Drop for SingleInstanceGuard {
    /// 在单实例锁释放时删除当前进程写入的锁文件。
    fn drop(&mut self) {
        if self.0 != 0 {
            unsafe {
                CloseHandle(self.0 as HANDLE);
            }
        }
    }
}

#[cfg(target_os = "windows")]
/// 尝试获取应用的单实例运行锁。
fn acquire_single_instance() -> bool {
    let name = OsStr::new(SINGLE_INSTANCE_MUTEX_NAME)
        .encode_wide()
        .chain(std::iter::once(0))
        .collect::<Vec<u16>>();

    let handle = unsafe { CreateMutexW(std::ptr::null(), 0, name.as_ptr()) };
    if handle.is_null() {
        return true;
    }

    let already_exists = unsafe { GetLastError() } == ERROR_ALREADY_EXISTS;
    if already_exists {
        request_existing_instance_show_main_window();
        unsafe {
            CloseHandle(handle);
        }
        return false;
    }

    let _ = SINGLE_INSTANCE_MUTEX.set(SingleInstanceGuard(handle as isize));
    true
}

#[cfg(target_os = "windows")]
fn request_existing_instance_show_main_window() {
    let class_name = to_wide_null(CLIPBOARD_LISTENER_CLASS_NAME);
    let hwnd = unsafe { FindWindowW(class_name.as_ptr(), class_name.as_ptr()) };
    if hwnd.is_null() {
        return;
    }

    unsafe {
        PostMessageW(hwnd, SHOW_MAIN_WINDOW_MESSAGE, 0, 0);
    }
}

/// 显示主窗口：取消最小化、显示窗口并聚焦。
fn show_main_window(app: &AppHandle) {
    if let Some(window) = app.get_webview_window(MAIN_WINDOW_LABEL) {
        let _ = window.unminimize();
        let _ = window.show();
        let _ = window.set_focus();
    }
}

fn app_settings_file_path() -> Result<PathBuf, String> {
    Ok(yb_root_dir()?.join("settings.json"))
}

fn normalize_main_window_dimension(value: f64, fallback: f64) -> f64 {
    if !value.is_finite() {
        return fallback;
    }

    if value < MAIN_WINDOW_MIN_DIMENSION {
        return fallback;
    }

    value.round()
}

fn is_hidden_window_position(value: f64) -> bool {
    value <= MAIN_WINDOW_HIDDEN_POSITION_THRESHOLD
}

fn should_restore_main_window_position(x: f64, y: f64) -> bool {
    x.is_finite() && y.is_finite() && !is_hidden_window_position(x) && !is_hidden_window_position(y)
}

/// 判断保存的窗口左上角物理坐标是否落在当前任一可用显示器的可见区域内（避免拔掉副屏后窗口跑到屏幕外）。
fn is_position_visible_on_monitors(x: f64, y: f64, monitors: &[(f64, f64, f64, f64)]) -> bool {
    if !should_restore_main_window_position(x, y) {
        return false;
    }
    if monitors.is_empty() {
        return true;
    }
    monitors.iter().any(|&(mon_x, mon_y, mon_w, mon_h)| {
        let min_x = mon_x - 200.0;
        let max_x = mon_x + (mon_w - 100.0).max(0.0);
        let min_y = mon_y - 40.0;
        let max_y = mon_y + (mon_h - 60.0).max(0.0);
        x >= min_x && x <= max_x && y >= min_y && y <= max_y
    })
}

fn sanitize_persisted_main_window_state(
    state: PersistedWindowState,
) -> (PersistedWindowState, bool) {
    let mut sanitized = state.clone();
    let mut changed = false;

    match (state.width, state.height) {
        (Some(width), Some(height)) => {
            let normalized_width =
                normalize_main_window_dimension(width, MAIN_WINDOW_DEFAULT_WIDTH);
            let normalized_height =
                normalize_main_window_dimension(height, MAIN_WINDOW_DEFAULT_HEIGHT);
            if sanitized.width != Some(normalized_width) {
                sanitized.width = Some(normalized_width);
                changed = true;
            }
            if sanitized.height != Some(normalized_height) {
                sanitized.height = Some(normalized_height);
                changed = true;
            }
        }
        (Some(_), None) | (None, Some(_)) => {
            sanitized.width = Some(MAIN_WINDOW_DEFAULT_WIDTH);
            sanitized.height = Some(MAIN_WINDOW_DEFAULT_HEIGHT);
            changed = true;
        }
        (None, None) => {}
    }

    if let (Some(x), Some(y)) = (state.x, state.y) {
        if !should_restore_main_window_position(x, y) {
            sanitized.x = None;
            sanitized.y = None;
            changed = true;
        }
    }

    (sanitized, changed)
}

fn load_main_window_state() -> Option<PersistedWindowState> {
    let path = app_settings_file_path().ok()?;
    let content = std::fs::read_to_string(path).ok()?;
    let root = serde_json::from_str::<JsonValue>(&content).ok()?;
    let object = root.as_object()?;
    let window_state = object.get(WINDOW_STATE_SETTINGS_KEY)?;
    let window_state = window_state.as_object()?;
    serde_json::from_value::<PersistedWindowState>(window_state.get(MAIN_WINDOW_STATE_KEY)?.clone())
        .ok()
}

/// 根据窗口当前状态构造待持久化的快照；最小化或隐藏状态直接跳过，避免覆盖有效几何信息或最大化标记。
fn capture_main_window_snapshot(
    visible: bool,
    minimized: bool,
    maximized: bool,
    size: Option<(f64, f64)>,
    position: Option<(f64, f64)>,
) -> Option<PersistedWindowState> {
    if !visible || minimized {
        return None;
    }
    Some(collect_main_window_state(maximized, size, position))
}

fn capture_window_state_sync(window: &tauri::Window) -> Option<PersistedWindowState> {
    let visible = window.is_visible().unwrap_or(true);
    let minimized = window.is_minimized().unwrap_or(false);
    let maximized = window.is_maximized().ok()?;
    let size = if maximized {
        None
    } else if let (Ok(size), Ok(scale_factor)) = (window.inner_size(), window.scale_factor()) {
        let logical_size = size.to_logical::<f64>(scale_factor);
        Some((logical_size.width, logical_size.height))
    } else {
        None
    };
    let position = if maximized {
        None
    } else {
        window
            .outer_position()
            .ok()
            .map(|position| (position.x as f64, position.y as f64))
    };
    capture_main_window_snapshot(visible, minimized, maximized, size, position)
}

fn save_main_window_state(window: &tauri::Window) {
    let Some(next_state) = capture_window_state_sync(window) else {
        return;
    };
    async_runtime::spawn(async move {
        let _ = persist_main_window_state_async(next_state).await;
    });
}

fn collect_main_window_state(
    maximized: bool,
    size: Option<(f64, f64)>,
    position: Option<(f64, f64)>,
) -> PersistedWindowState {
    let mut next_state = load_main_window_state().unwrap_or_default();
    next_state.maximized = maximized;

    if !maximized {
        if let Some((width, height)) = size {
            if width >= MAIN_WINDOW_MIN_DIMENSION && height >= MAIN_WINDOW_MIN_DIMENSION {
                next_state.width = Some(width);
                next_state.height = Some(height);
            }
        }
        if let Some((x, y)) = position {
            if should_restore_main_window_position(x, y) {
                next_state.x = Some(x);
                next_state.y = Some(y);
            }
        }
    }

    next_state
}

async fn persist_main_window_state_async(
    next_state: PersistedWindowState,
) -> Result<PersistedWindowState, String> {
    let _write_guard = app_settings_write_lock().lock().await;
    let path = match app_settings_file_path() {
        Ok(path) => path,
        Err(err) => return Err(err),
    };
    let existing = match tokio::fs::read_to_string(&path).await {
        Ok(content) => serde_json::from_str::<JsonValue>(&content)
            .unwrap_or_else(|_| JsonValue::Object(JsonMap::new())),
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => {
            JsonValue::Object(JsonMap::new())
        }
        Err(err) => {
            return Err(format!(
                "读取设置文件失败 [{}]: {err}",
                path.to_string_lossy()
            ))
        }
    };
    let mut root = match existing {
        JsonValue::Object(map) => map,
        _ => JsonMap::new(),
    };
    let mut window_state_map = match root.remove(WINDOW_STATE_SETTINGS_KEY) {
        Some(JsonValue::Object(map)) => map,
        _ => JsonMap::new(),
    };
    let Ok(serialized_state) = serde_json::to_value(next_state.clone()) else {
        return Err("序列化窗口状态失败".to_string());
    };
    window_state_map.insert(MAIN_WINDOW_STATE_KEY.to_string(), serialized_state);
    root.insert(
        WINDOW_STATE_SETTINGS_KEY.to_string(),
        JsonValue::Object(window_state_map),
    );

    if let Some(parent) = path.parent() {
        tokio::fs::create_dir_all(parent).await.map_err(|err| {
            format!("创建设置目录失败 [{}]: {err}", parent.to_string_lossy())
        })?;
    }
    let serialized_root = serde_json::to_string_pretty(&JsonValue::Object(root))
        .map_err(|err| format!("序列化设置文件失败: {err}"))?;
    let temp_path = path.with_extension("json.tmp");
    tokio::fs::write(&temp_path, &serialized_root)
        .await
        .map_err(|err| format!("写入设置临时文件失败 [{}]: {err}", temp_path.to_string_lossy()))?;
    if let Err(_rename_err) = tokio::fs::rename(&temp_path, &path).await {
        tokio::fs::write(&path, &serialized_root)
            .await
            .map_err(|err| format!("写入设置文件失败 [{}]: {err}", path.to_string_lossy()))?;
        let _ = tokio::fs::remove_file(&temp_path).await;
    }

    Ok(next_state)
}

async fn save_webview_main_window_state_async(
    window: &tauri::WebviewWindow,
) -> Result<Option<PersistedWindowState>, String> {
    let visible = window.is_visible().unwrap_or(true);
    let minimized = window.is_minimized().unwrap_or(false);
    let maximized = match window.is_maximized() {
        Ok(value) => value,
        Err(err) => return Err(format!("读取窗口最大化状态失败: {err}")),
    };

    let size = if maximized {
        None
    } else if let (Ok(size), Ok(scale_factor)) = (window.inner_size(), window.scale_factor()) {
        let logical_size = size.to_logical::<f64>(scale_factor);
        Some((logical_size.width, logical_size.height))
    } else {
        None
    };
    let position = if maximized {
        None
    } else {
        window
            .outer_position()
            .ok()
            .map(|position| (position.x as f64, position.y as f64))
    };
    let Some(next_state) =
        capture_main_window_snapshot(visible, minimized, maximized, size, position)
    else {
        return Ok(None);
    };

    persist_main_window_state_async(next_state).await.map(Some)
}

async fn cleanup_active_runtime_before_exit(app: &AppHandle) {
    let Some(store) = app.try_state::<DownloadStore>() else {
        return;
    };

    {
        let tokens = store.proc_registry.direct_download_cancellations.lock().await;
        for token in tokens.values() {
            token.cancel();
        }
    }

    let suspended_pids: Vec<u32> = store
        .proc_registry
        .suspended_ffmpeg_pids
        .lock()
        .await
        .drain()
        .map(|(_, pid)| pid)
        .collect();
    for pid in suspended_pids {
        let _ = resume_process_by_pid(pid).await;
        let _ = kill_process_by_pid(pid).await;
    }

    let download_pids: Vec<u32> = store
        .proc_registry.process_ids
        .lock()
        .await
        .drain()
        .map(|(_, pid)| pid)
        .collect();
    for pid in download_pids {
        let _ = kill_process_by_pid(pid).await;
    }

    let download_children: Vec<Arc<AsyncMutex<Child>>> = store
        .proc_registry.processes
        .lock()
        .await
        .drain()
        .map(|(_, child)| child)
        .collect();
    for child in download_children {
        let mut guard = child.lock().await;
        if let Some(pid) = guard.id() {
            let _ = kill_process_by_pid(pid).await;
        }
        let _ = guard.kill().await;
    }

    let stop_guard_children: Vec<Arc<AsyncMutex<Child>>> = store
        .proc_registry.download_stop_guards
        .lock()
        .await
        .drain()
        .map(|(_, child)| child)
        .collect();
    for child in stop_guard_children {
        let mut guard = child.lock().await;
        if let Some(pid) = guard.id() {
            let _ = kill_process_by_pid(pid).await;
        }
        let _ = guard.kill().await;
    }

    let preview_handles: Vec<PreviewProcessHandle> = store
        .proc_registry.preview_processes
        .lock()
        .await
        .drain()
        .flat_map(|(_, handles)| handles)
        .collect();
    for handle in preview_handles {
        if let Some(pid) = handle.pid {
            let _ = kill_process_by_pid(pid).await;
        }
        let mut guard = handle.child.lock().await;
        if let Some(pid) = guard.id() {
            let _ = kill_process_by_pid(pid).await;
        }
        let _ = guard.kill().await;
    }

    let _ = tokio::time::timeout(
        std::time::Duration::from_secs(2),
        flush_dirty_history_records(&store),
    )
    .await;
}

fn save_main_window_state_then_exit(app: &AppHandle, exit_code: i32) {
    if APP_EXIT_AFTER_WINDOW_STATE_SAVE.swap(true, Ordering::Relaxed) {
        return;
    }

    let app_handle = app.clone();
    let main_window = app.get_webview_window(MAIN_WINDOW_LABEL);
    async_runtime::spawn(async move {
        if let Some(window) = main_window {
            let _ = save_webview_main_window_state_async(&window).await;
        }
        let _ = tokio::time::timeout(
            std::time::Duration::from_secs(3),
            cleanup_active_runtime_before_exit(&app_handle),
        )
        .await;
        let _ = tokio::time::timeout(
            std::time::Duration::from_secs(3),
            stop_bgutil_provider_if_managed(),
        )
        .await;
        app_handle.exit(exit_code);
    });
}

fn restore_main_window_state(window: &tauri::WebviewWindow) {
    let Some(state) = load_main_window_state() else {
        return;
    };
    let (mut sanitized_state, mut changed) = sanitize_persisted_main_window_state(state);

    let monitors = window
        .available_monitors()
        .ok()
        .unwrap_or_default()
        .into_iter()
        .map(|monitor| {
            let pos = monitor.position();
            let size = monitor.size();
            (
                pos.x as f64,
                pos.y as f64,
                size.width as f64,
                size.height as f64,
            )
        })
        .collect::<Vec<_>>();

    let mut need_center = false;
    if let (Some(x), Some(y)) = (sanitized_state.x, sanitized_state.y) {
        if is_position_visible_on_monitors(x, y, &monitors) {
            let _ = window.set_position(PhysicalPosition::new(x, y));
        } else {
            sanitized_state.x = None;
            sanitized_state.y = None;
            changed = true;
            need_center = true;
        }
    }

    if let (Some(width), Some(height)) = (sanitized_state.width, sanitized_state.height) {
        let (clamped_w, clamped_h) = if let Ok(Some(monitor)) = window.current_monitor() {
            let scale = monitor.scale_factor().max(0.5);
            let max_w = (monitor.size().width as f64 / scale).max(MAIN_WINDOW_MIN_DIMENSION);
            let max_h = (monitor.size().height as f64 / scale).max(MAIN_WINDOW_MIN_DIMENSION);
            (width.min(max_w), height.min(max_h))
        } else {
            (width, height)
        };
        if (clamped_w - width).abs() > f64::EPSILON || (clamped_h - height).abs() > f64::EPSILON {
            sanitized_state.width = Some(clamped_w.round());
            sanitized_state.height = Some(clamped_h.round());
            changed = true;
        }
        let _ = window.set_size(LogicalSize::new(clamped_w, clamped_h));
    }

    if need_center {
        let _ = window.center();
    }

    if sanitized_state.maximized {
        let _ = window.maximize();
    }

    if changed {
        async_runtime::spawn(async move {
            let _ = persist_main_window_state_async(sanitized_state).await;
        });
    }
}

#[cfg(target_os = "windows")]
fn clipboard_text_cache() -> &'static Mutex<Option<String>> {
    LAST_CLIPBOARD_TEXT.get_or_init(|| Mutex::new(None))
}

#[cfg(target_os = "windows")]
fn to_wide_null(value: &str) -> Vec<u16> {
    OsStr::new(value)
        .encode_wide()
        .chain(std::iter::once(0))
        .collect()
}

#[cfg(target_os = "windows")]
fn emit_clipboard_changed_event() {
    let enabled = clipboard_monitor_state()
        .0
        .lock()
        .map(|guard| *guard)
        .unwrap_or(false);
    if !enabled {
        return;
    }
    let Some(app) = CLIPBOARD_LISTENER_APP.get() else {
        return;
    };
    let Ok(mut clipboard) = arboard::Clipboard::new() else {
        return;
    };
    let Ok(text) = clipboard.get_text() else {
        return;
    };
    let normalized = text.trim().to_string();

    let Ok(mut last_text) = clipboard_text_cache().lock() else {
        return;
    };
    if last_text
        .as_ref()
        .is_some_and(|cached| cached == &normalized)
    {
        return;
    }
    *last_text = Some(normalized.clone());
    let _ = app.emit(CLIPBOARD_CHANGED_EVENT, normalized);
}

#[cfg(target_os = "windows")]
unsafe extern "system" fn clipboard_listener_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match msg {
        WM_CREATE => {
            AddClipboardFormatListener(hwnd);
            0
        }
        WM_CLIPBOARDUPDATE => {
            emit_clipboard_changed_event();
            0
        }
        SHOW_MAIN_WINDOW_MESSAGE => {
            if let Some(app) = CLIPBOARD_LISTENER_APP.get() {
                show_main_window(app);
            }
            0
        }
        WM_DESTROY => {
            RemoveClipboardFormatListener(hwnd);
            PostQuitMessage(0);
            0
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}

#[cfg(target_os = "windows")]
fn start_clipboard_listener(app: AppHandle) {
    let _ = CLIPBOARD_LISTENER_APP.set(app);
    std::thread::spawn(move || {
        let class_name = to_wide_null(CLIPBOARD_LISTENER_CLASS_NAME);
        let instance = unsafe { GetModuleHandleW(std::ptr::null()) };
        let mut window_class: WNDCLASSW = unsafe { std::mem::zeroed() };
        window_class.lpfnWndProc = Some(clipboard_listener_wnd_proc);
        window_class.hInstance = instance;
        window_class.lpszClassName = class_name.as_ptr();

        unsafe {
            RegisterClassW(&window_class);
        }

        let hwnd = unsafe {
            CreateWindowExW(
                0,
                class_name.as_ptr(),
                class_name.as_ptr(),
                0,
                0,
                0,
                0,
                0,
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                instance,
                std::ptr::null(),
            )
        };
        if hwnd.is_null() {
            return;
        }

        let mut msg: MSG = unsafe { std::mem::zeroed() };
        while unsafe { GetMessageW(&mut msg, std::ptr::null_mut(), 0, 0) } > 0 {
            unsafe {
                TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
        }
    });
}

static CLIPBOARD_MONITOR_STATE: OnceLock<(Mutex<bool>, Condvar)> = OnceLock::new();

fn clipboard_monitor_state() -> &'static (Mutex<bool>, Condvar) {
    CLIPBOARD_MONITOR_STATE.get_or_init(|| (Mutex::new(load_clipboard_monitoring_enabled()), Condvar::new()))
}

/// 根据 `settings.json` JSON 值判断是否需要启用剪贴板监听。
///
/// 只要 `autoClipboardParsingEnabled == true` 或 `clipboardRecordMode != "none"` 即认为需要监听；
/// 配置缺失或解析失败时默认返回 `true`（与前端默认 `clipboardRecordMode: "all"` 保持一致）。
pub(in crate::app) fn is_clipboard_monitoring_enabled_from_value(value: &JsonValue) -> bool {
    let auto_parse = value
        .get("autoClipboardParsingEnabled")
        .and_then(JsonValue::as_bool)
        .unwrap_or(false);
    if auto_parse {
        return true;
    }
    match value
        .get("clipboardRecordMode")
        .and_then(JsonValue::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        Some("none") => false,
        _ => true,
    }
}

fn load_clipboard_monitoring_enabled() -> bool {
    app_settings_file_path_sync()
        .ok()
        .and_then(|path| std::fs::read_to_string(path).ok())
        .and_then(|content| serde_json::from_str::<JsonValue>(&content).ok())
        .map(|value| is_clipboard_monitoring_enabled_from_value(&value))
        .unwrap_or(true)
}

/// 在保存应用设置后动态启停后台剪贴板监听线程，关闭时立即挂起休眠以消除空闲唤醒。
pub(in crate::app) fn update_clipboard_monitoring_enabled_from_settings(value: &JsonValue) {
    let enabled = is_clipboard_monitoring_enabled_from_value(value);
    let (lock, cvar) = clipboard_monitor_state();
    if let Ok(mut guard) = lock.lock() {
        if *guard != enabled {
            *guard = enabled;
            cvar.notify_all();
        }
    }
}

#[cfg(not(target_os = "windows"))]
fn start_clipboard_listener(app: AppHandle) {
    std::thread::spawn(move || {
        let mut clipboard: Option<arboard::Clipboard> = None;
        let mut last_text: Option<String> = None;

        loop {
            let (lock, cvar) = clipboard_monitor_state();
            let mut enabled = lock.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
            while !*enabled {
                // 监听关闭时释放剪贴板句柄并彻底阻塞，零 CPU 唤醒、零 macOS 粘贴板访问。
                clipboard = None;
                last_text = None;
                enabled = cvar
                    .wait(enabled)
                    .unwrap_or_else(|poisoned| poisoned.into_inner());
            }
            drop(enabled);

            if clipboard.is_none() {
                clipboard = arboard::Clipboard::new().ok();
                if let Some(cb) = clipboard.as_mut() {
                    last_text = cb.get_text().ok().map(|text| text.trim().to_string());
                }
            } else if let Some(cb) = clipboard.as_mut() {
                match cb.get_text() {
                    Ok(text) => {
                        let normalized = text.trim().to_string();
                        if !last_text
                            .as_ref()
                            .is_some_and(|cached| cached == &normalized)
                        {
                            last_text = Some(normalized.clone());
                            let _ = app.emit(CLIPBOARD_CHANGED_EVENT, normalized);
                        }
                    }
                    Err(_) => {
                        // 若底层剪贴板会话失效则置空，下次轮询时按需重建。
                        clipboard = None;
                    }
                }
            }

            let wait_guard = lock.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
            let _ = cvar.wait_timeout(wait_guard, std::time::Duration::from_millis(1200));
        }
    });
}

fn schedule_main_window_state_save(window: tauri::Window) {
    let seq = WINDOW_STATE_SAVE_DEBOUNCE_SEQ.fetch_add(1, Ordering::Relaxed) + 1;
    async_runtime::spawn(async move {
        tokio::time::sleep(std::time::Duration::from_millis(800)).await;
        if WINDOW_STATE_SAVE_DEBOUNCE_SEQ.load(Ordering::Relaxed) == seq {
            save_main_window_state(&window);
        }
    });
}

/// 从已存在的锁文件中读取占用实例的信息。
async fn load_history_into_store(app: AppHandle, store: DownloadStore) {
    let loaded_history = load_history_async().await;
    let loaded_completed_history = load_completed_history_async().await;
    let loaded_active_tasks = loaded_history
        .iter()
        .filter(|item| is_active_task_status(&item.status))
        .cloned()
        .collect::<Vec<_>>();
    {
        let mut history = store.tasks.history.lock().await;
        if history.is_empty() {
            *history = loaded_history;
        } else if !loaded_history.is_empty() {
            let existing_ids = history
                .iter()
                .map(|item| item.id.clone())
                .collect::<HashSet<_>>();
            // 保持“最新任务在索引 0”的约定：新创建的任务在前，加载的旧历史在后。
            let mut merged_history = history.clone();
            merged_history.extend(
                loaded_history
                    .into_iter()
                    .filter(|item| !existing_ids.contains(&item.id)),
            );
            merged_history.truncate(MAX_HISTORY_TASKS);
            *history = merged_history;
        }
    }
    {
        let mut completed_history = store.tasks.completed_history.lock().await;
        if completed_history.is_empty() {
            *completed_history = loaded_completed_history;
        } else if !loaded_completed_history.is_empty() {
            let existing_ids = completed_history
                .iter()
                .map(|item| item.id.clone())
                .collect::<HashSet<_>>();
            let mut merged_history = completed_history.clone();
            merged_history.extend(
                loaded_completed_history
                    .into_iter()
                    .filter(|item| !existing_ids.contains(&item.id)),
            );
            *completed_history = merged_history;
        }
    }
    {
        let mut active_tasks = store.tasks.active_tasks.lock().await;
        if active_tasks.is_empty() {
            *active_tasks = loaded_active_tasks;
        }
    }
    mark_history_store_loaded();

    let _ = app.emit(HISTORY_LOADED_EVENT, ());
}

/// 注册应用状态与 Tauri 命令，并启动桌面应用运行时。
#[cfg_attr(mobile, tauri::mobile_entry_point)]
/// 初始化 Tauri 应用并注册窗口、状态和命令。
pub fn run() {
    command_registry::install_panic_hook();
    #[cfg(target_os = "windows")]
    if !acquire_single_instance() {
        return;
    }

    let store = DownloadStore::default();

    let app = tauri::Builder::default()
        .plugin(tauri_plugin_notification::init())
        .manage(store)
        .setup(|app| {
            if let Some(window) = app.get_webview_window(MAIN_WINDOW_LABEL) {
                restore_main_window_state(&window);
            }
            start_clipboard_listener(app.handle().clone());
            let app_handle = app.handle().clone();
            let store = app.state::<DownloadStore>().inner().clone();
            async_runtime::spawn(async {
                let _ = refresh_active_yt_dlp_channel_async().await;
            });
            async_runtime::spawn(async move {
                load_history_into_store(app_handle, store).await;
            });

            let tray_menu = MenuBuilder::new(app)
                .text(TRAY_MENU_SHOW_ID, "显示界面")
                .text(TRAY_MENU_QUIT_ID, "退出")
                .build()?;

            let mut tray_builder = TrayIconBuilder::with_id(TRAY_ICON_ID).menu(&tray_menu);

            if let Some(icon) = app.default_window_icon().cloned() {
                tray_builder = tray_builder.icon(icon);
            }

            tray_builder
                .show_menu_on_left_click(false)
                .on_menu_event(|app, event: MenuEvent| match event.id().as_ref() {
                    TRAY_MENU_SHOW_ID => show_main_window(app),
                    TRAY_MENU_QUIT_ID => save_main_window_state_then_exit(app, 0),
                    _ => {}
                })
                .on_tray_icon_event(|tray: &TrayIcon<_>, event: TrayIconEvent| {
                    if let TrayIconEvent::Click {
                        button: MouseButton::Left,
                        button_state: MouseButtonState::Up,
                        ..
                    } = event
                    {
                        show_main_window(tray.app_handle());
                    }
                })
                .build(app)?;

            Ok(())
        })
        .on_window_event(|window, event| {
            if window.label() != MAIN_WINDOW_LABEL {
                return;
            }

            match event {
                WindowEvent::CloseRequested { api, .. } => {
                    WINDOW_STATE_SAVE_DEBOUNCE_SEQ.fetch_add(1, Ordering::Relaxed);
                    save_main_window_state(window);
                    api.prevent_close();
                    let _ = window.hide();
                }
                WindowEvent::Moved(_) | WindowEvent::Resized(_) => {
                    schedule_main_window_state_save(window.clone());
                }
                _ => {}
            }
        })
        .invoke_handler(command_registry::invoke_handler())
        .build(tauri::generate_context!())
        .expect("error while building tauri application");

    app.run(|app, event| match event {
        RunEvent::ExitRequested { api, .. } => {
            if !APP_EXIT_AFTER_WINDOW_STATE_SAVE.load(Ordering::Relaxed) {
                api.prevent_exit();
                save_main_window_state_then_exit(app, 0);
            }
        }
        #[cfg(target_os = "macos")]
        RunEvent::Reopen {
            has_visible_windows,
            ..
        } => {
            if !has_visible_windows {
                show_main_window(app);
            }
        }
        _ => {}
    });
}

#[cfg(test)]
mod pipeline_integration_tests;

#[cfg(test)]
mod window_state_tests {
    use super::*;

    #[test]
    fn is_position_visible_on_monitors_rejects_unplugged_secondary_display() {
        let single_primary = vec![(0.0, 0.0, 1920.0, 1080.0)];
        assert!(is_position_visible_on_monitors(100.0, 100.0, &single_primary));
        assert!(!is_position_visible_on_monitors(2200.0, 100.0, &single_primary));
        assert!(!is_position_visible_on_monitors(-32000.0, -32000.0, &single_primary));

        let dual_displays = vec![(0.0, 0.0, 1920.0, 1080.0), (1920.0, 0.0, 1920.0, 1080.0)];
        assert!(is_position_visible_on_monitors(2200.0, 100.0, &dual_displays));
    }

    #[test]
    fn capture_main_window_snapshot_skips_minimized_or_hidden_window() {
        assert!(capture_main_window_snapshot(false, false, false, Some((1200.0, 800.0)), Some((100.0, 100.0))).is_none());
        assert!(capture_main_window_snapshot(true, true, false, Some((0.0, 0.0)), Some((-32000.0, -32000.0))).is_none());
        assert!(capture_main_window_snapshot(true, false, true, None, None).is_some());
    }

    #[test]
    fn is_clipboard_monitoring_enabled_from_value_respects_flags_and_defaults() {
        assert!(is_clipboard_monitoring_enabled_from_value(&serde_json::json!({})));
        assert!(is_clipboard_monitoring_enabled_from_value(&serde_json::json!({
            "clipboardRecordMode": "all",
            "autoClipboardParsingEnabled": false
        })));
        assert!(!is_clipboard_monitoring_enabled_from_value(&serde_json::json!({
            "clipboardRecordMode": "none",
            "autoClipboardParsingEnabled": false
        })));
        assert!(is_clipboard_monitoring_enabled_from_value(&serde_json::json!({
            "clipboardRecordMode": "none",
            "autoClipboardParsingEnabled": true
        })));
    }
}
