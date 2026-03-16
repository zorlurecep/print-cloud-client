use crate::printer::PrinterInfo;
use crate::protocol::{OutgoingMessage, PrinterListPayload};
use crate::state::AppState;
use tauri::State;

#[tauri::command]
pub async fn list_printers(state: State<'_, AppState>) -> Result<Vec<PrinterInfo>, String> {
    state
        .printer_backend
        .list_printers()
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn get_default_printer(
    state: State<'_, AppState>,
) -> Result<Option<PrinterInfo>, String> {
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
    state.send_signed_message(msg).await?;
    Ok(format!("Sent {} printers to cloud", count))
}

// ---------------------------------------------------------------------------
// Test print
// ---------------------------------------------------------------------------

/// Generate a minimal valid PDF for use as a test page.
/// Computes xref byte offsets dynamically so the file is always well-formed.
fn generate_test_pdf() -> Vec<u8> {
    let content = b"BT /F1 18 Tf 72 720 Td (Print Cloud Client - Test Page) Tj ET\n";

    let mut pdf: Vec<u8> = Vec::new();
    let mut offsets: Vec<usize> = Vec::new();

    pdf.extend_from_slice(b"%PDF-1.4\n");

    offsets.push(pdf.len());
    pdf.extend_from_slice(b"1 0 obj\n<</Type/Catalog/Pages 2 0 R>>\nendobj\n");

    offsets.push(pdf.len());
    pdf.extend_from_slice(b"2 0 obj\n<</Type/Pages/Kids[3 0 R]/Count 1>>\nendobj\n");

    offsets.push(pdf.len());
    pdf.extend_from_slice(
        b"3 0 obj\n<</Type/Page/Parent 2 0 R/MediaBox[0 0 612 792]\
/Contents 4 0 R/Resources<</Font<</F1 5 0 R>>>>>>\nendobj\n",
    );

    offsets.push(pdf.len());
    pdf.extend_from_slice(format!("4 0 obj\n<</Length {}>>\nstream\n", content.len()).as_bytes());
    pdf.extend_from_slice(content);
    pdf.extend_from_slice(b"endstream\nendobj\n");

    offsets.push(pdf.len());
    pdf.extend_from_slice(b"5 0 obj\n<</Type/Font/Subtype/Type1/BaseFont/Helvetica>>\nendobj\n");

    let xref_offset = pdf.len();
    pdf.extend_from_slice(b"xref\n0 6\n");
    pdf.extend_from_slice(b"0000000000 65535 f \n");
    for offset in &offsets {
        pdf.extend_from_slice(format!("{:010} 00000 n \n", offset).as_bytes());
    }

    pdf.extend_from_slice(b"trailer\n<</Size 6/Root 1 0 R>>\nstartxref\n");
    pdf.extend_from_slice(format!("{}\n", xref_offset).as_bytes());
    pdf.extend_from_slice(b"%%EOF\n");

    pdf
}

/// Detect MIME type from magic bytes so callers that don't know the format
/// up-front still pass a correct value to the printer backend.
fn detect_mime_type(bytes: &[u8]) -> &'static str {
    if bytes.starts_with(b"%PDF") || bytes.starts_with(b"%!") {
        "application/pdf"
    } else if bytes.starts_with(&[0x89, b'P', b'N', b'G', b'\r', b'\n', 0x1A, b'\n']) {
        "image/png"
    } else if bytes.starts_with(&[0xFF, 0xD8, 0xFF]) {
        "image/jpeg"
    } else {
        "application/octet-stream"
    }
}

fn spool_bytes(
    printer_name: &str,
    bytes: &[u8],
    mime_type: &str,
    state: &State<'_, AppState>,
) -> Result<String, String> {
    use crate::api::file_ops::mime_to_ext;
    use std::path::Path;

    let ext = mime_to_ext(mime_type);
    let temp_path = std::env::temp_dir().join(format!("pcc_print_{}{}", uuid::Uuid::new_v4(), ext));
    std::fs::write(&temp_path, bytes).map_err(|e| format!("Failed to write temp file: {}", e))?;

    let result = state
        .printer_backend
        .print_file(printer_name, Path::new(&temp_path), mime_type)
        .map_err(|e| e.to_string());

    let _ = std::fs::remove_file(&temp_path);
    result.map(|job_id| job_id.to_string())
}

#[tauri::command]
pub async fn test_print(
    printer_name: String,
    state: State<'_, AppState>,
) -> Result<String, String> {
    spool_bytes(
        &printer_name,
        &generate_test_pdf(),
        "application/pdf",
        &state,
    )
}

#[tauri::command]
pub async fn print_custom_file(
    printer_name: String,
    file_bytes: Vec<u8>,
    mime_type: Option<String>,
    state: State<'_, AppState>,
) -> Result<String, String> {
    if file_bytes.is_empty() {
        return Err("No file data provided".to_string());
    }
    let mime = mime_type
        .as_deref()
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| detect_mime_type(&file_bytes));
    spool_bytes(&printer_name, &file_bytes, mime, &state)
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
pub async fn collect_printer_diagnostics(
    app: tauri::AppHandle,
) -> Result<DiagnosticsResponse, String> {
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
    Ok(collector
        .diagnostics_output_dir()
        .to_string_lossy()
        .to_string())
}
