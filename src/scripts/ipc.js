// Thin wrapper over Tauri's invoke/listen for the commands defined in
// src-tauri/src/ipc/commands.rs. See spec §4.2.
//
// Requires `app.withGlobalTauri = true` in tauri.conf.json so that
// `window.__TAURI__` exists without a JS build step. If the global is
// missing this module throws on load so the error is visible immediately
// rather than swallowed inside a per-call catch.

if (!window.__TAURI__ || !window.__TAURI__.core || !window.__TAURI__.event) {
  const msg =
    'window.__TAURI__ unavailable — set "app.withGlobalTauri: true" in tauri.conf.json';
  // Render the error directly into the body so it's visible even without devtools.
  document.body.innerHTML =
    '<pre style="color:#f88;padding:12px;white-space:pre-wrap">' + msg + '</pre>';
  throw new Error(msg);
}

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
