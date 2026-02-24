//! WebSocket Connection Implementation
//!
//! Implements the Connection trait using WebSocket protocol.
//! Uses tokio-tungstenite for async WebSocket communication.
//!
//! This module handles the transport layer only. Message handling is delegated to the API layer.

use async_trait::async_trait;
use futures_util::{SinkExt, StreamExt};
use std::sync::Arc;
use tauri::{AppHandle, Emitter};
use tokio::sync::Mutex;
use tokio_tungstenite::{connect_async, tungstenite::Message};
use tracing::{debug, error, info};

use super::traits::Connection;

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
        info!("[WS] Connecting to: {}", url);

        // Check if already connected
        {
            let sender = self.sender.lock().await;
            if sender.is_some() {
                debug!("[WS] Already connected, skipping");
                return Ok("Already connected".to_string());
            }
        }

        debug!("[WS] Initiating handshake");
        let ws_stream = match connect_async(url).await {
            Ok((stream, response)) => {
                info!("[WS] Handshake successful | HTTP {}", response.status());
                debug!("[WS] Response headers: {:?}", response.headers());
                stream
            }
            Err(e) => {
                error!("[WS] Failed to connect to {}: {}", url, e);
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
                        let msg_type = serde_json::from_str::<serde_json::Value>(&text)
                            .ok()
                            .and_then(|v| {
                                v.get("type")
                                    .and_then(|t| t.as_str())
                                    .map(|s| s.to_string())
                            })
                            .unwrap_or_else(|| "<unknown>".to_string());
                        info!(
                            "[WS ←] Incoming message | type=\"{}\" | {} bytes",
                            msg_type,
                            text.len()
                        );
                        debug!("[WS ←] Full payload: {}", text);

                        // Parse message and delegate to API handler
                        if let Ok(message_json) = serde_json::from_str::<serde_json::Value>(&text) {
                            let app_clone = app_handle.clone();
                            tauri::async_runtime::spawn(async move {
                                if let Err(e) =
                                    crate::api::messages::handle_message(&app_clone, message_json)
                                        .await
                                {
                                    error!("Failed to handle message: {}", e);
                                }
                            });
                        }

                        // Emit message to frontend for logging/UI
                        let _ = app_handle.emit("ws-message", text);
                    }
                    Ok(Message::Binary(bytes)) => {
                        let app_clone = app_handle.clone();
                        tauri::async_runtime::spawn(async move {
                            if let Err(e) = crate::api::messages::handle_binary_frame(&app_clone, bytes).await {
                                error!("Failed to handle binary frame: {}", e);
                            }
                        });
                    }
                    Ok(Message::Close(_)) => {
                        info!("[WS ←] Connection closed by server");
                        let _ = app_handle.emit("ws-status", "disconnected");
                        break;
                    }
                    Err(e) => {
                        error!("[WS ←] Read error: {}", e);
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

        // Spawn a heartbeat task — first tick after one full interval, then every interval
        let ws_sender_heartbeat = self.sender.clone();
        tauri::async_runtime::spawn(async move {
            let start = tokio::time::Instant::now() + tokio::time::Duration::from_secs(30);
            let mut interval =
                tokio::time::interval_at(start, tokio::time::Duration::from_secs(30));
            loop {
                interval.tick().await;
                let mut sender_guard = ws_sender_heartbeat.lock().await;
                if let Some(ref mut sender) = *sender_guard {
                    let heartbeat_msg = r#"{"type":"heartbeat"}"#;
                    info!("[WS →] Sending heartbeat");
                    match sender.send(Message::Text(heartbeat_msg.to_string())).await {
                        Ok(_) => {
                            debug!("[WS →] Heartbeat sent successfully");
                        }
                        Err(e) => {
                            error!("[WS →] Failed to send heartbeat: {}", e);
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
        info!("[WS] Disconnecting");

        let mut sender_guard = self.sender.lock().await;

        if let Some(ref mut sender) = *sender_guard {
            let _ = sender.send(Message::Close(None)).await;
        }

        *sender_guard = None;
        let _ = app.emit("ws-status", "disconnected");

        Ok("Disconnected".to_string())
    }

    async fn send_message(&self, message: String) -> Result<String, String> {
        let msg_type = serde_json::from_str::<serde_json::Value>(&message)
            .ok()
            .and_then(|v| {
                v.get("type")
                    .and_then(|t| t.as_str())
                    .map(|s| s.to_string())
            })
            .unwrap_or_else(|| "<unknown>".to_string());
        info!(
            "[WS →] Outgoing message | type=\"{}\" | {} bytes",
            msg_type,
            message.len()
        );

        // Debug-log the payload but redact the token in auth messages
        if msg_type == "auth" {
            if let Ok(mut v) = serde_json::from_str::<serde_json::Value>(&message) {
                if let Some(token) = v.get_mut("payload").and_then(|p| p.get_mut("token")) {
                    *token = serde_json::Value::String("[REDACTED]".to_string());
                }
                debug!("[WS →] Full payload: {}", v);
            }
        } else {
            debug!("[WS →] Full payload: {}", message);
        }

        let mut sender_guard = self.sender.lock().await;

        if let Some(ref mut sender) = *sender_guard {
            match sender.send(Message::Text(message.clone())).await {
                Ok(_) => {
                    debug!("[WS →] Message sent successfully");
                    Ok("Message sent".to_string())
                }
                Err(e) => {
                    error!("[WS →] Send failed | type=\"{}\" | error: {}", msg_type, e);
                    *sender_guard = None;
                    Err(format!("Failed to send: {}", e))
                }
            }
        } else {
            error!(
                "[WS →] Cannot send message (type=\"{}\"): not connected",
                msg_type
            );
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
