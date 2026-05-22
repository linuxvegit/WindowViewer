//! Tauri command proxies. Each `#[tauri::command]` translates a UI
//! invocation into a `WorkerCmd` via the supervisor.

pub mod commands;
