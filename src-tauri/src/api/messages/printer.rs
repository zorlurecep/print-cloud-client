use crate::printer::{PrinterError, PrinterInfo};
use crate::protocol::{OutgoingMessage, PrinterListPayload};
use crate::state::AppState;
use tauri::{AppHandle, Emitter, Manager};
use tracing::{debug, error, info, trace};

use super::transfer::ContentProvider;
use crate::api::file_ops::{mime_to_ext, Base64DataUrl};

/// Build and send the current printer list to the cloud.
pub async fn send_printer_list(app: &AppHandle) -> Result<(), String> {
    let state = app.state::<AppState>();
    let printers: Vec<PrinterInfo> = state
        .printer_backend
        .list_printers()
        .map_err(|e| format!("Failed to list printers: {}", e))?;

    let count = printers.len();
    let names: Vec<String> = printers.iter().map(|p| p.name.clone()).collect();
    let msg = OutgoingMessage::PrinterList {
        payload: PrinterListPayload { printers },
    };
    state.send_signed_message(msg).await?;
    info!("[WS ->] Sent printer_list | {} printers: {:?}", count, names);
    Ok(())
}

pub async fn handle_request_printers(app: &AppHandle) -> Result<(), String> {
    info!("[WS <-] request_printers received");
    send_printer_list(app).await
}

pub async fn handle_force_get_printers(app: &AppHandle) -> Result<(), String> {
    info!("[WS <-] force_get_printers received -- performing forced printer refresh");
    send_printer_list(app).await
}

pub async fn handle_print_job(
    app: &AppHandle,
    message: serde_json::Value,
) -> Result<(), String> {
    let printer_location = message
        .get("payload")
        .and_then(|p| p.get("target"))
        .and_then(|t| t.get("location"))
        .and_then(|v| v.as_str())
        .ok_or_else(|| "Missing required field: payload.target.location".to_string())?;

    let content_url = message
        .get("payload")
        .and_then(|p| p.get("document"))
        .and_then(|d| d.get("contentUrl"))
        .and_then(|v| v.as_str())
        .ok_or_else(|| "Missing required field: payload.document.contentUrl".to_string())?;

    trace!(
        "[WS <-] print_job | printer=\"{}\" | contentUrl length={} chars",
        printer_location,
        content_url.len()
    );

    let content_provider = Base64DataUrl::from_pdf(content_url.to_string()).map_err(|e| {
        error!("Failed to create content provider: {}", e);
        e
    })?;

    process_print_job(app, printer_location, Box::new(content_provider)).await
}

/// Verify that the leading bytes of `data` are consistent with `mime_type`.
///
/// Returns `Err(FormatMismatch)` only when we can definitively say the content
/// does NOT match (wrong magic bytes for a known format).  Unknown or binary
/// types pass through unchecked so we never block legitimate jobs on ambiguous
/// content.
fn validate_file_format(data: &[u8], mime_type: &str) -> Result<(), PrinterError> {
    let ok = match mime_type {
        "application/pdf" => {
            data.starts_with(b"%PDF") || data.starts_with(b"%!")
        }
        "application/postscript" => {
            data.starts_with(b"%!") || data.starts_with(b"%PDF")
        }
        "image/png" => {
            data.starts_with(&[0x89, b'P', b'N', b'G', b'\r', b'\n', 0x1A, b'\n'])
        }
        "image/jpeg" => {
            data.starts_with(&[0xFF, 0xD8, 0xFF])
        }
        "application/zpl" | "text/plain" => {
            // ZPL streams start with ^XA (case-insensitive) but may also be
            // prefixed with whitespace or BOM.  We don't hard-fail on ZPL
            // because raw label data has many valid entry points.
            true
        }
        _ => true, // application/octet-stream and anything else: pass through.
    };

    if ok {
        Ok(())
    } else {
        let msg = format!(
            "File content does not match declared MIME type '{}'. \
             Verify the file was not corrupted in transit.",
            mime_type
        );
        Err(PrinterError::FormatMismatch(msg))
    }
}

pub async fn process_print_job(
    app: &AppHandle,
    printer_id: &str,
    content_provider: Box<dyn ContentProvider>,
) -> Result<(), String> {
    use std::path::Path;

    info!("[PRINT] Processing print job | printer=\"{}\"", printer_id);

    let mime_type = content_provider.content_type().to_string();
    let file_bytes = content_provider.fetch_content().await.map_err(|e| {
        error!(
            "[PRINT] Failed to fetch content for printer \"{}\": {}",
            printer_id, e
        );
        e
    })?;

    info!(
        "[PRINT] Content fetched | printer=\"{}\" | {} bytes ({:.1} KB) | mime={}",
        printer_id,
        file_bytes.len(),
        file_bytes.len() as f64 / 1024.0,
        mime_type,
    );

    // Phase 3: verify magic bytes before touching the printer.
    if let Err(e) = validate_file_format(&file_bytes, &mime_type) {
        error!("[PRINT] Pre-flight failed | printer=\"{}\" | {}", printer_id, e);
        let error_msg = e.to_string();
        let _ = app.emit(
            "print-error",
            &serde_json::json!({ "printer": printer_id, "error": error_msg }),
        );
        return Err(error_msg);
    }

    let ext = mime_to_ext(&mime_type);
    let file_path = std::env::temp_dir().join(format!("print_job_{}{}", uuid::Uuid::new_v4(), ext));

    debug!("[PRINT] Writing to temp file: {}", file_path.display());

    std::fs::write(&file_path, &file_bytes).map_err(|e| {
        error!("[PRINT] Failed to write temp file: {}", e);
        format!("Failed to write file: {}", e)
    })?;

    let state = app.state::<AppState>();

    debug!("[PRINT] Submitting to spooler | printer=\"{}\"", printer_id);

    match state
        .printer_backend
        .print_file(printer_id, Path::new(&file_path), &mime_type)
    {
        Ok(job_id) => {
            info!(
                "[PRINT] Job submitted | printer=\"{}\" | jobId=\"{}\"",
                printer_id, job_id
            );
            let _ = app.emit(
                "print-success",
                &serde_json::json!({
                    "printer": printer_id,
                    "jobId":   job_id.to_string(),
                }),
            );
            let _ = std::fs::remove_file(&file_path);
            Ok(())
        }
        Err(PrinterError::DriverIncompatible(ref msg)) => {
            // Surface driver incompatibility as a distinct, actionable error.
            error!("[PRINT] Driver incompatible | printer=\"{}\"", printer_id);
            let _ = std::fs::remove_file(&file_path);
            let _ = app.emit(
                "print-error",
                &serde_json::json!({ "printer": printer_id, "error": msg }),
            );
            Err(msg.clone())
        }
        Err(e) => {
            error!(
                "[PRINT] Job failed | printer=\"{}\" | error: {}",
                printer_id, e
            );
            let _ = std::fs::remove_file(&file_path);
            let error_msg = format!("Failed to print on {}: {}", printer_id, e);
            let _ = app.emit(
                "print-error",
                &serde_json::json!({ "printer": printer_id, "error": error_msg.clone() }),
            );
            Err(error_msg)
        }
    }
}
