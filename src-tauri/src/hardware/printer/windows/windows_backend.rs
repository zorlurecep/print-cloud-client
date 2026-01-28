//! Windows Printer Backend Implementation
//!
//! Uses native Win32 Print Spooler API for printer operations.

use async_trait::async_trait;
use log::{debug, error, info, warn};
use std::ffi::OsStr;
use std::os::windows::ffi::OsStrExt;
use std::ptr;

use windows::core::{PCWSTR, PWSTR};
use windows::Win32::Foundation::{GetLastError, HANDLE, WIN32_ERROR};
use windows::Win32::Graphics::Printing::{
    ClosePrinter, EndDocPrinter, EndPagePrinter, EnumPrintersW, GetDefaultPrinterW, GetPrinterW,
    OpenPrinterW, StartDocPrinterW, StartPagePrinter, WritePrinter, DOC_INFO_1W,
    PRINTER_ATTRIBUTE_SHARED, PRINTER_ENUM_CONNECTIONS, PRINTER_ENUM_LOCAL, PRINTER_INFO_2W,
    PRINTER_STATUS_BUSY, PRINTER_STATUS_DOOR_OPEN, PRINTER_STATUS_ERROR, PRINTER_STATUS_IO_ACTIVE,
    PRINTER_STATUS_MANUAL_FEED, PRINTER_STATUS_NO_TONER, PRINTER_STATUS_NOT_AVAILABLE,
    PRINTER_STATUS_OFFLINE, PRINTER_STATUS_OUT_OF_MEMORY, PRINTER_STATUS_OUTPUT_BIN_FULL,
    PRINTER_STATUS_PAGE_PUNT, PRINTER_STATUS_PAPER_JAM, PRINTER_STATUS_PAPER_OUT,
    PRINTER_STATUS_PAPER_PROBLEM, PRINTER_STATUS_PAUSED, PRINTER_STATUS_PENDING_DELETION,
    PRINTER_STATUS_POWER_SAVE, PRINTER_STATUS_PRINTING, PRINTER_STATUS_PROCESSING,
    PRINTER_STATUS_SERVER_UNKNOWN, PRINTER_STATUS_TONER_LOW, PRINTER_STATUS_USER_INTERVENTION,
    PRINTER_STATUS_WAITING, PRINTER_STATUS_WARMING_UP,
};

use crate::errors::PrintError;
use crate::hardware::printer::backend::PrinterBackend;
use crate::hardware::printer::types::{PrintJob, PrintResult, PrinterInfo, PrinterStatus};

/// Windows printer backend using native Win32 Print Spooler API.
#[derive(Debug, Default)]
pub struct WindowsPrinterBackend;

impl WindowsPrinterBackend {
    /// Create a new Windows printer backend.
    pub fn new() -> Self {
        Self
    }

    /// Convert a wide string pointer to a Rust String.
    fn pwstr_to_string(pwstr: PWSTR) -> String {
        if pwstr.is_null() {
            return String::new();
        }
        unsafe {
            let len = (0..).take_while(|&i| *pwstr.0.add(i) != 0).count();
            let slice = std::slice::from_raw_parts(pwstr.0, len);
            String::from_utf16_lossy(slice)
        }
    }

    /// Convert a Rust string to a wide string (null-terminated).
    fn string_to_wide(s: &str) -> Vec<u16> {
        OsStr::new(s)
            .encode_wide()
            .chain(std::iter::once(0))
            .collect()
    }

