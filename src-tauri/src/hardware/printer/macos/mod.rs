//! macOS Printer Implementation
//!
//! Uses CUPS via the `printers` crate for printer operations
//! and FSEvents for monitoring CUPS directory changes.

mod backend;
mod monitor;

pub use backend::MacOSPrinterBackend;
pub use monitor::MacOSPrinterMonitor;
