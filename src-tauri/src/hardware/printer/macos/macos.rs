//! macOS Printer Implementation
//!
//! Uses CUPS via the `printers` crate for printer operations
//! and FSEvents for monitoring CUPS directory changes.

#[path = "macos_backend.rs"]
mod backend;
#[path = "macos_monitor.rs"]
mod monitor;

pub use backend::MacOSPrinterBackend;
pub use monitor::MacOSPrinterMonitor;
