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
use tauri::Emitter;
use tokio::sync::RwLock;

const RECONNECT_POLL_INTERVAL: Duration = Duration::from_millis(500);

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
    // Outer loop: connection lifecycle
    loop {
        if stop.load(Ordering::Relaxed) {
            return;
        }

        // HidApi must be created fresh on each reconnect attempt.
        let api = match HidApi::new() {
            Ok(a) => a,
            Err(_) => {
                thread::sleep(RECONNECT_POLL_INTERVAL);
                continue;
            }
        };

        let conn = match ScaleConnection::open_first(&api) {
            Ok(c) => c,
            Err(_) => {
                // Device not yet present — wait silently and retry.
                thread::sleep(RECONNECT_POLL_INTERVAL);
                continue;
            }
        };

        // Device acquired — update state and notify frontend.
        {
            let mut s = state.blocking_write();
            s.connected = true;
            let payload = ScaleStatusPayload {
                connected: true,
                streaming: s.streaming,
                stream_id: s.stream_id.clone(),
            };
            let _ = app_handle.emit("scale_status", payload);
        }

        // Inner loop: read until device error.
        loop {
            if stop.load(Ordering::Relaxed) {
                return;
            }

            match conn.read_weight() {
                Err(ScaleError::Timeout) => {
                    // Normal: no weight change within the 2 s timeout window.
                    continue;
                }

                Err(e) => {
                    // Any other error means the device is gone.
                    let stream_id = {
                        let mut s = state.blocking_write();
                        let sid = s.stream_id.clone();
                        s.connected = false;
                        s.streaming = false;
                        s.stream_id = None;
                        sid
                    };

                    let _ = app_handle.emit(
                        "scale_status",
                        ScaleStatusPayload {
                            connected: false,
                            streaming: false,
                            stream_id: None,
                        },
                    );
                    let _ = app_handle.emit(
                        "scale_error",
                        ScaleErrorPayload {
                            code: "READ_ERROR".to_string(),
                            message: e.to_string(),
                            stream_id,
                        },
                    );
                    break;
                }

                Ok(reading) => {
                    // Filter unit-transition noise (matches PoC behaviour).
                    if matches!(reading.unit, WeightUnit::Unknown(_)) {
                        continue;
                    }

                    let (streaming, stream_id, has_pending) = {
                        let s = state.blocking_read();
                        (s.streaming, s.stream_id.clone(), s.pending_read.is_some())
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
                            let _ = tx.send(reading.clone());
                        }
                    }

                    // Emit to frontend if streaming is active.
                    if streaming {
                        let payload = reading_to_payload(&reading, stream_id);
                        let _ = app_handle.emit("scale_reading", payload);
                    }

                    let _ = (has_pending, streaming); // suppress unused warnings
                }
            }
        }

        // Brief pause before reconnect attempt.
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
