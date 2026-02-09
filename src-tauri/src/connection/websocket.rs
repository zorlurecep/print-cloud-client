//! WebSocket Connection Implementation
//!
//! Implements the Connection trait using WebSocket protocol.
//! Uses tokio-tungstenite for async WebSocket communication.
//!
//! This module handles the transport layer only. Message handling is delegated to the API layer.

use async_trait::async_trait;
use futures_util::{SinkExt, StreamExt};
use tracing::{debug, error, info, trace};
use std::sync::Arc;
use tauri::{AppHandle, Emitter};
use tokio::sync::Mutex;
use tokio_tungstenite::{connect_async, tungstenite::Message};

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

                        // Parse message and delegate to API handler
                        if let Ok(message_json) = serde_json::from_str::<serde_json::Value>(&text)
                        {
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
