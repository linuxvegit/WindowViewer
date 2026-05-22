//! Display enumeration. See spec §4.1 `MonitorInfo`.

use serde::Serialize;
use windows::Win32::Foundation::{BOOL, LPARAM, RECT, TRUE};
use windows::Win32::Graphics::Gdi::{
    EnumDisplayMonitors, GetMonitorInfoW, HDC, HMONITOR, MONITORINFOEXW,
};
// NOTE (windows v0.58 deviation from plan literal): `MONITORINFOF_PRIMARY`
// lives under `Win32::UI::WindowsAndMessaging` in this crate version, not
// under `Win32::Graphics::Gdi` as the plan source suggested.
use windows::Win32::UI::WindowsAndMessaging::MONITORINFOF_PRIMARY;

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct Rect {
    pub x: i32,
    pub y: i32,
    pub width: i32,
    pub height: i32,
}

#[derive(Debug, Clone, Serialize)]
pub struct MonitorInfo {
    pub id: i64,
    pub name: String,
    pub is_primary: bool,
    pub work_area: Rect,
}

/// Enumerate all displays via `EnumDisplayMonitors`.
///
/// MUST be called from the worker STA thread (Win32 thread affinity).
pub fn list_monitors() -> Vec<MonitorInfo> {
    let mut out: Vec<MonitorInfo> = Vec::new();
    let lparam = LPARAM(std::ptr::addr_of_mut!(out) as isize);

    unsafe {
        let _ = EnumDisplayMonitors(HDC::default(), None, Some(monitor_enum_proc), lparam);
    }

    out
}

unsafe extern "system" fn monitor_enum_proc(
    hmonitor: HMONITOR,
    _hdc: HDC,
    _rect: *mut RECT,
    lparam: LPARAM,
) -> BOOL {
    let mut info = MONITORINFOEXW::default();
    // MONITORINFOEXW is a fixed-size C struct (~144 bytes); the cast cannot
    // truncate on any supported target.
    #[allow(clippy::cast_possible_truncation)]
    {
        info.monitorInfo.cbSize = std::mem::size_of::<MONITORINFOEXW>() as u32;
    }

    let ok = unsafe { GetMonitorInfoW(hmonitor, &mut info.monitorInfo) };
    if !ok.as_bool() {
        return TRUE;
    }

    let r = info.monitorInfo.rcWork;
    let name_end = info.szDevice.iter().position(|&c| c == 0).unwrap_or(0);
    let name = String::from_utf16_lossy(&info.szDevice[..name_end]);

    let entry = MonitorInfo {
        id: hmonitor.0 as i64,
        name,
        is_primary: (info.monitorInfo.dwFlags & MONITORINFOF_PRIMARY) != 0,
        work_area: Rect {
            x: r.left,
            y: r.top,
            width: r.right - r.left,
            height: r.bottom - r.top,
        },
    };

    let vec_ptr = lparam.0 as *mut Vec<MonitorInfo>;
    unsafe { (*vec_ptr).push(entry) };

    TRUE
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    #[test]
    fn rect_serializes_with_default_field_names() {
        let r = Rect {
            x: 1,
            y: 2,
            width: 3,
            height: 4,
        };
        let s = serde_json::to_string(&r).unwrap();
        assert_eq!(s, r#"{"x":1,"y":2,"width":3,"height":4}"#);
    }

    #[test]
    #[ignore = "requires Windows desktop session; run manually"]
    fn list_monitors_returns_at_least_one() {
        let mons = list_monitors();
        assert!(!mons.is_empty());
        assert!(mons.iter().any(|m| m.is_primary));
    }
}
