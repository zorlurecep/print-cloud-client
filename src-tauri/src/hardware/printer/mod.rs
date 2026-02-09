pub mod backends;
pub mod errors;
pub mod monitor;
pub mod traits;
pub mod types;

pub use errors::{PrinterError, Result};
pub use traits::{PrinterBackend, PrinterDiscovery, PrinterOperations};
pub use types::{JobId, PrinterInfo, PrinterState};
pub use monitor::PrinterMonitor;

pub fn create_backend() -> Box<dyn PrinterBackend> {
    #[cfg(target_os = "macos")]
    {
        Box::new(backends::macos::MacOSBackend::new())
    }

    #[cfg(target_os = "windows")]
    {
        Box::new(backends::windows::WindowsBackend::new())
    }

    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    {
        Box::new(backends::mock::MockBackend::new())
    }
}
