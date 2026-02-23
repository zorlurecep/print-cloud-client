//! Message Handler API
//!
//! Handles incoming messages from various sources (WebSocket, HTTP, etc.)
//! Routes messages to appropriate handlers based on message type.

use crate::state::AppState;
use tauri::{AppHandle, Emitter, Manager};
use tracing::{debug, error, info, warn};

use super::file_ops::{Base64DataUrl, ContentProvider};

/// Handle incoming message from any connection type
pub async fn handle_message(app: &AppHandle, message: serde_json::Value) -> Result<(), String> {
    let msg_type = message
        .get("type")
        .and_then(|v| v.as_str())
        .unwrap_or("<none>");

    // Application-level messages are noteworthy; protocol bookkeeping stays at debug
    match msg_type {
        "print_job" | "request_printers" | "auth_result" => {
            info!("[WS ←] Received | type=\"{}\"", msg_type);
        }
        _ => {
            debug!("[WS ←] Received | type=\"{}\"", msg_type);
        }
    }
    debug!("[WS ←] Full message payload: {}", message);

    match msg_type {
        "print_job" => handle_print_job(app, message).await,
        "request_printers" => handle_request_printers(app).await,
        "auth_result" => handle_auth_result(app, message).await,
        "welcome" => handle_welcome(app, message).await,
        "heartbeat_ack" => {
            debug!("[WS ←] Heartbeat acknowledged by server");
            Ok(())
        }
        unknown => {
            warn!("[WS ←] Unhandled message type: \"{}\"", unknown);
            Ok(())
        }
    }
}

/// Handle the server's initial welcome message.
/// If a pending auth token is stored in state (from connect_with_token), send auth now.
async fn handle_welcome(app: &AppHandle, message: serde_json::Value) -> Result<(), String> {
    let server_msg = message
        .get("message")
        .and_then(|v| v.as_str())
        .unwrap_or("");
    info!("[WS ←] Server welcome: \"{}\"", server_msg);

    let state = app.state::<AppState>();
    if let Some(token) = state.get_auth_token().await {
        let device_name = crate::connection::commands::get_device_name();
        let machine_id = crate::connection::commands::get_machine_id();
        let auth_message = serde_json::json!({
            "type": "auth",
            "payload": {
                "token": token,
                "deviceName": device_name,
                "machineId": machine_id
            }
        });
        let auth_str = serde_json::to_string(&auth_message)
            .map_err(|e| format!("Failed to serialize auth message: {}", e))?;
        info!(
            "[WS →] Sending auth | type=\"auth\" | deviceName=\"{}\" | machineId=\"{}\"",
            device_name, machine_id
        );
        state.connection.send_message(auth_str).await?;
        state
            .set_connection_status(crate::state::ConnectionStatus::Authenticating)
            .await;
    }

    Ok(())
}

/// Handle auth_result — log success/failure clearly and emit a Tauri event to the frontend
async fn handle_auth_result(app: &AppHandle, message: serde_json::Value) -> Result<(), String> {
    let payload = message.get("payload");
    let success = payload
        .and_then(|p| p.get("success"))
        .and_then(|v| v.as_bool())
        .unwrap_or(false);
    let device_id = payload
        .and_then(|p| p.get("deviceId"))
        .and_then(|v| v.as_str())
        .unwrap_or("<none>");
    let msg = payload
        .and_then(|p| p.get("message"))
        .and_then(|v| v.as_str())
        .unwrap_or("");

    if success {
        info!(
            "[WS ←] Authentication successful | deviceId=\"{}\" | server message: \"{}\"",
            device_id, msg
        );
        let _ = app.emit(
            "auth-result",
            serde_json::json!({ "success": true, "deviceId": device_id }),
        );

        // Auth confirmed by server — now safe to send printer list
        let state = app.state::<AppState>();
        let backend = state.printer_backend.read().await;
        if let Ok(printers) = backend.list_printers() {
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
            let printer_names: Vec<&str> = printer_list
                .iter()
                .filter_map(|p| p["name"].as_str())
                .collect();
            let message = serde_json::json!({
                "type": "printer_list",
                "payload": { "printers": printer_list }
            });
            if let Err(e) = state.connection.send_message(message.to_string()).await {
                tracing::warn!("[WS →] Failed to send printer_list: {}", e);
            } else {
                info!(
                    "[WS →] Sent printer_list after auth | {} printers: {:?}",
                    printer_names.len(),
                    printer_names
                );
            }
        }
    } else {
        error!("[WS ←] Authentication FAILED | server message: \"{}\"", msg);
        let _ = app.emit(
            "auth-result",
            serde_json::json!({ "success": false, "message": msg }),
        );
    }
    Ok(())
}

