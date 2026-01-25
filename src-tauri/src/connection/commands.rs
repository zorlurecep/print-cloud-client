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
