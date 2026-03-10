// hardware/printer/backends/macos.rs

use crate::printer::{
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

/// Simple percent-decode for the path/query components of a `usb://` URI.
/// Only handles `%XX` sequences; `+` is not treated as a space (CUPS doesn't
/// encode spaces that way in device-uris).
fn urlencoding_decode(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut chars = s.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '%' {
            let hi = chars.next().unwrap_or('0');
            let lo = chars.next().unwrap_or('0');
            if let Ok(byte) = u8::from_str_radix(&format!("{}{}", hi, lo), 16) {
                out.push(byte as char);
            }
        } else {
            out.push(c);
        }
    }
    out
}

impl MacOSBackend {
    pub fn new() -> Self {
        info!("[MacOS] MacOS printer backend initialized");
        Self
    }

    /// Check whether a USB printer is physically connected by querying IOKit
    /// via `ioreg -p IOUSB`.
    ///
    /// This is the same data source that macOS Printers & Scanners uses and
    /// reflects device removal **immediately** on cable unplug -- unlike the
    /// CUPS scheduler which only updates when a job triggers a connection.
    ///
    /// We match on serial number (extracted from the CUPS `device-uri`) since
    /// that uniquely identifies the physical device across ports and hubs.
    ///
    /// If the device-uri has no serial, we fall back to matching on the USB
    /// product name string from the printer name.
    ///
    /// Returns `true` if the device is physically present, `false` if absent.
    fn usb_printer_present(device_uri: &str, printer_name: &str) -> bool {
        // Only applies to USB printers.
        if !device_uri.starts_with("usb://") {
            return true; // Network/IPP printers -- don't gate on USB presence.
        }

        // Extract serial from URI: usb://Vendor/Model?serial=XXXX
        let serial = device_uri
            .split('?')
            .nth(1)
            .and_then(|qs| {
                qs.split('&').find_map(|kv| {
                    kv.strip_prefix("serial=")
                        .map(|s| urlencoding_decode(s))
                })
            });

        let output = match std::process::Command::new("ioreg")
            .args(["-p", "IOUSB", "-l"])
            .output()
        {
            Ok(o) => o,
            Err(e) => {
                warn!("[MacOS] ioreg failed: {}", e);
                return true; // Fail open -- don't mark as offline if ioreg errors.
            }
        };

        let text = String::from_utf8_lossy(&output.stdout);

        if let Some(ref sn) = serial {
            // Match kUSBSerialNumberString or USB Serial Number
            let found = text.contains(&format!("\"kUSBSerialNumberString\" = \"{}\"", sn))
                || text.contains(&format!("\"USB Serial Number\" = \"{}\"", sn));
            if !found {
                debug!(
                    "[MacOS] USB printer \"{}\" serial {} not found in ioreg -- offline",
                    printer_name, sn
                );
            }
            found
        } else {
            // No serial: fall back to matching on product name extracted from URI.
            // usb://Brother/HL-L2310D%20series -> "HL-L2310D series"
            let product_encoded = device_uri
                .trim_start_matches("usb://")
                .splitn(2, '/')
                .nth(1)
                .unwrap_or("")
                .split('?')
                .next()
                .unwrap_or("");
            let product = urlencoding_decode(product_encoded);
            if product.is_empty() {
                return true; // Can't determine product -- fail open.
            }
            let found = text.contains(&format!("\"USB Product Name\" = \"{}\"", product))
                || text.contains(&format!("\"kUSBProductString\" = \"{}\"", product));
            if !found {
                debug!(
                    "[MacOS] USB printer \"{}\" product {:?} not found in ioreg -- offline",
                    printer_name, product
                );
            }
            found
        }
    }

