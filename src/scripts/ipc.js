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
