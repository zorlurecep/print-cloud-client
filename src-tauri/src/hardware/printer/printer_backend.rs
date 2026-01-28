//! Printer Backend Trait
//!
//! Defines the interface for printer operations.
//! Platform-specific implementations are in linux/, macos/, and windows/ subdirectories.

use async_trait::async_trait;

use super::types::{PrintJob, PrintResult, PrinterInfo, PrinterStatus};
use crate::errors::PrintError;

/// Trait for printer backend implementations.
///
/// This trait defines the interface that all printer backends must implement.
/// Different platforms (macOS, Windows, Linux) will have their own implementations.
#[async_trait]
pub trait PrinterBackend: Send + Sync {
    /// List all available printers.
    ///
    /// Returns only installed/configured printers, not just discovered ones.
    async fn list_printers(&self) -> Result<Vec<PrinterInfo>, PrintError>;

    /// Get the status of a specific printer.
    async fn get_printer_status(&self, printer_id: &str) -> Result<PrinterStatus, PrintError>;

    /// Submit a print job.
    async fn print(&self, job: PrintJob) -> Result<PrintResult, PrintError>;

    /// Get the default printer, if any.
    async fn get_default_printer(&self) -> Result<Option<PrinterInfo>, PrintError>;
}
