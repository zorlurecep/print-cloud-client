//! Connection Tauri Commands
//!
//! These commands are exposed to the frontend via Tauri's IPC.

use tauri::AppHandle;
use tauri::Manager;
use tracing::{debug, info, warn};

use crate::state::{AppState, ConnectionStatus};

/// Read or create the stable machine UUID from `<data_dir>/machine_id`.
///
/// On Windows the file is encrypted with DPAPI (tied to the current OS user).
/// On other platforms it is stored as plain text — the app data directory is
/// already protected by OS-level user account permissions.
///
/// Migration: if Windows finds a plain-text file from an older build it is
/// read, re-encrypted, and written back transparently.
pub fn read_or_create_machine_id(data_dir: &std::path::Path) -> String {
    let path = data_dir.join("machine_id");

    if let Some(id) = load_machine_id(&path) {
        return id;
    }

    let new_id = uuid::Uuid::new_v4().to_string();
    let _ = std::fs::create_dir_all(data_dir);
    if let Err(e) = save_machine_id(&path, &new_id) {
        warn!("Failed to persist machine_id: {}", e);
    }
    new_id
}

// ---------------------------------------------------------------------------
// Platform-specific machine_id persistence helpers
// ---------------------------------------------------------------------------

#[cfg(target_os = "windows")]
fn load_machine_id(path: &std::path::Path) -> Option<String> {
    let data = std::fs::read(path).ok()?;

    // Try DPAPI first (expected format for new/migrated files).
    if let Ok(plain) = dpapi_decrypt(&data) {
        if let Ok(id) = String::from_utf8(plain) {
            let id = id.trim().to_string();
            if !id.is_empty() {
                return Some(id);
            }
        }
    }

    // Fall back to plain text (migration path from pre-DPAPI installs).
    // Re-encrypt and overwrite so subsequent reads use DPAPI.
    if let Ok(text) = std::str::from_utf8(&data) {
        let id = text.trim().to_string();
        if !id.is_empty() {
            debug!("[MACHINE-ID] Migrating plain-text machine_id to DPAPI-encrypted format");
            let _ = save_machine_id(path, &id);
            return Some(id);
        }
    }

    None
}

#[cfg(target_os = "windows")]
fn save_machine_id(path: &std::path::Path, id: &str) -> Result<(), String> {
    let encrypted = dpapi_encrypt(id.as_bytes())?;
    std::fs::write(path, encrypted).map_err(|e| format!("write machine_id: {}", e))
}

#[cfg(not(target_os = "windows"))]
fn load_machine_id(path: &std::path::Path) -> Option<String> {
    std::fs::read_to_string(path)
        .ok()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
}

#[cfg(not(target_os = "windows"))]
fn save_machine_id(path: &std::path::Path, id: &str) -> Result<(), String> {
    std::fs::write(path, id).map_err(|e| format!("write machine_id: {}", e))
}

// ---------------------------------------------------------------------------
// DPAPI wrappers (Windows only)
// ---------------------------------------------------------------------------

#[cfg(target_os = "windows")]
fn dpapi_encrypt(data: &[u8]) -> Result<Vec<u8>, String> {
    use windows::Win32::Foundation::{LocalFree, HLOCAL};
    use windows::Win32::Security::Cryptography::{CryptProtectData, CRYPT_INTEGER_BLOB};

    let mut input = CRYPT_INTEGER_BLOB {
        cbData: data.len() as u32,
        pbData: data.as_ptr() as *mut u8,
    };
    let mut output = CRYPT_INTEGER_BLOB {
        cbData: 0,
        pbData: std::ptr::null_mut(),
    };

    unsafe {
        CryptProtectData(&mut input, None, None, None, None, 0, &mut output)
            .map_err(|e| format!("CryptProtectData: {}", e))?;
        let result = std::slice::from_raw_parts(output.pbData, output.cbData as usize).to_vec();
        LocalFree(Some(HLOCAL(output.pbData as _)));
        Ok(result)
    }
}

#[cfg(target_os = "windows")]
fn dpapi_decrypt(data: &[u8]) -> Result<Vec<u8>, String> {
    use windows::Win32::Foundation::{LocalFree, HLOCAL};
    use windows::Win32::Security::Cryptography::{CryptUnprotectData, CRYPT_INTEGER_BLOB};

    let mut input = CRYPT_INTEGER_BLOB {
        cbData: data.len() as u32,
        pbData: data.as_ptr() as *mut u8,
    };
    let mut output = CRYPT_INTEGER_BLOB {
        cbData: 0,
        pbData: std::ptr::null_mut(),
    };

    unsafe {
        CryptUnprotectData(&mut input, None, None, None, None, 0, &mut output)
            .map_err(|e| format!("CryptUnprotectData: {}", e))?;
        let result = std::slice::from_raw_parts(output.pbData, output.cbData as usize).to_vec();
        LocalFree(Some(HLOCAL(output.pbData as _)));
        Ok(result)
    }
}

/// Get a stable unique machine identifier, persisted as a UUID in the app data directory.
/// On first run the UUID is generated and written to `<app_data>/machine_id`; subsequent
/// runs read and return the same value.
pub(crate) fn get_machine_id(app: &AppHandle) -> String {
    match app.path().app_data_dir() {
        Ok(data_dir) => read_or_create_machine_id(&data_dir),
        Err(_) => {
            warn!("Could not resolve app data dir; using ephemeral machine ID");
            uuid::Uuid::new_v4().to_string()
        }
    }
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

    // Connect to WebSocket -- auth is sent from handle_welcome on receipt of "welcome"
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
        debug!(
            "[HTTP] Auth bridge poll #{} -- waiting {}ms",
            attempt, delay_ms
        );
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
    state.set_auth_token(None).await;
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

    // Parse the raw JSON from the frontend, sign it, and forward.
    let value: serde_json::Value =
        serde_json::from_str(&message).map_err(|e| format!("Invalid JSON: {}", e))?;

    let msg_type = value
        .get("type")
        .and_then(|v| v.as_str())
        .unwrap_or("unknown")
        .to_string();

    let payload = value
        .get("payload")
        .cloned()
        .unwrap_or_else(|| serde_json::Value::Object(serde_json::Map::new()));

    let signed = crate::crypto::signing::sign_message(
        &msg_type,
        payload,
        &state.device_key_pair.ed25519_signing_key,
    );

    state.connection.send_message(signed.to_json()).await
}

#[tauri::command]
pub async fn get_status(state: tauri::State<'_, AppState>) -> Result<String, String> {
    let status = state.get_connection_status().await;
    Ok(status.to_string())
}
