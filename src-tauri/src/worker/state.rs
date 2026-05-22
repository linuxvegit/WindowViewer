//! Worker state. Owned exclusively by the STA worker thread → no locks.
//! See spec §3.1. Phase 2 will add `icon_cache` + `namechange_throttle`.

use crate::win32::filters::Blacklist;

pub struct WorkerState {
    pub own_pid: u32,
    pub blacklist: Blacklist,
}

impl WorkerState {
    #[must_use]
    pub fn new() -> Self {
        Self {
            own_pid: std::process::id(),
            blacklist: default_blacklist(),
        }
    }
}

impl Default for WorkerState {
    fn default() -> Self {
        Self::new()
    }
}

/// Spec §7 default blacklist (Phase 5 will load from config; Phase 1 hard-codes).
fn default_blacklist() -> Blacklist {
    Blacklist {
        process_names: vec!["TextInputHost.exe".into()],
        class_names: vec![
            "Progman".into(),
            "WorkerW".into(),
            "Shell_TrayWnd".into(),
            "Shell_SecondaryTrayWnd".into(),
            "IME".into(),
            "MSCTFIME UI".into(),
        ],
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_state_has_own_pid_and_baseline_blacklist() {
        let s = WorkerState::new();
        assert_eq!(s.own_pid, std::process::id());
        assert!(s.blacklist.class_names.iter().any(|c| c == "Shell_TrayWnd"));
    }
}
