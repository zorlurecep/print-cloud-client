use crate::protocol::{LogsResponse, OutgoingMessage};
use crate::state::AppState;
use tauri::{AppHandle, Manager};
use tracing::{info, warn};

pub async fn handle_get_logs(
    app: &AppHandle,
    message: serde_json::Value,
) -> Result<(), String> {
    let max_lines = message
        .get("payload")
        .and_then(|p| p.get("max_lines"))
        .and_then(|v| v.as_u64())
        .unwrap_or(500) as usize;

    info!("[WS ←] get_logs | max_lines={}", max_lines);

    let state = app.state::<AppState>();

    let msg = match crate::api::logs::read_recent_logs(app, max_lines) {
        Ok((lines, filename)) => {
            let total = lines.len();
            info!("[WS →] logs_response | file={} lines={}", filename, total);
            OutgoingMessage::LogsResponse {
                payload: LogsResponse {
                    lines,
                    file: Some(filename),
                    total_lines: total,
                    error: None,
                },
            }
        }
        Err(e) => {
            warn!("[WS] get_logs failed: {}", e);
            OutgoingMessage::LogsResponse {
                payload: LogsResponse {
                    lines: vec![],
                    file: None,
                    total_lines: 0,
                    error: Some(e),
                },
            }
        }
    };

    state
        .connection
        .send_message(msg.to_json())
        .await
        .map(|_| ())
}
