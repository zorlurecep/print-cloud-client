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
    info!("[WS <-] Server welcome: \"{}\"", server_msg);

    let state = app.state::<AppState>();
    if let Some(token) = state.get_auth_token().await {
        let device_name = crate::connection::commands::get_device_name();
        let machine_id = crate::connection::commands::get_machine_id(app);
        let ed25519_public_key = state.device_key_pair.ed25519_public_key_b64.clone();
        let x25519_public_key = state.device_key_pair.x25519_public_key_b64.clone();
        info!(
            "[WS ->] Sending auth | deviceName=\"{}\" | machineId=\"{}\" \
             | ed25519_pub={} | x25519_pub={}",
            device_name, machine_id, ed25519_public_key, x25519_public_key
        );
        let msg = OutgoingMessage::Auth {
            payload: AuthPayload {
                token,
                device_name,
                machine_id,
                ed25519_public_key,
                x25519_public_key,
            },
        };
        state.send_signed_message(msg).await?;
        state
            .set_connection_status(crate::state::ConnectionStatus::Authenticating)
            .await;
    }

    Ok(())
}

pub async fn handle_auth_result(app: &AppHandle, message: serde_json::Value) -> Result<(), String> {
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
            "[WS <-] Authentication successful | deviceId=\"{}\" | message: \"{}\"",
            device_id, msg
        );
        let _ = app.emit(
            "auth-result",
            serde_json::json!({ "success": true, "deviceId": device_id }),
        );

        let state = app.state::<AppState>();

        // Mark connection as fully authenticated so the printer monitor
        // can send automatic updates via send_printer_list_to_cloud.
        state
            .set_connection_status(crate::state::ConnectionStatus::Connected)
            .await;

        let (scale_connected, scale_streaming, scale_stream_id) = {
            let s = state.scale.read().await;
            (s.connected, s.streaming, s.stream_id.clone())
        };
        let scale_msg = OutgoingMessage::ScaleStatus {
            payload: ScaleConnectionState {
                connected: scale_connected,
                streaming: scale_streaming,
                stream_id: scale_stream_id,
            },
        };
        if let Err(e) = state.send_signed_message(scale_msg).await {
            warn!("[WS ->] Failed to send scale_status after auth: {}", e);
        } else {
            info!(
                "[WS ->] Sent scale_status after auth | connected={} streaming={}",
                scale_connected, scale_streaming
            );
        }

        if let Err(e) = send_printer_list(app).await {
            warn!("[WS ->] Failed to send printer_list after auth: {}", e);
        }
    } else {
        let error_code = payload
            .and_then(|p| p.get("error"))
            .and_then(|v| v.as_str())
            .unwrap_or("");

        if error_code == "token_expired" {
            warn!("[WS <-] Authentication failed: token expired -- attempting refresh");
            let app_clone = app.clone();
            tauri::async_runtime::spawn(async move {
                if crate::api::token_refresh::refresh_token(&app_clone).await {
                    // New token is stored -- the server will close this connection
                    // after the auth failure, which triggers the reconnect loop.
                    // The reconnect loop will re-authenticate with the new token.
                    info!("[TOKEN-REFRESH] Token refreshed -- reconnect will re-authenticate");
                } else {
                    // Refresh denied (user revoked) -- clear token and stop reconnecting.
                    let state = app_clone.state::<AppState>();
                    if state.get_auth_token().await.is_none() {
                        warn!("[TOKEN-REFRESH] No token after refresh failure -- disconnecting");
                        if let Err(e) = state.connection.disconnect(&app_clone).await {
                            warn!("[WS] Failed to disconnect after refresh failure: {}", e);
                        }
                    }
                }
            });
        } else {
            error!(
                "[WS <-] Authentication FAILED | error: \"{}\" | message: \"{}\"",
                error_code, msg
            );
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
    }
    Ok(())
}
