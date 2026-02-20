// hardware/printer/diagnostics/traits.rs

use super::types::DiagnosticsSnapshot;
use std::path::PathBuf;

/// Trait for platform-specific diagnostics collection
pub trait DiagnosticsCollector: Send + Sync {
    /// Collect complete diagnostics snapshot
    fn collect(&self) -> Result<DiagnosticsSnapshot, String>;

    /// Save diagnostics snapshot to file
    fn save(&self, snapshot: &DiagnosticsSnapshot) -> Result<PathBuf, String>;

    /// Get the diagnostics output directory path
    fn diagnostics_output_dir(&self) -> &PathBuf;
}
