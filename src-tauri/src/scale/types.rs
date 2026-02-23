use chrono::{DateTime, Utc};
use serde::Serialize;
use tokio::sync::oneshot;

pub const DYMO_VID: u16 = 0x0922;
pub const DYMO_PID: u16 = 0x8009;

#[derive(Debug, Clone)]
pub struct ScaleInfo {
    pub vendor_id: u16,
    pub product_id: u16,
    pub manufacturer: Option<String>,
    pub product: Option<String>,
    pub path: String,
}

// Pounds is kept so that protocol.rs (copied verbatim) compiles — byte 0x0C maps to it.
// The Dymo MS10/M25 does not emit Pounds in practice; monitor.rs treats it as noise.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum WeightUnit {
    Grams,
    Ounces,
    Pounds,
    Unknown(u8),
}

impl std::fmt::Display for WeightUnit {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            WeightUnit::Grams => write!(f, "g"),
            WeightUnit::Ounces => write!(f, "oz"),
            WeightUnit::Pounds => write!(f, "lb"),
            WeightUnit::Unknown(b) => write!(f, "unit(0x{b:02X})"),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ScaleStatus {
    Fault,
    Zero,
    InMotion,
    Stable,
    UnderZero,
    OverLimit,
    Unknown(u8),
}

impl std::fmt::Display for ScaleStatus {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            ScaleStatus::Fault => write!(f, "Fault"),
            ScaleStatus::Zero => write!(f, "Zero"),
            ScaleStatus::InMotion => write!(f, "In Motion"),
            ScaleStatus::Stable => write!(f, "Stable"),
            ScaleStatus::UnderZero => write!(f, "Under Zero"),
            ScaleStatus::OverLimit => write!(f, "Over Limit"),
            ScaleStatus::Unknown(b) => write!(f, "status(0x{b:02X})"),
        }
    }
}

#[derive(Debug, Clone)]
pub struct WeightReading {
    pub status: ScaleStatus,
    pub unit: WeightUnit,
    pub value: f64,
    pub timestamp: DateTime<Utc>,
}

impl WeightReading {
    pub fn is_stable_positive(&self) -> bool {
        matches!(self.status, ScaleStatus::Stable) && self.value > 0.0
    }
}

// ---------------------------------------------------------------------------
// Tauri integration state
// ---------------------------------------------------------------------------

pub struct ScaleState {
    pub connected: bool,
    pub streaming: bool,
    pub stream_id: Option<String>,
    pub last_reading: Option<WeightReading>,
    /// Filled by scale_read command; consumed by the monitor when a stable reading arrives.
    pub pending_read: Option<oneshot::Sender<WeightReading>>,
    /// Set when streaming is initiated from the cloud (WS scale_stream_start).
    /// The monitor sends each reading here; the WS handler forwards them to PCS.
    pub ws_tx: Option<tokio::sync::mpsc::UnboundedSender<ScaleReadingPayload>>,
}

impl Default for ScaleState {
    fn default() -> Self {
        Self {
            connected: false,
            streaming: false,
            stream_id: None,
            last_reading: None,
            pending_read: None,
            ws_tx: None,
        }
    }
}

// ---------------------------------------------------------------------------
// Tauri event payloads
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Serialize)]
pub struct ScaleStatusPayload {
    pub connected: bool,
    pub streaming: bool,
    pub stream_id: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct ScaleReadingPayload {
    pub weight: f64,
    pub unit: String,      // "g" | "oz" | "kg" | "lb"
    pub status: String,    // "stable" | "zero" | "in_motion" | "over_limit" | "fault" | "under_zero"
    pub stream_id: Option<String>,
    pub timestamp: String, // ISO-8601
}

#[derive(Debug, Clone, Serialize)]
pub struct ScaleErrorPayload {
    pub code: String,      // "READ_ERROR" | "TIMEOUT" | "DEVICE_NOT_FOUND"
    pub message: String,
    pub stream_id: Option<String>,
}
