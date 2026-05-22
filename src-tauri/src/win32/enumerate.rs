//! `EnumWindows` → filtered `Vec<WindowInfo>`. See spec §4.1.
//!
//! Phase 1: `process_path` only carries the basename (`process_name`) — the
//! full path is wired through in a later phase when config/blacklist need it.

use crate::win32::filters::{is_user_window, Blacklist, WindowAttrs};
use serde::Serialize;
use windows::Win32::Foundation::{BOOL, HWND, LPARAM, TRUE};
use windows::Win32::Graphics::Dwm::{DwmGetWindowAttribute, DWMWA_CLOAKED};
use windows::Win32::Graphics::Gdi::{MonitorFromWindow, MONITOR_DEFAULTTONEAREST};
use windows::Win32::System::ProcessStatus::GetModuleFileNameExW;
use windows::Win32::System::Threading::{OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION};
use windows::Win32::UI::WindowsAndMessaging::{
    EnumWindows, GetClassNameW, GetWindow, GetWindowLongW, GetWindowTextW,
    GetWindowThreadProcessId, IsIconic, IsWindowVisible, IsZoomed, GWL_EXSTYLE, GW_OWNER,
};

#[derive(Debug, Clone, Serialize)]
pub struct WindowInfo {
    pub hwnd: i64,
    pub title: String,
    pub process_name: String,
    pub process_path: String,
    pub monitor_id: i64,
    pub is_minimized: bool,
    pub is_maximized: bool,
    pub is_uwp: bool,
    // Icons removed from WindowInfo — Phase 2 will introduce a separate
    // `get_icon` IPC command for lazy loading. See spec §5.5.
}

/// Snapshot every visible top-level window passing `is_user_window`.
/// MUST be called from the worker STA thread.
pub fn list_user_windows(blacklist: &Blacklist, own_pid: u32) -> Vec<WindowInfo> {
    let mut collected: Vec<(HWND, WindowAttrs, String)> = Vec::new();
    // The raw pointer is consumed by `enum_proc` which runs to completion
    // before `EnumWindows` returns; `collected` outlives both calls.
    #[allow(clippy::ptr_as_ptr)]
    let lparam = LPARAM(std::ptr::addr_of_mut!(collected) as isize);

    unsafe {
        let _ = EnumWindows(Some(enum_proc), lparam);
    }

    collected
        .into_iter()
        .filter(|(_, attrs, _)| is_user_window(attrs, blacklist, own_pid))
        .map(|(hwnd, attrs, full_path)| to_window_info(hwnd, attrs, full_path))
        .collect()
}

unsafe extern "system" fn enum_proc(hwnd: HWND, lparam: LPARAM) -> BOOL {
    let (attrs, full_path) = unsafe { collect_attrs(hwnd) };
    let vec_ptr = lparam.0 as *mut Vec<(HWND, WindowAttrs, String)>;
    unsafe { (*vec_ptr).push((hwnd, attrs, full_path)) };
    TRUE
}

unsafe fn collect_attrs(hwnd: HWND) -> (WindowAttrs, String) {
    let is_visible = unsafe { IsWindowVisible(hwnd).as_bool() };
    let title = unsafe { read_window_text(hwnd) };
    let class_name = unsafe { read_class_name(hwnd) };
    // GetWindowLongW returns i32; ex_style is a bitfield, so the
    // truncation-style cast to u32 is the documented Win32 pattern.
    #[allow(clippy::cast_sign_loss)]
    let ex_style = unsafe { GetWindowLongW(hwnd, GWL_EXSTYLE) } as u32;
    let owner_hwnd = unsafe { GetWindow(hwnd, GW_OWNER) }.map_or(0, |h| h.0 as isize);

    let mut pid: u32 = 0;
    let _ = unsafe { GetWindowThreadProcessId(hwnd, Some(&mut pid)) };

    let full_path = unsafe { read_process_path(pid) };
    let process_name = full_path.rsplit('\\').next().unwrap_or("").to_string();

    let is_cloaked = unsafe { read_cloaked(hwnd) };

    let attrs = WindowAttrs {
        pid,
        is_visible,
        title,
        class_name,
        process_name,
        is_cloaked,
        ex_style,
        owner_hwnd,
    };
    (attrs, full_path)
}

