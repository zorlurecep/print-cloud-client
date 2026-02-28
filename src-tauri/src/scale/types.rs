use chrono::{DateTime, Utc};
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

// Pounds is kept so that the DYMO HID protocol byte (0x0C) has a mapping.
// The MS10/M25 does not emit Pounds in practice; the monitor treats it as noise.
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

/// Raw weight reading from the scale hardware.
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
// Application-level scale state
// ---------------------------------------------------------------------------

/// Shared mutable state for the scale subsystem.
pub struct ScaleState {
    pub connected: bool,
    pub streaming: bool,
    pub stream_id: Option<String>,
    pub last_reading: Option<WeightReading>,
    /// Filled by `scale_read` command; consumed by the monitor on next stable reading.
    pub pending_read: Option<oneshot::Sender<WeightReading>>,
    /// Set when streaming is initiated from the cloud (`scale_stream_start`).
    /// The monitor sends each reading here; the WS handler forwards them to the cloud.
    pub ws_tx: Option<tokio::sync::mpsc::UnboundedSender<crate::protocol::ScaleReading>>,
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
