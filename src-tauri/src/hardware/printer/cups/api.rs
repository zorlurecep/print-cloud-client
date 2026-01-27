//! Safe CUPS API Wrapper
//!
//! Provides a wrapper around the cups_rs crate for:
//! - Enumerating printers (destinations)
//! - Getting default printer
//! - Submitting print jobs

use std::io::Write;

use cups_rs::{
    create_job, get_all_destinations, get_default_destination, get_destination,
    Destination, PrinterState as CupsPrinterStateRaw,
};
use log::{debug, error, info, trace};
use tempfile::NamedTempFile;

use crate::errors::PrintError;

/// CUPS printer state values
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CupsPrinterState {
    /// Printer is idle and ready
    Idle,
    /// Printer is currently processing a job
    Processing,
    /// Printer is stopped (paused or error)
    Stopped,
    /// Unknown state
    Unknown,
}

impl From<CupsPrinterStateRaw> for CupsPrinterState {
    fn from(state: CupsPrinterStateRaw) -> Self {
        match state {
            CupsPrinterStateRaw::Idle => CupsPrinterState::Idle,
            CupsPrinterStateRaw::Processing => CupsPrinterState::Processing,
            CupsPrinterStateRaw::Stopped => CupsPrinterState::Stopped,
            CupsPrinterStateRaw::Unknown => CupsPrinterState::Unknown,
        }
    }
}

/// Represents a CUPS printer/destination with its properties.
#[derive(Debug, Clone)]
pub struct CupsPrinter {
    /// Printer queue name (system identifier)
    pub name: String,
    /// Instance name (usually None for default instance)
    pub instance: Option<String>,
    /// Whether this is the default printer
    pub is_default: bool,
    /// Device URI (usb://, ipp://, socket://, etc.)
    pub device_uri: String,
    /// Human-readable printer description
    pub printer_info: String,
    /// Printer make and model (driver info)
    pub make_and_model: String,
    /// Whether the printer is shared on the network
    pub is_shared: bool,
    /// Current printer state
    pub state: CupsPrinterState,
    /// State reason messages (e.g., "offline-report", "media-empty")
    pub state_reasons: Vec<String>,
}

/// Safe wrapper around CUPS API functions.
pub struct CupsApi;

impl CupsApi {
    /// Get all CUPS destinations (printers).
    ///
    /// Returns a list of all configured printers/destinations.
    pub fn get_destinations() -> Result<Vec<CupsPrinter>, PrintError> {
        debug!("Getting CUPS destinations");

        let destinations = get_all_destinations().map_err(|e| {
            error!("Failed to get CUPS destinations: {}", e);
            PrintError::ListFailed(e.to_string())
        })?;

        let printers: Vec<CupsPrinter> = destinations
            .iter()
            .map(|dest| Self::convert_destination(dest))
            .collect();

        debug!("Found {} CUPS destinations", printers.len());
        Ok(printers)
    }

    /// Get the default printer name.
    ///
    /// Returns None if no default printer is configured.
    pub fn get_default_printer() -> Option<String> {
        match get_default_destination() {
            Ok(dest) => {
                debug!("Default CUPS printer: {}", dest.name);
                Some(dest.name)
            }
            Err(e) => {
                debug!("No default CUPS printer: {}", e);
                None
            }
        }
    }

