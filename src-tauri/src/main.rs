#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

/// 应用程序入口，负责启动 Tauri 桌面应用。
fn main() {
    yb_down_lib::run()
}
