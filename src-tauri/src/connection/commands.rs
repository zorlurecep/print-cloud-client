//! Connection Tauri Commands
//!
//! These commands are exposed to the frontend via Tauri's IPC.

use tauri::{AppHandle, Manager};
use tracing::{debug, info};

use crate::state::{AppState, ConnectionStatus};

/// Get a unique machine identifier based on MAC address
pub(crate) fn get_machine_id() -> String {
    // Try to get the primary MAC address
    match mac_address::get_mac_address() {
        Ok(Some(addr)) => {
            // Format: mac-AA:BB:CC:DD:EE:FF
            format!("mac-{}", addr)
        }
        _ => {
            // Fallback to hostname if MAC address unavailable
            hostname::get()
                .ok()
                .and_then(|h| h.into_string().ok())
                .unwrap_or_else(|| "unknown-device".to_string())
        }
    }
}

/// Get the human-readable device name to report to the cloud service.
/// Uses the system hostname (works correctly for GUI/Tauri processes on all platforms).
fn get_device_name() -> String {
    hostname::get()
        .ok()
        .and_then(|h| h.into_string().ok())
        .unwrap_or_else(|| "Unknown".to_string())
}

#[tauri::command]
pub async fn connect(app: AppHandle, state: tauri::State<'_, AppState>) -> Result<String, String> {
    debug!("Connect command received");

    // Update status to connecting
    state
        .set_connection_status(ConnectionStatus::Connecting)
        .await;

    // Get server URL from config
    let url = state.get_ws_url().await;
    info!("[WS] Connecting to server: {}", url);

    match state.connection.connect(&url, &app).await {
        Ok(result) => {
            state
                .set_connection_status(ConnectionStatus::Connected)
                .await;
            Ok(result)
        }
        Err(e) => {
            state
                .set_connection_status(ConnectionStatus::Error(e.clone()))
                .await;
            Err(e)
        }
    }
}

#[tauri::command]
pub async fn connect_with_token(
    token: String,
    app: AppHandle,
    state: tauri::State<'_, AppState>,
) -> Result<String, String> {
    debug!("Connect with token command received");

    // Update status to connecting
    state
        .set_connection_status(ConnectionStatus::Connecting)
        .await;

    // Get server URL from config
    let url = state.get_ws_url().await;
    info!("[WS] Connecting to server with authentication: {}", url);

    // Connect to WebSocket
    match state.connection.connect(&url, &app).await {
        Ok(_) => {
            // Send AUTH message with token (lowercase to match server)
            let auth_message = serde_json::json!({
                "type": "auth",
                "payload": {
                    "token": token,
                    "deviceName": get_device_name(),
                    "machineId": get_machine_id()
                }
            });

            let auth_str = serde_json::to_string(&auth_message)
                .map_err(|e| format!("Failed to serialize auth message: {}", e))?;

            let device_name = auth_message["payload"]["deviceName"]
                .as_str()
                .unwrap_or("unknown");
            let machine_id = auth_message["payload"]["machineId"]
                .as_str()
                .unwrap_or("unknown");
            info!(
                "[WS →] Sending auth | type=\"auth\" | deviceName=\"{}\" | machineId=\"{}\"",
                device_name, machine_id
            );

            state.connection.send_message(auth_str).await?;

            state
                .set_connection_status(ConnectionStatus::Connected)
                .await;

            // Send printer list after successful connection
            let connection = state.connection.clone();
            let app_handle = app.clone();
            tauri::async_runtime::spawn(async move {
                tokio::time::sleep(tokio::time::Duration::from_millis(1000)).await;

                // Get printers from backend in a scoped block
                let printer_list_result = {
                    let state = app_handle.state::<AppState>();
                    let backend = state.printer_backend.read().await;

                    // List printers from the backend
                    backend.list_printers().ok().map(|printers| {
                        // Convert to the format expected by cloud service
                        printers
                            .iter()
                            .map(|p| {
                                serde_json::json!({
                                    "osId": p.name,
                                    "name": p.name,
                                    "driver": serde_json::Value::Null,
                                    "status": format!("{:?}", p.state),
                                    "isDefault": p.is_default
                                })
                            })
                            .collect::<Vec<_>>()
                    })
                };

                // Send if we got printers
                if let Some(printer_list) = printer_list_result {
                    let printer_names: Vec<&str> = printer_list
                        .iter()
                        .filter_map(|p| p["name"].as_str())
                        .collect();
                    let message = serde_json::json!({
                        "type": "printer_list",
                        "payload": {
                            "printers": printer_list
                        }
                    });

                    if let Err(e) = connection.send_message(message.to_string()).await {
                        tracing::warn!("[WS →] Failed to send printer_list: {}", e);
                    } else {
                        tracing::info!(
                            "[WS →] Sent printer_list after auth | {} printers: {:?}",
                            printer_names.len(),
                            printer_names
                        );
                    }
                }
            });

            Ok("Connected with authentication".to_string())
        }
        Err(e) => {
            state
                .set_connection_status(ConnectionStatus::Error(e.clone()))
                .await;
            Err(e)
        }
    }
}

#[tauri::command]
pub async fn poll_for_token(max_attempts: u32, interval_ms: u64) -> Result<String, String> {
    debug!("Poll for token command received");

    use crate::api::auth_bridge;
    use std::sync::Arc;
    use tokio::sync::Mutex;

    // Create shared token storage
    let token_store = Arc::new(Mutex::new(None));
    let token_store_clone = token_store.clone();

    // Start auth bridge server in background
    tokio::spawn(async move {
        if let Err(e) = auth_bridge::start_auth_bridge_server(token_store_clone).await {
            tracing::error!("Auth bridge server error: {}", e);
        }
    });

    // Give server time to start
    tokio::time::sleep(tokio::time::Duration::from_millis(500)).await;

    // Poll for token
    for attempt in 0..max_attempts {
        debug!("[HTTP] Auth bridge poll {}/{}", attempt + 1, max_attempts);

        let token_guard = token_store.lock().await;
        if let Some(token) = token_guard.as_ref() {
            let token_value = token.clone();
            drop(token_guard); // Release lock before returning
            info!(
                "[HTTP] Auth bridge: token received (length={})",
                token_value.len()
            );
            return Ok(token_value);
        }
        drop(token_guard);

        // Wait before next attempt
        tokio::time::sleep(tokio::time::Duration::from_millis(interval_ms)).await;
    }

    Err("Token not found within timeout period".to_string())
}

#[tauri::command]
pub async fn disconnect(
    app: AppHandle,
    state: tauri::State<'_, AppState>,
) -> Result<String, String> {
    debug!("Disconnect command received");

    let result = state.connection.disconnect(&app).await;
    state
        .set_connection_status(ConnectionStatus::Disconnected)
        .await;
    result
}

#[tauri::command]
pub async fn send_message(
    message: String,
    state: tauri::State<'_, AppState>,
) -> Result<String, String> {
    debug!("Send message command received");
    state.connection.send_message(message).await
}

#[tauri::command]
pub async fn get_status(state: tauri::State<'_, AppState>) -> Result<String, String> {
    let status = state.get_connection_status().await;
    Ok(status.to_string())
}
