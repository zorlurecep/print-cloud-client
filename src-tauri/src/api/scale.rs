use crate::scale::monitor::reading_to_payload;
use crate::scale::types::{ScaleReadingPayload, ScaleStatusPayload};
use crate::state::AppState;
use tauri::State;
use tokio::time::{timeout, Duration};
use tracing::{debug, info, warn};
use uuid::Uuid;

const DEFAULT_READ_TIMEOUT_MS: u64 = 5_000;

/// One-shot stable reading. Blocks (async) until the monitor delivers a reading
/// or the timeout expires.
#[tauri::command]
pub async fn scale_read(
    timeout_ms: Option<u64>,
    state: State<'_, AppState>,
) -> Result<ScaleReadingPayload, String> {
    let wait_ms = timeout_ms.unwrap_or(DEFAULT_READ_TIMEOUT_MS);
    info!("scale_read: called, timeout={}ms", wait_ms);

    {
        let s = state.scale.read().await;
        debug!("scale_read: connected={} pending={}", s.connected, s.pending_read.is_some());
        if !s.connected {
            warn!("scale_read: rejected — DEVICE_NOT_CONNECTED");
            return Err("DEVICE_NOT_CONNECTED".to_string());
        }
        if s.pending_read.is_some() {
            warn!("scale_read: rejected — READ_ALREADY_PENDING");
            return Err("READ_ALREADY_PENDING".to_string());
        }
    }

    let (tx, rx) = tokio::sync::oneshot::channel();

    {
        let mut s = state.scale.write().await;
        s.pending_read = Some(tx);
        debug!("scale_read: pending_read slot filled, awaiting monitor delivery");
    }

    let wait = Duration::from_millis(wait_ms);

    match timeout(wait, rx).await {
        Ok(Ok(reading)) => {
            info!(
                "scale_read: received reading — status={:?} value={} unit={:?}",
                reading.status, reading.value, reading.unit
            );
            Ok(reading_to_payload(&reading, None))
        }
        Ok(Err(_)) => {
            // Sender dropped (monitor stopped) — clear pending slot.
            warn!("scale_read: oneshot sender dropped — SCALE_TIMEOUT");
            state.scale.write().await.pending_read = None;
            Err("SCALE_TIMEOUT".to_string())
        }
        Err(_elapsed) => {
            // Timed out — clear pending slot so monitor doesn't send to a gone receiver.
            warn!("scale_read: timed out after {}ms — SCALE_TIMEOUT", wait_ms);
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
    info!("scale_stream_start: called");

    let s = state.scale.read().await;
    debug!("scale_stream_start: connected={} streaming={}", s.connected, s.streaming);
    if !s.connected {
        warn!("scale_stream_start: rejected — DEVICE_NOT_CONNECTED");
        return Err("DEVICE_NOT_CONNECTED".to_string());
    }
    if s.streaming {
        let existing = s.stream_id.clone().unwrap_or_default();
        info!("scale_stream_start: already streaming, stream_id={}", existing);
        return Ok(existing);
    }
    drop(s);

    let stream_id = Uuid::new_v4().to_string();

    {
        let mut s = state.scale.write().await;
        s.streaming = true;
        s.stream_id = Some(stream_id.clone());
    }

    info!("scale_stream_start: streaming enabled, stream_id={}", stream_id);
    Ok(stream_id)
}

/// Stop an active stream. Returns STREAM_ID_MISMATCH if the provided id does
/// not match the current stream.
#[tauri::command]
pub async fn scale_stream_stop(
    stream_id: String,
    state: State<'_, AppState>,
) -> Result<String, String> {
    info!("scale_stream_stop: called, stream_id={}", stream_id);

    let s = state.scale.read().await;
    debug!("scale_stream_stop: current stream_id={:?}", s.stream_id);
    if s.stream_id.as_deref() != Some(stream_id.as_str()) {
        warn!("scale_stream_stop: STREAM_ID_MISMATCH (got={} have={:?})", stream_id, s.stream_id);
        return Err("STREAM_ID_MISMATCH".to_string());
    }
    drop(s);

    let mut s = state.scale.write().await;
    s.streaming = false;
    s.stream_id = None;

    info!("scale_stream_stop: streaming disabled");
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
