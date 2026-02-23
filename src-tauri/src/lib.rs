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
pub mod scale;
pub mod state;

use std::sync::Arc;
use std::sync::atomic::AtomicBool;

use connection::WebSocketConnection;
use state::AppState;
use tauri::Manager;
use tracing::{debug, error, info, trace, warn};
use tracing_subscriber::EnvFilter;

/// Log level configuration for the application.
#[derive(Debug, Clone, clap::ValueEnum)]
pub enum LogLevel {
    Trace,
    Debug,
    Info,
    Warn,
    Error,
}

impl From<LogLevel> for String {
    fn from(level: LogLevel) -> Self {
        match level {
            LogLevel::Trace => "trace".to_string(),
            LogLevel::Debug => "debug".to_string(),
            LogLevel::Info => "info".to_string(),
            LogLevel::Warn => "warn".to_string(),
            LogLevel::Error => "error".to_string(),
        }
    }
}

/// Run the Tauri application with the specified log level.
pub fn run(log_level_arg: String) {
    // Initialize tracing subscriber with env-filter
    // Build filter string with base level and specific overrides for noisy crates
    let filter_str = format!("{},tungstenite=info,tokio_tungstenite=info", log_level_arg);

    let env_filter = EnvFilter::try_from_default_env()
        .or_else(|_| EnvFilter::try_new(&filter_str))
        .unwrap_or_else(|_| EnvFilter::new("info,tungstenite=info,tokio_tungstenite=info"));

    tracing_subscriber::fmt().with_env_filter(env_filter).init();

    tauri::Builder::default()
        .plugin(tauri_plugin_shell::init())
        .invoke_handler(tauri::generate_handler![
            // API commands
            api::general::greet,
            api::general::get_auth_url,
            // Printer commands
            api::printer::list_printers,
            api::printer::get_default_printer,
            api::printer::test_print,
            api::printer::toggle_printer_backend,
            api::printer::get_printer_backend_mode,
            api::printer::send_printers_to_cloud,
            api::printer::collect_printer_diagnostics,
            api::printer::get_diagnostics_directory,
            // Scale commands
            api::scale::scale_read,
            api::scale::scale_stream_start,
            api::scale::scale_stream_stop,
            api::scale::get_scale_status,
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
                "Print Cloud Client starting with log level: {}",
                log_level_arg
            );

            // Load config from the bundled resources/config.json.
            // Edit that file in the repo to change server addresses without recompiling.
            let resource_dir = app.path().resource_dir().unwrap_or_else(|_| {
                warn!("Could not determine resource directory — using default config");
                std::path::PathBuf::from("resources")
            });
            // In dev builds, resource_dir() points to target/debug/ where resources aren't copied.
            // Fall back to the source resources/ directory so config.json is always picked up.
            #[cfg(debug_assertions)]
            let resource_dir = if !resource_dir.join("config.json").exists() {
                std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("resources")
            } else {
                resource_dir
            };
            let config = state::AppConfig::from_resource_dir(&resource_dir);
            info!(
                "Config loaded — ws_url: {}, auth_url: {}",
                config.ws_url(),
                config.auth_url()
            );
            app.manage(AppState::with_config(Arc::new(WebSocketConnection::new()), config));

            // Start the printer monitor
            let app_handle = app.handle().clone();
            tauri::async_runtime::spawn(async move {
                // Get state from the app handle inside the async block
                let state = app_handle.state::<AppState>();
                state.printer_monitor.start_monitoring();
            });

            // Start the scale monitor
            let scale_state = Arc::clone(&app.state::<AppState>().scale);
            let scale_app_handle = app.handle().clone();
            let scale_stop = Arc::new(AtomicBool::new(false));
            tauri::async_runtime::spawn(async move {
                tokio::task::spawn_blocking(move || {
                    scale::monitor::start_monitor(scale_app_handle, scale_state, scale_stop);
                })
                .await
                .ok();
            });

            Ok(())
        })
        .on_window_event(|window, event| {
            if let tauri::WindowEvent::CloseRequested { .. } = event {
                let app = window.app_handle().clone();
                tauri::async_runtime::block_on(async move {
                    let state = app.state::<AppState>();
                    if let Err(e) = state.connection.disconnect(&app).await {
                        warn!("Failed to disconnect cleanly on close: {}", e);
                    }
                });
            }
        })
        .run(tauri::generate_context!())
        .unwrap_or_else(|e| {
            error!("Error while running Tauri application: {}", e);
            std::process::exit(1);
        });
}