/// Handle print_job message
async fn handle_print_job(app: &AppHandle, message: serde_json::Value) -> Result<(), String> {
    info!("[WS ←] Processing print_job message");

    // Extract printer location and content URL from payload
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

    debug!(
        "[WS ←] print_job details | printer=\"{}\" | contentUrl length={} chars",
        printer_location,
        content_url.len()
    );

    // Create content provider (for now only base64 data URLs)
    let content_provider = Base64DataUrl::from_pdf(content_url.to_string()).map_err(|e| {
        error!("Failed to create content provider: {}", e);
        e
    })?;

    // Process the print job
    process_print_job(app, printer_location, Box::new(content_provider)).await
}

/// Handle printer list request from cloud service
async fn handle_request_printers(app: &AppHandle) -> Result<(), String> {
    info!("[WS ←] request_printers received");

    // Get the printer backend from state (singleton instance)
    let state = app.state::<AppState>();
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

            let printer_names: Vec<&str> = printer_list
                .iter()
                .filter_map(|p| p["name"].as_str())
                .collect();
            info!(
                "[WS ←] request_printers | found {} printers: {:?}",
                printer_names.len(),
                printer_names
            );

            // Send printer list back through WebSocket
            let message = serde_json::json!({
                "type": "printer_list",
                "payload": {
                    "printers": printer_list
                }
            });

            state.connection.send_message(message.to_string()).await?;
            info!(
                "[WS →] Sent printer_list in response to request_printers | {} printers",
                printer_names.len()
            );
            Ok(())
        }
        Err(e) => {
            error!("Failed to get printers: {}", e);
            Err(format!("Failed to list printers: {}", e))
        }
    }
}

/// Process a print job: fetch content, save to file, and print
async fn process_print_job(
    app: &AppHandle,
    printer_id: &str,
    content_provider: Box<dyn ContentProvider>,
) -> Result<(), String> {
    use std::path::Path;

    info!("[PRINT] Processing print job | printer=\"{}\"", printer_id);

    // Fetch content from provider
    let pdf_bytes = content_provider.fetch_content().await.map_err(|e| {
        error!(
            "[PRINT] Failed to fetch content for printer \"{}\": {}",
            printer_id, e
        );
        e
    })?;

    info!(
        "[PRINT] Content fetched | printer=\"{}\" | {} bytes ({:.1} KB)",
        printer_id,
        pdf_bytes.len(),
        pdf_bytes.len() as f64 / 1024.0
    );

    // Create a temporary file for the PDF
    let temp_dir = std::env::temp_dir();
    let file_name = format!("print_job_{}.pdf", uuid::Uuid::new_v4());
    let file_path = temp_dir.join(&file_name);

    debug!("[PRINT] Writing PDF to temp file: {}", file_path.display());

    // Write the PDF content to the file
    std::fs::write(&file_path, &pdf_bytes).map_err(|e| {
        error!("[PRINT] Failed to write temp file: {}", e);
        format!("Failed to write PDF file: {}", e)
    })?;

    debug!("[PRINT] Temp file written: {}", file_path.display());

    // Get the printer backend
    let state = app.state::<AppState>();
    let mode = state.get_printer_backend_mode().await;
    let backend = match mode {
        crate::state::PrinterBackendMode::Mock => {
            Box::new(crate::hardware::printer::backends::mock::MockBackend::new())
                as Box<dyn crate::hardware::printer::PrinterOperations>
        }
        crate::state::PrinterBackendMode::Platform => crate::hardware::printer::create_backend(),
    };

    debug!("[PRINT] Submitting to spooler | printer=\"{}\"", printer_id);

    // Print the file
    match backend.print_file(printer_id, Path::new(&file_path)) {
        Ok(job_id) => {
            info!(
                "[PRINT] Job submitted | printer=\"{}\" | jobId=\"{}\"",
                printer_id, job_id
            );
            let _ = app.emit(
                "print-success",
                &serde_json::json!({
                    "printer": printer_id,
                    "jobId": job_id.to_string(),
                    "message": format!("Print job submitted to {}", printer_id)
                }),
            );

            // Clean up the temporary file
            if let Err(e) = std::fs::remove_file(&file_path) {
                debug!("Failed to remove temporary file: {}", e);
            }

            Ok(())
        }
        Err(e) => {
            error!(
                "[PRINT] Job failed | printer=\"{}\" | error: {}",
                printer_id, e
            );

            // Clean up the temporary file
            if let Err(cleanup_err) = std::fs::remove_file(&file_path) {
                debug!(
                    "Failed to remove temporary file after error: {}",
                    cleanup_err
                );
            }

            let error_msg = format!("Failed to print on {}: {}", printer_id, e);
            let _ = app.emit(
                "print-error",
                &serde_json::json!({
                    "printer": printer_id,
                    "error": error_msg.clone()
                }),
            );

            Err(error_msg)
        }
    }
}