    /// Convert printer status flags to PrinterStatus.
    fn convert_status(status: u32) -> PrinterStatus {
        // Check for error conditions first
        if status
            & (PRINTER_STATUS_ERROR.0
                | PRINTER_STATUS_PAPER_JAM.0
                | PRINTER_STATUS_PAPER_OUT.0
                | PRINTER_STATUS_PAPER_PROBLEM.0
                | PRINTER_STATUS_NO_TONER.0
                | PRINTER_STATUS_DOOR_OPEN.0
                | PRINTER_STATUS_USER_INTERVENTION.0
                | PRINTER_STATUS_OUT_OF_MEMORY.0
                | PRINTER_STATUS_SERVER_UNKNOWN.0)
            != 0
        {
            let mut errors = Vec::new();
            if status & PRINTER_STATUS_ERROR.0 != 0 {
                errors.push("error");
            }
            if status & PRINTER_STATUS_PAPER_JAM.0 != 0 {
                errors.push("paper jam");
            }
            if status & PRINTER_STATUS_PAPER_OUT.0 != 0 {
                errors.push("paper out");
            }
            if status & PRINTER_STATUS_PAPER_PROBLEM.0 != 0 {
                errors.push("paper problem");
            }
            if status & PRINTER_STATUS_NO_TONER.0 != 0 {
                errors.push("no toner");
            }
            if status & PRINTER_STATUS_DOOR_OPEN.0 != 0 {
                errors.push("door open");
            }
            if status & PRINTER_STATUS_USER_INTERVENTION.0 != 0 {
                errors.push("user intervention required");
            }
            if status & PRINTER_STATUS_OUT_OF_MEMORY.0 != 0 {
                errors.push("out of memory");
            }
            if status & PRINTER_STATUS_SERVER_UNKNOWN.0 != 0 {
                errors.push("server unknown");
            }
            return PrinterStatus::Error(errors.join(", "));
        }

        // Check for offline
        if status & (PRINTER_STATUS_OFFLINE.0 | PRINTER_STATUS_NOT_AVAILABLE.0) != 0 {
            return PrinterStatus::Offline;
        }

        // Check for printing/processing
        if status
            & (PRINTER_STATUS_PRINTING.0
                | PRINTER_STATUS_PROCESSING.0
                | PRINTER_STATUS_IO_ACTIVE.0
                | PRINTER_STATUS_BUSY.0)
            != 0
        {
            return PrinterStatus::Printing;
        }

        // Check for other non-ready states that aren't errors
        if status
            & (PRINTER_STATUS_PAUSED.0
                | PRINTER_STATUS_PENDING_DELETION.0
                | PRINTER_STATUS_WARMING_UP.0
                | PRINTER_STATUS_POWER_SAVE.0
                | PRINTER_STATUS_WAITING.0
                | PRINTER_STATUS_MANUAL_FEED.0
                | PRINTER_STATUS_TONER_LOW.0
                | PRINTER_STATUS_OUTPUT_BIN_FULL.0
                | PRINTER_STATUS_PAGE_PUNT.0)
            != 0
        {
            // These are warning states, but printer is generally functional
            return PrinterStatus::Ready;
        }

        // Status 0 or only informational flags means ready
        PrinterStatus::Ready
    }

    /// Enumerate all printers using Win32 API.
    fn enumerate_printers() -> Result<Vec<PrinterInfo>, PrintError> {
        unsafe {
            // First call to get required buffer size
            let mut bytes_needed: u32 = 0;
            let mut count: u32 = 0;
            let flags = PRINTER_ENUM_LOCAL | PRINTER_ENUM_CONNECTIONS;

            // First call with null buffer to get size
            let _ = EnumPrintersW(
                flags,
                PCWSTR::null(),
                2, // PRINTER_INFO_2 level
                None,
                &mut bytes_needed,
                &mut count,
            );

            if bytes_needed == 0 {
                // No printers or error
                let error = GetLastError();
                if error != WIN32_ERROR(0) && error != WIN32_ERROR(122) {
                    // 122 = ERROR_INSUFFICIENT_BUFFER (expected)
                    error!("EnumPrintersW failed: {:?}", error);
                    return Err(PrintError::ListFailed(format!(
                        "EnumPrintersW failed: {:?}",
                        error
                    )));
                }
                return Ok(Vec::new());
            }

            // Allocate buffer
            let mut buffer = vec![0u8; bytes_needed as usize];

            // Second call to get actual data
            let result = EnumPrintersW(
                flags,
                PCWSTR::null(),
                2,
                Some(&mut buffer),
                &mut bytes_needed,
                &mut count,
            );

            if result.is_err() {
                let error = GetLastError();
                error!("EnumPrintersW failed on second call: {:?}", error);
                return Err(PrintError::ListFailed(format!(
                    "EnumPrintersW failed: {:?}",
                    error
                )));
            }

            // Parse PRINTER_INFO_2W structures
            let mut printers = Vec::with_capacity(count as usize);
            let printer_info_ptr = buffer.as_ptr() as *const PRINTER_INFO_2W;

            for i in 0..count {
                let info = &*printer_info_ptr.add(i as usize);

                let name = Self::pwstr_to_string(info.pPrinterName);
                let driver = Self::pwstr_to_string(info.pDriverName);
                let port = Self::pwstr_to_string(info.pPortName);
                let share_name = Self::pwstr_to_string(info.pShareName);

                let is_shared = info.Attributes & PRINTER_ATTRIBUTE_SHARED.0 != 0;
                let status = Self::convert_status(info.Status);

                // Use port name as URI
                let uri = if port.is_empty() { None } else { Some(port) };

                printers.push(PrinterInfo {
                    id: name.clone(),
                    name,
                    driver: if driver.is_empty() {
                        None
                    } else {
                        Some(driver)
                    },
                    uri,
                    is_default: false, // Will be set below
                    is_shared: is_shared || !share_name.is_empty(),
                    status,
                });
            }

            // Mark default printer
            if let Some(default_name) = Self::get_default_printer_name() {
                for printer in &mut printers {
                    if printer.id == default_name {
                        printer.is_default = true;
                        break;
                    }
                }
            }

            Ok(printers)
        }
    }

