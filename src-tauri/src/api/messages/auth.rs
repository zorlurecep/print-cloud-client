use crate::protocol::{AuthPayload, OutgoingMessage, ScaleConnectionState};
use crate::state::AppState;
use tauri::{AppHandle, Emitter, Manager};
use tracing::{error, info, warn};

use super::printer::send_printer_list;

pub async fn handle_welcome(app: &AppHandle, message: serde_json::Value) -> Result<(), String> {
    let server_msg = message
        .get("message")
        .and_then(|v| v.as_str())
        .unwrap_or("");
    info!("[WS ←] Server welcome: \"{}\"", server_msg);

    let state = app.state::<AppState>();
    if let Some(token) = state.get_auth_token().await {
        let device_name = crate::connection::commands::get_device_name();
        let machine_id = crate::connection::commands::get_machine_id(app);
        info!(
            "[WS →] Sending auth | deviceName=\"{}\" | machineId=\"{}\"",
            device_name, machine_id
        );
        let msg = OutgoingMessage::Auth {
            payload: AuthPayload {
                token,
                device_name,
                machine_id,
            },
        };
        state.connection.send_message(msg.to_json()).await?;
        state
            .set_connection_status(crate::state::ConnectionStatus::Authenticating)
            .await;
    }

    Ok(())
}

pub async fn handle_auth_result(
    app: &AppHandle,
    message: serde_json::Value,
) -> Result<(), String> {
    let payload = message.get("payload");
    let success = payload
        .and_then(|p| p.get("success"))
        .and_then(|v| v.as_bool())
        .unwrap_or(false);
    let device_id = payload
        .and_then(|p| p.get("deviceId"))
        .and_then(|v| v.as_str())
        .unwrap_or("<none>");
    let msg = payload
        .and_then(|p| p.get("message"))
        .and_then(|v| v.as_str())
        .unwrap_or("");

    if success {
        info!(
            "[WS ←] Authentication successful | deviceId=\"{}\" | message: \"{}\"",
            device_id, msg
        );
        let _ = app.emit(
            "auth-result",
            serde_json::json!({ "success": true, "deviceId": device_id }),
        );

        let state = app.state::<AppState>();

        let scale_connected = state.scale.read().await.connected;
        let scale_msg = OutgoingMessage::ScaleStatus {
            payload: ScaleConnectionState {
                connected: scale_connected,
                streaming: false,
                stream_id: None,
            },
        };
        if let Err(e) = state.connection.send_message(scale_msg.to_json()).await {
            warn!("[WS →] Failed to send scale_status after auth: {}", e);
        } else {
            info!(
                "[WS →] Sent scale_status after auth | connected={}",
                scale_connected
            );
        }

        if let Err(e) = send_printer_list(app).await {
            warn!("[WS →] Failed to send printer_list after auth: {}", e);
        }
    } else {
        error!("[WS ←] Authentication FAILED | message: \"{}\"", msg);
        let _ = app.emit(
            "auth-result",
            serde_json::json!({ "success": false, "message": msg }),
        );

        // Clear the stored token and disconnect intentionally so the reconnect
        // loop does not retry with the same rejected token.
        let state = app.state::<AppState>();
        state.set_auth_token(None).await;
        if let Err(e) = state.connection.disconnect(app).await {
            warn!("[WS] Failed to disconnect after auth failure: {}", e);
        }
    }
    Ok(())
}
