use crate::protocol::{ScaleConnectionState, ScaleReadError, ScaleReading};
use crate::scale::backends::dymo::{ScaleConnection, ScaleError};
use crate::scale::types::{ScaleState, ScaleStatus, WeightReading, WeightUnit};
use hidapi::HidApi;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::thread;
use std::time::Duration;
use tauri::{Emitter, Manager};
use tokio::sync::RwLock;
use tracing::{debug, info, trace, warn};

/// Start the scale monitor loop. Blocking -- call from within
/// `tokio::task::spawn_blocking`.
///
/// Two-loop reconnect pattern:
///   Outer loop -- device acquisition / reconnect
///   Inner loop -- continuous read until device error
///
/// The `HidApi` instance is created **once** before the loop.  Re-creating it on
/// every reconnect attempt would spawn a new `IOHIDManager` session on macOS on
/// each iteration, which on macOS 15 Sequoia+ can re-trigger the Accessories
/// privacy-permission check and temporarily hide the device from enumeration.
pub fn start_monitor(
    app_handle: tauri::AppHandle,
    state: Arc<RwLock<ScaleState>>,
    stop: Arc<AtomicBool>,
    reconnect_interval_ms: u64,
) {
    let reconnect_poll_interval = Duration::from_millis(reconnect_interval_ms);
    info!("Scale monitor starting");

    // Initialise HidApi once -- owns the IOHIDManager session for the lifetime of
    // the monitor thread.  refresh_devices() is called on each poll so newly
    // connected hardware is visible without tearing down and re-creating the
    // underlying session (which on macOS 15 Sequoia+ re-triggers the Accessories
    // privacy-permission check and temporarily hides the device).
    //
    // Exception: after a device that was previously open is lost (inner loop exits),
    // we recreate HidApi once -- a replug creates a new USB attachment and the
    // existing IOHIDManager session won't detect it via refresh_devices alone.
    let mut api = match HidApi::new() {
        Ok(a) => a,
        Err(e) => {
            warn!("Scale monitor: HidApi::new() failed: {e} -- exiting monitor");
            return;
        }
    };

    loop {
        if stop.load(Ordering::Relaxed) {
            info!("Scale monitor: stop flag set, exiting");
            return;
        }

        // Refresh the device enumeration list so newly connected hardware is
        // visible.  This reuses the existing IOHIDManager session.
        if let Err(e) = api.refresh_devices() {
            warn!("Scale monitor: refresh_devices() failed: {e} -- retrying");
            thread::sleep(reconnect_poll_interval);
            continue;
        }

        let conn = match ScaleConnection::open_first(&api) {
            Ok(c) => c,
            Err(e) => {
                debug!("Scale monitor: device not found ({e}) -- retrying");
                thread::sleep(reconnect_poll_interval);
                continue;
            }
        };

        info!("Scale monitor: device opened successfully");

        // Device acquired -- update state and notify frontend + cloud.
        {
            let mut s = state.blocking_write();
            s.connected = true;
            let payload = ScaleConnectionState {
                connected: true,
                streaming: s.streaming,
                stream_id: s.stream_id.clone(),
            };
            debug!(
                "Scale monitor: emitting scale_status connected=true streaming={}",
                payload.streaming
            );
            if let Err(e) = app_handle.emit("scale_status", &payload) {
                warn!("Scale monitor: failed to emit scale_status: {e}");
            }
        }

        // Notify cloud that scale is connected -- only if WS session is up.
        // If not yet authenticated, auth_result handler will report current state.
        {
            let app = app_handle.clone();
            tauri::async_runtime::spawn(async move {
                let state = app.state::<crate::state::AppState>();
                if !matches!(
                    state.get_connection_status().await,
                    crate::state::ConnectionStatus::Connected
                ) {
                    debug!("Scale monitor: WS not connected yet -- skipping scale_status send");
                    return;
                }
                let msg = crate::protocol::OutgoingMessage::ScaleStatus {
                    payload: ScaleConnectionState {
                        connected: true,
                        streaming: false,
                        stream_id: None,
                    },
                };
                if let Err(e) = state.send_signed_message(msg).await {
                    warn!("Scale monitor: failed to send scale_status connected=true: {e}");
                } else {
                    info!("Scale monitor: sent scale_status connected=true to cloud");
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
                    trace!("Scale monitor: read timeout (no data) -- continuing");
                    continue;
                }

                Err(e) => {
                    warn!("Scale monitor: read error -- device disconnected: {e}");
                    let stream_id = {
                        let mut s = state.blocking_write();
                        let sid = s.stream_id.clone();
                        s.connected = false;
                        s.streaming = false;
                        s.stream_id = None;
                        s.ws_tx = None;
                        sid
                    };

                    let disconnected = ScaleConnectionState {
                        connected: false,
                        streaming: false,
                        stream_id: None,
                    };
                    if let Err(e) = app_handle.emit("scale_status", &disconnected) {
                        warn!("Scale monitor: failed to emit scale_status disconnect: {e}");
                    }

                    // Notify cloud of disconnection.
                    {
                        let app = app_handle.clone();
                        tauri::async_runtime::spawn(async move {
                            let state = app.state::<crate::state::AppState>();
                            if !matches!(
                                state.get_connection_status().await,
                                crate::state::ConnectionStatus::Connected
                            ) {
                                return;
                            }
                            let msg = crate::protocol::OutgoingMessage::ScaleStatus {
                                payload: ScaleConnectionState {
                                    connected: false,
                                    streaming: false,
                                    stream_id: None,
                                },
                            };
                            if let Err(e) = state.send_signed_message(msg).await {
                                warn!(
                                    "Scale monitor: failed to send scale_status disconnected: {e}"
                                );
                            } else {
                                info!("Scale monitor: sent scale_status connected=false to cloud");
                            }
                        });
                    }

                    let error_payload = ScaleReadError {
                        code: "READ_ERROR".to_string(),
                        message: e.to_string(),
                        stream_id,
                    };
                    if let Err(e) = app_handle.emit("scale_error", &error_payload) {
                        warn!("Scale monitor: failed to emit scale_error: {e}");
                    }
                    break;
                }

                Ok(reading) => {
                    if matches!(reading.unit, WeightUnit::Unknown(_)) {
                        trace!("Scale monitor: skipping Unknown unit reading");
                        continue;
                    }

                    trace!(
                        "Scale monitor: reading -- status={:?} value={} unit={:?}",
                        reading.status,
                        reading.value,
                        reading.unit,
                    );

                    let (streaming, stream_id, has_pending, ws_tx) = {
                        let s = state.blocking_read();
                        (
                            s.streaming,
                            s.stream_id.clone(),
                            s.pending_read.is_some(),
                            s.ws_tx.clone(),
                        )
                    };

                    {
                        let mut s = state.blocking_write();
                        s.last_reading = Some(reading.clone());

                        if let Some(tx) = s.pending_read.take() {
                            drop(s);
                            debug!(
                                "Scale monitor: resolving pending scale_read status={:?} value={}",
                                reading.status, reading.value
                            );
                            let _ = tx.send(reading.clone());
                        }
                    }

                    if streaming {
                        debug!(
                            "Scale monitor: emitting scale_reading stream_id={:?} status={:?} value={}",
                            stream_id, reading.status, reading.value,
                        );
                        let canonical = reading_to_canonical(&reading);
                        if let Err(e) = app_handle.emit("scale_reading", &canonical) {
                            warn!("Scale monitor: failed to emit scale_reading: {e}");
                        }
                        if let Some(tx) = &ws_tx {
                            let _ = tx.send(canonical);
                        }
                    }

                    let _ = (has_pending, streaming);
                }
            }
        }

        info!("Scale monitor: device lost, reconnecting");
        thread::sleep(reconnect_poll_interval);
        match HidApi::new() {
            Ok(new_api) => api = new_api,
            Err(e) => warn!("Scale monitor: HidApi::new() failed after device loss: {e}"),
        }
    }
}

// ---------------------------------------------------------------------------
// Helpers
// ---------------------------------------------------------------------------

/// Convert a raw [`WeightReading`] into the canonical [`ScaleReading`] wire type,
/// applying display-value normalisation (g->kg at ≥1000 g, oz->lb at ≥16 oz).
pub fn reading_to_canonical(reading: &WeightReading) -> ScaleReading {
    let (weight, unit) = display_value(reading);
    let status = match &reading.status {
        ScaleStatus::Fault => "FAULT",
        ScaleStatus::Zero => "STABLE",
        ScaleStatus::InMotion => "UNSTABLE",
        ScaleStatus::Stable => "STABLE",
        ScaleStatus::UnderZero => "UNDERLOAD",
        ScaleStatus::OverLimit => "OVERLOAD",
        ScaleStatus::Unknown(_) => "UNKNOWN",
    }
    .to_string();

    ScaleReading {
        weight,
        unit,
        status,
        timestamp: reading.timestamp.to_rfc3339(),
    }
}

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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::scale::types::{ScaleStatus, WeightReading, WeightUnit};
    use chrono::Utc;

    fn reading(value: f64, unit: WeightUnit) -> WeightReading {
        WeightReading {
            status: ScaleStatus::Stable,
            unit,
            value,
            timestamp: Utc::now(),
        }
    }

    // --- display_value / reading_to_canonical ---

    #[test]
    fn grams_below_threshold_stays_g() {
        let r = reading(999.0, WeightUnit::Grams);
        let canonical = reading_to_canonical(&r);
        assert_eq!(canonical.unit, "g");
        assert_eq!(canonical.weight, 999.0);
    }

    #[test]
    fn grams_at_threshold_converts_to_kg() {
        let r = reading(1000.0, WeightUnit::Grams);
        let canonical = reading_to_canonical(&r);
        assert_eq!(canonical.unit, "kg");
        assert!((canonical.weight - 1.0).abs() < f64::EPSILON);
    }

    #[test]
    fn grams_above_threshold_converts_to_kg() {
        let r = reading(2500.0, WeightUnit::Grams);
        let canonical = reading_to_canonical(&r);
        assert_eq!(canonical.unit, "kg");
        assert!((canonical.weight - 2.5).abs() < f64::EPSILON);
    }

    #[test]
    fn ounces_below_threshold_stays_oz() {
        let r = reading(15.9, WeightUnit::Ounces);
        let canonical = reading_to_canonical(&r);
        assert_eq!(canonical.unit, "oz");
        assert!((canonical.weight - 15.9).abs() < f64::EPSILON);
    }

    #[test]
    fn ounces_at_threshold_converts_to_lb() {
        let r = reading(16.0, WeightUnit::Ounces);
        let canonical = reading_to_canonical(&r);
        assert_eq!(canonical.unit, "lb");
        assert!((canonical.weight - 1.0).abs() < f64::EPSILON);
    }

    #[test]
    fn pounds_passthrough() {
        let r = reading(2.5, WeightUnit::Pounds);
        let canonical = reading_to_canonical(&r);
        assert_eq!(canonical.unit, "lb");
        assert!((canonical.weight - 2.5).abs() < f64::EPSILON);
    }

    #[test]
    fn status_mapping() {
        let statuses = [
            (ScaleStatus::Fault, "FAULT"),
            (ScaleStatus::Zero, "STABLE"),
            (ScaleStatus::InMotion, "UNSTABLE"),
            (ScaleStatus::Stable, "STABLE"),
            (ScaleStatus::UnderZero, "UNDERLOAD"),
            (ScaleStatus::OverLimit, "OVERLOAD"),
            (ScaleStatus::Unknown(0xFF), "UNKNOWN"),
        ];
        for (status, expected) in &statuses {
            let r = WeightReading {
                status: status.clone(),
                unit: WeightUnit::Grams,
                value: 0.0,
                timestamp: Utc::now(),
            };
            assert_eq!(reading_to_canonical(&r).status, *expected);
        }
    }
}
