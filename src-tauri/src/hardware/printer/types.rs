// hardware/printer/types.rs

use serde::{Deserialize, Serialize};
use std::collections::HashMap;

/// Unique identifier for print jobs
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct JobId(pub String);

impl JobId {
    pub fn new(id: impl Into<String>) -> Self {
        Self(id.into())
    }
}

impl std::fmt::Display for JobId {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.0)
    }
}

/// Printer state enumeration
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum PrinterState {
    Idle = 3,
    Processing = 4,
    Stopped = 5,
    Unknown = 0,
}

impl PrinterState {
    pub fn from_i32(value: i32) -> Self {
        match value {
            3 => Self::Idle,
            4 => Self::Processing,
            5 => Self::Stopped,
            _ => Self::Unknown,
        }
    }
}

/// Complete printer information
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PrinterInfo {
    pub name: String,
    pub is_default: bool,
    pub state: PrinterState,
    pub state_message: String,
    pub is_accepting_jobs: bool,
    pub make_and_model: String,
    pub device_uri: String,
    pub uuid: Option<String>,
    pub is_discovered: bool,
    pub is_temporary: bool,
    pub is_local: bool,
    pub options: HashMap<String, String>,
}

impl PrinterInfo {
    /// Create PrinterInfo from CUPS destination data (macOS only)
    #[cfg(target_os = "macos")]
    pub fn new(name: String, is_default: bool, options: HashMap<String, String>) -> Self {
        let state = options
            .get("printer-state")
            .and_then(|s| s.parse::<i32>().ok())
            .map(PrinterState::from_i32)
            .unwrap_or(PrinterState::Unknown);

        let state_message = options
            .get("printer-state-message")
            .cloned()
            .unwrap_or_default();

        let is_accepting_jobs = options
            .get("printer-is-accepting-jobs")
            .map(|s| s == "true")
            .unwrap_or(true);

        let make_and_model = options
            .get("printer-make-and-model")
            .cloned()
            .unwrap_or_default();

        let device_uri = options.get("device-uri").cloned().unwrap_or_default();

        let uuid = options
            .get("device-uri")
            .and_then(|uri| {
                uri.find("uuid=").map(|start| {
                    let uuid_str = &uri[start + 5..];
                    let end = uuid_str.find('&').unwrap_or(uuid_str.len());
                    uuid_str[..end].to_string()
                })
            })
            .or_else(|| options.get("printer-uuid").cloned());

        let is_temporary = options
            .get("printer-is-temporary")
            .map(|s| s == "true")
            .unwrap_or(false);

        let is_discovered = device_uri.starts_with("dnssd://")
            || device_uri.starts_with("ippusb://")
            || device_uri.contains("._tcp.local");

        let is_local = device_uri.starts_with("usb://")
            || device_uri.starts_with("file://")
            || device_uri.starts_with("parallel://");

        Self {
            name,
            is_default,
            state,
            state_message,
            is_accepting_jobs,
            make_and_model,
            device_uri,
            uuid,
            is_discovered,
            is_temporary,
            is_local,
            options,
        }
    }

    /// Get stable identifier (UUID preferred, falls back to name)
    pub fn id(&self) -> String {
        self.uuid.clone().unwrap_or_else(|| self.name.clone())
    }

    /// Check if printers match by UUID (used by monitor)
    pub fn matches(&self, other: &PrinterInfo) -> bool {
        match (&self.uuid, &other.uuid) {
            (Some(a), Some(b)) => a == b,
            _ => self.name == other.name,
        }
    }
}
