//! Mock Printer Backend Implementation
//!
//! A mock implementation for UI development and testing.
//! Returns fake printer data and logs all operations.

use async_trait::async_trait;
use log::info;
use std::sync::atomic::{AtomicU32, Ordering};

use crate::errors::PrintError;
use crate::hardware::printer::backend::PrinterBackend;
use crate::hardware::printer::types::{PrintJob, PrintResult, PrinterInfo, PrinterStatus};

/// Counter for generating unique job IDs
static JOB_COUNTER: AtomicU32 = AtomicU32::new(1000);

/// Mock printer backend for UI development.
///
/// This backend doesn't interact with actual printers.
/// It returns fake printer data and logs all operations.
#[derive(Debug, Default)]
pub struct MockPrinterBackend;

impl MockPrinterBackend {
    /// Create a new mock printer backend.
    pub fn new() -> Self {
        info!("[MockPrinter] Mock printer backend initialized");
        Self
    }

    /// Generate fake printers for testing.
    fn get_mock_printers() -> Vec<PrinterInfo> {
        vec![
            PrinterInfo {
                id: "mock-printer-1".to_string(),
                name: "Mock Office Printer".to_string(),
                driver: Some("Mock Driver v1.0".to_string()),
                uri: Some("mock://printer-1".to_string()),
                is_default: true,
                is_shared: false,
                status: PrinterStatus::Ready,
            },
            PrinterInfo {
                id: "mock-printer-2".to_string(),
                name: "Mock Network Printer".to_string(),
                driver: Some("Mock Driver v1.0".to_string()),
                uri: Some("mock://printer-2".to_string()),
                is_default: false,
                is_shared: true,
                status: PrinterStatus::Ready,
            },
            PrinterInfo {
                id: "mock-printer-3".to_string(),
                name: "Mock Color Printer".to_string(),
                driver: Some("Mock Color Driver v2.0".to_string()),
                uri: Some("mock://printer-3".to_string()),
                is_default: false,
                is_shared: false,
                status: PrinterStatus::Printing,
            },
            PrinterInfo {
                id: "mock-printer-offline".to_string(),
                name: "Mock Offline Printer".to_string(),
                driver: Some("Mock Driver v1.0".to_string()),
                uri: Some("mock://printer-offline".to_string()),
                is_default: false,
                is_shared: false,
                status: PrinterStatus::Offline,
            },
            PrinterInfo {
                id: "mock-printer-error".to_string(),
                name: "Mock Error Printer".to_string(),
                driver: Some("Mock Driver v1.0".to_string()),
                uri: Some("mock://printer-error".to_string()),
                is_default: false,
                is_shared: false,
                status: PrinterStatus::Error("Paper jam".to_string()),
            },
        ]
    }
}

#[async_trait]
impl PrinterBackend for MockPrinterBackend {
    async fn list_printers(&self) -> Result<Vec<PrinterInfo>, PrintError> {
        info!("[MockPrinter] list_printers() called");

        let printers = Self::get_mock_printers();

        info!(
            "[MockPrinter] Returning {} mock printers",
            printers.len()
        );

        for printer in &printers {
            info!(
                "[MockPrinter]   - {} (id: {}, status: {:?})",
                printer.name, printer.id, printer.status
            );
        }

        Ok(printers)
    }

    async fn get_printer_status(&self, printer_id: &str) -> Result<PrinterStatus, PrintError> {
        info!(
            "[MockPrinter] get_printer_status() called for: {}",
            printer_id
        );

        let printers = Self::get_mock_printers();

        let printer = printers
            .iter()
            .find(|p| p.id == printer_id)
            .ok_or_else(|| {
                info!("[MockPrinter] Printer not found: {}", printer_id);
                PrintError::PrinterNotFound(printer_id.to_string())
            })?;

        info!(
            "[MockPrinter] Returning status {:?} for {}",
            printer.status, printer_id
        );

        Ok(printer.status.clone())
    }

    async fn print(&self, job: PrintJob) -> Result<PrintResult, PrintError> {
        info!("[MockPrinter] print() called");
        info!("[MockPrinter]   Job ID: {}", job.id);
        info!("[MockPrinter]   Printer: {}", job.printer_id);
        info!("[MockPrinter]   Title: {}", job.title);
        info!("[MockPrinter]   MIME Type: {}", job.mime_type);
        info!("[MockPrinter]   Data Size: {} bytes", job.data.len());
        info!("[MockPrinter]   Copies: {}", job.copies);

        // Check if the printer exists
        let printers = Self::get_mock_printers();
        let printer = printers
            .iter()
            .find(|p| p.id == job.printer_id);

        if printer.is_none() {
            info!(
                "[MockPrinter] Print failed: Printer not found: {}",
                job.printer_id
            );
            return Err(PrintError::PrinterNotFound(job.printer_id.clone()));
        }

        let printer = printer.unwrap();

        // Simulate different behaviors based on printer status
        match &printer.status {
            PrinterStatus::Offline => {
                info!(
                    "[MockPrinter] Print failed: Printer {} is offline",
                    job.printer_id
                );
                return Ok(PrintResult {
                    job_id: job.id,
                    os_job_id: None,
                    success: false,
                    error: Some("Printer is offline".to_string()),
                });
            }
            PrinterStatus::Error(msg) => {
                info!(
                    "[MockPrinter] Print failed: Printer {} has error: {}",
                    job.printer_id, msg
                );
                return Ok(PrintResult {
                    job_id: job.id,
                    os_job_id: None,
                    success: false,
                    error: Some(format!("Printer error: {}", msg)),
                });
            }
            _ => {}
        }

        // Generate a mock job ID
        let mock_job_id = JOB_COUNTER.fetch_add(1, Ordering::SeqCst);

        info!(
            "[MockPrinter] Print job accepted. Mock OS Job ID: {}",
            mock_job_id
        );

        Ok(PrintResult {
            job_id: job.id,
            os_job_id: Some(mock_job_id.to_string()),
            success: true,
            error: None,
        })
    }

    async fn get_default_printer(&self) -> Result<Option<PrinterInfo>, PrintError> {
        info!("[MockPrinter] get_default_printer() called");

        let printers = Self::get_mock_printers();

        let default = printers.into_iter().find(|p| p.is_default);

        match &default {
            Some(printer) => {
                info!(
                    "[MockPrinter] Returning default printer: {} ({})",
                    printer.name, printer.id
                );
            }
            None => {
                info!("[MockPrinter] No default printer configured");
            }
        }

        Ok(default)
    }
}