unsafe fn read_window_text(hwnd: HWND) -> String {
    let mut buf = [0u16; 512];
    let len = unsafe { GetWindowTextW(hwnd, &mut buf) };
    if len <= 0 {
        return String::new();
    }
    // `len` is guaranteed > 0 here; the cast is a positive i32 → usize widening.
    #[allow(clippy::cast_sign_loss)]
    let n = len as usize;
    String::from_utf16_lossy(&buf[..n])
}

unsafe fn read_class_name(hwnd: HWND) -> String {
    let mut buf = [0u16; 256];
    let len = unsafe { GetClassNameW(hwnd, &mut buf) };
    if len <= 0 {
        return String::new();
    }
    // `len` is guaranteed > 0 here; the cast is a positive i32 → usize widening.
    #[allow(clippy::cast_sign_loss)]
    let n = len as usize;
    String::from_utf16_lossy(&buf[..n])
}

unsafe fn read_process_path(pid: u32) -> String {
    if pid == 0 {
        return String::new();
    }
    let Ok(handle) = (unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) }) else {
        return String::new();
    };
    let mut buf = [0u16; 1024];
    let len = unsafe { GetModuleFileNameExW(handle, None, &mut buf) };
    if len == 0 {
        return String::new();
    }
    String::from_utf16_lossy(&buf[..len as usize])
}

unsafe fn read_cloaked(hwnd: HWND) -> bool {
    let mut cloaked: u32 = 0;
    // size_of::<u32>() is constant 4; the cast cannot truncate.
    #[allow(clippy::cast_possible_truncation)]
    let size = std::mem::size_of::<u32>() as u32;
    let _ = unsafe {
        DwmGetWindowAttribute(
            hwnd,
            DWMWA_CLOAKED,
            std::ptr::addr_of_mut!(cloaked).cast(),
            size,
        )
    };
    cloaked != 0
}

fn to_window_info(hwnd: HWND, attrs: WindowAttrs, full_path: String) -> WindowInfo {
    let is_minimized = unsafe { IsIconic(hwnd).as_bool() };
    let is_maximized = unsafe { IsZoomed(hwnd).as_bool() };
    let monitor_id = unsafe { MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST) }.0 as i64;
    let is_uwp = attrs
        .process_name
        .eq_ignore_ascii_case("ApplicationFrameHost.exe");

    WindowInfo {
        hwnd: hwnd.0 as i64,
        title: attrs.title,
        process_name: attrs.process_name,
        process_path: full_path,
        monitor_id,
        is_minimized,
        is_maximized,
        is_uwp,
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    #[test]
    fn window_info_serializes() {
        let w = WindowInfo {
            hwnd: 12345,
            title: "Test".into(),
            process_name: "notepad.exe".into(),
            process_path: "C:\\Windows\\notepad.exe".into(),
            monitor_id: 1,
            is_minimized: false,
            is_maximized: false,
            is_uwp: false,
        };
        let s = serde_json::to_string(&w).unwrap();
        assert!(s.contains("\"hwnd\":12345"));
        assert!(s.contains("\"is_uwp\":false"));
    }

    #[test]
    #[ignore = "requires Windows desktop session; run manually"]
    fn list_user_windows_returns_some_real_windows() {
        let own_pid = std::process::id();
        let wins = list_user_windows(&Blacklist::default(), own_pid);
        // On a dev session there's typically ≥1 user window (terminal, etc.).
        // We can't assert non-empty universally (e.g. CI sandbox), so just
        // assert the call doesn't panic and HWNDs are non-zero where present.
        for w in &wins {
            assert!(w.hwnd != 0);
        }
    }
}
