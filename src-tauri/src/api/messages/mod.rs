//! Message Handler API
//!
//! Routes incoming WebSocket messages to domain-specific handlers.

mod auth;
mod diagnostics;
mod logs;
mod printer;
mod scale;
mod transfer;
mod url_job;

// Public surface -- same paths as before
pub use printer::send_printer_list;
pub use transfer::handle_binary_frame;

use tauri::{AppHandle, Manager};
use tracing::{debug, info, trace, warn};

pub async fn handle_message(app: &AppHandle, message: serde_json::Value) -> Result<(), String> {
    // Verify the Ed25519 signature from PCS using the current verifying key.
    // The key is fetched from /.well-known/pubkey at startup; falls back to the
    // compiled-in constant until that fetch completes (or if it fails).
    let pcs_key = app
        .state::<crate::state::AppState>()
        .get_pcs_verifying_key()
        .await;
    if let Err(e) = crate::crypto::signing::verify_incoming(&message, &pcs_key) {
        warn!(
            "[CRYPTO] Incoming message signature invalid -- dropping: {}",
            e
        );
        return Err(format!("signature verification failed: {}", e));
    }

    let msg_type = message
        .get("type")
        .and_then(|v| v.as_str())
        .unwrap_or("<none>");

    match msg_type {
        "print_job" | "request_printers" | "auth_result" | "scale_read_request"
        | "scale_stream_start" | "scale_stream_stop" | "get_logs" | "get_diagnostics"
        | "print_url_job" => {
            info!("[WS <-] Received | type=\"{}\"", msg_type);
        }
        _ => {
            debug!("[WS <-] Received | type=\"{}\"", msg_type);
        }
    }
    trace!("[WS <-] Full message payload: {}", message);

    match msg_type {
        "print_job" => printer::handle_print_job(app, message).await,
        "request_printers" => printer::handle_request_printers(app).await,
        "force_get_printers" => printer::handle_force_get_printers(app).await,
        "auth_result" => auth::handle_auth_result(app, message).await,
        "welcome" => auth::handle_welcome(app, message).await,
        "scale_read_request" => scale::handle_scale_read_request(app, message).await,
        "scale_stream_start" => scale::handle_scale_stream_start(app, message).await,
        "scale_stream_stop" => scale::handle_scale_stream_stop(app, message).await,
        "file_transfer_start" => transfer::handle_file_transfer_start(app, message).await,
        "file_transfer_end" => transfer::handle_file_transfer_end(app, message).await,
        "print_url_job" => url_job::handle_print_url_job(app, message).await,
        "get_logs" => logs::handle_get_logs(app, message).await,
        "get_diagnostics" => diagnostics::handle_get_diagnostics(app).await,
        "heartbeat_ack" => {
            debug!("[WS <-] Heartbeat acknowledged by server");
            // Proactively refresh the token when it reaches 80% of its TTL,
            // so reconnects after expiry never need to wait for a reactive refresh.
            let state = app.state::<crate::state::AppState>();
            if state.get_auth_token().await.is_some() && state.should_proactive_refresh().await {
                let app_clone = app.clone();
                tauri::async_runtime::spawn(async move {
                    if crate::api::token_refresh::refresh_token(&app_clone).await {
                        info!("[TOKEN-REFRESH] Proactive token refresh succeeded");
                    }
                });
            }
            Ok(())
        }
        unknown => {
            warn!(
                "[WS <-] Unhandled message type: \"{}\" -- full payload: {}",
                unknown, message
            );
            Ok(())
        }
    }
}
