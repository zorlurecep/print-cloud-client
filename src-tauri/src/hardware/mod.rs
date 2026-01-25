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

pub use printer::{PrintJob, PrintResult, PrinterBackend, PrinterInfo, PrinterStatus};
