//! Window operations: activate (main path), close/min/max/restore (Phase 3).
//!
//! Phase 1 only implements `activate` main path. Returns `Deferred` if
//! `SetForegroundWindow` fails — Phase 4 will replace `Deferred` with
//! `AttachThreadInput` + `FlashWindowEx` fallbacks before returning.

use crate::error::{ActivateResult, AppError};
use windows::Win32::Foundation::HWND;
use windows::Win32::UI::WindowsAndMessaging::{
    GetForegroundWindow, IsIconic, IsWindow, SetForegroundWindow, ShowWindow, SW_RESTORE,
};

pub fn activate(hwnd: isize) -> Result<ActivateResult, AppError> {
    // `isize` → `*mut c_void` is the documented Win32 HWND construction pattern.
    let h = HWND(hwnd as _);

    if !unsafe { IsWindow(h).as_bool() } {
        return Err(AppError::WindowGone { hwnd });
    }

    if unsafe { IsIconic(h).as_bool() } {
        let _ = unsafe { ShowWindow(h, SW_RESTORE) };
    }

    let _ = unsafe { SetForegroundWindow(h) };

    if unsafe { GetForegroundWindow() } == h {
        Ok(ActivateResult::Succeeded)
    } else {
        Ok(ActivateResult::Deferred)
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    #[test]
    fn activate_invalid_hwnd_returns_window_gone() {
        // HWND 1 is never valid.
        let result = activate(1);
        assert!(matches!(result, Err(AppError::WindowGone { hwnd: 1 })));
    }
}
