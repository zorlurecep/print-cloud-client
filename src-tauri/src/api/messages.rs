//! Message Handler API
//!
//! Handles incoming messages from various sources (WebSocket, HTTP, etc.)
//! Routes messages to appropriate handlers based on message type.

use crate::api::transfer::ActiveTransfer;
use crate::scale::monitor::reading_to_payload;
use crate::state::AppState;
use sha2::{Digest, Sha256};
use std::sync::Arc;
use tauri::{AppHandle, Emitter, Manager};
use tokio::io::AsyncWriteExt;
use tokio::sync::Notify;
use tracing::{debug, error, info, warn};

use super::file_ops::{Base64DataUrl, ContentProvider, StreamedFile};

/// Handle incoming message from any connection type
pub async fn handle_message(app: &AppHandle, message: serde_json::Value) -> Result<(), String> {
    let msg_type = message
        .get("type")
        .and_then(|v| v.as_str())
        .unwrap_or("<none>");

    // Application-level messages are noteworthy; protocol bookkeeping stays at debug
    match msg_type {
        "print_job" | "request_printers" | "auth_result"
        | "scale_read_request" | "scale_stream_start" | "scale_stream_stop"
        | "get_logs" => {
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
        "force_get_printers" => handle_force_get_printers(app).await,
        "auth_result" => handle_auth_result(app, message).await,
        "welcome" => handle_welcome(app, message).await,
        "scale_read_request" => handle_scale_read_request(app, message).await,
        "scale_stream_start" => handle_scale_stream_start(app, message).await,
        "scale_stream_stop" => handle_scale_stream_stop(app, message).await,
        "file_transfer_start" => handle_file_transfer_start(app, message).await,
        "file_transfer_end" => handle_file_transfer_end(app, message).await,
        "get_logs" => handle_get_logs(app, message).await,
        "heartbeat_ack" => {
            debug!("[WS ←] Heartbeat acknowledged by server");
            Ok(())
        }
        unknown => {
            warn!(
                "[WS ←] Unhandled message type: \"{}\" — no handler registered on PCC for this message; full payload: {}",
                unknown, message
            );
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
        let machine_id = crate::connection::commands::get_machine_id(app);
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

        // Auth confirmed by server — now safe to send scale status + printer list
        let state = app.state::<AppState>();

        // Inform PCS of current scale connection state.
        let scale_connected = state.scale.read().await.connected;
        let scale_msg = serde_json::json!({
            "type": "scale_status",
            "payload": { "connected": scale_connected }
        });
        if let Err(e) = state.connection.send_message(scale_msg.to_string()).await {
            warn!("[WS →] Failed to send scale_status after auth: {}", e);
        } else {
            info!("[WS →] Sent scale_status after auth | connected={}", scale_connected);
        }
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

/// Handle force_get_printers - same as request_printers but triggered by server force refresh
async fn handle_force_get_printers(app: &AppHandle) -> Result<(), String> {
    info!("[WS ←] force_get_printers received - performing forced printer refresh");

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
                "[WS ←] force_get_printers | found {} printers: {:?}",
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
                "[WS →] Sent printer_list in response to force_get_printers | {} printers",
                printer_names.len()
            );
            Ok(())
        }
        Err(e) => {
            error!("Failed to get printers for force refresh: {}", e);
            Err(format!("Failed to list printers: {}", e))
        }
    }
}

// ---------------------------------------------------------------------------
// Scale WS handlers
// ---------------------------------------------------------------------------

/// Handle `scale_read_request` from PCS.
///
/// Performs a one-shot read from the scale hardware and sends the result (or
/// an error) back over the WebSocket, echoing the `request_id` so PCS can
/// correlate the response to the waiting HTTP caller.
async fn handle_scale_read_request(app: &AppHandle, message: serde_json::Value) -> Result<(), String> {
    let request_id = message.get("request_id").and_then(|v| v.as_str()).map(str::to_owned);
    let timeout_ms = message
        .get("payload")
        .and_then(|p| p.get("timeout_ms"))
        .and_then(|v| v.as_u64())
        .unwrap_or(5_000);

    info!(
        "[WS ←] scale_read_request | request_id={:?} timeout={}ms",
        request_id, timeout_ms
    );

    let state = app.state::<AppState>();

    // Validate preconditions — respond with scale_error on failure.
    {
        let s = state.scale.read().await;
        if !s.connected {
            warn!("[WS] scale_read_request: DEVICE_NOT_CONNECTED");
            let msg = serde_json::json!({
                "type": "scale_error",
                "payload": { "code": "DEVICE_NOT_CONNECTED", "message": "Scale device is not connected", "stream_id": null },
                "request_id": request_id
            });
            return state.connection.send_message(msg.to_string()).await.map(|_| ());
        }
        if s.pending_read.is_some() {
            warn!("[WS] scale_read_request: READ_ALREADY_PENDING");
            let msg = serde_json::json!({
                "type": "scale_error",
                "payload": { "code": "READ_ALREADY_PENDING", "message": "A scale read is already in progress", "stream_id": null },
                "request_id": request_id
            });
            return state.connection.send_message(msg.to_string()).await.map(|_| ());
        }
    }

    // Register oneshot channel — monitor delivers the next stable reading here.
    let (tx, rx) = tokio::sync::oneshot::channel();
    state.scale.write().await.pending_read = Some(tx);

    match tokio::time::timeout(tokio::time::Duration::from_millis(timeout_ms), rx).await {
        Ok(Ok(reading)) => {
            let payload = reading_to_payload(&reading, None);
            info!(
                "[WS →] scale_reading | request_id={:?} weight={} {}",
                request_id, payload.weight, payload.unit
            );
            let msg = serde_json::json!({
                "type": "scale_reading",
                "payload": {
                    "weight": payload.weight,
                    "unit": payload.unit,
                    "status": payload.status,
                    "timestamp": payload.timestamp,
                    "stream_id": null
                },
                "request_id": request_id
            });
            state.connection.send_message(msg.to_string()).await.map(|_| ())
        }
        _ => {
            // Timeout or sender dropped — clear the slot so the monitor isn't blocked.
            state.scale.write().await.pending_read = None;
            warn!("[WS →] scale_error SCALE_TIMEOUT | request_id={:?}", request_id);
            let msg = serde_json::json!({
                "type": "scale_error",
                "payload": { "code": "SCALE_TIMEOUT", "message": "Scale read timed out", "stream_id": null },
                "request_id": request_id
            });
            state.connection.send_message(msg.to_string()).await.map(|_| ())
        }
    }
}

/// Handle `scale_stream_start` from PCS.
///
/// Enables the scale monitor's streaming flag using the `stream_id` assigned
/// by PCS, then spawns a task that forwards each reading to PCS over the
/// WebSocket until the stream is stopped or the device disconnects.
async fn handle_scale_stream_start(app: &AppHandle, message: serde_json::Value) -> Result<(), String> {
    let payload = message.get("payload");
    let stream_id = payload
        .and_then(|p| p.get("stream_id"))
        .and_then(|v| v.as_str())
        .ok_or_else(|| "scale_stream_start: missing payload.stream_id".to_string())?
        .to_string();
    let interval_ms = payload.and_then(|p| p.get("interval_ms")).and_then(|v| v.as_u64());

    info!(
        "[WS ←] scale_stream_start | stream_id={} interval_ms={:?}",
        stream_id, interval_ms
    );

    let state = app.state::<AppState>();

    if !state.scale.read().await.connected {
        warn!("[WS] scale_stream_start: scale not connected — ignoring");
        return Ok(());
    }

    let (ws_tx, mut ws_rx) = tokio::sync::mpsc::unbounded_channel::<crate::scale::types::ScaleReadingPayload>();

    {
        let mut s = state.scale.write().await;
        s.streaming = true;
        s.stream_id = Some(stream_id.clone());
        s.ws_tx = Some(ws_tx);
    }

    info!("[WS] scale_stream_start: streaming enabled, stream_id={}", stream_id);

    // Spawn a task that drains the channel and forwards readings to PCS.
    let connection = state.connection.clone();
    let sid = stream_id.clone();
    tauri::async_runtime::spawn(async move {
        while let Some(reading) = ws_rx.recv().await {
            let msg = serde_json::json!({
                "type": "scale_reading",
                "payload": {
                    "weight": reading.weight,
                    "unit": reading.unit,
                    "status": reading.status,
                    "timestamp": reading.timestamp,
                    "stream_id": sid
                }
            });
            if let Err(e) = connection.send_message(msg.to_string()).await {
                warn!("[WS →] scale_reading forward failed (stream_id={}): {}", sid, e);
                break;
            }
        }
        debug!("[WS] scale_stream forward task ended for stream_id={}", sid);
    });

    Ok(())
}

/// Handle `scale_stream_stop` from PCS.
///
/// Clears the streaming flag and drops the WS sender, which causes the
/// forward task spawned by `handle_scale_stream_start` to exit cleanly.
async fn handle_scale_stream_stop(app: &AppHandle, message: serde_json::Value) -> Result<(), String> {
    let stream_id = message
        .get("payload")
        .and_then(|p| p.get("stream_id"))
        .and_then(|v| v.as_str())
        .unwrap_or("<none>");

    info!("[WS ←] scale_stream_stop | stream_id={}", stream_id);

    let state = app.state::<AppState>();
    let mut s = state.scale.write().await;

    if s.stream_id.as_deref() == Some(stream_id) {
        s.streaming = false;
        s.stream_id = None;
        s.ws_tx = None; // Dropping the sender ends the forward task's recv loop.
        info!("[WS] scale_stream_stop: streaming disabled");
    } else {
        warn!(
            "[WS] scale_stream_stop: stream_id mismatch (got=\"{}\" have={:?}) — ignoring",
            stream_id, s.stream_id
        );
    }

    Ok(())
}

// ---------------------------------------------------------------------------
// Binary file transfer handlers
// ---------------------------------------------------------------------------

/// Handle incoming binary frame (a chunk of file data from PCS).
pub async fn handle_binary_frame(app: &AppHandle, bytes: Vec<u8>) -> Result<(), String> {
    let state = app.state::<AppState>();
    let mut guard = state.active_transfer.lock().await;

    if let Some(ref mut transfer) = *guard {
        let chunk_len = bytes.len() as u64;

        transfer.file.write_all(&bytes).await.map_err(|e| {
            error!(
                "[TRANSFER] Write failed | transferId={} bytesWritten={} chunk={} err={}",
                transfer.transfer_id, transfer.bytes_written, chunk_len, e
            );
            format!("Write error: {}", e)
        })?;

        transfer.hasher.update(&bytes);
        transfer.bytes_written += chunk_len;

        // Log progress every 4 MB
        const LOG_INTERVAL: u64 = 4 * 1024 * 1024;
        let written = transfer.bytes_written;
        let expected = transfer.expected_size;
        // Determine if we just crossed a 4 MB boundary
        if written / LOG_INTERVAL != (written - chunk_len) / LOG_INTERVAL {
            let pct = if expected > 0 {
                format!("{:.0}%", (written as f64 / expected as f64) * 100.0)
            } else {
                "?%".to_string()
            };
            debug!(
                "[TRANSFER] Progress | transferId={} written={} / {} ({})",
                transfer.transfer_id, written, expected, pct
            );
        }

        // Notify handle_file_transfer_end once all expected bytes have arrived
        if expected > 0 && written >= expected {
            transfer.all_bytes_written.notify_one();
        }
    } else {
        warn!("[TRANSFER] Received binary frame with no active transfer — dropping {} bytes", bytes.len());
    }

    Ok(())
}

/// Handle `file_transfer_start` from PCS.
async fn handle_file_transfer_start(app: &AppHandle, message: serde_json::Value) -> Result<(), String> {
    let payload = message.get("payload");

    let transfer_id = payload
        .and_then(|p| p.get("transferId")).and_then(|v| v.as_str())
        .ok_or("file_transfer_start: missing transferId")?.to_string();
    let job_id = payload
        .and_then(|p| p.get("jobId")).and_then(|v| v.as_str())
        .unwrap_or("").to_string();
    let printer_name = payload
        .and_then(|p| p.get("printerName")).and_then(|v| v.as_str())
        .ok_or("file_transfer_start: missing printerName")?.to_string();
    let copies = payload
        .and_then(|p| p.get("copies")).and_then(|v| v.as_u64())
        .unwrap_or(1) as u32;
    let mime_type = payload
        .and_then(|p| p.get("mimeType")).and_then(|v| v.as_str())
        .unwrap_or("application/pdf").to_string();
    let expected_sha256 = payload
        .and_then(|p| p.get("sha256")).and_then(|v| v.as_str())
        .unwrap_or("").to_string();
    let expected_size = payload
        .and_then(|p| p.get("fileSize")).and_then(|v| v.as_u64())
        .unwrap_or(0);

    let temp_path = std::env::temp_dir().join(format!("pcc_transfer_{}.pdf", transfer_id));

    let file = tokio::fs::File::create(&temp_path).await.map_err(|e| {
        error!("[TRANSFER] Failed to create temp file {:?}: {}", temp_path, e);
        format!("Failed to create temp file: {}", e)
    })?;

    info!(
        "[TRANSFER] Starting | transferId={} jobId={} printer=\"{}\" expectedSize={}",
        transfer_id, job_id, printer_name, expected_size
    );

    let state = app.state::<AppState>();
    let mut guard = state.active_transfer.lock().await;
    *guard = Some(ActiveTransfer {
        transfer_id,
        job_id,
        printer_name,
        copies,
        mime_type,
        expected_sha256,
        expected_size,
        temp_path,
        file,
        hasher: Sha256::new(),
        bytes_written: 0,
        all_bytes_written: Arc::new(Notify::new()),
    });

    Ok(())
}

/// Handle `file_transfer_end` from PCS — verify hash and send ACK.
async fn handle_file_transfer_end(app: &AppHandle, message: serde_json::Value) -> Result<(), String> {
    let transfer_id_msg = message
        .get("payload").and_then(|p| p.get("transferId")).and_then(|v| v.as_str())
        .ok_or("file_transfer_end: missing transferId")?.to_string();

    let state = app.state::<AppState>();

    // Messages are processed inline in the WS read loop, so by the time
    // file_transfer_end is handled, all binary frames have already been awaited.
    // The Notify path below is a safety net for any unexpected out-of-order delivery.
    let notify = {
        let guard = state.active_transfer.lock().await;
        match &*guard {
            None => {
                warn!("[TRANSFER] file_transfer_end with no active transfer");
                return Ok(());
            }
            Some(t) if t.expected_size > 0 && t.bytes_written < t.expected_size => {
                debug!(
                    "[TRANSFER] Unexpected: binary frames not yet complete | transferId={} written={} / {}",
                    t.transfer_id, t.bytes_written, t.expected_size
                );
                Some(Arc::clone(&t.all_bytes_written))
            }
            Some(_) => None, // all bytes already written, proceed immediately
        }
    };
    if let Some(notify) = notify {
        let wait_result = tokio::time::timeout(
            tokio::time::Duration::from_secs(60),
            notify.notified(),
        ).await;
        if wait_result.is_err() {
            state.active_transfer.lock().await.take();
            return Err(format!("[TRANSFER] Timed out waiting for binary frames | transferId={}", transfer_id_msg));
        }
    }

    let transfer = {
        let mut guard = state.active_transfer.lock().await;
        guard.take()
    };

    let transfer = match transfer {
        Some(t) => t,
        None => {
            warn!("[TRANSFER] file_transfer_end with no active transfer");
            return Ok(());
        }
    };

    if transfer.transfer_id != transfer_id_msg {
        warn!(
            "[TRANSFER] transferId mismatch: got={} have={}",
            transfer_id_msg, transfer.transfer_id
        );
    }

    // Flush and finalize
    let ActiveTransfer {
        transfer_id,
        printer_name,
        copies: _,
        expected_sha256,
        temp_path,
        mut file,
        hasher,
        bytes_written,
        ..
    } = transfer;

    file.flush().await.map_err(|e| format!("Flush failed: {}", e))?;
    drop(file);

    let actual_hash = format!("{:x}", hasher.finalize());

    info!(
        "[TRANSFER] End | transferId={} bytes={} expectedHash={} actualHash={}",
        transfer_id, bytes_written, expected_sha256, actual_hash
    );

    // Verify SHA-256 (skip check if no hash was provided by uploader)
    let status = if expected_sha256.is_empty() || actual_hash == expected_sha256 {
        "ok"
    } else {
        error!(
            "[TRANSFER] Hash mismatch | transferId={} expected={} got={}",
            transfer_id, expected_sha256, actual_hash
        );
        // Clean up temp file on mismatch
        let _ = tokio::fs::remove_file(&temp_path).await;
        "hash_mismatch"
    };

    // Send ACK to PCS
    let ack = serde_json::json!({
        "type": "file_transfer_ack",
        "payload": { "transferId": transfer_id, "status": status }
    });
    state.connection.send_message(ack.to_string()).await.map_err(|e| {
        error!("[TRANSFER] Failed to send ACK: {}", e);
        e
    })?;

    info!("[TRANSFER] ACK sent | transferId={} status={}", transfer_id, status);

    // On success, submit print job
    if status == "ok" {
        let content_provider = StreamedFile { path: temp_path.clone() };
        let print_result = process_print_job(app, &printer_name, Box::new(content_provider)).await;
        // Clean up temp file after printing (whether success or failure)
        let _ = tokio::fs::remove_file(&temp_path).await;
        if let Err(e) = print_result {
            error!("[TRANSFER] Print failed after successful transfer: {}", e);
        }
    }

    Ok(())
}

/// Handle `get_logs` from PCS — read the most recent log file and send it back.
async fn handle_get_logs(app: &AppHandle, message: serde_json::Value) -> Result<(), String> {
    let max_lines = message
        .get("payload")
        .and_then(|p| p.get("max_lines"))
        .and_then(|v| v.as_u64())
        .unwrap_or(500) as usize;

    info!("[WS ←] get_logs | max_lines={}", max_lines);

    let state = app.state::<AppState>();

    match super::logs::read_recent_logs(app, max_lines) {
        Ok((lines, filename)) => {
            let total_lines = lines.len();
            info!("[WS →] logs_response | file={} lines={}", filename, total_lines);
            let response = serde_json::json!({
                "type": "logs_response",
                "payload": {
                    "lines": lines,
                    "file": filename,
                    "total_lines": total_lines
                }
            });
            state.connection.send_message(response.to_string()).await.map(|_| ())
        }
        Err(e) => {
            warn!("[WS] get_logs failed: {}", e);
            let response = serde_json::json!({
                "type": "logs_response",
                "payload": {
                    "lines": [],
                    "file": null,
                    "total_lines": 0,
                    "error": e
                }
            });
            state.connection.send_message(response.to_string()).await.map(|_| ())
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
