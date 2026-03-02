use crate::protocol::{OutgoingMessage, ScaleReadError, ScaleReading};
use crate::scale::monitor::reading_to_canonical;
use crate::state::AppState;
use std::sync::Arc;
use tauri::{AppHandle, Manager};
use tracing::{debug, info, warn};

pub async fn handle_scale_read_request(
    app: &AppHandle,
    message: serde_json::Value,
) -> Result<(), String> {
    let request_id = message
        .get("request_id")
        .and_then(|v| v.as_str())
        .map(str::to_owned);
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

    {
        let s = state.scale.read().await;
        if !s.connected {
            warn!("[WS] scale_read_request: DEVICE_NOT_CONNECTED");
            let msg = OutgoingMessage::ScaleError {
                payload: ScaleReadError {
                    code: "DEVICE_NOT_CONNECTED".to_string(),
                    message: "Scale device is not connected".to_string(),
                    stream_id: None,
                },
                request_id,
            };
            return state
                .connection
                .send_message(msg.to_json())
                .await
                .map(|_| ());
        }
        if s.pending_read.is_some() {
            warn!("[WS] scale_read_request: READ_ALREADY_PENDING");
            let msg = OutgoingMessage::ScaleError {
                payload: ScaleReadError {
                    code: "READ_ALREADY_PENDING".to_string(),
                    message: "A scale read is already in progress".to_string(),
                    stream_id: None,
                },
                request_id,
            };
            return state
                .connection
                .send_message(msg.to_json())
                .await
                .map(|_| ());
        }
    }

    let (tx, rx) = tokio::sync::oneshot::channel();
    state.scale.write().await.pending_read = Some(tx);

    match tokio::time::timeout(tokio::time::Duration::from_millis(timeout_ms), rx).await {
        Ok(Ok(reading)) => {
            let canonical = reading_to_canonical(&reading);
            info!(
                "[WS →] scale_reading | request_id={:?} weight={} {}",
                request_id, canonical.weight, canonical.unit
            );
            let msg = OutgoingMessage::ScaleReading {
                payload: canonical,
                request_id,
                stream_id: None,
            };
            state
                .connection
                .send_message(msg.to_json())
                .await
                .map(|_| ())
        }
        _ => {
            state.scale.write().await.pending_read = None;
            warn!(
                "[WS →] scale_error SCALE_TIMEOUT | request_id={:?}",
                request_id
            );
            let msg = OutgoingMessage::ScaleError {
                payload: ScaleReadError {
                    code: "SCALE_TIMEOUT".to_string(),
                    message: "Scale read timed out".to_string(),
                    stream_id: None,
                },
                request_id,
            };
            state
                .connection
                .send_message(msg.to_json())
                .await
                .map(|_| ())
        }
    }
}

pub async fn handle_scale_stream_start(
    app: &AppHandle,
    message: serde_json::Value,
) -> Result<(), String> {
    let payload = message.get("payload");
    let stream_id = payload
        .and_then(|p| p.get("stream_id"))
        .and_then(|v| v.as_str())
        .ok_or_else(|| "scale_stream_start: missing payload.stream_id".to_string())?
        .to_string();
    let interval_ms = payload
        .and_then(|p| p.get("interval_ms"))
        .and_then(|v| v.as_u64());

    info!(
        "[WS ←] scale_stream_start | stream_id={} interval_ms={:?}",
        stream_id, interval_ms
    );

    let state = app.state::<AppState>();

    if !state.scale.read().await.connected {
        warn!("[WS] scale_stream_start: scale not connected — ignoring");
        return Ok(());
    }

    let (ws_tx, mut ws_rx) = tokio::sync::mpsc::unbounded_channel::<ScaleReading>();

    {
        let mut s = state.scale.write().await;
        s.streaming = true;
        s.stream_id = Some(stream_id.clone());
        s.ws_tx = Some(ws_tx);
    }

    info!(
        "[WS] scale_stream_start: streaming enabled, stream_id={}",
        stream_id
    );

    let connection = state.connection.clone();
    let scale_state = Arc::clone(&state.scale);
    let sid = stream_id.clone();
    tauri::async_runtime::spawn(async move {
        while let Some(reading) = ws_rx.recv().await {
            info!(
                "[WS →] scale_reading stream | stream_id={} weight={} {}",
                sid, reading.weight, reading.unit
            );
            let msg = OutgoingMessage::ScaleReading {
                payload: reading,
                request_id: None,
                stream_id: Some(sid.clone()),
            };
            if let Err(e) = connection.send_message(msg.to_json()).await {
                warn!(
                    "[WS →] scale_reading forward failed (stream_id={}): {}",
                    sid, e
                );
                break;
            }
        }
        // Clean up streaming state so the next scale_stream_start works cleanly.
        {
            let mut s = scale_state.write().await;
            if s.stream_id.as_deref() == Some(sid.as_str()) {
                s.streaming = false;
                s.stream_id = None;
                s.ws_tx = None;
            }
        }
        debug!("[WS] scale_stream forward task ended for stream_id={}", sid);
    });

    Ok(())
}

pub async fn handle_scale_stream_stop(
    app: &AppHandle,
    message: serde_json::Value,
) -> Result<(), String> {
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
        s.ws_tx = None;
        info!("[WS] scale_stream_stop: streaming disabled");
    } else {
        warn!(
            "[WS] scale_stream_stop: stream_id mismatch (got=\"{}\" have={:?}) — ignoring",
            stream_id, s.stream_id
        );
    }

    Ok(())
}
