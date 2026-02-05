//! Connection Tauri Commands
//!
//! These commands are exposed to the frontend via Tauri's IPC.

use log::debug;
use tauri::AppHandle;

use crate::state::{AppState, ConnectionStatus};

#[tauri::command]
pub async fn connect(app: AppHandle, state: tauri::State<'_, AppState>) -> Result<String, String> {
    debug!("Connect command received");

    // Update status to connecting
    state.set_connection_status(ConnectionStatus::Connecting).await;

    // Get server URL from config
    let url = state.get_server_url().await;

    match state.connection.connect(&url, &app).await {
        Ok(result) => {
            state.set_connection_status(ConnectionStatus::Connected).await;
            Ok(result)
        }
        Err(e) => {
            state.set_connection_status(ConnectionStatus::Error(e.clone())).await;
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
    state.set_connection_status(ConnectionStatus::Connecting).await;

    // Get server URL from config
    let url = state.get_server_url().await;

    // Connect to WebSocket
    match state.connection.connect(&url, &app).await {
        Ok(_) => {
            // Send AUTH message with token (lowercase to match server)
            let auth_message = serde_json::json!({
                "type": "auth",
                "payload": {
                    "token": token,
                    "deviceName": std::env::var("COMPUTERNAME")
                        .or_else(|_| std::env::var("HOSTNAME"))
                        .unwrap_or_else(|_| "Unknown".to_string()),
                    "machineId": format!("tauri-{}", uuid::Uuid::new_v4())
                }
            });

            let auth_str = serde_json::to_string(&auth_message)
                .map_err(|e| format!("Failed to serialize auth message: {}", e))?;

            state.connection.send_message(auth_str).await?;
            
            state.set_connection_status(ConnectionStatus::Connected).await;
            Ok("Connected with authentication".to_string())
        }
        Err(e) => {
            state.set_connection_status(ConnectionStatus::Error(e.clone())).await;
            Err(e)
        }
    }
}

#[tauri::command]
pub async fn poll_for_token(
    max_attempts: u32,
    interval_ms: u64,
) -> Result<String, String> {
    debug!("Poll for token command received");

    use std::sync::Arc;
    use tokio::sync::Mutex;
    use crate::api::auth_bridge;

    // Create shared token storage
    let token_store = Arc::new(Mutex::new(None));
    let token_store_clone = token_store.clone();

    // Start auth bridge server in background
    tokio::spawn(async move {
        if let Err(e) = auth_bridge::start_auth_bridge_server(token_store_clone).await {
            log::error!("Auth bridge server error: {}", e);
        }
    });

    // Give server time to start
    tokio::time::sleep(tokio::time::Duration::from_millis(500)).await;

    // Poll for token
    for attempt in 0..max_attempts {
        debug!("Polling attempt {} of {}", attempt + 1, max_attempts);

        let token_guard = token_store.lock().await;
        if let Some(token) = token_guard.as_ref() {
            let token_value = token.clone();
            drop(token_guard); // Release lock before returning
            debug!("Token found!");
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
    state.set_connection_status(ConnectionStatus::Disconnected).await;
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
