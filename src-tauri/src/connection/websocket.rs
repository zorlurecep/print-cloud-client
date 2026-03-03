//! WebSocket Connection Implementation
//!
//! Implements the Connection trait using WebSocket protocol.
//! Uses tokio-tungstenite for async WebSocket communication.
//!
//! This module handles the transport layer only. Message handling is delegated to the API layer.

use async_trait::async_trait;
use futures_util::{SinkExt, StreamExt};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use tauri::{AppHandle, Emitter, Manager};
use tokio::sync::Mutex;
use tokio_tungstenite::{connect_async, tungstenite::Message};
use tracing::{debug, error, info, trace, warn};

use super::traits::Connection;

type WsSender = futures_util::stream::SplitSink<
    tokio_tungstenite::WebSocketStream<tokio_tungstenite::MaybeTlsStream<tokio::net::TcpStream>>,
    Message,
>;

pub struct WebSocketConnection {
    sender: Arc<Mutex<Option<WsSender>>>,
    heartbeat_interval_secs: u64,
    /// Set to true before calling `disconnect()` so the reconnect loop knows
    /// the drop was intentional and should not trigger a reconnect.
    intentional_disconnect: Arc<AtomicBool>,
    /// Incremented on each connect() so stale heartbeat tasks from old connections exit.
    heartbeat_generation: Arc<std::sync::atomic::AtomicU64>,
}

impl WebSocketConnection {
    pub fn new(heartbeat_interval_secs: u64) -> Self {
        Self {
            sender: Arc::new(Mutex::new(None)),
            heartbeat_interval_secs,
            intentional_disconnect: Arc::new(AtomicBool::new(false)),
            heartbeat_generation: Arc::new(std::sync::atomic::AtomicU64::new(0)),
        }
    }
}

