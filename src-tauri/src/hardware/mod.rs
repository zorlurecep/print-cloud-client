//! Hardware Integration
//!
//! This module handles communication with local hardware devices.
//!
//! Supported hardware:
//! - Printers (via OS print system)
//!
//! Planned (post-MVP):
//! - Electronic scales (RS-232, USB-HID)

pub mod printer;

// Re-export commonly used types for convenience
pub use printer::{
    NativePrinterBackend, PrintJob, PrintResult, PrinterBackend, PrinterInfo,
    PrinterListChangedEvent, PrinterMonitor, PrinterMonitorConfig, PrinterMonitorTrait,
    PrinterStatus,
};