    fn list_local_printers() -> Result<Vec<PrinterInfo>> {
        trace!("[MacOS] Listing local printers via CUPS");
        let mut printers: Vec<PrinterInfo> = Vec::new();

        let mut enumerate_cb =
            |_: u32, dest: &Destination, printers: &mut Vec<PrinterInfo>| {
                let mut opts: HashMap<String, String> = dest
                    .options
                    .iter()
                    .map(|(k, v)| (k.clone(), v.clone()))
                    .collect();

                // Determine USB physical presence via IOKit (ioreg) -- the
                // same source macOS Printers & Scanners uses.  CUPS scheduler
                // state is stale until a print job triggers a connection;
                // ioreg reflects cable-unplug immediately.
                let device_uri = opts
                    .get("device-uri")
                    .cloned()
                    .unwrap_or_default();
                if !device_uri.is_empty()
                    && !Self::usb_printer_present(&device_uri, &dest.name)
                {
                    debug!(
                        "[MacOS] Printer \"{}\" not in ioreg USB tree -- marking Stopped/offline",
                        dest.name
                    );
                    opts.insert("printer-state".to_string(), "5".to_string());
                    opts.insert(
                        "printer-is-accepting-jobs".to_string(),
                        "false".to_string(),
                    );
                    // Prepend offline reason without discarding any existing reasons.
                    let existing = opts
                        .remove("printer-state-reasons")
                        .unwrap_or_default();
                    let reasons = if existing.is_empty() || existing == "none" {
                        "offline".to_string()
                    } else {
                        format!("offline,{}", existing)
                    };
                    opts.insert("printer-state-reasons".to_string(), reasons);
                }

                trace!(
                    "[MacOS] Found printer: {} (default: {}, state: {:?}, accepting: {:?}, reasons: {:?})",
                    dest.name,
                    dest.is_default,
                    opts.get("printer-state"),
                    opts.get("printer-is-accepting-jobs"),
                    opts.get("printer-state-reasons"),
                );
                if tracing::enabled!(tracing::Level::TRACE) {
                    for (k, v) in &opts {
                        trace!("[MacOS]   option: {} = {}", k, v);
                    }
                }
                printers.push(PrinterInfo::new(dest.name.clone(), dest.is_default, opts));
                true
            };

        enum_destinations(
            cups_ptype_e_CUPS_PRINTER_LOCAL,
            0,
            None,
            0,
            0,
            &mut enumerate_cb,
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

impl MacOSBackend {
    /// Map a MIME type to the CUPS `document-format` option value.
    ///
    /// Declaring this explicitly guarantees CUPS selects the correct filter
    /// chain from the printer PPD rather than guessing from the file extension.
    /// Label/binary formats use `application/vnd.cups-raw` to bypass filters
    /// intentionally -- those streams are already in the printer's native language.
    fn cups_document_format(mime_type: &str) -> &'static str {
        match mime_type {
            "application/pdf"        => "application/pdf",
            "application/postscript" => "application/postscript",
            "image/png"              => "image/png",
            "image/jpeg"             => "image/jpeg",
            // ZPL/EPL/label: printer-ready, must bypass CUPS filter chain.
            "application/zpl"
            | "application/octet-stream"
            | "text/plain"           => "application/vnd.cups-raw",
            _                        => "application/octet-stream",
        }
    }
}

impl PrinterOperations for MacOSBackend {
    fn print_file(&self, printer_id: &str, file_path: &Path, mime_type: &str) -> Result<JobId> {
        info!("[MacOS] print_file() called");
        info!("[MacOS]   Printer: {}", printer_id);
        info!("[MacOS]   File: {}", file_path.display());
        info!("[MacOS]   MIME: {}", mime_type);

        // Validate file
        if !file_path.exists() {
            error!("[MacOS] File not found: {}", file_path.display());
            return Err(PrinterError::Io(std::io::Error::new(
                std::io::ErrorKind::NotFound,
                format!("File not found: {}", file_path.display()),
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

        let file_path_str = file_path
            .to_str()
            .ok_or_else(|| PrinterError::InvalidConfig("Invalid file path encoding".into()))?;
        let file_cstr = CString::new(file_path_str)
            .map_err(|_| PrinterError::InvalidConfig("Invalid file path".into()))?;

        let title = file_path
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("Print Job");
        let title_cstr = CString::new(title)
            .map_err(|_| PrinterError::InvalidConfig("Invalid job title".into()))?;

        let doc_format = Self::cups_document_format(mime_type);
        debug!("[MacOS] Sending to CUPS: title=\"{}\" document-format={}", title, doc_format);

        // Build CUPS options with an explicit document-format declaration.
        // This forces CUPS to select the correct PPD filter chain rather than
        // guessing the format from the file extension or magic bytes.
        let fmt_key = CString::new("document-format")
            .map_err(|_| PrinterError::Platform("CString failed".into()))?;
        let fmt_val = CString::new(doc_format)
            .map_err(|_| PrinterError::Platform("CString failed".into()))?;

        unsafe {
            let mut num_options: i32 = 0;
            let mut options: *mut cups_rs::bindings::cups_option_t = ptr::null_mut();

            num_options = cups_rs::bindings::cupsAddOption(
                fmt_key.as_ptr(),
                fmt_val.as_ptr(),
                num_options,
                &mut options,
            );

            let job_id = cups_rs::bindings::cupsPrintFile(
                printer_cstr.as_ptr(),
                file_cstr.as_ptr(),
                title_cstr.as_ptr(),
                num_options,
                options,
            );

            cups_rs::bindings::cupsFreeOptions(num_options, options);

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

            info!("[MacOS] Print job accepted | jobId={} documentFormat={}", job_id, doc_format);
            Ok(JobId::new(job_id.to_string()))
        }
    }
}
