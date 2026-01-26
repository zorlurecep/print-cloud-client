//! Windows Printer Implementation
//!
//! Uses the `printers` crate for printer operations
//! and the Windows Print Spooler Notification API for monitoring.

mod backend;
mod monitor;

pub use backend::WindowsPrinterBackend;
pub use monitor::WindowsPrinterMonitor;
