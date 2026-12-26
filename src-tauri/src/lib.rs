/// 应用模块，包含 Tauri 命令、下载逻辑、预览功能等核心实现。
mod app;

/// 导出应用运行时入口函数，供 main.rs 调用。
pub use app::run;
