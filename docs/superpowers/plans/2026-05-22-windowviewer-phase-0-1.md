# WindowViewer Phase 0+1 Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** 完成 WindowViewer 的环境搭建(Phase 0)和 MVP(Phase 1)—— 收尾后能打开 Panel、看见用户窗口列表、点击切换窗口,Panel 装饰正确(skipTaskbar、可 resize),Worker 在 STA 线程上跑,Supervisor 在 panic 时自动重启,单实例锁工作,列表有 Sticky Z-order。

**Architecture:** Tauri 2 + Rust 后端 + 原生 HTML/CSS/JS 前端。单进程,主线程跑 Tauri/WebView2,一个专属 Win32 STA worker thread 跑所有 `EnumWindows`/`SetForegroundWindow`/COM 调用。主线程承担 supervisor 角色对 worker 做自动重启。UI 通过 sticky Z-order 维持位置稳定。

**Tech Stack:** Rust 1.78+, Tauri 2, `windows` crate (Win32 API), `tokio`, `tracing`, `thiserror`, `serde`。前端纯 HTML/CSS/JS,无构建。Tauri 插件:`tauri-plugin-single-instance`。

**Phase 2(图标懒加载 + WinEventHook 自动刷新)在独立 plan 中实施。**

**Spec reference:** `docs/superpowers/specs/2026-05-22-windowviewer-design.md`(下文用 §N.M 引用其章节)。
**Domain glossary:** `CONTEXT.md`
**ADRs:** `docs/adr/0001-tauri-rust-stack.md`、`docs/adr/0002-single-process-sta-worker-thread.md`

---

## File Structure

This plan creates the following files. Subsequent phases (2-8) will add `icon.rs`, `hook.rs`, `throttle.rs`, `config/`, `tray.rs`, etc.

```
Q:\src\WindowViewer\
├── .gitignore                       (existing, extend in Task 0.1)
├── .editorconfig                    (NEW Task 0.4)
├── rustfmt.toml                     (NEW Task 0.4)
├── README.md                        (NEW Task 0.1)
├── package.json                     (NEW Task 0.2)
├── .github/workflows/
│   └── ci.yml                       (NEW Task 0.5)
├── docs/                            (existing)
├── src/                             (NEW frontend)
│   ├── index.html                   (Task 0.2 stub → Task 1.16 real)
│   ├── styles/
│   │   ├── common.css               (NEW Task 1.16)
│   │   └── panel.css                (NEW Task 1.16)
│   └── scripts/
│       ├── ipc.js                   (NEW Task 1.14)
│       └── main.js                  (NEW Task 1.15)
└── src-tauri/                       (NEW Rust backend)
    ├── Cargo.toml                   (NEW Task 0.2)
    ├── build.rs                     (NEW Task 0.2)
    ├── tauri.conf.json              (Task 0.2 minimal → Task 1.13 refined)
    ├── capabilities/
    │   └── default.json             (NEW Task 0.2)
    ├── icons/
    │   ├── icon.ico                 (NEW Task 0.2 — placeholder)
    │   └── icon.png                 (NEW Task 0.2 — placeholder)
    └── src/
        ├── main.rs                  (Task 0.2 stub → Task 1.12 real)
        ├── lib.rs                   (NEW Task 1.1, extended each task)
        ├── error.rs                 (NEW Task 1.1)
        ├── win32/
        │   ├── mod.rs               (NEW Task 1.2)
        │   ├── filters.rs           (NEW Task 1.2 — is_user_window + tests)
        │   ├── monitor.rs           (NEW Task 1.3 — EnumDisplayMonitors)
        │   ├── enumerate.rs         (NEW Task 1.4 — EnumWindows wrapper)
        │   └── window_ops.rs        (NEW Task 1.5 — activate main path)
        ├── worker/
        │   ├── mod.rs               (NEW Task 1.6, finalized Task 1.10)
        │   ├── state.rs             (NEW Task 1.6)
        │   ├── commands.rs          (NEW Task 1.7 — WorkerCmd enum)
        │   ├── thread.rs            (NEW Task 1.8 — STA + message pump)
        │   └── supervisor.rs        (NEW Task 1.9 — timeout/retry/restart)
        └── ipc/
            ├── mod.rs               (NEW Task 1.11)
            └── commands.rs          (NEW Task 1.11 — Tauri command proxies)
```

**Responsibilities:**
- `win32/`: Pure-ish Win32 wrappers. `filters.rs` is fully pure (table-driven tested). The others wrap unsafe Win32 calls behind safe Rust functions, intended for single-threaded use from the worker.
- `worker/`: Stateful coordination. `state.rs` holds per-worker state (no locks; STA single-thread). `commands.rs` defines the command enum and per-command handlers. `thread.rs` runs the Win32 message pump. `supervisor.rs` is the OTP-style auto-restart logic.
- `ipc/`: Thin `#[tauri::command]` proxies. Each translates a UI invocation into a `WorkerCmd` and awaits the oneshot reply via the supervisor.
- `error.rs`: `AppError` enum + `From<AppError> for String` for IPC boundaries (§8.1).

---

## Phase 0: Environment Setup (~45 min)

### Task 0.1: Repo skeleton (.gitignore + README)

**Files:**
- Modify: `Q:\src\WindowViewer\.gitignore`
- Create: `Q:\src\WindowViewer\README.md`

- [ ] **Step 1: Extend `.gitignore`**

Replace the existing `.gitignore` with:

```gitignore
# Rust
/target
/src-tauri/target
**/*.rs.bk
Cargo.lock.bak

# Node
/node_modules
npm-debug.log*
yarn-debug.log*
yarn-error.log*

# Tauri / build artifacts
/dist
/src-tauri/gen
/src-tauri/WixTools

# OS
Thumbs.db
.DS_Store

# IDE
.vscode/
.idea/
*.iml

# Logs / runtime
*.log
logs/

# Local config
.env
.env.local
.claude/
.superpowers/
```

- [ ] **Step 2: Write `README.md`**

```markdown
# WindowViewer

A persistent secondary-screen window switcher for Windows 10/11.

See `docs/superpowers/specs/2026-05-22-windowviewer-design.md` for the design.

## Quick start

```bash
# Prereqs: Rust 1.78+, Node 20+ (for Tauri CLI), Windows 10/11 with WebView2.
npm install
npm run tauri dev
```

## Layout
- `src/` — frontend (HTML/CSS/JS)
- `src-tauri/` — Rust backend
- `docs/` — design spec, ADRs, plans
- `CONTEXT.md` — domain glossary
```

- [ ] **Step 3: Commit**

```bash
git add .gitignore README.md
git commit -m "chore: extend gitignore and add README"
```

---

### Task 0.2: Cargo + Tauri scaffold (manual, no `tauri init`)

We write all files explicitly instead of running the interactive `npx tauri init` — reproducible and self-documenting.

**Files:**
- Create: `Q:\src\WindowViewer\package.json`
- Create: `Q:\src\WindowViewer\src-tauri\Cargo.toml`
- Create: `Q:\src\WindowViewer\src-tauri\build.rs`
- Create: `Q:\src\WindowViewer\src-tauri\tauri.conf.json`
- Create: `Q:\src\WindowViewer\src-tauri\capabilities\default.json`
- Create: `Q:\src\WindowViewer\src-tauri\icons\icon.ico` (placeholder)
- Create: `Q:\src\WindowViewer\src-tauri\icons\icon.png` (placeholder)
- Create: `Q:\src\WindowViewer\src-tauri\src\main.rs` (stub)
- Create: `Q:\src\WindowViewer\src\index.html` (stub)

- [ ] **Step 1: Write `package.json`**

