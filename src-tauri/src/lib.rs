//! Print Cloud Client
//!
//! Desktop client for Print Cloud Gateway.
//!
//! This is the Rust backend for the Tauri application.
//! It handles:
//! - WebSocket communication with the cloud service
//! - Local hardware integration (printers, scales)
//! - Application state management

pub mod api;
pub mod connection;
pub mod errors;
pub mod hardware;
pub mod state;

use std::sync::Arc;

use connection::WebSocketConnection;
use log::{debug, error, info, trace};
use state::AppState;
use tauri::Manager;
use tauri_plugin_log::{Target, TargetKind};

/// Log level configuration for the application.
#[derive(Debug, Clone, clap::ValueEnum)]
pub enum LogLevel {
    Trace,
    Debug,
    Info,
    Warn,
    Error,
}

impl From<LogLevel> for log::LevelFilter {
    fn from(level: LogLevel) -> Self {
        match level {
            LogLevel::Trace => log::LevelFilter::Trace,
            LogLevel::Debug => log::LevelFilter::Debug,
            LogLevel::Info => log::LevelFilter::Info,
            LogLevel::Warn => log::LevelFilter::Warn,
            LogLevel::Error => log::LevelFilter::Error,
        }
    }
}

/// Run the Tauri application with the specified log level.
pub fn run(log_level: log::LevelFilter) {
    tauri::Builder::default()
        .plugin(tauri_plugin_shell::init())
        .plugin(
            tauri_plugin_log::Builder::new()
                .level(log_level)
                .level_for("tungstenite", log::LevelFilter::Info)
                .level_for("tokio_tungstenite", log::LevelFilter::Info)
                .targets([
                    Target::new(TargetKind::Stdout),
                    Target::new(TargetKind::Webview),
                ])
                .build(),
        )
        .manage(AppState::new(Arc::new(WebSocketConnection::new())))
        .invoke_handler(tauri::generate_handler![
            // API commands
            api::general::greet,
            // Printer commands
            api::printer::list_printers,
            api::printer::get_default_printer,
            api::printer::test_print,
            api::printer::toggle_printer_backend,
            api::printer::get_printer_backend_mode,
            api::printer::send_printers_to_cloud,
            // Connection commands
            connection::commands::connect,
            connection::commands::connect_with_token,
            connection::commands::poll_for_token,
            connection::commands::disconnect,
            connection::commands::send_message,
            connection::commands::get_status,
        ])
        .setup(move |app| {
            trace!("Trace level logging enabled");
            debug!("Debug level logging enabled");
            info!(
                "Print Cloud Client starting with log level: {:?}",
                log_level
            );

            // Start the printer monitor
            let app_handle = app.handle().clone();
            tauri::async_runtime::spawn(async move {
                // Get state from the app handle inside the async block
                let state = app_handle.state::<AppState>();
                state.printer_monitor.start_monitoring();
            });

            Ok(())
        })
        .run(tauri::generate_context!())
        .unwrap_or_else(|e| {
            error!("Error while running Tauri application: {}", e);
            std::process::exit(1);
        });
}
