#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod api;
mod connection;
mod state;

use std::sync::Arc;

use clap::{Parser, ValueEnum};
use connection::WebSocketConnection;
use log::{debug, error, info, trace};
use state::AppState;
use tauri_plugin_log::{Target, TargetKind};

#[derive(Debug, Clone, ValueEnum)]
enum LogLevel {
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

#[derive(Parser, Debug)]
#[command(name = "print-cloud-client")]
#[command(about = "Desktop client for Print Cloud Gateway")]
#[command(version)]
struct Args {
    /// Set the log level
    #[arg(short = 'v', long = "verbosity", default_value = "info")]
    log_level: LogLevel,
}

fn main() {
    let args = Args::parse();
    let log_level: log::LevelFilter = args.log_level.into();

    tauri::Builder::default()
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
        .manage(AppState {
            connection: Arc::new(WebSocketConnection::new()),
        })
        .invoke_handler(tauri::generate_handler![
            api::general::greet,
            connection::commands::connect,
            connection::commands::send_message,
            connection::commands::disconnect,
            connection::commands::get_status,
        ])
        .setup(move |_app| {
            trace!("Trace level logging enabled");
            debug!("Debug level logging enabled");
            info!("Application starting with log level: {:?}", log_level);
            Ok(())
        })
        .run(tauri::generate_context!())
        .unwrap_or_else(|e| {
            error!("Error while running Tauri application: {}", e);
            std::process::exit(1);
        });
}
