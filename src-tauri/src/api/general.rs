use chrono::Local;
use tauri::Manager;
use tracing::info;

use crate::connection::commands::get_machine_id;
use crate::state::AppState;

#[tauri::command]
pub fn greet(name: &str) -> String {
    let timestamp = Local::now().format("%H:%M:%S").to_string();
    info!("Greet command invoked with name: {}", name);
    format!("Hello, {}! [Client -> Service at {}]", name, timestamp)
}

/// Returns the URL to open in the browser for the desktop login flow.
///
/// Opens the ATS frontend auth page (`/auth`) with the device's machineId as a query
/// parameter. The ATS frontend detects the machineId, shows the login form, and after
/// a successful login delivers the token directly to the local auth bridge
/// (`http://127.0.0.1:34521/auth`) -- no callback parameter needed.
#[tauri::command]
pub async fn get_auth_url(
    app: tauri::AppHandle,
    state: tauri::State<'_, AppState>,
) -> Result<String, String> {
    let auth_base = state.get_auth_url().await;
    let device_id = get_machine_id(&app);
    Ok(format!(
        "{}/auth?machineId={}",
        auth_base.trim_end_matches('/'),
        device_id,
    ))
}

/// Returns "release" in production builds, "dev" in debug builds.
/// Used by the frontend to decide which UI to render.
#[tauri::command]
pub fn get_app_mode() -> &'static str {
    if cfg!(debug_assertions) {
        "dev"
    } else {
        "release"
    }
}

/// Returns whether the app is currently authenticated and connected.
/// Called by the frontend on startup to catch auto-connect that completed before
/// the `auth-result` event listener was registered.
#[tauri::command]
pub async fn get_auth_status(state: tauri::State<'_, AppState>) -> Result<bool, String> {
    Ok(matches!(
        state.get_connection_status().await,
        crate::state::ConnectionStatus::Connected
    ))
}

/// Hides the main window. Called by the frontend after a successful login in release mode.
#[tauri::command]
pub fn hide_window(app: tauri::AppHandle) -> Result<(), String> {
    if let Some(window) = app.get_webview_window("main") {
        window.hide().map_err(|e| e.to_string())?;
        info!("[TRAY] Main window hidden after login");
    }
    Ok(())
}
