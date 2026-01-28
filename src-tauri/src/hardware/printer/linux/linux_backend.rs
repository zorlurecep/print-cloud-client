//! Linux Printer Backend Implementation
//!
//! Uses native CUPS API via cups-sys FFI bindings.

use async_trait::async_trait;
use log::{debug, info, warn};

use crate::errors::PrintError;
use crate::hardware::printer::backend::PrinterBackend;
use crate::hardware::printer::cups::{CupsApi, CupsPrinter, CupsPrinterState};
use crate::hardware::printer::types::{PrintJob, PrintResult, PrinterInfo, PrinterStatus};

/// Linux printer backend using native CUPS API.
#[derive(Debug, Default)]
pub struct LinuxPrinterBackend;

impl LinuxPrinterBackend {
    /// Create a new Linux printer backend.
    pub fn new() -> Self {
        Self
    }

    /// Convert a CupsPrinter to our PrinterInfo.
    fn convert_printer(printer: &CupsPrinter) -> PrinterInfo {
        let status = match printer.state {
            CupsPrinterState::Idle => PrinterStatus::Ready,
            CupsPrinterState::Processing => PrinterStatus::Printing,
            CupsPrinterState::Stopped => {
                // Check state reasons for more detail
                if printer.state_reasons.iter().any(|r| r.contains("offline")) {
                    PrinterStatus::Offline
                } else if !printer.state_reasons.is_empty() {
                    PrinterStatus::Error(printer.state_reasons.join(", "))
                } else {
                    PrinterStatus::Error("Printer stopped".to_string())
                }
            }
            CupsPrinterState::Unknown => PrinterStatus::Unknown,
        };

        PrinterInfo {
            id: printer.name.clone(),
            name: printer.printer_info.clone(),
            driver: Some(printer.make_and_model.clone()),
            uri: Some(printer.device_uri.clone()),
            is_default: printer.is_default,
            is_shared: printer.is_shared,
            status,
        }
    }

    /// Check if a printer is properly installed (not just discovered).
    fn is_installed_printer(printer: &CupsPrinter) -> bool {
        let uri = &printer.device_uri;
        let uri_lower = uri.to_lowercase();

        // Filter out printers with empty or placeholder URIs
        if uri.is_empty() || uri == "file:///dev/null" {
            debug!(
                "Filtering out printer with invalid URI: {} (uri: {})",
                printer.name, uri
            );
            return false;
        }

        // Filter out implicit class URIs (virtual printer groups)
        if uri_lower.starts_with("implicitclass://") {
            debug!(
                "Filtering out implicit class: {} (uri: {})",
                printer.name, uri
            );
            return false;
        }

        // Log accepted printers with their URI scheme for debugging
        let scheme = uri.split("://").next().unwrap_or("unknown");
        debug!(
            "Accepting installed printer: {} (scheme: {}, uri: {})",
            printer.name, scheme, uri
        );

        true
    }

    /// Log all printers found by the system (for debugging).
    fn log_all_printers(printers: &[CupsPrinter]) {
        info!(
            "=== All printers reported by CUPS ({} total) ===",
            printers.len()
        );
        for (i, printer) in printers.iter().enumerate() {
            info!(
                "  [{}] name='{}' info='{}' uri='{}' driver='{}' default={} shared={} state={:?}",
                i + 1,
                printer.name,
                printer.printer_info,
                printer.device_uri,
                printer.make_and_model,
                printer.is_default,
                printer.is_shared,
                printer.state
            );
        }
        info!("=== End of printer list ===");
    }
}

#[async_trait]
impl PrinterBackend for LinuxPrinterBackend {
    async fn list_printers(&self) -> Result<Vec<PrinterInfo>, PrintError> {
        info!("Listing available printers (Linux/CUPS native)");

        let all_printers = CupsApi::get_destinations()?;

        if all_printers.is_empty() {
            info!("No printers found on this device");
            return Ok(Vec::new());
        }

        Self::log_all_printers(&all_printers);

        let printer_list: Vec<PrinterInfo> = all_printers
            .iter()
            .filter(|p| Self::is_installed_printer(p))
            .map(Self::convert_printer)
            .collect();

        info!(
            "After filtering: {} installed printer(s) (filtered out {} invalid)",
            printer_list.len(),
            all_printers.len() - printer_list.len()
        );

        Ok(printer_list)
    }

    async fn get_printer_status(&self, printer_id: &str) -> Result<PrinterStatus, PrintError> {
        debug!("Getting status for printer: {}", printer_id);

        let printers = CupsApi::get_destinations()?;

        let printer = printers
            .iter()
            .find(|p| p.name == printer_id)
            .ok_or_else(|| {
                warn!("Printer not found: {}", printer_id);
                PrintError::PrinterNotFound(printer_id.to_string())
            })?;

        let status = match printer.state {
            CupsPrinterState::Idle => PrinterStatus::Ready,
            CupsPrinterState::Processing => PrinterStatus::Printing,
            CupsPrinterState::Stopped => {
                if printer.state_reasons.iter().any(|r| r.contains("offline")) {
                    PrinterStatus::Offline
                } else if !printer.state_reasons.is_empty() {
                    PrinterStatus::Error(printer.state_reasons.join(", "))
                } else {
                    PrinterStatus::Error("Printer stopped".to_string())
                }
            }
            CupsPrinterState::Unknown => PrinterStatus::Unknown,
        };

        Ok(status)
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

        // Verify printer exists
        if !CupsApi::printer_exists(&job.printer_id) {
            warn!("Printer not found: {}", job.printer_id);
            return Err(PrintError::PrinterNotFound(job.printer_id.clone()));
        }

        match CupsApi::print(&job.printer_id, &job.data, &job.title, job.copies) {
            Ok(os_job_id) => {
                info!(
                    "Print job '{}' submitted successfully (CUPS job ID: {})",
                    job.id, os_job_id
                );
                Ok(PrintResult {
                    job_id: job.id,
                    os_job_id: Some(os_job_id.to_string()),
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

        let default_name = match CupsApi::get_default_printer() {
            Some(name) => name,
            None => {
                info!("No default printer configured");
                return Ok(None);
            }
        };

        let printers = CupsApi::get_destinations()?;

        let default_printer = printers
            .iter()
            .filter(|p| Self::is_installed_printer(p))
            .find(|p| p.name == default_name || p.is_default)
            .map(Self::convert_printer);

        match &default_printer {
            Some(printer) => info!("Default printer: {}", printer.name),
            None => info!("No default printer found (might be filtered)"),
        }

        Ok(default_printer)
    }
}
