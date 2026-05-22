#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

// NOTE: stub main. Task 1.12 will rewrite this to wire the supervisor + plugins.
// The `expect` here is the standard Tauri scaffolding pattern; suppressed locally
// rather than weakening the project-wide lint config.
#[allow(clippy::expect_used)]
fn main() {
    tauri::Builder::default()
        .run(tauri::generate_context!())
        .expect("error while running WindowViewer");
}
