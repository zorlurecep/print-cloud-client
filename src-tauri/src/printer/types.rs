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
    /// Short human-readable summary of the current state (e.g. "Ready", "toner-low").
    pub state_message: String,
    /// Machine-readable reason tokens from the IPP `printer-state-reasons` attribute
    /// (macOS/CUPS) or mapped from Windows `PRINTER_STATUS_*` flags.
    /// Examples: `["toner-low"]`, `["media-jam", "door-open"]`, `[]` when none.
    pub state_reasons: Vec<String>,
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

        // `printer-state-reasons` is a space- or comma-separated list of IPP
        // reason tokens.  CUPS sometimes uses spaces, sometimes commas.  The
        // special value "none" means no abnormal conditions.
        let state_reasons: Vec<String> = options
            .get("printer-state-reasons")
            .map(|s| {
                if s == "none" {
                    vec![]
                } else {
                    s.split([',', ' '])
                        .map(str::trim)
                        .filter(|r| !r.is_empty() && *r != "none")
                        .map(str::to_owned)
                        .collect()
                }
            })
            .unwrap_or_default();

        Self {
            name,
            is_default,
            state,
            state_message,
            state_reasons,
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

#[cfg(test)]
mod tests {
    use super::*;

    fn bare(name: &str) -> PrinterInfo {
        PrinterInfo {
            name: name.to_string(),
            is_default: false,
            state: PrinterState::Idle,
            state_message: String::new(),
            state_reasons: vec![],
            is_accepting_jobs: true,
            make_and_model: String::new(),
            device_uri: String::new(),
            uuid: None,
            is_discovered: false,
            is_temporary: false,
            is_local: false,
            options: HashMap::new(),
        }
    }

    fn with_uuid(name: &str, uuid: &str) -> PrinterInfo {
        PrinterInfo {
            uuid: Some(uuid.to_string()),
            ..bare(name)
        }
    }

    // --- PrinterState::from_i32 ---

    #[test]
    fn state_from_i32_known_values() {
        assert_eq!(PrinterState::from_i32(3), PrinterState::Idle);
        assert_eq!(PrinterState::from_i32(4), PrinterState::Processing);
        assert_eq!(PrinterState::from_i32(5), PrinterState::Stopped);
    }

    #[test]
    fn state_from_i32_unknown_fallback() {
        assert_eq!(PrinterState::from_i32(0), PrinterState::Unknown);
        assert_eq!(PrinterState::from_i32(99), PrinterState::Unknown);
        assert_eq!(PrinterState::from_i32(-1), PrinterState::Unknown);
    }

    // --- PrinterInfo::id ---

    #[test]
    fn id_returns_uuid_when_present() {
        let p = with_uuid("HP LaserJet", "uuid-1234");
        assert_eq!(p.id(), "uuid-1234");
    }

    #[test]
    fn id_falls_back_to_name_when_no_uuid() {
        let p = bare("HP LaserJet");
        assert_eq!(p.id(), "HP LaserJet");
    }

    // --- PrinterInfo::matches ---

    #[test]
    fn matches_by_uuid_when_both_present() {
        let a = with_uuid("HP", "uuid-abc");
        let b = with_uuid("Different Name", "uuid-abc");
        assert!(a.matches(&b));
    }

    #[test]
    fn no_match_when_uuids_differ() {
        let a = with_uuid("HP", "uuid-abc");
        let b = with_uuid("HP", "uuid-xyz");
        assert!(!a.matches(&b));
    }

    #[test]
    fn matches_by_name_when_uuid_absent() {
        let a = bare("HP LaserJet");
        let b = bare("HP LaserJet");
        assert!(a.matches(&b));
    }

    #[test]
    fn no_match_when_names_differ_and_no_uuid() {
        let a = bare("HP LaserJet");
        let b = bare("Epson");
        assert!(!a.matches(&b));
    }

    #[test]
    fn matches_by_name_when_one_side_missing_uuid() {
        let a = with_uuid("HP", "uuid-abc");
        let b = bare("HP");
        // One side has no UUID -- falls back to name comparison
        assert!(a.matches(&b));
    }
}
