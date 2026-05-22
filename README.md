# WindowViewer

A persistent secondary-screen window switcher for Windows 10/11. Shows a live list of open user windows on the desktop, click to switch focus, drag across monitors, close/minimize/maximize — without ever blocking the mouse cursor.

See `docs/superpowers/specs/2026-05-22-windowviewer-design.md` for the design.

## Quick start

```powershell
# Prereqs: Rust 1.78+, Node 20+ (for Tauri CLI), Windows 10/11 with WebView2.
npm install
npm run tauri dev
```

> **First build note:** `cargo` will download the `windows` crate on first compile. Expect 5–10 minutes for the initial `cargo check` to finish. Subsequent builds are fast.

## Layout

- `src/` — frontend (HTML/CSS/JS, no build step)
- `src-tauri/` — Rust backend (Tauri 2)
- `docs/` — design spec, ADRs, implementation plans
- `CONTEXT.md` — domain glossary
