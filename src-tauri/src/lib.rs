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
pub mod crypto;
pub mod errors;
pub mod printer;
pub mod protocol;
pub mod scale;
pub mod state;
pub mod tray;

use std::sync::atomic::AtomicBool;
use std::sync::Arc;

use connection::WebSocketConnection;
use state::AppState;
use tauri::Manager;
use tracing::{debug, error, info, trace, warn};
use tracing_appender::non_blocking::WorkerGuard;
use tracing_subscriber::{layer::SubscriberExt, util::SubscriberInitExt, EnvFilter};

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

/// Resolve the application log directory without requiring a running AppHandle.
///
/// - macOS:   ~/Library/Application Support/<bundle-id>/logs
/// - Windows: %APPDATA%\<bundle-id>\logs
pub fn app_log_dir() -> std::path::PathBuf {
    const BUNDLE_ID: &str = "com.printcloud.client";
    dirs::data_dir()
        .unwrap_or_else(|| std::path::PathBuf::from("."))
        .join(BUNDLE_ID)
        .join("logs")
}

/// Run the Tauri application with the specified log level.
/// Returns a [`WorkerGuard`] that must be held alive for the duration of the program
/// to ensure the file appender flushes all buffered log records on exit.
pub fn run(log_level_arg: String) -> WorkerGuard {
    // Install the ring crypto provider for rustls before any TLS code runs.
    // Required because multiple crates (tokio-tungstenite, reqwest)
    // all use rustls and rustls 0.23+ requires an explicit default provider.
    let _ = rustls::crypto::ring::default_provider().install_default();

    // Build filter string -- silence known-noisy third-party crates
    let filter_str = format!(
        "{},tungstenite=warn,tokio_tungstenite=warn,rustls=warn,h2=warn,hyper=warn,tower=warn,tokio_rustls=warn",
        log_level_arg
    );

    let env_filter = EnvFilter::try_from_default_env()
        .or_else(|_| EnvFilter::try_new(&filter_str))
        .unwrap_or_else(|_| EnvFilter::new(
            "info,tungstenite=warn,tokio_tungstenite=warn,rustls=warn,h2=warn,hyper=warn,tower=warn,tokio_rustls=warn"
        ));

    // Rolling daily log file: <app_data>/logs/print-cloud-client.YYYY-MM-DD.log
    let log_dir = app_log_dir();
    std::fs::create_dir_all(&log_dir).ok();
    let file_appender = tracing_appender::rolling::daily(&log_dir, "print-cloud-client.log");
    let (non_blocking, guard) = tracing_appender::non_blocking(file_appender);

    let stdout_timer = tracing_subscriber::fmt::time::ChronoLocal::new("%H:%M:%S%.3f".to_string());
    let file_timer =
        tracing_subscriber::fmt::time::ChronoLocal::new("%Y-%m-%d %H:%M:%S%.3f".to_string());

    tracing_subscriber::registry()
        .with(env_filter)
        .with(
            tracing_subscriber::fmt::layer()
                .with_timer(stdout_timer)
                .with_target(false)
                .with_writer(std::io::stdout),
        )
        .with(
            tracing_subscriber::fmt::layer()
                .with_timer(file_timer)
                .with_target(false)
                .with_writer(non_blocking)
                .with_ansi(false),
        )
        .init();

    tauri::Builder::default()
        .plugin(tauri_plugin_shell::init())
        .plugin(tauri_plugin_autostart::init(
            tauri_plugin_autostart::MacosLauncher::LaunchAgent,
            None,
        ))
        .invoke_handler(tauri::generate_handler![
            // API commands
            api::general::greet,
            api::general::get_auth_url,
            api::general::get_app_mode,
            api::general::get_auth_status,
            api::general::hide_window,
            // Printer commands
            api::printer::list_printers,
            api::printer::get_default_printer,
            api::printer::send_printers_to_cloud,
            api::printer::test_print,
            api::printer::print_custom_file,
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

            // Config loading strategy:
            //
            // Release builds: URLs are baked into Default::default() at compile time from
            // resources/config.json (via build.rs -> option_env!). No file I/O at runtime --
            // the binary is fully self-contained.
            //
            // Dev builds: load from the source resources/config.json at runtime so you can
            // change URLs without recompiling (fast iteration against localhost).
            #[cfg(not(debug_assertions))]
            let config = state::AppConfig::default();

            #[cfg(debug_assertions)]
            let config = {
                let src_resources = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
                    .join("resources");
                state::AppConfig::from_resource_dir(&src_resources)
            };

            info!(
                "Config loaded -- ws_url: {}, auth_url: {}",
                config.ws_url(),
                config.auth_url()
            );

            // Resolve the app data directory -- used for machine_id, key file, and logs.
            let data_dir = app.path().app_data_dir().map_err(|e| {
                error!("[CRYPTO] FATAL: could not resolve app data directory: {}", e);
                Box::<dyn std::error::Error>::from(e.to_string())
            })?;

            // Load or create the stable machine UUID (used both as device identity
            // and as the binding key for the encrypted device_keys.dat file).
            let machine_id = crate::connection::commands::read_or_create_machine_id(&data_dir);
            info!("[CRYPTO] machine_id={}", machine_id);

            // Load or generate the device Ed25519/X25519 key pair from the encrypted
            // key file in the app data directory. This is a hard requirement -- if key
            // initialisation fails the app cannot operate securely and we abort startup.
            let device_key_pair =
                crypto::keys::load_or_generate(&data_dir, &machine_id).map_err(|e| {
                    error!("[CRYPTO] FATAL: could not initialise device key pair: {}", e);
                    Box::<dyn std::error::Error>::from(e)
                })?;

            // Seed the PCS verifying key from the compiled-in constant.
            // A background task (spawned below) will fetch /.well-known/pubkey and
            // replace this with the live key, enabling rotation without a rebuild.
            let pcs_verifying_key =
                crypto::signing::compiled_pcs_verifying_key().map_err(|e| {
                    error!("[CRYPTO] FATAL: could not decode compiled-in PCS key: {}", e);
                    Box::<dyn std::error::Error>::from(e)
                })?;

            let ws_connection = Arc::new(WebSocketConnection::new(config.heartbeat_interval_secs));
            app.manage(AppState::with_config(
                ws_connection,
                config,
                device_key_pair,
                pcs_verifying_key,
                data_dir.clone(),
                machine_id.clone(),
            ));

            // Fetch the live PCS Ed25519 public key from /.well-known/pubkey.
            // Runs in the background so it doesn't block startup; the compiled-in
            // key is used until this resolves.
            {
                let fetch_app = app.handle().clone();
                tauri::async_runtime::spawn(async move {
                    let state = fetch_app.state::<AppState>();
                    let pcs_http_url = state.config.read().await.pcs_http_url();
                    let url = format!("{}/.well-known/pubkey", pcs_http_url);
                    match reqwest::get(&url).await {
                        Ok(resp) if resp.status().is_success() => {
                            match resp.json::<serde_json::Value>().await {
                                Ok(body) => {
                                    let pub_key_b64 = body
                                        .get("publicKey")
                                        .and_then(|v| v.as_str())
                                        .unwrap_or_default();
                                    match crypto::signing::decode_verifying_key(pub_key_b64) {
                                        Ok(key) => {
                                            state.update_pcs_verifying_key(key).await;
                                            info!(
                                                "[CRYPTO] PCS verifying key updated from /.well-known/pubkey | key={}",
                                                pub_key_b64
                                            );
                                        }
                                        Err(e) => {
                                            warn!("[CRYPTO] /.well-known/pubkey returned invalid key: {}", e);
                                        }
                                    }
                                }
                                Err(e) => {
                                    warn!("[CRYPTO] Failed to parse /.well-known/pubkey response: {}", e);
                                }
                            }
                        }
                        Ok(resp) => {
                            warn!("[CRYPTO] /.well-known/pubkey returned HTTP {}", resp.status());
                        }
                        Err(e) => {
                            warn!("[CRYPTO] Could not reach /.well-known/pubkey -- using compiled-in key: {}", e);
                        }
                    }
                });
            }

            // Start the printer monitor.
            // Passes the AppHandle so state changes are propagated to the
            // frontend (printer_status / printer_list events) and to the
            // cloud (PrinterList WS message) whenever they occur.
            {
                let printer_handle = app.handle().clone();
                let state = app.state::<AppState>();
                state.printer_monitor.start_monitoring(printer_handle);
            }

            // Start the scale monitor
            let app_state = app.state::<AppState>();
            let scale_state = Arc::clone(&app_state.scale);
            let scale_reconnect_ms = app_state.config.try_read()
                .map(|c| c.scale_reconnect_interval_ms)
                .unwrap_or(5000);
            let scale_app_handle = app.handle().clone();
            let scale_stop = Arc::new(AtomicBool::new(false));
            tauri::async_runtime::spawn(async move {
                tokio::task::spawn_blocking(move || {
                    scale::monitor::start_monitor(scale_app_handle, scale_state, scale_stop, scale_reconnect_ms);
                })
                .await
                .ok();
            });

            // Start the transfer temp file cleanup task.
            api::transfer_cleanup::start_cleanup_task(app.handle().clone());

            // If a token was persisted from a previous session, connect automatically
            // without requiring the user to log in again.
            if let Some(saved_token) = crypto::token_store::load_token(&data_dir, &machine_id) {
                let auto_app = app.handle().clone();
                tauri::async_runtime::spawn(async move {
                    let state = auto_app.state::<AppState>();
                    let url = state.get_ws_url().await;
                    info!("[AUTH] Saved token found -- attempting auto-connect to {}", url);
                    state.set_auth_token(Some(saved_token)).await;
                    state.set_connection_status(crate::state::ConnectionStatus::Connecting).await;
                    if let Err(e) = state.connection.connect(&url, &auto_app).await {
                        warn!("[AUTH] Auto-connect failed: {}", e);
                        state.set_auth_token(None).await;
                        state.set_connection_status(crate::state::ConnectionStatus::Disconnected).await;
                    }
                });
            }

            // In release builds: set up the system tray and run in the background.
            // On macOS, switch to "accessory" activation policy so the app has no
            // dock icon -- the menu-bar tray icon is the only entry point.
            #[cfg(not(debug_assertions))]
            {
                #[cfg(target_os = "macos")]
                app.set_activation_policy(tauri::ActivationPolicy::Accessory);

                if let Err(e) = tray::setup_tray(app.handle()) {
                    error!("[TRAY] Failed to initialise system tray: {}", e);
                }
            }


            Ok(())
        })
        .on_window_event(|window, event| {
            if let tauri::WindowEvent::CloseRequested { api, .. } = event {
                #[cfg(not(debug_assertions))]
                {
                    // Release: hide instead of exit so the app keeps running in the tray.
                    api.prevent_close();
                    let _ = window.hide();
                }
                #[cfg(debug_assertions)]
                {
                    let _ = api; // suppress unused warning in dev
                    let app = window.app_handle().clone();
                    tauri::async_runtime::block_on(async move {
                        let state = app.state::<AppState>();
                        if let Err(e) = state.connection.disconnect(&app).await {
                            warn!("Failed to disconnect cleanly on close: {}", e);
                        }
                    });
                }
            }
        })
        .run(tauri::generate_context!())
        .unwrap_or_else(|e| {
            error!("Error while running Tauri application: {}", e);
            std::process::exit(1);
        });

    guard
}
