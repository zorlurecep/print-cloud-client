// hardware/printer/diagnostics/types.rs

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;

/// Complete diagnostics snapshot
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DiagnosticsSnapshot {
    /// Metadata about this diagnostics collection
    pub metadata: DiagnosticsMetadata,
    /// System information
    pub system: SystemInfo,
    /// Per-printer diagnostics
    pub printers: Vec<PrinterDiagnostics>,
}

/// Metadata about diagnostics collection
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DiagnosticsMetadata {
    /// Version of the diagnostics format
    pub version: String,
    /// When diagnostics were collected
    pub timestamp: DateTime<Utc>,
    /// How long collection took (milliseconds)
    pub collection_duration_ms: u64,
    /// Hostname of the machine
    pub hostname: String,
}

/// System information
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SystemInfo {
    /// OS name (e.g., "macOS", "Windows")
    pub os_name: String,
    /// OS version (e.g., "14.1.2", "Windows 11")
    pub os_version: String,
    /// Kernel version
    pub kernel_version: String,
    /// CPU architecture (e.g., "aarch64", "x86_64")
    pub architecture: String,
    /// Username running the client
    pub username: String,
}

/// Complete diagnostics for a single printer
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PrinterDiagnostics {
    /// Basic printer information
    pub basic: BasicPrinterInfo,
    /// Connection details
    pub connection: ConnectionInfo,
    /// Driver information
    pub driver: DriverInfo,
    /// Printer capabilities
    pub capabilities: PrinterCapabilities,
    /// Current configuration (all option key-value pairs)
    pub configuration: HashMap<String, String>,
}

/// Basic printer information
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BasicPrinterInfo {
    /// Printer name
    pub name: String,
    /// Printer state (idle, processing, stopped, unknown)
    pub state: String,
    /// State message/reason (error details, etc.)
    pub state_message: String,
    /// Is this the default printer
    pub is_default: bool,
    /// Is accepting jobs
    pub is_accepting_jobs: bool,
    /// Make and model string
    pub make_and_model: String,
    /// Printer location
    pub location: String,
    /// Printer info/description
    pub info: String,
}

/// Connection details
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ConnectionInfo {
    /// Full device URI (e.g., "ipp://192.168.1.100/ipp/print", "usb://HP/LaserJet")
    pub device_uri: String,
    /// Connection protocol (ipp, socket, usb, lpd, etc.)
    pub protocol: String,
    /// Host (for network printers)
    pub host: Option<String>,
    /// Port (for network printers)
    pub port: Option<u16>,
    /// Is this a network printer
    pub is_network: bool,
    /// Is this a local printer (USB, parallel, etc.)
    pub is_local: bool,
}

/// Driver information
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DriverInfo {
    /// Driver name
    pub name: String,
    /// Manufacturer
    pub manufacturer: String,
    /// Model name
    pub model_name: String,
    /// Driver version (if available)
    pub version: Option<String>,
    /// Driver type (e.g., "PostScript", "Raster", "PCL", "XPS")
    pub driver_type: String,
    /// Platform-specific driver path or identifier
    pub driver_path: Option<String>,
    /// Filter chain used for processing print jobs
    pub filter_chain: Vec<String>,
}

/// Printer capabilities
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PrinterCapabilities {
    /// Supported paper sizes
    pub paper_sizes: Vec<String>,
    /// Supports color printing
    pub supports_color: bool,
    /// Color modes available
    pub color_modes: Vec<String>,
    /// Supports duplex
    pub supports_duplex: bool,
    /// Duplex modes available
    pub duplex_modes: Vec<String>,
    /// Available resolutions (e.g., "600dpi", "1200dpi")
    pub resolutions: Vec<String>,
    /// Supported media types (e.g., "Plain", "Photo")
    pub media_types: Vec<String>,
}
