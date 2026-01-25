//! Printer Backend Abstraction
//!
//! Defines the trait and types for printer operations.
//! Platform-specific implementations will be added as submodules.

use async_trait::async_trait;
use serde::{Deserialize, Serialize};

use crate::errors::PrintError;

/// Information about a printer.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PrinterInfo {
    /// Unique identifier for the printer
    pub id: String,

    /// Human-readable printer name
    pub name: String,

    /// Printer driver/model information
    pub driver: Option<String>,

    /// Printer URI (connection endpoint)
    /// Common schemes:
    /// - usb:// - USB connected printer
    /// - ipp:// / ipps:// - Network printer (IPP protocol)
    /// - socket:// - Network printer (raw socket)
    /// - lpd:// - Network printer (LPD protocol)
    /// - smb:// - Windows shared printer
    /// - dnssd:// - Discovered but not installed (filtered out)
    pub uri: Option<String>,

    /// Whether this is the default printer
    pub is_default: bool,

    /// Whether this printer is shared on the network
    pub is_shared: bool,

    /// Current status of the printer
    pub status: PrinterStatus,
}

/// Printer status.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum PrinterStatus {
    /// Printer is ready to accept jobs
    Ready,

    /// Printer is currently printing
    Printing,

    /// Printer is offline or unavailable
    Offline,

    /// Printer has an error condition
    Error(String),

    /// Printer status is unknown
    Unknown,
}

impl Default for PrinterStatus {
    fn default() -> Self {
        Self::Unknown
    }
}

/// A print job to be sent to a printer.
#[derive(Debug, Clone)]
pub struct PrintJob {
    /// Unique job identifier
    pub id: String,

    /// Target printer ID
    pub printer_id: String,

    /// Job title (for display in print queue)
    pub title: String,

    /// Print data (raw bytes)
    pub data: Vec<u8>,

    /// MIME type of the print data
    pub mime_type: String,

    /// Number of copies to print
    pub copies: u32,
}

impl PrintJob {
    /// Create a new print job.
    pub fn new(
        id: impl Into<String>,
        printer_id: impl Into<String>,
        title: impl Into<String>,
        data: Vec<u8>,
        mime_type: impl Into<String>,
    ) -> Self {
        Self {
            id: id.into(),
            printer_id: printer_id.into(),
            title: title.into(),
            data,
            mime_type: mime_type.into(),
            copies: 1,
        }
    }

    /// Set the number of copies.
    pub fn with_copies(mut self, copies: u32) -> Self {
        self.copies = copies;
        self
    }
}

/// Result of a print operation.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PrintResult {
    /// The job ID assigned by our application
    pub job_id: String,

    /// The OS-level job ID (for tracking)
    pub os_job_id: Option<String>,

    /// Whether the job was successfully submitted
    pub success: bool,

    /// Error message if the job failed
    pub error: Option<String>,
}

/// Trait for printer backend implementations.
///
/// This trait defines the interface that all printer backends must implement.
/// Different platforms (macOS, Windows, Linux) will have their own implementations.
#[async_trait]
pub trait PrinterBackend: Send + Sync {
    /// List all available printers.
    async fn list_printers(&self) -> Result<Vec<PrinterInfo>, PrintError>;

    /// Get the status of a specific printer.
    async fn get_printer_status(&self, printer_id: &str) -> Result<PrinterStatus, PrintError>;

    /// Submit a print job.
    async fn print(&self, job: PrintJob) -> Result<PrintResult, PrintError>;

    /// Get the default printer, if any.
    async fn get_default_printer(&self) -> Result<Option<PrinterInfo>, PrintError>;
}