#[async_trait]
impl Connection for WebSocketConnection {
    async fn connect(&self, url: &str, app: &AppHandle) -> Result<String, String> {
        info!("[WS] Connecting to: {}", url);

        // Clear intentional-disconnect flag for this new session.
        self.intentional_disconnect.store(false, Ordering::Relaxed);

        // Bump generation so any lingering heartbeat task from a previous connection exits.
        let my_gen = self.heartbeat_generation.fetch_add(1, Ordering::Relaxed) + 1;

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
                trace!("[WS] Response headers: {:?}", response.headers());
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
        let intentional_disconnect = self.intentional_disconnect.clone();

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
                        trace!("[WS ←] Full payload: {}", text);

                        // Process inline (not spawned) to preserve message ordering.
                        // file_transfer_start must complete before binary frames are read,
                        // and binary frames must complete before file_transfer_end runs.
                        if let Ok(message_json) = serde_json::from_str::<serde_json::Value>(&text) {
                            if let Err(e) = crate::api::messages::handle_message(&app_handle, message_json).await {
                                error!("Failed to handle message: {}", e);
                            }
                        }

                        // Emit message to frontend for logging/UI
                        let _ = app_handle.emit("ws-message", text);
                    }
                    Ok(Message::Binary(bytes)) => {
                        // Process inline to guarantee ordering with surrounding text frames.
                        if let Err(e) = crate::api::messages::handle_binary_frame(&app_handle, bytes).await {
                            error!("Failed to handle binary frame: {}", e);
                        }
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
            {
                let mut sender = ws_sender.lock().await;
                *sender = None;
            }

            // If the drop was not intentional, trigger the reconnect loop.
            if !intentional_disconnect.load(Ordering::Relaxed) {
                info!("[WS] Connection lost — spawning reconnect loop");
                spawn_reconnect_loop(app_handle, intentional_disconnect);
            }
        });

        // Spawn a heartbeat task — first tick after one full interval, then every interval
        let ws_sender_heartbeat = self.sender.clone();
        let heartbeat_secs = self.heartbeat_interval_secs;
        let gen_flag = self.heartbeat_generation.clone();
        tauri::async_runtime::spawn(async move {
            let start = tokio::time::Instant::now() + tokio::time::Duration::from_secs(heartbeat_secs);
            let mut interval =
                tokio::time::interval_at(start, tokio::time::Duration::from_secs(heartbeat_secs));
            loop {
                interval.tick().await;
                // Exit if a newer connection has been established.
                if gen_flag.load(Ordering::Relaxed) != my_gen {
                    debug!("[WS] Heartbeat task superseded by newer connection, exiting");
                    break;
                }
                let mut sender_guard = ws_sender_heartbeat.lock().await;
                if let Some(ref mut sender) = *sender_guard {
                    let heartbeat_msg = crate::protocol::OutgoingMessage::Heartbeat.to_json();
                    info!("[WS →] Sending heartbeat");
                    match sender.send(Message::Text(heartbeat_msg)).await {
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

        // Signal that this drop is intentional so the reconnect loop does not fire.
        self.intentional_disconnect.store(true, Ordering::Relaxed);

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
                trace!("[WS →] Full payload: {}", v);
            }
        } else {
            trace!("[WS →] Full payload: {}", message);
        }

        let mut sender_guard = self.sender.lock().await;

        if let Some(ref mut sender) = *sender_guard {
            match sender.send(Message::Text(message.clone())).await {
                Ok(_) => {
                    trace!("[WS →] Message sent successfully");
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

// ---------------------------------------------------------------------------
// Reconnect loop
// ---------------------------------------------------------------------------

/// Spawns a background task that attempts to reconnect with exponential backoff.
///
/// Reads `max_reconnect_attempts` and `reconnect_delay_secs` from the stored config.
/// If a token is available it re-authenticates automatically after reconnecting.
/// Stops early if `intentional_disconnect` is set (e.g. explicit user disconnect).
fn spawn_reconnect_loop(app: AppHandle, intentional_disconnect: Arc<AtomicBool>) {
    tauri::async_runtime::spawn(async move {
        use crate::state::{AppState, ConnectionStatus};

        let state = app.state::<AppState>();
        let (max_attempts, base_delay_secs) = {
            let cfg = state.config.read().await;
            (cfg.max_reconnect_attempts, cfg.reconnect_delay_secs)
        };

        let mut attempt = 0u32;

        loop {
            if intentional_disconnect.load(Ordering::Relaxed) {
                info!("[WS] Reconnect loop: intentional disconnect detected, stopping");
                return;
            }

            if max_reconnect_attempts_exceeded(max_attempts, attempt) {
                error!(
                    "[WS] Reconnect loop: gave up after {} attempts",
                    attempt
                );
                state
                    .set_connection_status(ConnectionStatus::Error(
                        "Max reconnection attempts reached".to_string(),
                    ))
                    .await;
                let _ = app.emit("ws-status", "failed");
                return;
            }

            attempt += 1;

            // Exponential backoff: delay = base * 2^(attempt-1), capped at 60 s
            let delay_secs = (base_delay_secs * (1u64 << (attempt - 1).min(6))).min(60);
            warn!(
                "[WS] Reconnect attempt {}/{} in {}s",
                attempt,
                if max_attempts == 0 { "∞".to_string() } else { max_attempts.to_string() },
                delay_secs,
            );

            state
                .set_connection_status(ConnectionStatus::Reconnecting { attempt })
                .await;
            let _ = app.emit("ws-status", format!("reconnecting:{}", attempt));

            tokio::time::sleep(tokio::time::Duration::from_secs(delay_secs)).await;

            if intentional_disconnect.load(Ordering::Relaxed) {
                return;
            }

            let url = state.get_ws_url().await;
            match state.connection.connect(&url, &app).await {
                Ok(_) => {
                    info!("[WS] Reconnect attempt {} succeeded", attempt);
                    // Re-authenticate if a token is stored
                    if let Some(token) = state.get_auth_token().await {
                        state
                            .set_connection_status(ConnectionStatus::Authenticating)
                            .await;
                        // Auth is sent from handle_welcome when the server sends "welcome"
                        // — we just need the token to be present in state, which it already is.
                        // Re-store to ensure it is set (it persists across reconnects).
                        state.set_auth_token(Some(token)).await;
                    } else {
                        state
                            .set_connection_status(ConnectionStatus::Connected)
                            .await;
                    }
                    return;
                }
                Err(e) => {
                    warn!("[WS] Reconnect attempt {} failed: {}", attempt, e);
                    // Loop continues — will wait and retry
                }
            }
        }
    });
}

/// Returns true when the attempt limit has been reached.
/// `max_attempts == 0` means unlimited.
fn max_reconnect_attempts_exceeded(max_attempts: u32, attempt: u32) -> bool {
    max_attempts > 0 && attempt >= max_attempts
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unlimited_attempts_never_exceeded() {
        assert!(!max_reconnect_attempts_exceeded(0, 0));
        assert!(!max_reconnect_attempts_exceeded(0, 100));
        assert!(!max_reconnect_attempts_exceeded(0, u32::MAX));
    }

    #[test]
    fn limited_attempts_not_exceeded_before_limit() {
        assert!(!max_reconnect_attempts_exceeded(5, 0));
        assert!(!max_reconnect_attempts_exceeded(5, 4));
    }

    #[test]
    fn limited_attempts_exceeded_at_and_after_limit() {
        assert!(max_reconnect_attempts_exceeded(5, 5));
        assert!(max_reconnect_attempts_exceeded(5, 6));
    }

    #[test]
    fn limit_of_one_exceeded_after_first_attempt() {
        assert!(!max_reconnect_attempts_exceeded(1, 0));
        assert!(max_reconnect_attempts_exceeded(1, 1));
    }
}
