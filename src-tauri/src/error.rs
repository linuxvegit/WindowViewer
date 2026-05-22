//! Application error type. See spec §8.1.

use std::io;
use thiserror::Error;

#[derive(Debug, Error)]
pub enum AppError {
    #[error("window gone: hwnd={hwnd}")]
    WindowGone { hwnd: isize },

    #[error("close failed")]
    CloseFailed,

    #[error("monitor gone: id={id}")]
    MonitorGone { id: i64 },

    #[error("icon extraction failed: {0}")]
    IconExtractFailed(String),

    #[error("config corrupt: {0}")]
    ConfigCorrupt(String),

    #[error("config write failed: {0}")]
    ConfigWriteFailed(#[from] io::Error),

    #[error("win32 error 0x{0:08x}: {1}")]
    Win32Error(u32, String),
}

/// `ActivateResult` is **not** an error — `activate` returns this instead of
/// `Result<(), ActivationFailed>`. See spec §5.4.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ActivateResult {
    Succeeded,
    Deferred,
}

impl From<AppError> for String {
    fn from(e: AppError) -> Self {
        e.to_string()
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    #[test]
    fn window_gone_displays_hwnd() {
        let e = AppError::WindowGone { hwnd: 0x1234 };
        assert_eq!(e.to_string(), "window gone: hwnd=4660");
    }

    #[test]
    fn app_error_converts_to_string() {
        let e = AppError::CloseFailed;
        let s: String = e.into();
        assert_eq!(s, "close failed");
    }

    #[test]
    fn activate_result_serializes_snake_case() {
        let json = serde_json::to_string(&ActivateResult::Deferred).unwrap();
        assert_eq!(json, "\"deferred\"");
    }
}
