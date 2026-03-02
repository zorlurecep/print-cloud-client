//! Connection Tauri Commands
//!
//! These commands are exposed to the frontend via Tauri's IPC.

use tauri::AppHandle;
use tauri::Manager;
use tracing::{debug, info, warn};

use crate::state::{AppState, ConnectionStatus};

/// Get a stable unique machine identifier, persisted as a UUID in the app data directory.
/// On first run the UUID is generated and written to `<app_data>/machine_id`; subsequent
/// runs read and return the same value.
pub(crate) fn get_machine_id(app: &AppHandle) -> String {
    let id_file = app
        .path()
        .app_data_dir()
        .map(|d| d.join("machine_id"));

    if let Ok(ref path) = id_file {
        // Return existing ID if already persisted
        if let Ok(existing) = std::fs::read_to_string(path) {
            let id = existing.trim().to_string();
            if !id.is_empty() {
                return id;
            }
        }

        // Generate a new UUID and persist it
        let new_id = uuid::Uuid::new_v4().to_string();
        if let Some(parent) = path.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        if let Err(e) = std::fs::write(path, &new_id) {
            warn!("Failed to persist machine_id: {}", e);
        }
        return new_id;
    }

    // Last-resort fallback: ephemeral UUID (should not normally happen)
    warn!("Could not resolve app data dir; using ephemeral machine ID");
    uuid::Uuid::new_v4().to_string()
}

/// Get the human-readable device name to report to the cloud service.
/// Uses the system hostname (works correctly for GUI/Tauri processes on all platforms).
pub(crate) fn get_device_name() -> String {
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

    // Store token so it can be sent once the server's welcome message arrives
    state.set_auth_token(Some(token)).await;
    state
        .set_connection_status(ConnectionStatus::Authenticating)
        .await;

    // Connect to WebSocket — auth is sent from handle_welcome on receipt of "welcome"
    match state.connection.connect(&url, &app).await {
        Ok(_) => Ok("Connected with authentication".to_string()),
        Err(e) => {
            state.set_auth_token(None).await;
            state
                .set_connection_status(ConnectionStatus::Error(e.clone()))
                .await;
            Err(e)
        }
    }
}

#[tauri::command]
pub async fn poll_for_token(
    app: AppHandle,
    state: tauri::State<'_, AppState>,
) -> Result<String, String> {
    debug!("Poll for token command received");

    use crate::api::auth_bridge;

    // Clear any stale token from a previous login flow before starting to poll.
    *state.auth_bridge_token.lock().await = None;

    // Start the auth bridge server only once: if it is already listening on
    // port 34521 this spawn will error and log, but the existing server is
    // still functional and shares the same token store via AppState.
    let token_store_for_server = state.auth_bridge_token.clone();
    let _app = app.clone();
    tokio::spawn(async move {
        if let Err(e) = auth_bridge::start_auth_bridge_server(token_store_for_server).await {
            // "Address already in use" is expected on re-login; log at debug.
            tracing::debug!("Auth bridge server: {}", e);
        }
    });

    // Give the server a moment to bind on first launch.
    tokio::time::sleep(tokio::time::Duration::from_millis(300)).await;

    // Poll indefinitely with exponential backoff until the browser delivers a token.
    // Starts at 500 ms, doubles each attempt, caps at 5 s.
    let mut attempt = 0u32;
    loop {
        let token_guard = state.auth_bridge_token.lock().await;
        if let Some(token) = token_guard.as_ref() {
            let token_value = token.clone();
            drop(token_guard);
            info!(
                "[HTTP] Auth bridge: token received after {} poll(s) (length={})",
                attempt + 1,
                token_value.len()
            );
            return Ok(token_value);
        }
        drop(token_guard);

        attempt += 1;
        let delay_ms = (500u64 * (1u64 << attempt.min(4))).min(5_000);
        debug!("[HTTP] Auth bridge poll #{} — waiting {}ms", attempt, delay_ms);
        tokio::time::sleep(tokio::time::Duration::from_millis(delay_ms)).await;
    }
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
