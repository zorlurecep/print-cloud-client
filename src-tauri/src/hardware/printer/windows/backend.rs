//! Windows Printer Backend Implementation
//!
//! Uses the `printers` crate to interface with the Windows Print Spooler.

use async_trait::async_trait;
use log::{debug, info, warn};
use printers::common::base::job::PrinterJobOptions;
use printers::common::base::printer::Printer;

use crate::errors::PrintError;
use crate::hardware::printer::backend::PrinterBackend;
use crate::hardware::printer::types::{PrintJob, PrintResult, PrinterInfo, PrinterStatus};

/// Windows printer backend using the Print Spooler via the `printers` crate.
#[derive(Debug, Default)]
pub struct WindowsPrinterBackend;

impl WindowsPrinterBackend {
    /// Create a new Windows printer backend.
    pub fn new() -> Self {
        Self
    }

    /// Convert a `printers` crate Printer to our PrinterInfo.
    fn convert_printer(printer: &Printer) -> PrinterInfo {
        PrinterInfo {
            id: printer.system_name.clone(),
            name: printer.name.clone(),
            driver: Some(printer.driver_name.clone()),
            uri: Some(printer.uri.clone()),
            is_default: printer.is_default,
            is_shared: printer.is_shared,
            status: PrinterStatus::Ready,
        }
    }

    /// Check if a printer is valid and should be listed.
    fn is_valid_printer(printer: &Printer) -> bool {
        let uri = &printer.uri;

        // Filter out printers with empty URIs
        if uri.is_empty() {
            debug!(
                "Filtering out printer with empty URI: {}",
                printer.name
            );
            return false;
        }

        // Log accepted printers for debugging
        debug!(
            "Accepting printer: {} (uri: {})",
            printer.name, uri
        );

        true
    }

    /// Log all printers found by the system (for debugging).
    fn log_all_printers(printers: &[Printer]) {
        info!(
            "=== All printers reported by Windows ({} total) ===",
            printers.len()
        );
        for (i, printer) in printers.iter().enumerate() {
            info!(
                "  [{}] name='{}' system_name='{}' uri='{}' driver='{}' default={} shared={}",
                i + 1,
                printer.name,
                printer.system_name,
                printer.uri,
                printer.driver_name,
                printer.is_default,
                printer.is_shared
            );
        }
        info!("=== End of printer list ===");
    }
}

#[async_trait]
impl PrinterBackend for WindowsPrinterBackend {
    async fn list_printers(&self) -> Result<Vec<PrinterInfo>, PrintError> {
        info!("Listing available printers (Windows)");

        let all_printers = printers::get_printers();

        if all_printers.is_empty() {
            info!("No printers found on this device");
            return Ok(Vec::new());
        }

        Self::log_all_printers(&all_printers);

        let printer_list: Vec<PrinterInfo> = all_printers
            .iter()
            .filter(|p| Self::is_valid_printer(p))
            .map(Self::convert_printer)
            .collect();

        info!("Found {} valid printer(s)", printer_list.len());

        Ok(printer_list)
    }

    async fn get_printer_status(&self, printer_id: &str) -> Result<PrinterStatus, PrintError> {
        debug!("Getting status for printer: {}", printer_id);

        match printers::get_printer_by_name(printer_id) {
            Some(_) => Ok(PrinterStatus::Ready),
            None => {
                warn!("Printer not found: {}", printer_id);
                Err(PrintError::PrinterNotFound(printer_id.to_string()))
            }
        }
    }

    async fn print(&self, job: PrintJob) -> Result<PrintResult, PrintError> {
        info!(
            "Submitting print job '{}' to printer '{}'",
            job.title, job.printer_id
        );
        debug!(
            "Job details: id={}, mime_type={}, data_size={} bytes, copies={}",
            job.id,
            job.mime_type,
            job.data.len(),
            job.copies
        );

        let printer = printers::get_printer_by_name(&job.printer_id).ok_or_else(|| {
            warn!("Printer not found: {}", job.printer_id);
            PrintError::PrinterNotFound(job.printer_id.clone())
        })?;

        let options = PrinterJobOptions {
            name: Some(job.title.as_str()),
            raw_properties: &[],
        };

        match printer.print(&job.data, options) {
            Ok(_) => {
                info!("Print job '{}' submitted successfully", job.id);
                Ok(PrintResult {
                    job_id: job.id,
                    os_job_id: None,
                    success: true,
                    error: None,
                })
            }
            Err(e) => {
                let error_msg = e.to_string();
                warn!("Print job '{}' failed: {}", job.id, error_msg);
                Ok(PrintResult {
                    job_id: job.id,
                    os_job_id: None,
                    success: false,
                    error: Some(error_msg),
                })
            }
        }
    }

    async fn get_default_printer(&self) -> Result<Option<PrinterInfo>, PrintError> {
        debug!("Getting default printer");

        let printers = printers::get_printers();

        let default_printer = printers
            .iter()
            .filter(|p| Self::is_valid_printer(p))
            .find(|p| p.is_default)
            .map(Self::convert_printer);

        match &default_printer {
            Some(printer) => info!("Default printer: {}", printer.name),
            None => info!("No default printer found"),
        }

        Ok(default_printer)
    }
}
