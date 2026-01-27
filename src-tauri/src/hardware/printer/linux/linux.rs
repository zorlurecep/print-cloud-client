//! Linux Printer Implementation
//!
//! Uses CUPS via the `printers` crate for printer operations
//! and inotify for monitoring CUPS config file changes.

#[path = "linux_backend.rs"]
mod backend;
#[path = "linux_monitor.rs"]
mod monitor;

pub use backend::LinuxPrinterBackend;
pub use monitor::LinuxPrinterMonitor;
