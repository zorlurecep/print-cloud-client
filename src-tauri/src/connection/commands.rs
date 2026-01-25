use tauri::AppHandle;

use crate::state::AppState;

#[tauri::command]
pub async fn connect(app: AppHandle, state: tauri::State<'_, AppState>) -> Result<String, String> {
    let url = "ws://localhost:3000/ws";
    state.connection.connect(url, &app).await
}

#[tauri::command]
pub async fn send_message(
    message: String,
    state: tauri::State<'_, AppState>,
) -> Result<String, String> {
    state.connection.send_message(message).await
}

#[tauri::command]
pub async fn disconnect(
    app: AppHandle,
    state: tauri::State<'_, AppState>,
) -> Result<String, String> {
    state.connection.disconnect(&app).await
}

#[tauri::command]
pub async fn get_status(state: tauri::State<'_, AppState>) -> Result<String, String> {
    Ok(state.connection.get_status().await)
}