    /// Print data to a printer.
    ///
    /// Since CUPS requires a file path, this writes the data to a temporary file
    /// and then submits it to CUPS.
    ///
    /// Returns the CUPS job ID on success.
    pub fn print(
        printer_name: &str,
        data: &[u8],
        job_title: &str,
        _copies: u32,
    ) -> Result<i32, PrintError> {
        debug!(
            "Printing to '{}': title='{}', size={} bytes",
            printer_name,
            job_title,
            data.len()
        );

        // Get the printer destination
        let destination = get_destination(printer_name).map_err(|e| {
            error!("Failed to get printer '{}': {}", printer_name, e);
            PrintError::PrinterNotFound(printer_name.to_string())
        })?;

        // Write data to a temporary file
        let mut temp_file = NamedTempFile::new().map_err(|e| {
            error!("Failed to create temp file for print job: {}", e);
            PrintError::JobFailed(format!("Failed to create temp file: {}", e))
        })?;

        temp_file.write_all(data).map_err(|e| {
            error!("Failed to write print data to temp file: {}", e);
            PrintError::JobFailed(format!("Failed to write temp file: {}", e))
        })?;

        // Ensure data is flushed
        temp_file.flush().map_err(|e| {
            error!("Failed to flush temp file: {}", e);
            PrintError::JobFailed(format!("Failed to flush temp file: {}", e))
        })?;

        let temp_path = temp_file.path();

        // Create and submit the print job
        let job = create_job(&destination, job_title).map_err(|e| {
            error!("Failed to create print job: {}", e);
            PrintError::JobFailed(format!("Failed to create job: {}", e))
        })?;

        // Determine MIME type based on data
        let mime_type = Self::detect_mime_type(data);

        let temp_path_str = temp_path.to_str().ok_or_else(|| {
            PrintError::JobFailed("Invalid temp file path".to_string())
        })?;

        job.submit_file(temp_path_str, &mime_type).map_err(|e| {
            error!("Failed to submit print job: {}", e);
            PrintError::JobFailed(format!("Failed to submit job: {}", e))
        })?;

        let job_id = job.id;
        info!("Print job submitted: job_id={}", job_id);

        Ok(job_id)
    }

    /// Check if a printer exists.
    pub fn printer_exists(printer_name: &str) -> bool {
        get_destination(printer_name).is_ok()
    }

    /// Detect MIME type from data bytes.
    fn detect_mime_type(data: &[u8]) -> String {
        // Check for common file signatures
        if data.starts_with(b"%PDF") {
            "application/pdf".to_string()
        } else if data.starts_with(b"\x89PNG") {
            "image/png".to_string()
        } else if data.starts_with(b"\xFF\xD8\xFF") {
            "image/jpeg".to_string()
        } else if data.starts_with(b"GIF8") {
            "image/gif".to_string()
        } else if data.starts_with(b"%!PS") {
            "application/postscript".to_string()
        } else {
            // Default to octet-stream for unknown types
            "application/octet-stream".to_string()
        }
    }

    /// Convert a cups_rs Destination to our CupsPrinter struct.
    fn convert_destination(dest: &Destination) -> CupsPrinter {
        let name = dest.name.clone();
        let instance = dest.instance.clone();
        let is_default = dest.is_default;

        // Get options from the destination
        let device_uri = dest.device_uri()
            .map(|s| s.clone())
            .unwrap_or_default();

        let printer_info = dest.info()
            .map(|s| s.clone())
            .unwrap_or_else(|| name.clone());

        let make_and_model = dest.make_and_model()
            .map(|s| s.clone())
            .unwrap_or_default();

        // Check if shared from options
        let is_shared = dest.options
            .get("printer-is-shared")
            .map(|v| v == "true")
            .unwrap_or(false);

        let state = CupsPrinterState::from(dest.state());
        let state_reasons = dest.state_reasons();

        trace!(
            "CUPS destination: name='{}' uri='{}' info='{}' model='{}' default={} shared={} state={:?}",
            name, device_uri, printer_info, make_and_model, is_default, is_shared, state
        );

        CupsPrinter {
            name,
            instance,
            is_default,
            device_uri,
            printer_info,
            make_and_model,
            is_shared,
            state,
            state_reasons,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_mime_type_detection() {
        assert_eq!(CupsApi::detect_mime_type(b"%PDF-1.4"), "application/pdf");
        assert_eq!(CupsApi::detect_mime_type(b"\x89PNG\r\n"), "image/png");
        assert_eq!(CupsApi::detect_mime_type(b"\xFF\xD8\xFF\xE0"), "image/jpeg");
        assert_eq!(CupsApi::detect_mime_type(b"GIF89a"), "image/gif");
        assert_eq!(
            CupsApi::detect_mime_type(b"%!PS-Adobe"),
            "application/postscript"
        );
        assert_eq!(
            CupsApi::detect_mime_type(b"random data"),
            "application/octet-stream"
        );
    }
}
