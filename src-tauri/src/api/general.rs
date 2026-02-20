use chrono::Local;
use tracing::info;

use crate::state::AppState;

#[tauri::command]
pub fn greet(name: &str) -> String {
    let timestamp = Local::now().format("%H:%M:%S").to_string();
    info!("Greet command invoked with name: {}", name);
    format!("Hello, {}! [Client -> Service at {}]", name, timestamp)
}

/// Returns the configured auth service URL so the frontend can open the correct login page.
#[tauri::command]
pub async fn get_auth_url(state: tauri::State<'_, AppState>) -> Result<String, String> {
    Ok(state.get_auth_url().await)
}
