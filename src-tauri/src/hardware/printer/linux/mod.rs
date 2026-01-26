//! Linux Printer Implementation
//!
//! Uses CUPS via the `printers` crate for printer operations
//! and inotify for monitoring CUPS config file changes.

mod backend;
mod monitor;

pub use backend::LinuxPrinterBackend;
pub use monitor::LinuxPrinterMonitor;
