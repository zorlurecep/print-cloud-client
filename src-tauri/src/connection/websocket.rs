//! WebSocket Connection Implementation
//!
//! Implements the Connection trait using WebSocket protocol.
//! Uses tokio-tungstenite for async WebSocket communication.

use async_trait::async_trait;
use futures_util::{SinkExt, StreamExt};
use log::{debug, error, info, trace};
use std::sync::Arc;
use tauri::{AppHandle, Emitter, Manager};
use tokio::sync::Mutex;
use tokio_tungstenite::{connect_async, tungstenite::Message};

use super::traits::Connection;
use crate::state::AppState;

/// Helper function to handle print_job messages
fn handle_print_job(message_text: &str, app: &AppHandle) {
    // Parse the message as JSON
    match serde_json::from_str::<serde_json::Value>(message_text) {
        Ok(json) => {
            if let Some("print_job") = json.get("type").and_then(|v| v.as_str()) {
                debug!("Received print_job message");

                // Extract printer location and content URL from payload
                if let (Some(printer_location), Some(content_url)) = (
                    json.get("payload")
                        .and_then(|p| p.get("target"))
                        .and_then(|t| t.get("location"))
                        .and_then(|v| v.as_str()),
                    json.get("payload")
                        .and_then(|p| p.get("document"))
                        .and_then(|d| d.get("contentUrl"))
                        .and_then(|v| v.as_str()),
                ) {
                    debug!("Processing print job for printer: {}", printer_location);

                    // Extract base64 content from data URL (format: data:application/pdf;base64,<content>)
                    if let Some(base64_content) =
                        content_url.strip_prefix("data:application/pdf;base64,")
                    {
                        let app_handle = app.clone();
                        let printer_id = printer_location.to_string();
                        let base64_content = base64_content.to_string();

                        tauri::async_runtime::spawn(async move {
                            if let Err(e) =
                                process_print_job(&app_handle, &printer_id, &base64_content).await
                            {
                                error!("Failed to process print job: {}", e);
                                let _ = app_handle.emit(
                                    "print-error",
                                    &format!("Failed to process print job: {}", e),
                                );
                            }
                        });
                    } else {
                        error!("Content URL does not have expected data URL format");
                    }
                } else {
                    error!("print_job message missing required fields (target.location or document.contentUrl)");
                }
            }
        }
        Err(e) => {
            trace!(
                "Failed to parse message as JSON (not a JSON message): {}",
                e
            );
        }
    }
}

/// Process a print job: decode base64 content, save to file, and print
async fn process_print_job(
    app: &AppHandle,
    printer_id: &str,
    base64_content: &str,
) -> Result<(), String> {
    use base64::Engine;
    use std::path::Path;

    debug!("Decoding base64 PDF content");

    // Decode base64 content
    let engine = base64::engine::general_purpose::STANDARD;
    let pdf_bytes = engine
        .decode(base64_content)
        .map_err(|e| format!("Failed to decode base64 content: {}", e))?;

    debug!("Base64 decoded successfully, {} bytes", pdf_bytes.len());

    // Create a temporary file for the PDF
    let temp_dir = std::env::temp_dir();
    let file_name = format!("print_job_{}.pdf", uuid::Uuid::new_v4());
    let file_path = temp_dir.join(&file_name);

    debug!("Writing PDF to temporary file: {}", file_path.display());

    // Write the PDF content to the file
    std::fs::write(&file_path, &pdf_bytes)
        .map_err(|e| format!("Failed to write PDF file: {}", e))?;

    debug!("PDF file written successfully");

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

    debug!("Calling print_file with printer_id: {}", printer_id);

    // Print the file
    match backend.print_file(printer_id, Path::new(&file_path)) {
        Ok(job_id) => {
            info!("Print job submitted successfully with job ID: {}", job_id);
            let _ = app.emit(
                "print-success",
                &format!("Print job submitted with ID: {}", job_id),
            );

            // Clean up the temporary file
            if let Err(e) = std::fs::remove_file(&file_path) {
                debug!("Failed to remove temporary PDF file: {}", e);
            }

            Ok(())
        }
        Err(e) => {
            error!("Failed to print file: {}", e);

            // Clean up the temporary file
            if let Err(cleanup_err) = std::fs::remove_file(&file_path) {
                debug!(
                    "Failed to remove temporary PDF file after error: {}",
                    cleanup_err
                );
            }

            Err(e.to_string())
        }
    }
}

type WsSender = futures_util::stream::SplitSink<
    tokio_tungstenite::WebSocketStream<tokio_tungstenite::MaybeTlsStream<tokio::net::TcpStream>>,
    Message,
>;

pub struct WebSocketConnection {
    sender: Arc<Mutex<Option<WsSender>>>,
}

