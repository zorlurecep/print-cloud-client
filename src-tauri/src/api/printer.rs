use crate::printer::PrinterInfo;
use crate::protocol::{OutgoingMessage, PrinterListPayload};
use crate::state::AppState;
use tauri::State;

#[tauri::command]
pub async fn list_printers(state: State<'_, AppState>) -> Result<Vec<PrinterInfo>, String> {
    state.printer_backend.list_printers().map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn get_default_printer(state: State<'_, AppState>) -> Result<Option<PrinterInfo>, String> {
    state
        .printer_backend
        .list_printers()
        .map(|printers| printers.into_iter().find(|p| p.is_default))
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn send_printers_to_cloud(state: State<'_, AppState>) -> Result<String, String> {
    let printers = state
        .printer_backend
        .list_printers()
        .map_err(|e| format!("Failed to list printers: {}", e))?;

    let count = printers.len();
    let msg = OutgoingMessage::PrinterList {
        payload: PrinterListPayload { printers },
    };
    state.connection.send_message(msg.to_json()).await?;
    Ok(format!("Sent {} printers to cloud", count))
}

// ---------------------------------------------------------------------------
// Diagnostics
// ---------------------------------------------------------------------------

use serde::{Deserialize, Serialize};

#[derive(Debug, Serialize, Deserialize)]
pub struct DiagnosticsResponse {
    pub file_path: String,
    pub collection_duration_ms: u64,
    pub printer_count: usize,
}

#[tauri::command]
pub async fn collect_printer_diagnostics(app: tauri::AppHandle) -> Result<DiagnosticsResponse, String> {
    use crate::printer::create_diagnostics_collector;
    use tauri::Manager;

    let diagnostics_dir = app
        .path()
        .app_data_dir()
        .map_err(|e| format!("Failed to get app data directory: {}", e))?
        .join("diagnostics");

    let collector = create_diagnostics_collector(diagnostics_dir);
    let snapshot = collector.collect()?;

    Ok(DiagnosticsResponse {
        file_path: collector.save(&snapshot)?.to_string_lossy().to_string(),
        collection_duration_ms: snapshot.metadata.collection_duration_ms,
        printer_count: snapshot.printers.len(),
    })
}

#[tauri::command]
pub async fn get_diagnostics_directory(app: tauri::AppHandle) -> Result<String, String> {
    use crate::printer::create_diagnostics_collector;
    use tauri::Manager;

    let diagnostics_dir = app
        .path()
        .app_data_dir()
        .map_err(|e| format!("Failed to get app data directory: {}", e))?
        .join("diagnostics");

    let collector = create_diagnostics_collector(diagnostics_dir);
    Ok(collector.diagnostics_output_dir().to_string_lossy().to_string())
}
