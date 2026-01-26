//! macOS Printer Backend Implementation
//!
//! Uses the `printers` crate to interface with CUPS on macOS.
//! Includes macOS-specific filtering for discovered (dnssd://) printers.

use async_trait::async_trait;
use log::{debug, info, warn};
use printers::common::base::job::PrinterJobOptions;
use printers::common::base::printer::Printer;

use crate::errors::PrintError;
use crate::hardware::printer::backend::PrinterBackend;
use crate::hardware::printer::types::{PrintJob, PrintResult, PrinterInfo, PrinterStatus};

/// macOS printer backend using CUPS via the `printers` crate.
#[derive(Debug, Default)]
pub struct MacOSPrinterBackend;

impl MacOSPrinterBackend {
    /// Create a new macOS printer backend.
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

    /// Check if a printer is properly installed (not just discovered).
    ///
    /// On macOS, printers discovered via Bonjour/mDNS but not yet added
    /// to CUPS have dnssd:// URIs. These should be filtered out.
    ///
    /// USB printers on macOS may appear with:
    /// - usb:// - Direct USB connection
    /// - ipp://localhost - IPP Everywhere / AirPrint capable USB printers
    fn is_installed_printer(printer: &Printer) -> bool {
        let uri = &printer.uri;
        let uri_lower = uri.to_lowercase();

        // macOS-specific: Filter out Bonjour-discovered but not installed printers
        if uri_lower.starts_with("dnssd://") {
            debug!(
                "Filtering out discovered (not installed) printer: {} (uri: {})",
                printer.name, uri
            );
            return false;
        }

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
    fn log_all_printers(printers: &[Printer]) {
        info!(
            "=== All printers reported by macOS CUPS ({} total) ===",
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
impl PrinterBackend for MacOSPrinterBackend {
    async fn list_printers(&self) -> Result<Vec<PrinterInfo>, PrintError> {
        info!("Listing available printers (macOS/CUPS)");

        let all_printers = printers::get_printers();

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
            "After filtering: {} installed printer(s) (filtered out {} discovered-only)",
            printer_list.len(),
            all_printers.len() - printer_list.len()
        );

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
            .filter(|p| Self::is_installed_printer(p))
            .find(|p| p.is_default)
            .map(Self::convert_printer);

        match &default_printer {
            Some(printer) => info!("Default printer: {}", printer.name),
            None => info!("No default printer found"),
        }

        Ok(default_printer)
    }
}
