//! `WorkerCmd` + dispatch. See spec §4.2.
//!
//! Phase 1 implements `ListWindows`, `ListMonitors`, `Activate`, `Shutdown`.
//! Phase 2 adds `GetIcon`.
//! Phase 3 adds `Close`, `Minimize`, `Maximize`, `Restore`.
//! Phase 4 adds `MoveToMonitor`.
//! Phase 5 adds `ReloadConfig`.

use crate::error::{ActivateResult, AppError};
use crate::win32::enumerate::{list_user_windows, WindowInfo};
use crate::win32::monitor::{list_monitors, MonitorInfo};
use crate::win32::window_ops;
use crate::worker::state::WorkerState;
use tokio::sync::oneshot;

#[allow(clippy::large_enum_variant)]
pub enum WorkerCmd {
    ListWindows {
        reply: oneshot::Sender<Result<Vec<WindowInfo>, AppError>>,
    },
    ListMonitors {
        reply: oneshot::Sender<Result<Vec<MonitorInfo>, AppError>>,
    },
    Activate {
        hwnd: isize,
        reply: oneshot::Sender<Result<ActivateResult, AppError>>,
    },
    Shutdown,
}

#[derive(Debug, PartialEq, Eq)]
pub enum ControlFlow {
    Continue,
    Shutdown,
}

/// Dispatch a single command synchronously on the worker thread.
/// If `reply.send` returns Err, the UI side dropped its receiver → log and continue.
pub fn handle(cmd: WorkerCmd, state: &mut WorkerState) -> ControlFlow {
    match cmd {
        WorkerCmd::ListWindows { reply } => {
            let result = Ok(list_user_windows(&state.blacklist, state.own_pid));
            let _ = reply.send(result);
            ControlFlow::Continue
        }
        WorkerCmd::ListMonitors { reply } => {
            let _ = reply.send(Ok(list_monitors()));
            ControlFlow::Continue
        }
        WorkerCmd::Activate { hwnd, reply } => {
            let _ = reply.send(window_ops::activate(hwnd));
            ControlFlow::Continue
        }
        WorkerCmd::Shutdown => ControlFlow::Shutdown,
    }
}