    /// Get the default printer name.
    fn get_default_printer_name() -> Option<String> {
        unsafe {
            // First call to get required buffer size
            let mut size: u32 = 0;
            let _ = GetDefaultPrinterW(PWSTR::null(), &mut size);

            if size == 0 {
                return None;
            }

            // Allocate buffer
            let mut buffer = vec![0u16; size as usize];
            let pwstr = PWSTR::from_raw(buffer.as_mut_ptr());

            // Second call to get actual name
            if GetDefaultPrinterW(pwstr, &mut size).is_ok() {
                // Remove null terminator from count
                let len = (0..size as usize)
                    .take_while(|&i| buffer[i] != 0)
                    .count();
                Some(String::from_utf16_lossy(&buffer[..len]))
            } else {
                None
            }
        }
    }

    /// Check if a printer is valid and should be listed.
    fn is_valid_printer(printer: &PrinterInfo) -> bool {
        // Filter out printers with empty URIs/ports
        if printer.uri.as_ref().map_or(true, |u| u.is_empty()) {
            debug!(
                "Filtering out printer with empty port: {}",
                printer.name
            );
            return false;
        }

        debug!(
            "Accepting printer: {} (port: {:?})",
            printer.name, printer.uri
        );
        true
    }

    /// Log all printers found by the system (for debugging).
    fn log_all_printers(printers: &[PrinterInfo]) {
        info!(
            "=== All printers reported by Windows ({} total) ===",
            printers.len()
        );
        for (i, printer) in printers.iter().enumerate() {
            info!(
                "  [{}] name='{}' driver='{:?}' port='{:?}' default={} shared={} status={:?}",
                i + 1,
                printer.name,
                printer.driver,
                printer.uri,
                printer.is_default,
                printer.is_shared,
                printer.status
            );
        }
        info!("=== End of printer list ===");
    }

    /// Print raw data to a printer.
    fn print_raw(
        printer_name: &str,
        data: &[u8],
        job_title: &str,
    ) -> Result<u32, PrintError> {
        unsafe {
            let printer_name_wide = Self::string_to_wide(printer_name);
            let mut handle = HANDLE::default();

            // Open printer
            let result = OpenPrinterW(
                PCWSTR::from_raw(printer_name_wide.as_ptr()),
                &mut handle,
                None,
            );

            if result.is_err() {
                let error = GetLastError();
                error!("OpenPrinterW failed for '{}': {:?}", printer_name, error);
                return Err(PrintError::PrinterNotFound(printer_name.to_string()));
            }

            // Prepare document info
            let title_wide = Self::string_to_wide(job_title);
            let datatype_wide = Self::string_to_wide("RAW");

            let doc_info = DOC_INFO_1W {
                pDocName: PWSTR::from_raw(title_wide.as_ptr() as *mut _),
                pOutputFile: PWSTR::null(),
                pDatatype: PWSTR::from_raw(datatype_wide.as_ptr() as *mut _),
            };

            // Start document
            let job_id = StartDocPrinterW(handle, 1, &doc_info as *const _ as *const u8);
            if job_id == 0 {
                let error = GetLastError();
                error!("StartDocPrinterW failed: {:?}", error);
                let _ = ClosePrinter(handle);
                return Err(PrintError::JobFailed(format!(
                    "StartDocPrinter failed: {:?}",
                    error
                )));
            }

            // Start page
            if StartPagePrinter(handle).is_err() {
                let error = GetLastError();
                error!("StartPagePrinter failed: {:?}", error);
                let _ = EndDocPrinter(handle);
                let _ = ClosePrinter(handle);
                return Err(PrintError::JobFailed(format!(
                    "StartPagePrinter failed: {:?}",
                    error
                )));
            }

            // Write data
            let mut bytes_written: u32 = 0;
            let write_result = WritePrinter(
                handle,
                data.as_ptr() as *const _,
                data.len() as u32,
                &mut bytes_written,
            );

            if write_result.is_err() {
                let error = GetLastError();
                error!("WritePrinter failed: {:?}", error);
                let _ = EndPagePrinter(handle);
                let _ = EndDocPrinter(handle);
                let _ = ClosePrinter(handle);
                return Err(PrintError::JobFailed(format!(
                    "WritePrinter failed: {:?}",
                    error
                )));
            }

            if bytes_written != data.len() as u32 {
                warn!(
                    "WritePrinter: wrote {} of {} bytes",
                    bytes_written,
                    data.len()
                );
            }

            // End page and document
            let _ = EndPagePrinter(handle);
            let _ = EndDocPrinter(handle);
            let _ = ClosePrinter(handle);

            Ok(job_id)
        }
    }

