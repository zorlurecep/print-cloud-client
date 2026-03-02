use chrono::Local;
use tracing::info;

use crate::connection::commands::get_machine_id;
use crate::state::AppState;

#[tauri::command]
pub fn greet(name: &str) -> String {
    let timestamp = Local::now().format("%H:%M:%S").to_string();
    info!("Greet command invoked with name: {}", name);
    format!("Hello, {}! [Client -> Service at {}]", name, timestamp)
}

/// Returns the configured auth service URL so the frontend can open the correct login page.
/// The device ID is appended as a query parameter so the ATS can associate the login with this device.
#[tauri::command]
pub async fn get_auth_url(app: tauri::AppHandle, state: tauri::State<'_, AppState>) -> Result<String, String> {
    let base_url = state.get_auth_url().await;
    let device_id = get_machine_id(&app);
    let separator = if base_url.contains('?') { '&' } else { '?' };
    Ok(format!("{}{}machineId={}", base_url, separator, device_id))
}
