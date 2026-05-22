#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use tauri::{Emitter, Manager};
use tokio::sync::Mutex;
use tracing::info;
use tracing_subscriber::EnvFilter;
use windowviewer_lib::ipc::commands::SupervisorState;
use windowviewer_lib::worker::spawn_supervised_worker;
use windowviewer_lib::worker::supervisor::SupervisorEvent;

// The `.expect` on `tauri::Builder::run` is the standard Tauri scaffolding pattern;
// a runtime panic here is appropriate — the app cannot continue if Tauri fails to
// initialize. Suppressed locally rather than weakening the project-wide lint config.
#[allow(clippy::expect_used)]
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
        .invoke_handler(tauri::generate_handler![
            windowviewer_lib::ipc::commands::list_windows,
            windowviewer_lib::ipc::commands::list_monitors,
            windowviewer_lib::ipc::commands::activate
        ])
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
