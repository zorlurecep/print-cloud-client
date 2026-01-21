#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use chrono::Local;
use log::{info, error};

#[tauri::command]
fn greet(name: &str) -> String {
    let timestamp = Local::now().format("%H:%M:%S").to_string();
    info!("Greet command invoked with name: {}", name);
    format!("Hello, {}! [Rust -> JS at {}]", name, timestamp)
}

fn main() {
    // Initialize logging plugin
    // This will default to printing to stdout/stderr and a log file
    tauri::Builder::default()
        .plugin(tauri_plugin_log::Builder::default().build())
        .invoke_handler(tauri::generate_handler![greet])
        .setup(|_app| {
            info!("Application is starting up...");
            Ok(())
        })
        .run(tauri::generate_context!())
        .unwrap_or_else(|e| {
            error!("Error while running Tauri application: {}", e);
            std::process::exit(1);
        });
}
