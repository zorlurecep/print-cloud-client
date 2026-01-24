#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use chrono::Local;
use futures_util::{SinkExt, StreamExt};
use log::{error, info};
use std::sync::Arc;
use tauri::{AppHandle, Emitter};
use tokio::sync::Mutex;
use tokio_tungstenite::{connect_async, tungstenite::Message};

type WsSender = Arc<Mutex<Option<futures_util::stream::SplitSink<
    tokio_tungstenite::WebSocketStream<tokio_tungstenite::MaybeTlsStream<tokio::net::TcpStream>>,
    Message,
>>>>;

struct AppState {
    ws_sender: WsSender,
}

#[tauri::command]
fn greet(name: &str) -> String {
    let timestamp = Local::now().format("%H:%M:%S").to_string();
    info!("Greet command invoked with name: {}", name);
    format!("Hello, {}! [Client -> Service at {}]", name, timestamp)
}

#[tauri::command]
async fn connect_websocket(app: AppHandle, state: tauri::State<'_, AppState>) -> Result<String, String> {
    let url = "ws://localhost:3000/ws";
    info!("Attempting to connect to WebSocket: {}", url);

    // Check if already connected
    {
        let sender = state.ws_sender.lock().await;
        if sender.is_some() {
            info!("WebSocket already connected");
            return Ok("Already connected".to_string());
        }
    }

    let ws_stream = match connect_async(url).await {
        Ok((stream, _)) => {
            info!("WebSocket connected successfully");
            stream
        }
        Err(e) => {
            error!("Failed to connect to WebSocket: {}", e);
            return Err(format!("Connection failed: {}", e));
        }
    };

    let (write, mut read) = ws_stream.split();

    // Store the sender
    {
        let mut sender = state.ws_sender.lock().await;
        *sender = Some(write);
    }

    // Emit connected event
    let _ = app.emit("ws-status", "connected");

    // Spawn a task to handle incoming messages
    let app_handle = app.clone();
    let ws_sender = state.ws_sender.clone();

    tauri::async_runtime::spawn(async move {
        while let Some(msg) = read.next().await {
            match msg {
                Ok(Message::Text(text)) => {
                    info!("Received from server: {}", text);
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

    Ok("Connected".to_string())
}

#[tauri::command]
async fn send_message(message: String, state: tauri::State<'_, AppState>) -> Result<String, String> {
    info!("Sending message: {}", message);

    let mut sender_guard = state.ws_sender.lock().await;

    if let Some(ref mut sender) = *sender_guard {
        match sender.send(Message::Text(message.clone())).await {
            Ok(_) => {
                info!("Message sent successfully");
                Ok("Message sent".to_string())
            }
            Err(e) => {
                error!("Failed to send message: {}", e);
                *sender_guard = None;
                Err(format!("Failed to send: {}", e))
            }
        }
    } else {
        Err("Not connected to WebSocket".to_string())
    }
}

#[tauri::command]
async fn disconnect_websocket(app: AppHandle, state: tauri::State<'_, AppState>) -> Result<String, String> {
    info!("Disconnecting WebSocket");

    let mut sender_guard = state.ws_sender.lock().await;

    if let Some(ref mut sender) = *sender_guard {
        let _ = sender.send(Message::Close(None)).await;
    }

    *sender_guard = None;
    let _ = app.emit("ws-status", "disconnected");

    Ok("Disconnected".to_string())
}

#[tauri::command]
async fn get_ws_status(state: tauri::State<'_, AppState>) -> Result<String, String> {
    let sender = state.ws_sender.lock().await;
    if sender.is_some() {
        Ok("connected".to_string())
    } else {
        Ok("disconnected".to_string())
    }
}

fn main() {
    tauri::Builder::default()
        .plugin(tauri_plugin_log::Builder::default().build())
        .manage(AppState {
            ws_sender: Arc::new(Mutex::new(None)),
        })
        .invoke_handler(tauri::generate_handler![
            greet,
            connect_websocket,
            send_message,
            disconnect_websocket,
            get_ws_status
        ])
        .setup(|_app| {
            info!("Application is starting up...");
            Ok(())
        })
        .run(tauri::generate_context!())
        .unwrap_or_else(|e| {
            error!("Error while running Tauri application: {}", e);
            std::process::exit(1);
        });
}
