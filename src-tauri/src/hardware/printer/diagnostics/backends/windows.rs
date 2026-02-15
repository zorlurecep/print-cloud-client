// hardware/printer/diagnostics/backends/windows.rs

use super::super::traits::DiagnosticsCollector;
use super::super::types::*;
use std::path::PathBuf;
use tracing::warn;

/// Diagnostics collector for Windows (TODO: Implement)
pub struct WindowsDiagnosticsCollector {
    output_dir: PathBuf,
}

impl WindowsDiagnosticsCollector {
    pub fn new(output_dir: PathBuf) -> Self {
        warn!("[Diagnostics] Windows diagnostics collector not yet implemented");
        Self { output_dir }
    }
}

impl DiagnosticsCollector for WindowsDiagnosticsCollector {
    fn collect(&self) -> Result<DiagnosticsSnapshot, String> {
        Err("Windows diagnostics collection not yet implemented".to_string())
    }

    fn save(&self, _snapshot: &DiagnosticsSnapshot) -> Result<PathBuf, String> {
        Err("Windows diagnostics save not yet implemented".to_string())
    }

    fn diagnostics_output_dir(&self) -> &PathBuf {
        &self.output_dir
    }
}
