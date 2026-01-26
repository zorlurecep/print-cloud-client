//! Native Printer Backend Implementation
//!
//! Uses the `printers` crate to interface with the OS print system.
//! Supports Windows, macOS, and Linux via CUPS.

use async_trait::async_trait;
use log::{debug, info, warn};
use printers::common::base::job::PrinterJobOptions;
use printers::common::base::printer::Printer;

use super::{PrintJob, PrintResult, PrinterBackend, PrinterInfo, PrinterStatus};
use crate::errors::PrintError;

/// Native printer backend using the OS print system.
#[derive(Debug, Default)]
pub struct NativePrinterBackend;

impl NativePrinterBackend {
    /// Create a new native printer backend.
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
            status: PrinterStatus::Ready, // The printers crate doesn't expose status
        }
    }

    /// Check if a printer is properly installed (not just discovered).
    ///
    /// Installed printers have URIs like:
    /// - usb://... - USB connected printers (direct USB)
    /// - ipp://... or ipps://... - Network printers (IPP) or local USB via IPP Everywhere
    /// - socket://... - Network printers (raw socket)
    /// - lpd://... - Network printers (LPD)
    /// - smb://... - Windows shared printers
    /// - serial://... - Serial port connected printers
    /// - parallel://... - Parallel port printers
    /// - hp://... - HP printers via HPLIP
    /// - gutenprint*://... - Gutenprint driver connections
    ///
    /// Discovered but NOT installed printers have:
    /// - dnssd://... - Bonjour/mDNS discovered (macOS)
    ///
    /// macOS note: USB printers often appear with ipp://localhost URIs when using
    /// IPP Everywhere or AirPrint, not just usb:// URIs.
    fn is_installed_printer(printer: &Printer) -> bool {
        let uri = &printer.uri;
        let uri_lower = uri.to_lowercase();

        // Discovered but not installed printers on macOS use dnssd:// URIs
        // These are printers found via Bonjour but not yet added to CUPS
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
        info!("=== All printers reported by OS ({} total) ===", printers.len());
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
impl PrinterBackend for NativePrinterBackend {
    async fn list_printers(&self) -> Result<Vec<PrinterInfo>, PrintError> {
        info!("Listing available printers");

        let all_printers = printers::get_printers();

        if all_printers.is_empty() {
            info!("No printers found on this device");
            return Ok(Vec::new());
        }

        // Log all printers for debugging (helps diagnose detection issues)
        Self::log_all_printers(&all_printers);

        // Filter to only installed printers (not just discovered)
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

        // Check if printer exists
        match printers::get_printer_by_name(printer_id) {
            Some(_) => {
                // The printers crate doesn't expose detailed status information
                // We just verify the printer exists and assume it's ready
                Ok(PrinterStatus::Ready)
            }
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

        // Find the printer by ID (system_name)
        let printer = printers::get_printer_by_name(&job.printer_id).ok_or_else(|| {
            warn!("Printer not found: {}", job.printer_id);
            PrintError::PrinterNotFound(job.printer_id.clone())
        })?;

        // Build print options
        let options = PrinterJobOptions {
            name: Some(job.title.as_str()),
            raw_properties: &[],
        };

        // Submit the print job
        match printer.print(&job.data, options) {
            Ok(_) => {
                info!("Print job '{}' submitted successfully", job.id);
                Ok(PrintResult {
                    job_id: job.id,
                    os_job_id: None, // The printers crate doesn't return an OS job ID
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

        // Find default printer among installed printers only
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

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn test_list_printers() {
        let backend = NativePrinterBackend::new();
        let result = backend.list_printers().await;
        assert!(result.is_ok());
        // We can't assert on the number of printers since it depends on the system
    }

    #[tokio::test]
    async fn test_get_default_printer() {
        let backend = NativePrinterBackend::new();
        let result = backend.get_default_printer().await;
        assert!(result.is_ok());
    }

    #[tokio::test]
    async fn test_get_status_nonexistent_printer() {
        let backend = NativePrinterBackend::new();
        let result = backend
            .get_printer_status("nonexistent_printer_12345")
            .await;
        assert!(matches!(result, Err(PrintError::PrinterNotFound(_))));
    }
}