impl WebSocketConnection {
    pub fn new() -> Self {
        Self {
            sender: Arc::new(Mutex::new(None)),
        }
    }
}

impl Default for WebSocketConnection {
    fn default() -> Self {
        Self::new()
    }
}

#[async_trait]
impl Connection for WebSocketConnection {
    async fn connect(&self, url: &str, app: &AppHandle) -> Result<String, String> {
        info!("Attempting to connect to WebSocket: {}", url);
        trace!("Connection URL: {}", url);

        // Check if already connected
        {
            debug!("Checking existing connection state");
            let sender = self.sender.lock().await;
            if sender.is_some() {
                debug!("WebSocket already connected, skipping connection");
                return Ok("Already connected".to_string());
            }
        }

        debug!("Initiating WebSocket handshake");
        let ws_stream = match connect_async(url).await {
            Ok((stream, response)) => {
                info!("WebSocket connected successfully");
                debug!(
                    "WebSocket handshake response status: {:?}",
                    response.status()
                );
                trace!("WebSocket handshake headers: {:?}", response.headers());
                stream
            }
            Err(e) => {
                error!("Failed to connect to WebSocket: {}", e);
                debug!("Connection error details: {:?}", e);
                return Err(format!("Connection failed: {}", e));
            }
        };

        let (write, mut read) = ws_stream.split();

        // Store the sender
        {
            let mut sender = self.sender.lock().await;
            *sender = Some(write);
        }

        // Emit connected event
        let _ = app.emit("ws-status", "connected");

        // Spawn a task to handle incoming messages
        let app_handle = app.clone();
        let ws_sender = self.sender.clone();

        tauri::async_runtime::spawn(async move {
            while let Some(msg) = read.next().await {
                match msg {
                    Ok(Message::Text(text)) => {
                        debug!("Received message from server");
                        trace!("Message content: {}", text);

                        // Handle print_job messages
                        handle_print_job(&text, &app_handle);

                        // Emit message to frontend for logging/UI
                        let _ = app_handle.emit("ws-message", text);
                    }
                    Ok(Message::Close(_)) => {
                        info!("WebSocket closed by server");
                        let _ = app_handle.emit("ws-status", "disconnected");
                        break;
                    }
                    Err(e) => {
                        error!("WebSocket error: {}", e);
                        let _ = app_handle.emit("ws-status", "disconnected");
                        break;
                    }
                    _ => {}
                }
            }

            // Clear the sender when connection is closed
            let mut sender = ws_sender.lock().await;
            *sender = None;
        });

        // Spawn a heartbeat task
        let ws_sender_heartbeat = self.sender.clone();
        tauri::async_runtime::spawn(async move {
            let mut interval = tokio::time::interval(tokio::time::Duration::from_secs(30));
            loop {
                interval.tick().await;

                let mut sender_guard = ws_sender_heartbeat.lock().await;
                if let Some(ref mut sender) = *sender_guard {
                    let heartbeat_msg = r#"{"type":"heartbeat"}"#;
                    match sender.send(Message::Text(heartbeat_msg.to_string())).await {
                        Ok(_) => {
                            debug!("Heartbeat sent");
                        }
                        Err(e) => {
                            error!("Failed to send heartbeat: {}", e);
                            *sender_guard = None;
                            break;
                        }
                    }
                } else {
                    // Connection closed, exit heartbeat loop
                    break;
                }
            }
        });

        Ok("Connected".to_string())
    }

    async fn disconnect(&self, app: &AppHandle) -> Result<String, String> {
        info!("Disconnecting WebSocket");

        let mut sender_guard = self.sender.lock().await;

        if let Some(ref mut sender) = *sender_guard {
            let _ = sender.send(Message::Close(None)).await;
        }

        *sender_guard = None;
        let _ = app.emit("ws-status", "disconnected");

        Ok("Disconnected".to_string())
    }

    async fn send_message(&self, message: String) -> Result<String, String> {
        debug!("Preparing to send message");
        trace!("Message content: {}", message);

        let mut sender_guard = self.sender.lock().await;

        if let Some(ref mut sender) = *sender_guard {
            trace!("Sender acquired, sending message");
            match sender.send(Message::Text(message.clone())).await {
                Ok(_) => {
                    info!("Message sent successfully");
                    debug!("Message length: {} bytes", message.len());
                    Ok("Message sent".to_string())
                }
                Err(e) => {
                    error!("Failed to send message: {}", e);
                    debug!("Send error details: {:?}", e);
                    *sender_guard = None;
                    Err(format!("Failed to send: {}", e))
                }
            }
        } else {
            debug!("Cannot send message: not connected");
            Err("Not connected".to_string())
        }
    }

    async fn get_status(&self) -> String {
        let sender = self.sender.lock().await;
        if sender.is_some() {
            "connected".to_string()
        } else {
            "disconnected".to_string()
        }
    }
}
