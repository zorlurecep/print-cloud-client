//! Windows Printer Implementation
//!
//! Uses the `printers` crate for printer operations
//! and the Windows Print Spooler Notification API for monitoring.

#[path = "windows_backend.rs"]
mod backend;
#[path = "windows_monitor.rs"]
mod monitor;

pub use backend::WindowsPrinterBackend;
pub use monitor::WindowsPrinterMonitor;
