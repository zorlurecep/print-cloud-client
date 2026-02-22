// hardware/printer/backends/macos.rs

use crate::hardware::printer::{
    JobId, PrinterDiscovery, PrinterError, PrinterInfo, PrinterOperations, Result,
};
use cups_rs::bindings::cups_ptype_e_CUPS_PRINTER_LOCAL;
use cups_rs::*;
use std::collections::HashMap;
use std::ffi::CString;
use std::path::Path;
use std::ptr;
use tracing::{debug, error, info, trace, warn};

pub struct MacOSBackend;

impl MacOSBackend {
    pub fn new() -> Self {
        info!("[MacOS] MacOS printer backend initialized");
        Self
    }

    fn list_local_printers() -> Result<Vec<PrinterInfo>> {
        trace!("[MacOS] Listing local printers via CUPS");
        let mut printers: Vec<PrinterInfo> = Vec::new();

        enum_destinations(
            cups_ptype_e_CUPS_PRINTER_LOCAL,
            0,
            None,
            0,
            0,
            &mut |_: u32, dest: &Destination, printers: &mut Vec<PrinterInfo>| {
                let opts: HashMap<String, String> = dest
                    .options
                    .iter()
                    .map(|(k, v)| (k.clone(), v.clone()))
                    .collect();

                trace!(
                    "[MacOS] Found printer: {} (default: {})",
                    dest.name,
                    dest.is_default
                );
                printers.push(PrinterInfo::new(dest.name.clone(), dest.is_default, opts));
                true
            },
            &mut printers,
        )
        .map_err(|e| {
            error!("[MacOS] CUPS enumeration failed: {:?}", e);
            PrinterError::Platform(format!("CUPS error: {:?}", e))
        })?;

        debug!("[MacOS] Found {} local printers", printers.len());
        Ok(printers)
    }

    fn printer_exists(printer_id: &str) -> bool {
        let exists = Self::list_local_printers()
            .ok()
            .map(|printers| {
                printers
                    .iter()
                    .any(|p| p.id() == printer_id || p.name == printer_id)
            })
            .unwrap_or(false);

        if exists {
            trace!("[MacOS] Printer exists: {}", printer_id);
        } else {
            warn!("[MacOS] Printer not found: {}", printer_id);
        }

        exists
    }
}

impl PrinterDiscovery for MacOSBackend {
    fn list_printers(&self) -> Result<Vec<PrinterInfo>> {
        trace!("[MacOS] list_printers() called");
        Self::list_local_printers()
    }

    fn find_by_name(&self, name: &str) -> Result<Option<PrinterInfo>> {
        trace!("[MacOS] find_by_name() called: {}", name);
        let result = Self::list_local_printers()?
            .into_iter()
            .find(|p| p.name == name);

        if result.is_some() {
            trace!("[MacOS] Printer found by name: {}", name);
        } else {
            warn!("[MacOS] Printer not found by name: {}", name);
        }

        Ok(result)
    }
}

impl PrinterOperations for MacOSBackend {
    fn print_file(&self, printer_id: &str, pdf_path: &Path) -> Result<JobId> {
        info!("[MacOS] print_file() called");
        info!("[MacOS]   Printer: {}", printer_id);
        info!("[MacOS]   File: {}", pdf_path.display());

        // Validate file
        if !pdf_path.exists() {
            error!("[MacOS] File not found: {}", pdf_path.display());
            return Err(PrinterError::Io(std::io::Error::new(
                std::io::ErrorKind::NotFound,
                format!("File not found: {}", pdf_path.display()),
            )));
        }

        // Validate printer exists
        if !Self::printer_exists(printer_id) {
            error!("[MacOS] Printer not found: {}", printer_id);
            return Err(PrinterError::NotFound(printer_id.to_string()));
        }

        // Prepare C strings
        let printer_cstr = CString::new(printer_id)
            .map_err(|_| PrinterError::InvalidConfig("Invalid printer name".into()))?;

        let file_path_str = pdf_path
            .to_str()
            .ok_or_else(|| PrinterError::InvalidConfig("Invalid file path encoding".into()))?;
        let file_cstr = CString::new(file_path_str)
            .map_err(|_| PrinterError::InvalidConfig("Invalid file path".into()))?;

        let title = pdf_path
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("Print Job");
        let title_cstr = CString::new(title)
            .map_err(|_| PrinterError::InvalidConfig("Invalid job title".into()))?;

        debug!("[MacOS] Sending print job to CUPS: {}", title);

        // Print via CUPS
        unsafe {
            let job_id = cups_rs::bindings::cupsPrintFile(
                printer_cstr.as_ptr(),
                file_cstr.as_ptr(),
                title_cstr.as_ptr(),
                0,
                ptr::null_mut(),
            );

            if job_id == 0 {
                let error = cups_rs::bindings::cupsLastErrorString();
                let error_msg = if !error.is_null() {
                    std::ffi::CStr::from_ptr(error)
                        .to_string_lossy()
                        .to_string()
                } else {
                    "Unknown CUPS error".to_string()
                };
                error!("[MacOS] Print failed: {}", error_msg);
                return Err(PrinterError::PrintFailed(error_msg));
            }

            info!("[MacOS] Print job accepted. Job ID: {}", job_id);
            Ok(JobId::new(job_id.to_string()))
        }
    }
}
