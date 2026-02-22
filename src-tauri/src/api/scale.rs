use crate::scale::monitor::reading_to_payload;
use crate::scale::types::{ScaleReadingPayload, ScaleStatusPayload};
use crate::state::AppState;
use tauri::State;
use tokio::time::{timeout, Duration};
use uuid::Uuid;

const DEFAULT_READ_TIMEOUT_MS: u64 = 5_000;

/// One-shot stable reading. Blocks (async) until the monitor delivers a reading
/// or the timeout expires.
#[tauri::command]
pub async fn scale_read(
    timeout_ms: Option<u64>,
    state: State<'_, AppState>,
) -> Result<ScaleReadingPayload, String> {
    {
        let s = state.scale.read().await;
        if !s.connected {
            return Err("DEVICE_NOT_CONNECTED".to_string());
        }
        if s.pending_read.is_some() {
            return Err("READ_ALREADY_PENDING".to_string());
        }
    }

    let (tx, rx) = tokio::sync::oneshot::channel();

    {
        let mut s = state.scale.write().await;
        s.pending_read = Some(tx);
    }

    let wait = Duration::from_millis(timeout_ms.unwrap_or(DEFAULT_READ_TIMEOUT_MS));

    match timeout(wait, rx).await {
        Ok(Ok(reading)) => Ok(reading_to_payload(&reading, None)),
        Ok(Err(_)) => {
            // Sender dropped (monitor stopped) — clear pending slot.
            state.scale.write().await.pending_read = None;
            Err("SCALE_TIMEOUT".to_string())
        }
        Err(_elapsed) => {
            // Timed out — clear pending slot so monitor doesn't send to a gone receiver.
            state.scale.write().await.pending_read = None;
            Err("SCALE_TIMEOUT".to_string())
        }
    }
}

/// Begin streaming weight readings. Idempotent — returns the existing stream_id
/// if streaming is already active.
#[tauri::command]
pub async fn scale_stream_start(
    interval_ms: Option<u64>, // reserved for future use
    state: State<'_, AppState>,
) -> Result<String, String> {
    let _ = interval_ms; // not used yet

    let s = state.scale.read().await;
    if !s.connected {
        return Err("DEVICE_NOT_CONNECTED".to_string());
    }
    if s.streaming {
        return Ok(s.stream_id.clone().unwrap_or_default());
    }
    drop(s);

    let stream_id = Uuid::new_v4().to_string();

    {
        let mut s = state.scale.write().await;
        s.streaming = true;
        s.stream_id = Some(stream_id.clone());
    }

    Ok(stream_id)
}

/// Stop an active stream. Returns STREAM_ID_MISMATCH if the provided id does
/// not match the current stream.
#[tauri::command]
pub async fn scale_stream_stop(
    stream_id: String,
    state: State<'_, AppState>,
) -> Result<String, String> {
    let s = state.scale.read().await;
    if s.stream_id.as_deref() != Some(stream_id.as_str()) {
        return Err("STREAM_ID_MISMATCH".to_string());
    }
    drop(s);

    let mut s = state.scale.write().await;
    s.streaming = false;
    s.stream_id = None;

    Ok("stopped".to_string())
}

/// Return a snapshot of current scale connection/streaming state.
#[tauri::command]
pub async fn get_scale_status(state: State<'_, AppState>) -> Result<ScaleStatusPayload, String> {
    let s = state.scale.read().await;
    Ok(ScaleStatusPayload {
        connected: s.connected,
        streaming: s.streaming,
        stream_id: s.stream_id.clone(),
    })
}
