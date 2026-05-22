//! `#[tauri::command]` proxies. See spec §4.2.

use crate::error::ActivateResult;
use crate::win32::enumerate::WindowInfo;
use crate::win32::monitor::MonitorInfo;
use crate::worker::commands::WorkerCmd;
use crate::worker::supervisor::Supervisor;
use tauri::State;
use tokio::sync::{oneshot, Mutex};

/// Shared Supervisor behind a tokio mutex. Only one command at a time
/// crosses the IPC↔worker boundary — fine for UI flows.
pub type SupervisorState = Mutex<Supervisor>;

#[tauri::command]
pub async fn list_windows(sup: State<'_, SupervisorState>) -> Result<Vec<WindowInfo>, String> {
    let mut sup = sup.lock().await;
    sup.run(|| {
        let (tx, rx) = oneshot::channel();
        (WorkerCmd::ListWindows { reply: tx }, rx)
    })
    .await
    .map_err(Into::into)
}

#[tauri::command]
pub async fn list_monitors(sup: State<'_, SupervisorState>) -> Result<Vec<MonitorInfo>, String> {
    let mut sup = sup.lock().await;
    sup.run(|| {
        let (tx, rx) = oneshot::channel();
        (WorkerCmd::ListMonitors { reply: tx }, rx)
    })
    .await
    .map_err(Into::into)
}

#[tauri::command]
#[allow(clippy::cast_possible_truncation)] // i64 → isize: safe on 64-bit Windows (only target)
pub async fn activate(
    hwnd: i64,
    sup: State<'_, SupervisorState>,
) -> Result<ActivateResult, String> {
    let mut sup = sup.lock().await;
    sup.run(|| {
        let (tx, rx) = oneshot::channel();
        (
            WorkerCmd::Activate {
                hwnd: hwnd as isize,
                reply: tx,
            },
            rx,
        )
    })
    .await
    .map_err(Into::into)
}
