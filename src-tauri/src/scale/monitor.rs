use crate::scale::device::{ScaleConnection, ScaleError};
use crate::scale::types::{
    ScaleErrorPayload, ScaleReadingPayload, ScaleState, ScaleStatus, ScaleStatusPayload,
    WeightReading, WeightUnit,
};
use hidapi::HidApi;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread;
use std::time::Duration;
use tauri::{Emitter, Manager};
use tokio::sync::RwLock;
use tracing::{debug, info, trace, warn};

const RECONNECT_POLL_INTERVAL: Duration = Duration::from_millis(5000);

/// Start the scale monitor loop. This is a blocking function intended to be
/// called from within `tokio::task::spawn_blocking`.
///
/// Two-loop reconnect pattern (mirrors PoC stream.rs):
///   Outer loop — device acquisition / reconnect
///   Inner loop — continuous read until device error
pub fn start_monitor(
    app_handle: tauri::AppHandle,
    state: Arc<RwLock<ScaleState>>,
    stop: Arc<AtomicBool>,
) {
    info!("Scale monitor starting");

    // Outer loop: connection lifecycle
    loop {
        if stop.load(Ordering::Relaxed) {
            info!("Scale monitor: stop flag set, exiting");
            return;
        }

        // HidApi must be created fresh on each reconnect attempt.
        let api = match HidApi::new() {
            Ok(a) => a,
            Err(e) => {
                warn!("Scale monitor: HidApi::new() failed: {e} — retrying in 500 ms");
                thread::sleep(RECONNECT_POLL_INTERVAL);
                continue;
            }
        };

        let conn = match ScaleConnection::open_first(&api) {
            Ok(c) => c,
            Err(e) => {
                // Device not yet present — wait silently and retry.
                debug!("Scale monitor: device not found ({e}) — retrying in 500 ms");
                thread::sleep(RECONNECT_POLL_INTERVAL);
                continue;
            }
        };

        info!("Scale monitor: device opened successfully");

        // Device acquired — update state and notify frontend + cloud.
        {
            let mut s = state.blocking_write();
            s.connected = true;
            let payload = ScaleStatusPayload {
                connected: true,
                streaming: s.streaming,
                stream_id: s.stream_id.clone(),
            };
            debug!("Scale monitor: emitting scale_status connected=true streaming={}", payload.streaming);
            if let Err(e) = app_handle.emit("scale_status", payload) {
                warn!("Scale monitor: failed to emit scale_status: {e}");
            }
        }

        // Notify PCS that the scale is connected — only if WS session is up.
        // If not yet connected, auth_result handler will report current scale state.
        {
            let app = app_handle.clone();
            tauri::async_runtime::spawn(async move {
                let state = app.state::<crate::state::AppState>();
                if !matches!(state.get_connection_status().await, crate::state::ConnectionStatus::Connected) {
                    debug!("Scale monitor: WS not connected yet — skipping scale_status send (auth_result will cover it)");
                    return;
                }
                let msg = serde_json::json!({
                    "type": "scale_status",
                    "payload": { "connected": true }
                });
                if let Err(e) = state.connection.send_message(msg.to_string()).await {
                    warn!("Scale monitor: failed to send scale_status connected=true to PCS: {e}");
                } else {
                    info!("Scale monitor: sent scale_status connected=true to PCS");
                }
            });
        }

        // Inner loop: read until device error.
        loop {
            if stop.load(Ordering::Relaxed) {
                info!("Scale monitor: stop flag set inside read loop, exiting");
                return;
            }

            match conn.read_weight() {
                Err(ScaleError::Timeout) => {
                    // Normal: no data within the 2 s timeout window.
                    trace!("Scale monitor: read timeout (no data) — continuing");
                    continue;
                }

                Err(e) => {
                    // Any other error means the device is gone.
                    warn!("Scale monitor: read error — device disconnected: {e}");
                    let stream_id = {
                        let mut s = state.blocking_write();
                        let sid = s.stream_id.clone();
                        s.connected = false;
                        s.streaming = false;
                        s.stream_id = None;
                        s.ws_tx = None; // Drop sender — ends the WS forward task.
                        sid
                    };

                    if let Err(e) = app_handle.emit(
                        "scale_status",
                        ScaleStatusPayload {
                            connected: false,
                            streaming: false,
                            stream_id: None,
                        },
                    ) {
                        warn!("Scale monitor: failed to emit scale_status disconnect: {e}");
                    }

                    // Notify PCS that the scale disconnected — only if WS session is up.
                    {
                        let app = app_handle.clone();
                        tauri::async_runtime::spawn(async move {
                            let state = app.state::<crate::state::AppState>();
                            if !matches!(state.get_connection_status().await, crate::state::ConnectionStatus::Connected) {
                                debug!("Scale monitor: WS not connected — skipping scale_status disconnect send");
                                return;
                            }
                            let msg = serde_json::json!({
                                "type": "scale_status",
                                "payload": { "connected": false }
                            });
                            if let Err(e) = state.connection.send_message(msg.to_string()).await {
                                warn!("Scale monitor: failed to send scale_status connected=false to PCS: {e}");
                            } else {
                                info!("Scale monitor: sent scale_status connected=false to PCS");
                            }
                        });
                    }

                    if let Err(e) = app_handle.emit(
                        "scale_error",
                        ScaleErrorPayload {
                            code: "READ_ERROR".to_string(),
                            message: e.to_string(),
                            stream_id,
                        },
                    ) {
                        warn!("Scale monitor: failed to emit scale_error: {e}");
                    }
                    break;
                }

                Ok(reading) => {
                    // Filter unit-transition noise (matches PoC behaviour).
                    if matches!(reading.unit, WeightUnit::Unknown(_)) {
                        trace!("Scale monitor: skipping Unknown unit reading");
                        continue;
                    }

                    trace!(
                        "Scale monitor: reading — status={:?} value={} unit={:?}",
                        reading.status, reading.value, reading.unit,
                    );

                    let (streaming, stream_id, has_pending, ws_tx) = {
                        let s = state.blocking_read();
                        (s.streaming, s.stream_id.clone(), s.pending_read.is_some(), s.ws_tx.clone())
                    };

                    // Persist the latest reading.
                    {
                        let mut s = state.blocking_write();
                        s.last_reading = Some(reading.clone());

                        // Resolve a waiting scale_read command if one exists.
                        if let Some(tx) = s.pending_read.take() {
                            // Drop the write lock before sending to avoid any lock
                            // ordering issues with the command side.
                            drop(s);
                            debug!(
                                "Scale monitor: resolving pending scale_read status={:?} value={}",
                                reading.status, reading.value
                            );
                            let _ = tx.send(reading.clone());
                        }
                    }

                    // Emit to frontend and/or forward to WS if streaming is active.
                    if streaming {
                        debug!(
                            "Scale monitor: emitting scale_reading stream_id={:?} status={:?} value={}",
                            stream_id, reading.status, reading.value,
                        );
                        let payload = reading_to_payload(&reading, stream_id);
                        if let Err(e) = app_handle.emit("scale_reading", payload.clone()) {
                            warn!("Scale monitor: failed to emit scale_reading: {e}");
                        }
                        // Forward to WS channel if stream was initiated from the cloud.
                        if let Some(tx) = &ws_tx {
                            let _ = tx.send(payload);
                        }
                    }

                    let _ = (has_pending, streaming); // suppress unused warnings
                }
            }
        }

        info!("Scale monitor: device lost, reconnecting in 500 ms");
        thread::sleep(RECONNECT_POLL_INTERVAL);
    }
}

