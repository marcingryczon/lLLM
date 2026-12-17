//! Tauri commands, grouped by feature. Registered in `crate::run`.

pub mod artifact;
pub mod chat;
pub mod data;
pub mod knowledge;
pub mod mcp;
pub mod memory;
pub mod sessions;
pub mod settings;

/// Runs slow work (the whole history, many files) off the window's thread: a plain
/// `#[tauri::command] fn` runs on it and the window stands still meanwhile.
pub(crate) async fn in_background<T: Send + 'static>(work: impl FnOnce() -> T + Send + 'static) -> Result<T, String> {
    tauri::async_runtime::spawn_blocking(work).await.map_err(|e| e.to_string())
}
