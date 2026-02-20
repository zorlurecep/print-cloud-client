// src/api/printer.rs

use crate::hardware::printer::{create_diagnostics_collector, PrinterInfo};
use crate::state::{AppState, PrinterBackendMode};
use serde::{Deserialize, Serialize};
use tauri::State;

#[derive(Debug, Serialize, Deserialize)]
pub struct PrinterResponse {
    pub name: String,
    pub is_default: bool,
    pub state: String,
    pub uuid: Option<String>,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct BackendToggleResponse {
    pub current_mode: String,
    pub message: String,
}

impl From<PrinterInfo> for PrinterResponse {
    fn from(info: PrinterInfo) -> Self {
        Self {
            name: info.name,
            is_default: info.is_default,
            state: format!("{:?}", info.state),
            uuid: info.uuid,
        }
    }
}

#[tauri::command]
pub async fn list_printers(state: State<'_, AppState>) -> Result<Vec<PrinterResponse>, String> {
    // Use the singleton backend from state
    let backend = state.printer_backend.read().await;

    match backend.list_printers() {
        Ok(printers) => Ok(printers.into_iter().map(Into::into).collect()),
        Err(e) => Err(e.to_string()),
    }
}

#[tauri::command]
pub async fn get_default_printer(state: State<'_, AppState>) -> Result<Option<PrinterResponse>, String> {
    // Use the singleton backend from state
    let backend = state.printer_backend.read().await;

    match backend.list_printers() {
        Ok(printers) => {
            let default = printers.into_iter().find(|p| p.is_default);
            Ok(default.map(Into::into))
        }
        Err(e) => Err(e.to_string()),
    }
}

#[tauri::command]
pub async fn test_print() -> Result<String, String> {
    // TODO: Implement test print with hardcoded PDF
    Err("Not implemented yet".into())
}

#[tauri::command]
pub async fn toggle_printer_backend(state: State<'_, AppState>) -> Result<BackendToggleResponse, String> {
    let new_mode = state.toggle_printer_backend().await;
    let mode_name = match new_mode {
        PrinterBackendMode::Mock => "Mock",
        PrinterBackendMode::Platform => "Platform",
    };

    Ok(BackendToggleResponse {
        current_mode: mode_name.to_string(),
        message: format!("Switched to {} backend", mode_name),
    })
}

#[tauri::command]
pub async fn get_printer_backend_mode(state: State<'_, AppState>) -> Result<String, String> {
    let mode = state.get_printer_backend_mode().await;
    let mode_name = match mode {
        PrinterBackendMode::Mock => "Mock",
        PrinterBackendMode::Platform => {
            #[cfg(target_os = "macos")]
            {
                "macOS"
            }
            #[cfg(target_os = "windows")]
            {
                "Windows"
            }
            #[cfg(not(any(target_os = "macos", target_os = "windows")))]
            {
                "Platform"
            }
        }
    };
    Ok(mode_name.to_string())
}

#[tauri::command]
pub async fn send_printers_to_cloud(state: State<'_, AppState>) -> Result<String, String> {
    // Use the singleton backend from state
    let backend = state.printer_backend.read().await;

    // List printers from the backend
    match backend.list_printers() {
        Ok(printers) => {
            // Convert to the format expected by cloud service
            let printer_list: Vec<serde_json::Value> = printers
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
                .collect();

            // Send printer list through WebSocket
            let message = serde_json::json!({
                "type": "printer_list",
                "payload": {
                    "printers": printer_list
                }
            });

            state.connection.send_message(message.to_string()).await?;
            Ok(format!("Sent {} printers to cloud service", printer_list.len()))
        }
        Err(e) => Err(format!("Failed to list printers: {}", e)),
    }
}

#[derive(Debug, Serialize, Deserialize)]
pub struct DiagnosticsResponse {
    pub file_path: String,
    pub collection_duration_ms: u64,
    pub printer_count: usize,
}

#[tauri::command]
pub async fn collect_printer_diagnostics(app: tauri::AppHandle) -> Result<DiagnosticsResponse, String> {
    use tauri::Manager;

    // Get the application data directory
    let app_data_dir = app
        .path()
        .app_data_dir()
        .map_err(|e| format!("Failed to get app data directory: {}", e))?;

    let diagnostics_dir = app_data_dir.join("diagnostics");

    // Create diagnostics collector using factory function
    let collector = create_diagnostics_collector(diagnostics_dir);

    // Collect diagnostics
    let snapshot = collector.collect()?;

    let printer_count = snapshot.printers.len();
    let duration = snapshot.metadata.collection_duration_ms;

    // Save to file
    let file_path = collector.save(&snapshot)?;

    Ok(DiagnosticsResponse {
        file_path: file_path.to_string_lossy().to_string(),
        collection_duration_ms: duration,
        printer_count,
    })
}

#[tauri::command]
pub async fn get_diagnostics_directory(app: tauri::AppHandle) -> Result<String, String> {
    use tauri::Manager;

    // Get the application data directory
    let app_data_dir = app
        .path()
        .app_data_dir()
        .map_err(|e| format!("Failed to get app data directory: {}", e))?;

    let diagnostics_dir = app_data_dir.join("diagnostics");

    // Create collector to get the output directory from the trait
    let collector = create_diagnostics_collector(diagnostics_dir);

    Ok(collector.diagnostics_output_dir().to_string_lossy().to_string())
}