// ---------------------------------------------------------------------------
// Helpers
// ---------------------------------------------------------------------------

/// Convert a WeightReading to a ScaleReadingPayload, applying the same
/// display-value conversion as the PoC's main.rs.
pub fn reading_to_payload(reading: &WeightReading, stream_id: Option<String>) -> ScaleReadingPayload {
    let (weight, unit) = display_value(reading);

    let status = match &reading.status {
        ScaleStatus::Fault => "fault",
        ScaleStatus::Zero => "zero",
        ScaleStatus::InMotion => "in_motion",
        ScaleStatus::Stable => "stable",
        ScaleStatus::UnderZero => "under_zero",
        ScaleStatus::OverLimit => "over_limit",
        ScaleStatus::Unknown(_) => "unknown",
    }
    .to_string();

    ScaleReadingPayload {
        weight,
        unit,
        status,
        stream_id,
        timestamp: reading.timestamp.to_rfc3339(),
    }
}

/// Apply the PoC display-value conversion:
///   Grams  ≥ 1000 → kg
///   Ounces ≥ 16   → lb
///   Otherwise     → value as-is, unit string from WeightUnit
fn display_value(reading: &WeightReading) -> (f64, String) {
    match &reading.unit {
        WeightUnit::Grams if reading.value >= 1000.0 => (reading.value / 1000.0, "kg".to_string()),
        WeightUnit::Ounces if reading.value >= 16.0 => (reading.value / 16.0, "lb".to_string()),
        WeightUnit::Grams => (reading.value, "g".to_string()),
        WeightUnit::Ounces => (reading.value, "oz".to_string()),
        WeightUnit::Pounds => (reading.value, "lb".to_string()),
        WeightUnit::Unknown(_) => (reading.value, "?".to_string()),
    }
}