```json
{
  "name": "windowviewer",
  "version": "0.1.0",
  "private": true,
  "scripts": {
    "tauri": "tauri",
    "dev": "tauri dev",
    "build": "tauri build"
  },
  "devDependencies": {
    "@tauri-apps/cli": "^2.0.0"
  }
}
```

- [ ] **Step 2: Write `src-tauri/Cargo.toml`**

```toml
[package]
name = "windowviewer"
version = "0.1.0"
description = "Persistent secondary-screen window switcher for Windows"
edition = "2021"
rust-version = "1.78"
authors = ["WindowViewer Contributors"]

[lib]
name = "windowviewer_lib"
crate-type = ["staticlib", "cdylib", "rlib"]

[build-dependencies]
tauri-build = { version = "2.0", features = [] }

[dependencies]
tauri = { version = "2.0", features = [] }
tauri-plugin-single-instance = "2.0"
serde = { version = "1", features = ["derive"] }
serde_json = "1"
thiserror = "1"
tokio = { version = "1", features = ["sync", "rt-multi-thread", "macros", "time"] }
tracing = "0.1"
tracing-subscriber = { version = "0.3", features = ["env-filter"] }

[dependencies.windows]
version = "0.58"
features = [
    "Win32_Foundation",
    "Win32_UI_WindowsAndMessaging",
    "Win32_Graphics_Gdi",
    "Win32_Graphics_Dwm",
    "Win32_System_Com",
    "Win32_System_Threading",
    "Win32_System_ProcessStatus",
    "Win32_UI_HiDpi",
]

[profile.release]
opt-level = 3
lto = true
codegen-units = 1
strip = true

[lints.rust]
unsafe_op_in_unsafe_fn = "warn"

[lints.clippy]
pedantic = { level = "warn", priority = -1 }
nursery = { level = "warn", priority = -1 }
unwrap_used = "warn"
expect_used = "warn"
panic = "warn"
missing_errors_doc = "allow"
missing_panics_doc = "allow"
module_name_repetitions = "allow"
```

- [ ] **Step 3: Write `src-tauri/build.rs`**

```rust
fn main() {
    tauri_build::build();
}
```

- [ ] **Step 4: Write `src-tauri/tauri.conf.json`** (Phase 0 minimal, refined in Task 1.13)

```json
{
  "$schema": "https://schema.tauri.app/config/2",
  "productName": "WindowViewer",
  "version": "0.1.0",
  "identifier": "com.windowviewer.app",
  "build": {
    "beforeDevCommand": "",
    "beforeBuildCommand": "",
    "frontendDist": "../src",
    "devUrl": null
  },
  "app": {
    "windows": [
      {
        "label": "panel",
        "title": "WindowViewer",
        "url": "index.html",
        "width": 400,
        "height": 900,
        "resizable": true,
        "decorations": true
      }
    ],
    "security": {
      "csp": null
    }
  },
  "bundle": {
    "active": true,
    "targets": "all",
    "icon": ["icons/icon.ico", "icons/icon.png"]
  }
}
```

- [ ] **Step 5: Write `src-tauri/capabilities/default.json`**

```json
{
  "$schema": "../gen/schemas/desktop-schema.json",
  "identifier": "default",
  "description": "Default capabilities for WindowViewer Panel",
  "windows": ["panel"],
  "permissions": [
    "core:default",
    "core:event:allow-listen",
    "core:event:allow-emit",
    "core:window:allow-show",
    "core:window:allow-hide",
    "core:window:allow-start-dragging"
  ]
}
```

- [ ] **Step 6: Create placeholder icons**

Tauri requires icons exist before `tauri build`. For development we use placeholders — a 32×32 transparent PNG and a corresponding ICO.

Run from `Q:\src\WindowViewer`:

```powershell
# Create the icons directory
New-Item -ItemType Directory -Force -Path src-tauri\icons | Out-Null

# Use any Tauri default icon as placeholder; for reproducibility, write a 32x32 magenta PNG using PowerShell:
$bytes = [System.IO.File]::ReadAllBytes((Resolve-Path "$env:USERPROFILE\.cargo\registry"))
```

If that path is unavailable, copy a 32×32 PNG from any source into `src-tauri\icons\icon.png` and use Tauri's CLI to derive the ICO:

```powershell
npx tauri icon src-tauri\icons\icon.png
```

This generates `icon.ico`, `Square*Logo.png`, etc., into `src-tauri/icons/`. Don't worry about visual quality — Phase 8 replaces these.

- [ ] **Step 7: Write `src/index.html`** (Phase 0 stub, real UI in Task 1.16)

```html
<!doctype html>
<html lang="en">
  <head>
    <meta charset="UTF-8" />
    <title>WindowViewer</title>
  </head>
  <body>
    <p>WindowViewer Phase 0 boot OK</p>
  </body>
</html>
```

- [ ] **Step 8: Write `src-tauri/src/main.rs`** (Phase 0 stub, real wiring in Task 1.12)

```rust
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

fn main() {
    tauri::Builder::default()
        .run(tauri::generate_context!())
        .expect("error while running WindowViewer");
}
```

- [ ] **Step 9: Run `npm install` + `cargo check`**

```powershell
npm install
cargo check --manifest-path src-tauri\Cargo.toml
```

Expected: `npm install` completes; `cargo check` downloads + compiles deps (5–10 min first time), exits 0. Any errors here mean Tauri/windows-rs feature gates are wrong — fix Cargo.toml before proceeding.

- [ ] **Step 10: Commit**

```bash
git add package.json package-lock.json src-tauri/ src/index.html
git commit -m "chore: scaffold Tauri 2 + Rust project"
```

---

### Task 0.3: First successful `tauri dev` boot

**Files:** (none changed)

- [ ] **Step 1: Run `npm run tauri dev`**

```powershell
npm run tauri dev
```

Expected: a blank 400×900 Tauri window pops up titled "WindowViewer" with the text "WindowViewer Phase 0 boot OK". Console shows no errors.

- [ ] **Step 2: Close the window**

The dev process exits.

- [ ] **Step 3: No commit needed** (no file changes; this is a verification step).

---

### Task 0.4: rustfmt + clippy + editorconfig

**Files:**
- Create: `Q:\src\WindowViewer\.editorconfig`
- Create: `Q:\src\WindowViewer\rustfmt.toml`

- [ ] **Step 1: Write `.editorconfig`**

```ini
root = true

[*]
charset = utf-8
end_of_line = lf
indent_style = space
insert_final_newline = true
trim_trailing_whitespace = true

[*.{rs,toml}]
indent_size = 4

[*.{json,js,ts,html,css}]
indent_size = 2

[*.md]
trim_trailing_whitespace = false
```

- [ ] **Step 2: Write `rustfmt.toml`**

```toml
edition = "2021"
max_width = 100
use_field_init_shorthand = true
use_try_shorthand = true
```

- [ ] **Step 3: Verify rustfmt + clippy run clean**

```powershell
cargo fmt --manifest-path src-tauri\Cargo.toml --all -- --check
cargo clippy --manifest-path src-tauri\Cargo.toml -- -D warnings
```

Expected: both exit 0. (The stub main.rs is trivial; if clippy complains here, fix before continuing.)

- [ ] **Step 4: Commit**

```bash
git add .editorconfig rustfmt.toml
git commit -m "chore: add editorconfig and rustfmt config"
```

---

### Task 0.5: Minimal GitHub Actions CI

**Files:**
- Create: `Q:\src\WindowViewer\.github\workflows\ci.yml`

- [ ] **Step 1: Write `ci.yml`**

