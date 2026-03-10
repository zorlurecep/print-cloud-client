use crate::printer::diagnostics::create_diagnostics_collector;
use crate::protocol::{DiagnosticsResponse, OutgoingMessage};
use crate::state::AppState;
use tauri::{AppHandle, Manager};
use tracing::{info, warn};

pub async fn handle_get_diagnostics(app: &AppHandle) -> Result<(), String> {
    info!("[WS <-] get_diagnostics");

    let state = app.state::<AppState>();

    let output_dir = app
        .path()
        .app_data_dir()
        .map(|p| p.join("diagnostics"))
        .unwrap_or_else(|_| std::path::PathBuf::from("diagnostics"));

    let msg = match create_diagnostics_collector(output_dir).collect() {
        Ok(snapshot) => {
            info!(
                "[WS ->] diagnostics_response | printers={}",
                snapshot.printers.len()
            );
            OutgoingMessage::DiagnosticsResponse {
                payload: DiagnosticsResponse {
                    snapshot: Some(snapshot),
                    error: None,
                },
            }
        }
        Err(e) => {
            warn!("[WS] get_diagnostics failed: {}", e);
            OutgoingMessage::DiagnosticsResponse {
                payload: DiagnosticsResponse {
                    snapshot: None,
                    error: Some(e),
                },
            }
        }
    };

    state.send_signed_message(msg).await
}