    /// Get printer status by name.
    fn get_printer_status_by_name(printer_name: &str) -> Result<PrinterStatus, PrintError> {
        unsafe {
            let printer_name_wide = Self::string_to_wide(printer_name);
            let mut handle = HANDLE::default();

            // Open printer
            let result = OpenPrinterW(
                PCWSTR::from_raw(printer_name_wide.as_ptr()),
                &mut handle,
                None,
            );

            if result.is_err() {
                return Err(PrintError::PrinterNotFound(printer_name.to_string()));
            }

            // Get printer info
            let mut bytes_needed: u32 = 0;
            let _ = GetPrinterW(handle, 2, None, &mut bytes_needed);

            if bytes_needed == 0 {
                let _ = ClosePrinter(handle);
                return Ok(PrinterStatus::Unknown);
            }

            let mut buffer = vec![0u8; bytes_needed as usize];
            let result = GetPrinterW(handle, 2, Some(&mut buffer), &mut bytes_needed);

            let _ = ClosePrinter(handle);

            if result.is_err() {
                return Ok(PrinterStatus::Unknown);
            }

            let info = &*(buffer.as_ptr() as *const PRINTER_INFO_2W);
            Ok(Self::convert_status(info.Status))
        }
    }
}

#[async_trait]
impl PrinterBackend for WindowsPrinterBackend {
    async fn list_printers(&self) -> Result<Vec<PrinterInfo>, PrintError> {
        info!("Listing available printers (Windows native)");

        let all_printers = Self::enumerate_printers()?;

        if all_printers.is_empty() {
            info!("No printers found on this device");
            return Ok(Vec::new());
        }

        Self::log_all_printers(&all_printers);

        let printer_list: Vec<PrinterInfo> = all_printers
            .into_iter()
            .filter(|p| Self::is_valid_printer(p))
            .collect();

        info!("Found {} valid printer(s)", printer_list.len());

        Ok(printer_list)
    }

    async fn get_printer_status(&self, printer_id: &str) -> Result<PrinterStatus, PrintError> {
        debug!("Getting status for printer: {}", printer_id);
        Self::get_printer_status_by_name(printer_id)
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

        // For multiple copies, we submit multiple jobs or use printer options
        // For simplicity, we'll submit the data once (printer handles copies via options)
        match Self::print_raw(&job.printer_id, &job.data, &job.title) {
            Ok(os_job_id) => {
                info!(
                    "Print job '{}' submitted successfully (Windows job ID: {})",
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

        let default_name = match Self::get_default_printer_name() {
            Some(name) => name,
            None => {
                info!("No default printer configured");
                return Ok(None);
            }
        };

        let printers = Self::enumerate_printers()?;

        let default_printer = printers
            .into_iter()
            .filter(|p| Self::is_valid_printer(p))
            .find(|p| p.id == default_name || p.is_default);

        match &default_printer {
            Some(printer) => info!("Default printer: {}", printer.name),
            None => info!("No default printer found"),
        }

        Ok(default_printer)
    }
}
