//! `is_user_window` core filter — see spec §5.1. Pure function.

pub const WS_EX_APPWINDOW: u32 = 0x0004_0000;
pub const WS_EX_TOOLWINDOW: u32 = 0x0000_0080;

#[derive(Debug, Clone)]
pub struct WindowAttrs {
    pub pid: u32,
    pub is_visible: bool,
    pub title: String,
    pub class_name: String,
    pub process_name: String,
    pub is_cloaked: bool,
    pub ex_style: u32,
    pub owner_hwnd: isize,
}

/// Blacklist: OR across `process_names` and `class_names`.
/// `process_names` case-insensitive; `class_names` case-sensitive.
/// Phase 1 uses exact match; Phase 5 swaps in `globset` (signature unchanged).
#[derive(Debug, Default, Clone)]
pub struct Blacklist {
    pub process_names: Vec<String>,
    pub class_names: Vec<String>,
}

impl Blacklist {
    #[must_use]
    pub fn matches(&self, process_name: &str, class_name: &str) -> bool {
        let proc_lower = process_name.to_ascii_lowercase();
        let proc_hit = self
            .process_names
            .iter()
            .any(|p| p.to_ascii_lowercase() == proc_lower);
        let class_hit = self.class_names.iter().any(|c| c == class_name);
        proc_hit || class_hit
    }
}

#[must_use]
pub fn is_user_window(attrs: &WindowAttrs, blacklist: &Blacklist, own_pid: u32) -> bool {
    if attrs.pid == own_pid {
        return false;
    }
    if !attrs.is_visible {
        return false;
    }
    if attrs.title.is_empty() {
        return false;
    }
    if attrs.is_cloaked {
        return false;
    }
    if blacklist.matches(&attrs.process_name, &attrs.class_name) {
        return false;
    }

    if (attrs.ex_style & WS_EX_APPWINDOW) != 0 {
        return true;
    }
    if (attrs.ex_style & WS_EX_TOOLWINDOW) != 0 {
        return false;
    }
    if attrs.owner_hwnd != 0 {
        return false;
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    fn base() -> WindowAttrs {
        WindowAttrs {
            pid: 1234,
            is_visible: true,
            title: "Some App".into(),
            class_name: "Chrome_WidgetWin_1".into(),
            process_name: "chrome.exe".into(),
            is_cloaked: false,
            ex_style: 0,
            owner_hwnd: 0,
        }
    }

    const OWN_PID: u32 = 999;

    #[test]
    fn typical_window_is_user_window() {
        assert!(is_user_window(&base(), &Blacklist::default(), OWN_PID));
    }

    #[test]
    fn own_process_excluded() {
        let mut a = base();
        a.pid = OWN_PID;
        assert!(!is_user_window(&a, &Blacklist::default(), OWN_PID));
    }

    #[test]
    fn invisible_excluded() {
        let mut a = base();
        a.is_visible = false;
        assert!(!is_user_window(&a, &Blacklist::default(), OWN_PID));
    }

    #[test]
    fn empty_title_excluded() {
        let mut a = base();
        a.title = String::new();
        assert!(!is_user_window(&a, &Blacklist::default(), OWN_PID));
    }

    #[test]
    fn cloaked_excluded() {
        let mut a = base();
        a.is_cloaked = true;
        assert!(!is_user_window(&a, &Blacklist::default(), OWN_PID));
    }

    #[test]
    fn toolwindow_excluded() {
        let mut a = base();
        a.ex_style = WS_EX_TOOLWINDOW;
        assert!(!is_user_window(&a, &Blacklist::default(), OWN_PID));
    }

    #[test]
    fn appwindow_included_even_when_owned() {
        let mut a = base();
        a.ex_style = WS_EX_APPWINDOW;
        a.owner_hwnd = 0x1234;
        assert!(is_user_window(&a, &Blacklist::default(), OWN_PID));
    }

    #[test]
    fn appwindow_beats_toolwindow() {
        let mut a = base();
        a.ex_style = WS_EX_APPWINDOW | WS_EX_TOOLWINDOW;
        assert!(is_user_window(&a, &Blacklist::default(), OWN_PID));
    }

    #[test]
    fn owned_non_appwindow_excluded() {
        let mut a = base();
        a.owner_hwnd = 0x1234;
        assert!(!is_user_window(&a, &Blacklist::default(), OWN_PID));
    }

    #[test]
    fn blacklist_process_case_insensitive() {
        let bl = Blacklist {
            process_names: vec!["CHROME.exe".into()],
            class_names: vec![],
        };
        assert!(!is_user_window(&base(), &bl, OWN_PID));
    }

    #[test]
    fn blacklist_class_case_sensitive_miss() {
        let bl = Blacklist {
            process_names: vec![],
            class_names: vec!["chrome_widgetwin_1".into()],
        };
        assert!(is_user_window(&base(), &bl, OWN_PID));
    }

    #[test]
    fn blacklist_class_case_sensitive_hit() {
        let bl = Blacklist {
            process_names: vec![],
            class_names: vec!["Chrome_WidgetWin_1".into()],
        };
        assert!(!is_user_window(&base(), &bl, OWN_PID));
    }

    #[test]
    fn blacklist_or_process_only() {
        let bl = Blacklist {
            process_names: vec!["chrome.exe".into()],
            class_names: vec!["nope".into()],
        };
        assert!(!is_user_window(&base(), &bl, OWN_PID));
    }

    #[test]
    fn blacklist_or_class_only() {
        let bl = Blacklist {
            process_names: vec!["nope.exe".into()],
            class_names: vec!["Chrome_WidgetWin_1".into()],
        };
        assert!(!is_user_window(&base(), &bl, OWN_PID));
    }

    #[test]
    fn blacklist_neither_hits() {
        let bl = Blacklist {
            process_names: vec!["nope.exe".into()],
            class_names: vec!["NopeCls".into()],
        };
        assert!(is_user_window(&base(), &bl, OWN_PID));
    }

    #[test]
    fn shell_progman_excluded_via_blacklist() {
        let bl = Blacklist {
            process_names: vec![],
            class_names: vec!["Progman".into()],
        };
        let mut a = base();
        a.process_name = "explorer.exe".into();
        a.class_name = "Progman".into();
        a.title = "Program Manager".into();
        assert!(!is_user_window(&a, &bl, OWN_PID));
    }

    #[test]
    fn uwp_calculator_passes_after_real_pid_substitution() {
        // §5.2 substitutes ApplicationFrameHost.exe → Calculator.exe before filter.
        // Default blacklist does NOT contain the host, so Calculator passes (§7).
        let bl = Blacklist {
            process_names: vec![],
            class_names: vec![],
        };
        let mut a = base();
        a.process_name = "Calculator.exe".into();
        a.class_name = "ApplicationFrameWindow".into();
        a.title = "Calculator".into();
        assert!(is_user_window(&a, &bl, OWN_PID));
    }

    #[test]
    fn matches_helper_or_semantics() {
        let bl = Blacklist {
            process_names: vec!["one.exe".into()],
            class_names: vec!["TwoCls".into()],
        };
        assert!(bl.matches("ONE.EXE", "Other"));
        assert!(bl.matches("other.exe", "TwoCls"));
        assert!(!bl.matches("OTHER.EXE", "Other"));
        assert!(bl.matches("ONE.EXE", "TwoCls"));
    }
}
