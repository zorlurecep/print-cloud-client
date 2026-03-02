pub mod backends;
pub mod diagnostics;
pub mod errors;
pub mod monitor;
pub mod traits;
pub mod types;

pub use diagnostics::{create_diagnostics_collector, DiagnosticsCollector, DiagnosticsSnapshot};
pub use errors::{PrinterError, Result};
pub use monitor::PrinterMonitor;
pub use traits::{PrinterBackend, PrinterDiscovery, PrinterOperations};
pub use types::{JobId, PrinterInfo, PrinterState};

use std::sync::Arc;

#[cfg(not(any(target_os = "macos", target_os = "windows")))]
compile_error!("Unsupported platform: only macOS and Windows are supported");

pub fn create_backend() -> Arc<dyn PrinterBackend> {
    #[cfg(target_os = "macos")]
    {
        Arc::new(backends::macos::MacOSBackend::new())
    }

    #[cfg(target_os = "windows")]
    {
        Arc::new(backends::windows::WindowsBackend::new())
    }
}
