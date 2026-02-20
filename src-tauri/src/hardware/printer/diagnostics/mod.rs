// hardware/printer/diagnostics/mod.rs

pub mod backends;
pub mod traits;
pub mod types;

pub use traits::DiagnosticsCollector;
pub use types::*;

use std::path::PathBuf;

/// Create a diagnostics collector for the current platform
pub fn create_diagnostics_collector(output_dir: PathBuf) -> Box<dyn DiagnosticsCollector> {
    #[cfg(target_os = "macos")]
    {
        Box::new(backends::macos::MacOSDiagnosticsCollector::new(output_dir))
    }

    #[cfg(target_os = "windows")]
    {
        Box::new(backends::windows::WindowsDiagnosticsCollector::new(
            output_dir,
        ))
    }

    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    {
        Box::new(backends::mock::MockDiagnosticsCollector::new(output_dir))
    }
}