```yaml
name: CI

on:
  push:
    branches: [main]
  pull_request:
    branches: [main]

jobs:
  rust:
    runs-on: windows-latest
    steps:
      - uses: actions/checkout@v4

      - uses: dtolnay/rust-toolchain@stable
        with:
          components: rustfmt, clippy

      - uses: Swatinem/rust-cache@v2
        with:
          workspaces: src-tauri

      - name: rustfmt
        working-directory: src-tauri
        run: cargo fmt --all -- --check

      - name: clippy
        working-directory: src-tauri
        run: cargo clippy --all-targets -- -D warnings

      - name: test
        working-directory: src-tauri
        run: cargo test --all
```

- [ ] **Step 2: Commit**

```bash
git add .github/workflows/ci.yml
git commit -m "ci: add windows rust fmt+clippy+test workflow"
```

Note: actual CI run happens after first `git push`. Locally we've already verified fmt + clippy in Task 0.4 + 1.1.

---

## Phase 1: MVP (~3 h)

End state of Phase 1:
- Panel window opens at 400×900 with proper decorations (decorations=true, skipTaskbar=true, min/max width bounds, resizable).
- Renders a list of `UserWindow`s (no icons yet — that's Phase 2).
- Click a list item → activates that window (`SetForegroundWindow` main path).
- Worker thread runs Win32 calls via STA + message pump.
- Supervisor catches worker panics and auto-restarts with 3×/60s fatal cap.
- Second instance launch → re-shows existing Panel (single-instance plugin).
- List has sticky Z-order: initial fill by Z-order, subsequent diffs preserve positions.

### Task 1.1: `error.rs` — AppError + IPC string conversion

**Files:**
- Create: `Q:\src\WindowViewer\src-tauri\src\error.rs`
- Create: `Q:\src\WindowViewer\src-tauri\src\lib.rs`

- [ ] **Step 1: Write `error.rs`** (impl + tests in one block — small pure code)

```rust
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
```

- [ ] **Step 2: Create `lib.rs`**

```rust
pub mod error;
```

- [ ] **Step 3: Run tests**

```powershell
cargo test --manifest-path src-tauri\Cargo.toml --lib error::tests
```

Expected: 3 tests pass.

- [ ] **Step 4: Commit**

```bash
git add src-tauri/src/error.rs src-tauri/src/lib.rs
git commit -m "feat(error): add AppError and ActivateResult"
```

---

### Task 1.2: `win32/filters.rs` — `is_user_window` core filter

This is the most important pure function in the codebase. Table-driven, exhaustively tested per §9.1.

**Files:**
- Create: `Q:\src\WindowViewer\src-tauri\src\win32\mod.rs`
- Create: `Q:\src\WindowViewer\src-tauri\src\win32\filters.rs`
- Modify: `Q:\src\WindowViewer\src-tauri\src\lib.rs`

- [ ] **Step 1: Register `win32` in `lib.rs`**

```rust
pub mod error;
pub mod win32;
```

- [ ] **Step 2: Write `win32/mod.rs`**

```rust
//! Win32 thin wrappers + pure filter logic.
//!
//! `filters` is fully pure (table-driven tests).
//! Other modules wrap `unsafe` Win32 calls behind safe Rust and are intended
//! to be called from the single STA worker thread.

pub mod filters;
```

- [ ] **Step 3: Write `win32/filters.rs`**

```rust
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
```

- [ ] **Step 4: Run tests**

```powershell
cargo test --manifest-path src-tauri\Cargo.toml --lib win32::filters
```

Expected: 18 tests pass.

- [ ] **Step 5: Run clippy**

```powershell
cargo clippy --manifest-path src-tauri\Cargo.toml -- -D warnings
```

Expected: clean.

- [ ] **Step 6: Commit**

```bash
git add src-tauri/src/win32/mod.rs src-tauri/src/win32/filters.rs src-tauri/src/lib.rs
git commit -m "feat(win32): is_user_window with table-driven tests"
```

---

### Task 1.3: `win32/monitor.rs` — display enumeration

**Files:**
- Create: `Q:\src\WindowViewer\src-tauri\src\win32\monitor.rs`
- Modify: `Q:\src\WindowViewer\src-tauri\src\win32\mod.rs`

- [ ] **Step 1: Register submodule**

Update `src-tauri/src/win32/mod.rs`:

```rust
pub mod filters;
pub mod monitor;
```

- [ ] **Step 2: Write `monitor.rs`**

```rust
//! Display enumeration. See spec §4.1 `MonitorInfo`.

use serde::Serialize;
use windows::Win32::Foundation::{BOOL, LPARAM, RECT, TRUE};
use windows::Win32::Graphics::Gdi::{
    EnumDisplayMonitors, GetMonitorInfoW, HDC, HMONITOR, MONITORINFOEXW, MONITORINFOF_PRIMARY,
};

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
    info.monitorInfo.cbSize = std::mem::size_of::<MONITORINFOEXW>() as u32;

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
    use super::*;

    #[test]
    fn rect_serializes_with_default_field_names() {
        let r = Rect { x: 1, y: 2, width: 3, height: 4 };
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
```

- [ ] **Step 3: Run tests**

```powershell
cargo test --manifest-path src-tauri\Cargo.toml --lib win32::monitor
cargo test --manifest-path src-tauri\Cargo.toml --lib win32::monitor -- --ignored
```

Expected: 1 unit test passes; 1 ignored test passes when run on a Windows desktop.

- [ ] **Step 4: Commit**

```bash
git add src-tauri/src/win32/mod.rs src-tauri/src/win32/monitor.rs
git commit -m "feat(win32): monitor enumeration via EnumDisplayMonitors"
```

---

### Task 1.4: `win32/enumerate.rs` — EnumWindows producing `WindowInfo`

**Files:**
- Create: `Q:\src\WindowViewer\src-tauri\src\win32\enumerate.rs`
- Modify: `Q:\src\WindowViewer\src-tauri\src\win32\mod.rs`

- [ ] **Step 1: Register submodule**

```rust
pub mod filters;
pub mod monitor;
pub mod enumerate;
```

- [ ] **Step 2: Write `enumerate.rs`**

```rust
//! `EnumWindows` → filtered `Vec<WindowInfo>`. See spec §4.1.
//!
//! Phase 1: process_path only carries the basename (process_name) — the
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
    let ex_style = unsafe { GetWindowLongW(hwnd, GWL_EXSTYLE) } as u32;
    let owner_hwnd = unsafe { GetWindow(hwnd, GW_OWNER) }
        .map(|h| h.0 as isize)
        .unwrap_or(0);

    let mut pid: u32 = 0;
    let _ = unsafe { GetWindowThreadProcessId(hwnd, Some(&mut pid)) };

    let full_path = unsafe { read_process_path(pid) };
    let process_name = full_path
        .rsplit('\\')
        .next()
        .unwrap_or("")
        .to_string();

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
    String::from_utf16_lossy(&buf[..len as usize])
}

unsafe fn read_class_name(hwnd: HWND) -> String {
    let mut buf = [0u16; 256];
    let len = unsafe { GetClassNameW(hwnd, &mut buf) };
    if len <= 0 {
        return String::new();
    }
    String::from_utf16_lossy(&buf[..len as usize])
}

unsafe fn read_process_path(pid: u32) -> String {
    if pid == 0 {
        return String::new();
    }
    let handle = match unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) } {
        Ok(h) => h,
        Err(_) => return String::new(),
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
    let _ = unsafe {
        DwmGetWindowAttribute(
            hwnd,
            DWMWA_CLOAKED,
            std::ptr::addr_of_mut!(cloaked).cast(),
            std::mem::size_of::<u32>() as u32,
        )
    };
    cloaked != 0
}

fn to_window_info(hwnd: HWND, attrs: WindowAttrs, full_path: String) -> WindowInfo {
    let is_minimized = unsafe { IsIconic(hwnd).as_bool() };
    let is_maximized = unsafe { IsZoomed(hwnd).as_bool() };
    let monitor_id = unsafe { MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST) }.0 as i64;
    let is_uwp = attrs.process_name.eq_ignore_ascii_case("ApplicationFrameHost.exe");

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
```

- [ ] **Step 3: Run tests**

```powershell
cargo test --manifest-path src-tauri\Cargo.toml --lib win32::enumerate
cargo test --manifest-path src-tauri\Cargo.toml --lib win32::enumerate -- --ignored
```

Expected: 1 unit test passes; ignored test passes on a real Windows session.

- [ ] **Step 4: Commit**

```bash
git add src-tauri/src/win32/mod.rs src-tauri/src/win32/enumerate.rs
git commit -m "feat(win32): EnumWindows producing filtered WindowInfo"
```

---

### Task 1.5: `win32/window_ops.rs` — Activate main path

Phase 1 implements only `SetForegroundWindow` main path (§5.4 step 1). Task 4.x adds AttachThreadInput + FlashWindowEx fallbacks.

**Files:**
- Create: `Q:\src\WindowViewer\src-tauri\src\win32\window_ops.rs`
- Modify: `Q:\src\WindowViewer\src-tauri\src\win32\mod.rs`

- [ ] **Step 1: Register submodule**

```rust
pub mod filters;
pub mod monitor;
pub mod enumerate;
pub mod window_ops;
```

- [ ] **Step 2: Write `window_ops.rs`**

```rust
//! Window operations: activate (main path), close/min/max/restore (Phase 3).
//!
//! Phase 1 only implements `activate` main path. Returns `Deferred` if
//! `SetForegroundWindow` fails — Phase 4 will replace `Deferred` with
//! AttachThreadInput + FlashWindowEx fallbacks before returning.

use crate::error::{ActivateResult, AppError};
use windows::Win32::Foundation::HWND;
use windows::Win32::UI::WindowsAndMessaging::{
    GetForegroundWindow, IsIconic, IsWindow, SetForegroundWindow, ShowWindow, SW_RESTORE,
};

pub fn activate(hwnd: isize) -> Result<ActivateResult, AppError> {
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
    use super::*;

    #[test]
    fn activate_invalid_hwnd_returns_window_gone() {
        // HWND 1 is never valid.
        let result = activate(1);
        assert!(matches!(result, Err(AppError::WindowGone { hwnd: 1 })));
    }
}
```

- [ ] **Step 3: Run tests**

```powershell
cargo test --manifest-path src-tauri\Cargo.toml --lib win32::window_ops
```

Expected: 1 test passes.

- [ ] **Step 4: Commit**

```bash
git add src-tauri/src/win32/mod.rs src-tauri/src/win32/window_ops.rs
git commit -m "feat(win32): activate window (main path)"
```

---

### Task 1.6: `worker/state.rs` — per-worker state

**Files:**
- Create: `Q:\src\WindowViewer\src-tauri\src\worker\mod.rs`
- Create: `Q:\src\WindowViewer\src-tauri\src\worker\state.rs`
- Modify: `Q:\src\WindowViewer\src-tauri\src\lib.rs`

- [ ] **Step 1: Register `worker` in `lib.rs`**

```rust
pub mod error;
pub mod win32;
pub mod worker;
```

- [ ] **Step 2: Write `worker/mod.rs`** (skeleton; finalized in Task 1.10)

```rust
//! Worker thread: single STA, runs all Win32/COM calls.
//! See spec §3.1 + ADR-0002.

pub mod commands;
pub mod state;
pub mod supervisor;
pub mod thread;
```

- [ ] **Step 3: Write `state.rs`**

```rust
//! Worker state. Owned exclusively by the STA worker thread → no locks.
//! See spec §3.1. Phase 2 will add icon_cache + namechange_throttle.

use crate::win32::filters::Blacklist;

pub struct WorkerState {
    pub own_pid: u32,
    pub blacklist: Blacklist,
}

impl WorkerState {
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
```

- [ ] **Step 4: Run tests**

```powershell
cargo test --manifest-path src-tauri\Cargo.toml --lib worker::state
```

Expected: 1 test passes.

- [ ] **Step 5: Commit**

```bash
git add src-tauri/src/lib.rs src-tauri/src/worker/mod.rs src-tauri/src/worker/state.rs
git commit -m "feat(worker): WorkerState container with default blacklist"
```

---

### Task 1.7: `worker/commands.rs` — WorkerCmd enum + dispatcher

**Files:**
- Create: `Q:\src\WindowViewer\src-tauri\src\worker\commands.rs`

- [ ] **Step 1: Write `commands.rs`**

```rust
//! `WorkerCmd` + dispatch. See spec §4.2.
//!
//! Phase 1 implements ListWindows, ListMonitors, Activate, Shutdown.
//! Phase 2 adds GetIcon.
//! Phase 3 adds Close, Minimize, Maximize, Restore.
//! Phase 4 adds MoveToMonitor.
//! Phase 5 adds ReloadConfig.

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
```

- [ ] **Step 2: cargo check + clippy**

```powershell
cargo check --manifest-path src-tauri\Cargo.toml
cargo clippy --manifest-path src-tauri\Cargo.toml -- -D warnings
```

Expected: both clean.

- [ ] **Step 3: Commit**

```bash
git add src-tauri/src/worker/commands.rs
git commit -m "feat(worker): WorkerCmd enum and dispatcher"
```

---

### Task 1.8: `worker/thread.rs` — Win32 STA message pump

This is the trickiest piece of MVP: spawn an OS thread, init COM as STA, run a `GetMessage` loop, dispatch commands posted via `PostThreadMessage(WM_USER_CMD, ..., lparam=Box<WorkerCmd> raw ptr)`. See spec §3.1 + ADR-0002.

**Files:**
- Create: `Q:\src\WindowViewer\src-tauri\src\worker\thread.rs`

- [ ] **Step 1: Write `thread.rs`**

```rust
//! Win32 STA worker thread. CoInitialize(STA) + GetMessage loop.
//! Receives commands via PostThreadMessage(WM_USER_CMD) with a
//! Box<WorkerCmd> smuggled in lparam. See spec §3.1, ADR-0002.

use crate::worker::commands::{handle, ControlFlow, WorkerCmd};
use crate::worker::state::WorkerState;
use std::sync::mpsc as std_mpsc;
use std::thread::{self, JoinHandle};
use tokio::sync::mpsc as tokio_mpsc;
use tracing::{error, info};
use windows::Win32::Foundation::{LPARAM, WPARAM};
use windows::Win32::System::Com::{CoInitializeEx, CoUninitialize, COINIT_APARTMENTTHREADED};
use windows::Win32::System::Threading::GetCurrentThreadId;
use windows::Win32::UI::WindowsAndMessaging::{
    DispatchMessageW, GetMessageW, PeekMessageW, PostThreadMessageW, TranslateMessage,
    MSG, PM_NOREMOVE, WM_APP,
};

const WM_USER_CMD: u32 = WM_APP + 1;
const WM_USER_QUIT: u32 = WM_APP + 2;

pub struct WorkerHandle {
    pub tx: tokio_mpsc::UnboundedSender<WorkerCmd>,
    pub join: JoinHandle<()>,
    thread_id: u32,
}

impl WorkerHandle {
    pub fn request_shutdown(&self) {
        unsafe {
            let _ = PostThreadMessageW(self.thread_id, WM_USER_QUIT, WPARAM(0), LPARAM(0));
        }
    }
}

/// Spawn the worker thread. Blocks until CoInitialize succeeds and the
/// message queue exists, then returns.
pub fn spawn() -> WorkerHandle {
    let (tx, mut rx) = tokio_mpsc::unbounded_channel::<WorkerCmd>();
    let (ready_tx, ready_rx) = std_mpsc::channel::<u32>();

    let join = thread::Builder::new()
        .name("ww-win32-worker".into())
        .spawn(move || {
            // 1. Init COM as STA.
            let hr = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
            if hr.is_err() {
                error!(?hr, "CoInitializeEx(STA) failed");
                let _ = ready_tx.send(0);
                return;
            }
            info!("worker thread CoInitialize(STA) OK");

            // 2. Force the message queue to exist (required before PostThreadMessage).
            let thread_id = unsafe { GetCurrentThreadId() };
            let mut throwaway = MSG::default();
            let _ = unsafe { PeekMessageW(&mut throwaway, None, 0, 0, PM_NOREMOVE) };

            // 3. Spawn forwarder: tokio mpsc → PostThreadMessage.
            let _forwarder = thread::Builder::new()
                .name("ww-cmd-forwarder".into())
                .spawn(move || {
                    while let Some(cmd) = rx.blocking_recv() {
                        let boxed: Box<WorkerCmd> = Box::new(cmd);
                        let raw = Box::into_raw(boxed) as isize;
                        let res = unsafe {
                            PostThreadMessageW(thread_id, WM_USER_CMD, WPARAM(0), LPARAM(raw))
                        };
                        if res.is_err() {
                            // Worker thread is gone — reclaim the Box to avoid leak.
                            let _ = unsafe { Box::from_raw(raw as *mut WorkerCmd) };
                            break;
                        }
                    }
                })
                .expect("spawn cmd forwarder");

            let _ = ready_tx.send(thread_id);

            // 4. Run message loop.
            let mut state = WorkerState::new();
            let mut msg = MSG::default();
            loop {
                let value: i32 = unsafe { GetMessageW(&mut msg, None, 0, 0).0 };
                if value <= 0 {
                    break; // 0 = WM_QUIT, -1 = error
                }

                match msg.message {
                    WM_USER_CMD => {
                        let raw = msg.lParam.0 as *mut WorkerCmd;
                        if raw.is_null() {
                            continue;
                        }
                        let cmd = unsafe { Box::from_raw(raw) };
                        if handle(*cmd, &mut state) == ControlFlow::Shutdown {
                            break;
                        }
                    }
                    WM_USER_QUIT => break,
                    _ => {
                        let _ = unsafe { TranslateMessage(&msg) };
                        unsafe { DispatchMessageW(&msg) };
                    }
                }
            }

            unsafe { CoUninitialize() };
            info!("worker thread exiting");
        })
        .expect("spawn worker thread");

    let thread_id = ready_rx.recv().unwrap_or(0);
    WorkerHandle { tx, join, thread_id }
}
```

- [ ] **Step 2: cargo check + clippy**

```powershell
cargo check --manifest-path src-tauri\Cargo.toml
cargo clippy --manifest-path src-tauri\Cargo.toml -- -D warnings
```

Expected: clean. If pedantic clippy complains about `as` casts in unsafe FFI, add localized `#[allow(clippy::cast_possible_truncation)]` with a comment.

- [ ] **Step 3: Commit**

```bash
git add src-tauri/src/worker/thread.rs
git commit -m "feat(worker): Win32 STA message pump"
```

---

### Task 1.9: `worker/supervisor.rs` — timeout/retry/restart with 3×/60s fatal cap

**Files:**
- Create: `Q:\src\WindowViewer\src-tauri\src\worker\supervisor.rs`

- [ ] **Step 1: Write `supervisor.rs`**

```rust
//! Worker supervisor: command timeout, retry-once, auto-restart with
//! 3/60s fatal cap. See spec §8.2.

use crate::error::AppError;
use crate::worker::commands::WorkerCmd;
use crate::worker::thread::{self, WorkerHandle};
use std::collections::VecDeque;
use std::time::Duration;
use tokio::sync::mpsc;
use tokio::time::{timeout, Instant};
use tracing::{error, info, warn};

const DEFAULT_TIMEOUT_MS: u64 = 3000;
const RESTART_WINDOW_SECS: u64 = 60;
const RESTART_LIMIT: usize = 3;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SupervisorEvent {
    WorkerRestarted,
    WorkerFatal,
}

pub struct Supervisor {
    handle: Option<WorkerHandle>,
    restart_times: VecDeque<Instant>,
    event_tx: mpsc::UnboundedSender<SupervisorEvent>,
    timeout_dur: Duration,
}

impl Supervisor {
    pub fn new(event_tx: mpsc::UnboundedSender<SupervisorEvent>) -> Self {
        Self {
            handle: Some(thread::spawn()),
            restart_times: VecDeque::new(),
            event_tx,
            timeout_dur: Duration::from_millis(DEFAULT_TIMEOUT_MS),
        }
    }

    /// Send a command and await its oneshot reply, with timeout/retry/restart.
    /// `make_cmd` is called once per attempt and returns the cmd + reply receiver.
    pub async fn run<T, F>(&mut self, mut make_cmd: F) -> Result<T, SupervisorError>
    where
        F: FnMut() -> (WorkerCmd, tokio::sync::oneshot::Receiver<Result<T, AppError>>),
    {
        for attempt in 0..2 {
            let handle = match self.handle.as_ref() {
                Some(h) => h,
                None => return Err(SupervisorError::Fatal),
            };

            let (cmd, rx) = make_cmd();
            if handle.tx.send(cmd).is_err() {
                self.restart()?;
                continue;
            }

            match timeout(self.timeout_dur, rx).await {
                Ok(Ok(Ok(value))) => return Ok(value),
                Ok(Ok(Err(app_err))) => return Err(SupervisorError::App(app_err)),
                Ok(Err(_recv)) => {
                    self.restart()?;
                    continue;
                }
                Err(_to) => {
                    if attempt == 0 {
                        warn!("worker command timeout (attempt 1), retrying");
                        continue;
                    }
                    error!("worker command timeout on retry, treating as crash");
                    self.restart()?;
                    continue;
                }
            }
        }

        Err(SupervisorError::Fatal)
    }

    fn restart(&mut self) -> Result<(), SupervisorError> {
        let now = Instant::now();
        while let Some(t) = self.restart_times.front() {
            if now.duration_since(*t) > Duration::from_secs(RESTART_WINDOW_SECS) {
                self.restart_times.pop_front();
            } else {
                break;
            }
        }

        if self.restart_times.len() >= RESTART_LIMIT {
            error!("worker restart limit ({}/60s) exceeded — fatal", RESTART_LIMIT);
            let _ = self.event_tx.send(SupervisorEvent::WorkerFatal);
            self.handle = None;
            return Err(SupervisorError::Fatal);
        }

        if let Some(old) = self.handle.take() {
            old.request_shutdown();
            // Don't join — a wedged worker would hang the supervisor.
        }

        info!("respawning worker");
        self.handle = Some(thread::spawn());
        self.restart_times.push_back(now);
        let _ = self.event_tx.send(SupervisorEvent::WorkerRestarted);
        Ok(())
    }
}

#[derive(Debug)]
pub enum SupervisorError {
    App(AppError),
    Fatal,
}

impl From<SupervisorError> for String {
    fn from(e: SupervisorError) -> Self {
        match e {
            SupervisorError::App(a) => a.to_string(),
            SupervisorError::Fatal => "worker fatal".into(),
        }
    }
}

pub fn spawn_supervised_worker() -> (Supervisor, mpsc::UnboundedReceiver<SupervisorEvent>) {
    let (event_tx, event_rx) = mpsc::unbounded_channel();
    (Supervisor::new(event_tx), event_rx)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn constants_pinned() {
        assert_eq!(RESTART_LIMIT, 3);
        assert_eq!(RESTART_WINDOW_SECS, 60);
        assert_eq!(DEFAULT_TIMEOUT_MS, 3000);
    }

    #[test]
    fn supervisor_error_app_converts_to_string() {
        let e = SupervisorError::App(AppError::WindowGone { hwnd: 7 });
        let s: String = e.into();
        assert_eq!(s, "window gone: hwnd=7");
    }

    #[test]
    fn supervisor_error_fatal_converts_to_string() {
        let s: String = SupervisorError::Fatal.into();
        assert_eq!(s, "worker fatal");
    }
}
```

- [ ] **Step 2: Run tests**

```powershell
cargo test --manifest-path src-tauri\Cargo.toml --lib worker::supervisor
```

Expected: 3 tests pass.

> **Note:** Full restart-logic unit tests (mock-injected failures via a `WorkerSpawner` trait) deferred to Phase 8 — they require introducing an injection seam. Restart constants are pinned and string conversions tested; behavior is exercised by Task 1.17 manual check and the §9.3 GUI checklist.

- [ ] **Step 3: Commit**

```bash
git add src-tauri/src/worker/supervisor.rs
git commit -m "feat(worker): supervisor with timeout/retry/restart/fatal-cap"
```

---

### Task 1.10: `worker/mod.rs` — re-export public API

**Files:**
- Modify: `Q:\src\WindowViewer\src-tauri\src\worker\mod.rs`

- [ ] **Step 1: Update mod.rs**

```rust
//! Worker thread: single STA, runs all Win32/COM calls.
//! See spec §3.1 + ADR-0002.

pub mod commands;
pub mod state;
pub mod supervisor;
pub mod thread;

pub use commands::WorkerCmd;
pub use supervisor::{spawn_supervised_worker, Supervisor, SupervisorError, SupervisorEvent};
```

- [ ] **Step 2: cargo check**

```powershell
cargo check --manifest-path src-tauri\Cargo.toml
```

Expected: clean.

- [ ] **Step 3: Commit**

```bash
git add src-tauri/src/worker/mod.rs
git commit -m "feat(worker): re-export supervisor public API"
```

---

### Task 1.11: `ipc/commands.rs` — Tauri command proxies

**Files:**
- Create: `Q:\src\WindowViewer\src-tauri\src\ipc\mod.rs`
- Create: `Q:\src\WindowViewer\src-tauri\src\ipc\commands.rs`
- Modify: `Q:\src\WindowViewer\src-tauri\src\lib.rs`

- [ ] **Step 1: Register `ipc` in lib.rs**

```rust
pub mod error;
pub mod ipc;
pub mod win32;
pub mod worker;
```

- [ ] **Step 2: Write `ipc/mod.rs`**

```rust
//! Tauri command proxies. Each `#[tauri::command]` translates a UI
//! invocation into a `WorkerCmd` via the supervisor.

pub mod commands;
```

- [ ] **Step 3: Write `ipc/commands.rs`**

```rust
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
pub async fn list_windows(
    sup: State<'_, SupervisorState>,
) -> Result<Vec<WindowInfo>, String> {
    let mut sup = sup.lock().await;
    sup.run(|| {
        let (tx, rx) = oneshot::channel();
        (WorkerCmd::ListWindows { reply: tx }, rx)
    })
    .await
    .map_err(Into::into)
}

#[tauri::command]
pub async fn list_monitors(
    sup: State<'_, SupervisorState>,
) -> Result<Vec<MonitorInfo>, String> {
    let mut sup = sup.lock().await;
    sup.run(|| {
        let (tx, rx) = oneshot::channel();
        (WorkerCmd::ListMonitors { reply: tx }, rx)
    })
    .await
    .map_err(Into::into)
}

#[tauri::command]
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
```

- [ ] **Step 4: cargo check + clippy**

```powershell
cargo check --manifest-path src-tauri\Cargo.toml
cargo clippy --manifest-path src-tauri\Cargo.toml -- -D warnings
```

Expected: clean.

- [ ] **Step 5: Commit**

```bash
git add src-tauri/src/ipc/ src-tauri/src/lib.rs
git commit -m "feat(ipc): list_windows, list_monitors, activate proxies"
```

---

### Task 1.12: `main.rs` — wire Tauri + supervisor + single-instance

**Files:**
- Modify: `Q:\src\WindowViewer\src-tauri\src\main.rs`

- [ ] **Step 1: Rewrite `main.rs`**

```rust
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use tauri::{Emitter, Manager};
use tokio::sync::Mutex;
use tracing::info;
use tracing_subscriber::EnvFilter;
use windowviewer_lib::ipc::commands::{activate, list_monitors, list_windows, SupervisorState};
use windowviewer_lib::worker::spawn_supervised_worker;
use windowviewer_lib::worker::supervisor::SupervisorEvent;

fn main() {
    init_logging();

    let (supervisor, mut event_rx) = spawn_supervised_worker();
    let supervisor_state: SupervisorState = Mutex::new(supervisor);

    tauri::Builder::default()
        .plugin(tauri_plugin_single_instance::init(|app, _argv, _cwd| {
            if let Some(panel) = app.get_webview_window("panel") {
                let _ = panel.show();
                let _ = panel.set_focus();
            }
        }))
        .manage(supervisor_state)
        .setup(move |app| {
            let handle = app.handle().clone();
            tauri::async_runtime::spawn(async move {
                while let Some(ev) = event_rx.recv().await {
                    let event_name = match ev {
                        SupervisorEvent::WorkerRestarted => "worker-restarted",
                        SupervisorEvent::WorkerFatal => "worker-fatal",
                    };
                    if matches!(ev, SupervisorEvent::WorkerFatal) {
                        if let Some(panel) = handle.get_webview_window("panel") {
                            let _ = panel.show();
                        }
                    }
                    let _ = handle.emit(event_name, ());
                }
            });
            info!("WindowViewer setup complete");
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![list_windows, list_monitors, activate])
        .run(tauri::generate_context!())
        .expect("error while running WindowViewer");
}

fn init_logging() {
    let filter = EnvFilter::try_from_default_env()
        .unwrap_or_else(|_| EnvFilter::new("info,windowviewer_lib=debug"));
    tracing_subscriber::fmt()
        .with_env_filter(filter)
        .with_target(true)
        .init();
}
```

- [ ] **Step 2: cargo check**

```powershell
cargo check --manifest-path src-tauri\Cargo.toml
```

Expected: clean.

- [ ] **Step 3: Commit**

```bash
git add src-tauri/src/main.rs
git commit -m "feat: wire supervisor + tauri + single-instance plugin in main"
```

---

### Task 1.13: Refine `tauri.conf.json` — Panel decorations (§6.5)

**Files:**
- Modify: `Q:\src\WindowViewer\src-tauri\tauri.conf.json`

- [ ] **Step 1: Update the `app.windows` array**

Replace the `windows` array with:

```json
"windows": [
  {
    "label": "panel",
    "title": "WindowViewer",
    "url": "index.html",
    "width": 400,
    "height": 900,
    "minWidth": 280,
    "maxWidth": 720,
    "minHeight": 200,
    "resizable": true,
    "decorations": true,
    "skipTaskbar": true,
    "alwaysOnTop": false,
    "shadow": true,
    "transparent": false
  }
]
```

- [ ] **Step 2: Verify `npm run tauri dev` boots**

```powershell
npm run tauri dev
```

Expected: Panel opens, **not** in taskbar, **not** in Alt+Tab. Resize works; tries to shrink below 280px wide → refuses.

Close window to exit.

- [ ] **Step 3: Commit**

```bash
git add src-tauri/tauri.conf.json
git commit -m "feat(panel): apply §6.5 decorations (skipTaskbar, size bounds)"
```

---

### Task 1.14: Frontend — `ipc.js` wrapper

**Files:**
- Create: `Q:\src\WindowViewer\src\scripts\ipc.js`

- [ ] **Step 1: Write `ipc.js`**

```javascript
// Thin wrapper over Tauri's invoke/listen for the commands defined in
// src-tauri/src/ipc/commands.rs. See spec §4.2.

const { invoke } = window.__TAURI__.core;
const { listen } = window.__TAURI__.event;

export async function listWindows() {
  return await invoke('list_windows');
}

export async function listMonitors() {
  return await invoke('list_monitors');
}

export async function activate(hwnd) {
  return await invoke('activate', { hwnd });
}

export function onWorkerRestarted(handler) {
  return listen('worker-restarted', handler);
}

export function onWorkerFatal(handler) {
  return listen('worker-fatal', handler);
}

// Phase 2 will add: onWindowsChanged, getIcon.
```

- [ ] **Step 2: Commit**

```bash
git add src/scripts/ipc.js
git commit -m "feat(ui): ipc wrapper for backend commands"
```

---

### Task 1.15: Frontend — `main.js` with sticky Z-order (§6.3)

**Files:**
- Create: `Q:\src\WindowViewer\src\scripts\main.js`

- [ ] **Step 1: Write `main.js`**

```javascript
// Panel main script. Phase 1: list render + sticky Z-order + click activate.
// Phase 2 will add: icon lazy loading, listening to windows-changed events.
// See spec §6.3.

import {
  listWindows,
  activate,
  onWorkerRestarted,
  onWorkerFatal,
} from './ipc.js';

const listEl = document.getElementById('window-list');
const statusEl = document.getElementById('status');
const bannerEl = document.getElementById('banner');

// Sticky position list.
let displayedHwnds = [];
let infoByHwnd = new Map();

async function refresh({ resetOrder = false } = {}) {
  let wins;
  try {
    wins = await listWindows();
  } catch (e) {
    statusEl.textContent = `Error: ${e}`;
    return;
  }

  const incomingHwnds = wins.map((w) => w.hwnd);
  const incomingSet = new Set(incomingHwnds);
  infoByHwnd = new Map(wins.map((w) => [w.hwnd, w]));

  if (resetOrder || displayedHwnds.length === 0) {
    // Initial fill or F5 reset → adopt backend Z-order verbatim.
    displayedHwnds = incomingHwnds.slice();
  } else {
    // Diff:
    //   - keep order of existing HWNDs still present
    //   - drop HWNDs no longer present
    //   - append new HWNDs in their arrival order
    const kept = displayedHwnds.filter((h) => incomingSet.has(h));
    const existingSet = new Set(kept);
    const appended = incomingHwnds.filter((h) => !existingSet.has(h));
    displayedHwnds = [...kept, ...appended];
  }

  render();
}

function render() {
  listEl.innerHTML = '';
  for (const hwnd of displayedHwnds) {
    const info = infoByHwnd.get(hwnd);
    if (!info) continue;
    const item = document.createElement('li');
    item.className = 'window-item';
    if (info.is_minimized) item.classList.add('is-minimized');
    if (info.is_maximized) item.classList.add('is-maximized');
    item.dataset.hwnd = String(hwnd);

    const title = document.createElement('div');
    title.className = 'title';
    title.textContent = info.title;
    item.appendChild(title);

    const sub = document.createElement('div');
    sub.className = 'sub';
    sub.textContent = info.process_name;
    item.appendChild(sub);

    item.addEventListener('click', async () => {
      try {
        const result = await activate(hwnd);
        if (result === 'deferred') {
          pulse(item);
        }
      } catch (e) {
        if (String(e).includes('window gone')) {
          displayedHwnds = displayedHwnds.filter((h) => h !== hwnd);
          infoByHwnd.delete(hwnd);
          render();
        }
      }
    });

    listEl.appendChild(item);
  }
  statusEl.textContent = `${displayedHwnds.length} windows`;
}

function pulse(el) {
  el.classList.add('pulse');
  setTimeout(() => el.classList.remove('pulse'), 500);
}

function showBanner(text, durationMs = 5000) {
  bannerEl.textContent = text;
  bannerEl.classList.add('visible');
  setTimeout(() => bannerEl.classList.remove('visible'), durationMs);
}

// F5 → reset order.
window.addEventListener('keydown', (e) => {
  if (e.key === 'F5') {
    e.preventDefault();
    refresh({ resetOrder: true });
  }
});

// Worker events.
(async () => {
  await onWorkerRestarted(() => showBanner('窗口监听已恢复', 5000));
  await onWorkerFatal(() =>
    showBanner('WindowViewer 内部出错,请重启', 30000),
  );
})();

// Initial fill.
refresh();
// Phase 2 replaces this poll with windows-changed event subscription.
setInterval(() => refresh(), 2000);
```

- [ ] **Step 2: Commit**

```bash
git add src/scripts/main.js
git commit -m "feat(ui): render list with sticky Z-order, click to activate"
```

---

### Task 1.16: Frontend — `index.html` + styles

**Files:**
- Modify: `Q:\src\WindowViewer\src\index.html`
- Create: `Q:\src\WindowViewer\src\styles\common.css`
- Create: `Q:\src\WindowViewer\src\styles\panel.css`

- [ ] **Step 1: Rewrite `index.html`**

```html
<!doctype html>
<html lang="en">
  <head>
    <meta charset="UTF-8" />
    <meta name="viewport" content="width=device-width, initial-scale=1" />
    <title>WindowViewer</title>
    <link rel="stylesheet" href="styles/common.css" />
    <link rel="stylesheet" href="styles/panel.css" />
  </head>
  <body>
    <header class="toolbar">
      <input type="search" id="search" placeholder="Search windows…  (Ctrl+F)" />
    </header>
    <div id="banner" class="banner" aria-live="polite"></div>
    <main>
      <ul id="window-list" class="window-list"></ul>
    </main>
    <footer id="status" class="status">0 windows</footer>
    <script type="module" src="scripts/main.js"></script>
  </body>
</html>
```

- [ ] **Step 2: Write `styles/common.css`**

```css
* { box-sizing: border-box; }
html, body { height: 100%; margin: 0; }
body {
  background: #1e1e22;
  color: #e6e6e6;
  font-family: 'Segoe UI', system-ui, sans-serif;
  font-size: 13px;
  display: flex;
  flex-direction: column;
}
```

- [ ] **Step 3: Write `styles/panel.css`**

```css
.toolbar {
  background: #26262c;
  padding: 8px 10px;
  border-bottom: 1px solid #333;
  flex-shrink: 0;
}
.toolbar input[type='search'] {
  width: 100%;
  background: #1a1a1f;
  border: 1px solid #3a3a42;
  color: #ddd;
  padding: 6px 10px;
  border-radius: 4px;
  font-size: 13px;
}

.banner {
  background: #2a2a32;
  color: #cbb;
  padding: 6px 12px;
  font-size: 12px;
  display: none;
}
.banner.visible { display: block; }

main {
  flex: 1 1 auto;
  overflow-y: auto;
}

.window-list {
  list-style: none;
  margin: 0;
  padding: 0;
}
.window-item {
  padding: 10px 12px;
  border-bottom: 1px solid #2a2a30;
  cursor: pointer;
  transition: background 0.08s ease;
}
.window-item:hover { background: #2a2a32; }
.window-item.is-minimized { opacity: 0.55; }
.window-item.is-maximized .title::after {
  content: ' [max]';
  color: #888;
  font-size: 11px;
}
.window-item.is-minimized .title::after {
  content: ' [min]';
  color: #888;
  font-size: 11px;
}
.window-item.pulse {
  animation: pulse 0.5s ease;
}
@keyframes pulse {
  0%, 100% { background: transparent; }
  50% { background: #5c4e2a; }
}
.window-item .title {
  white-space: nowrap;
  overflow: hidden;
  text-overflow: ellipsis;
}
.window-item .sub {
  color: #888;
  font-size: 11px;
  margin-top: 2px;
}

.status {
  background: #1a1a1f;
  color: #888;
  padding: 6px 12px;
  font-size: 11px;
  border-top: 1px solid #2a2a30;
  flex-shrink: 0;
}
```

- [ ] **Step 4: Run `npm run tauri dev` — end-to-end MVP verification**

```powershell
npm run tauri dev
```

Expected (manual verification — record results in your run notes):
1. Panel opens at 400×900, dark theme.
2. Window list populates within 2s.
3. List reflects open windows; WindowViewer Panel itself does NOT appear (own_pid filter).
4. Click any list item → that window comes to front. Mouse cursor doesn't move.
5. Open Notepad → appears at the **end** of the list within 2s (sticky, not top).
6. Close a window → row disappears.
7. Press F5 → list re-sorts by Z-order.
8. Panel not in taskbar; not in Alt+Tab.
9. Resize: refuses to shrink below 280×200.

Close window to exit.

- [ ] **Step 5: Commit**

```bash
git add src/index.html src/styles/common.css src/styles/panel.css
git commit -m "feat(ui): panel layout — toolbar, list, banner, status"
```

---

### Task 1.17: Phase 1 manual checkpoint — single-instance + supervisor smoke

**Files:** (none committed)

- [ ] **Step 1: Verify single-instance plugin**

Run `npm run tauri dev`. While running, in another terminal launch the dev exe:

```powershell
.\src-tauri\target\debug\windowviewer.exe
```

Expected: second invocation exits immediately; existing Panel surfaces. (Single-instance plugin behavior may differ between `tauri dev` and a real release build — if the dev test is inconclusive, do `cargo build --manifest-path src-tauri\Cargo.toml` then run the debug exe twice as the authoritative check.)

- [ ] **Step 2: Supervisor smoke (temporary panic injection)**

Edit `src-tauri/src/worker/commands.rs` `handle()` `ListWindows` arm — add **at the top of the arm**:

```rust
WorkerCmd::ListWindows { reply } => {
    #[cfg(debug_assertions)]
    if std::env::var("WW_TEST_PANIC").is_ok() {
        panic!("test panic for supervisor");
    }
    let result = Ok(list_user_windows(&state.blacklist, state.own_pid));
    let _ = reply.send(result);
    ControlFlow::Continue
}
```

Run with env var set:

```powershell
$env:WW_TEST_PANIC = "1"
npm run tauri dev
```

Expected: within ~3s the banner "窗口监听已恢复" appears in the Panel (supervisor restarted the worker). List won't load because the env var keeps making the new worker panic too — that's fine. Then in the dev console:

```powershell
Remove-Item env:WW_TEST_PANIC
```

The next refresh succeeds and shows windows again.

After repeating the panic ≥ 4 times within 60s (just set/unset the env var a few times), the supervisor should emit `worker-fatal` and the banner becomes "WindowViewer 内部出错,请重启".

- [ ] **Step 3: REVERT the test panic before committing anything else**

```powershell
# Edit src-tauri/src/worker/commands.rs and remove the panic block.
git diff src-tauri/src/worker/commands.rs  # should be empty after revert
```

- [ ] **Step 4: No commit** for this task; it's a verification gate.

Phase 1 complete. ✅

---

## Self-Review

(Run this checklist yourself after writing — do NOT spawn a subagent.)

### 1. Spec coverage

Phase 0 covers env / CI / scaffolding — not directly tied to a spec section.

Phase 1 maps to spec as follows:

| Spec section | Plan task(s) |
|--------------|--------------|
| §2 #1 Tauri 2 + Rust | Task 0.2 |
| §2 #2 STA worker + Supervisor | Tasks 1.6, 1.8, 1.9 |
| §2 #3 `UserWindow` | Task 1.2, 1.4 (own_pid filter) |
| §2 #4 Panel decorations | Task 1.13 |
| §2 #5 Activate (main path only) | Task 1.5 |
| §2 #7 Sticky Z-order | Task 1.15 |
| §3.1 thread model ASCII figure | Task 1.8 implements it |
| §4.1 `WindowInfo`, `MonitorInfo`, `Rect` | Tasks 1.3, 1.4 |
| §4.2 `WorkerCmd` enum | Task 1.7 |
| §5.1 `is_user_window` | Task 1.2 |
| §5.4 activate main path | Task 1.5 |
| §6.1 Panel layout | Task 1.16 |
| §6.3 sticky Z-order | Task 1.15 |
| §6.5 Panel decorations | Task 1.13 |
| §8.1 `AppError` | Task 1.1 |
| §8.2 Supervisor | Task 1.9 |
| §9.1 table-driven tests | Task 1.2 (filters) |
| §10.5 single-instance | Task 1.12 |

**Deferred to later plans (intentional, called out in tasks):**
- §5.2 UWP real-process identification → later phase (UWP windows still appear because filter doesn't require special handling; just won't have UWP-specific icons).
- §5.4 AttachThreadInput + FlashWindowEx fallbacks → Phase 4.
- §5.5 icon lazy loading → Phase 2.
- §4.4 + §4.5 WinEventHook + bottom-up refresh → Phase 2 (Phase 1 uses 2s polling in main.js as placeholder; explicitly called out in Task 1.15 comment).
- §6.4 search → Phase 3.
- §6.6 SettingsWindow → Phase 5.
- §7 config persistence → Phase 5 (Phase 1 hard-codes default blacklist in `state.rs`).
- §10.1-10.4 autostart, tray, position self-heal → Phase 5/6.

No spec requirement that should be in Phase 0+1 is missing.

### 2. Placeholder scan

Checked for: "TBD", "TODO", "implement later", "fill in details", "add appropriate", "similar to Task". None found. Steps with deferred content are explicit: they say "Phase N will add X" and reference the matching task in the future plan.

### 3. Type consistency

- `WorkerCmd` variants used in Task 1.11 IPC (`ListWindows`, `ListMonitors`, `Activate`) match the enum defined in Task 1.7.
- `ActivateResult` (snake_case serialization) defined in Task 1.1; consumed in `main.js` Task 1.15 via `result === 'deferred'` — matches.
- `Supervisor.run()` signature in Task 1.9 takes `FnMut() -> (WorkerCmd, oneshot::Receiver<Result<T, AppError>>)`; usage in Task 1.11 IPC closures matches.
- `WindowInfo` field names (`hwnd`, `title`, `process_name`, `is_minimized`, `is_maximized`) used in Task 1.15 main.js match the Rust struct in Task 1.4 via default serde naming.
- `SupervisorEvent::WorkerRestarted` → event name `"worker-restarted"` (Task 1.12) → JS handler `onWorkerRestarted` (Task 1.14). Chain matches.

### 4. Known minor risks (called out, not blocking)

- **Tauri 2 API surface** (`Emitter`, `Manager` trait methods) may drift between minor versions. If `npm run tauri dev` fails with import errors in Task 1.12, run `cargo doc --open -p tauri` to confirm the current API and update imports.
- **`tauri-plugin-single-instance` dev-mode behavior** can be inconsistent — Task 1.17 step 1 calls this out and provides the release-build fallback.
- **First-time `cargo check`** in Task 0.2 step 9 downloads the `windows` crate (large; 5–10 min). Documented in README (Task 0.1) and risk table (§12).

---

## Execution Handoff

**Plan complete and saved to** `docs/superpowers/plans/2026-05-22-windowviewer-phase-0-1.md`. Two execution options:

**1. Subagent-Driven (recommended)** — I dispatch a fresh subagent per task, review between tasks, fast iteration.

**2. Inline Execution** — Execute tasks in this session using executing-plans, batch execution with checkpoints.

**Which approach?**