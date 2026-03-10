use crate::printer::{
    JobId, PrinterDiscovery, PrinterError, PrinterInfo, PrinterOperations, PrinterState, Result,
};
use image;
use pdfium_render::prelude::*;
use std::collections::hash_map::DefaultHasher;
use std::collections::HashMap;
use std::hash::{Hash, Hasher};
use std::path::Path;
use tracing::{debug, error, info, trace, warn};
use windows::core::PCWSTR;
use windows::Win32::{
    Graphics::{Gdi::*, Printing::*},
    Storage::Xps::*,
};

pub struct WindowsBackend;

impl WindowsBackend {
    pub fn new() -> Self {
        info!("[Windows] Windows printer backend initialized");
        Self
    }

    fn generate_uuid(port: &str, driver: &str) -> String {
        let port_upper = port.to_uppercase();

        // WSD printers have built-in UUID
        if port_upper.starts_with("WSD-") {
            return port[4..].to_string();
        }

        // Generate deterministic UUID from port + driver
        let mut h1 = DefaultHasher::new();
        port.hash(&mut h1);
        driver.hash(&mut h1);
        let part1 = h1.finish();

        let mut h2 = DefaultHasher::new();
        "salt_for_entropy".hash(&mut h2);
        port.hash(&mut h2);
        driver.hash(&mut h2);
        let part2 = h2.finish();

        let full_hex = format!("{:016x}{:016x}", part1, part2);

        format!(
            "{}-{}-{}-{}-{}",
            &full_hex[0..8],
            &full_hex[8..12],
            &full_hex[12..16],
            &full_hex[16..20],
            &full_hex[20..32]
        )
    }

    fn list_local_printers() -> Result<Vec<PrinterInfo>> {
        trace!("[Windows] Listing printers via Windows API");
        let mut printers = Vec::new();

        unsafe {
            let flags = PRINTER_ENUM_LOCAL | PRINTER_ENUM_CONNECTIONS;
            let mut bytes_needed: u32 = 0;
            let mut count: u32 = 0;

            let _ = EnumPrintersW(
                flags,
                PCWSTR::null(),
                2,
                None,
                &mut bytes_needed,
                &mut count,
            );

            if bytes_needed == 0 {
                trace!("[Windows] No printers found");
                return Ok(printers);
            }

            let mut buffer: Vec<u8> = vec![0; bytes_needed as usize];

            let result = EnumPrintersW(
                flags,
                PCWSTR::null(),
                2,
                Some(&mut buffer),
                &mut bytes_needed,
                &mut count,
            );

            if !result.is_ok() {
                error!("[Windows] Failed to enumerate printers");
                return Err(PrinterError::Platform(
                    "Failed to enumerate printers".into(),
                ));
            }

            let info_ptr = buffer.as_ptr() as *const PRINTER_INFO_2W;
            let info_slice = std::slice::from_raw_parts(info_ptr, count as usize);

            for info in info_slice {
                let safe_string = |pwstr: windows::core::PWSTR| {
                    if pwstr.is_null() {
                        String::new()
                    } else {
                        pwstr.to_string().unwrap_or_default()
                    }
                };

                let name = safe_string(info.pPrinterName);
                let port = safe_string(info.pPortName);
                let driver = safe_string(info.pDriverName);
                let location = safe_string(info.pLocation);
                let comment = safe_string(info.pComment);

                let uuid = if !port.is_empty() {
                    Some(Self::generate_uuid(&port, &driver))
                } else {
                    None
                };

                // Map Windows PRINTER_STATUS_* flags to IPP-style reason tokens.
                // This gives consumers the same vocabulary on both platforms.
                let mut state_reasons: Vec<String> = Vec::new();
                let s = info.Status;
                if (s & PRINTER_STATUS_PAPER_JAM)         != 0 { state_reasons.push("media-jam".into()); }
                if (s & PRINTER_STATUS_PAPER_OUT)         != 0 { state_reasons.push("media-empty".into()); }
                if (s & PRINTER_STATUS_MANUAL_FEED)       != 0 { state_reasons.push("media-needed".into()); }
                if (s & PRINTER_STATUS_PAPER_PROBLEM)     != 0 { state_reasons.push("media-problem".into()); }
                if (s & PRINTER_STATUS_OUTPUT_BIN_FULL)   != 0 { state_reasons.push("output-full".into()); }
                if (s & PRINTER_STATUS_TONER_LOW)         != 0 { state_reasons.push("toner-low".into()); }
                if (s & PRINTER_STATUS_NO_TONER)          != 0 { state_reasons.push("toner-empty".into()); }
                if (s & PRINTER_STATUS_DOOR_OPEN)         != 0 { state_reasons.push("door-open".into()); }
                if (s & PRINTER_STATUS_OFFLINE)           != 0 { state_reasons.push("offline".into()); }
                if (s & PRINTER_STATUS_OUT_OF_MEMORY)     != 0 { state_reasons.push("spool-area-full".into()); }
                if (s & PRINTER_STATUS_USER_INTERVENTION) != 0 { state_reasons.push("user-intervention-required".into()); }
                if (s & PRINTER_STATUS_PAUSED)            != 0 { state_reasons.push("paused".into()); }

                let state = if (s & (PRINTER_STATUS_PAUSED
                    | PRINTER_STATUS_OFFLINE
                    | PRINTER_STATUS_ERROR
                    | PRINTER_STATUS_PAPER_JAM
                    | PRINTER_STATUS_PAPER_OUT
                    | PRINTER_STATUS_NO_TONER
                    | PRINTER_STATUS_DOOR_OPEN
                    | PRINTER_STATUS_USER_INTERVENTION)) != 0
                {
                    PrinterState::Stopped
                } else if (s & (PRINTER_STATUS_PRINTING | PRINTER_STATUS_BUSY)) != 0 {
                    PrinterState::Processing
                } else {
                    PrinterState::Idle
                };

                let state_message = if state_reasons.is_empty() {
                    match state {
                        PrinterState::Idle       => "Ready".to_string(),
                        PrinterState::Processing => "Processing".to_string(),
                        PrinterState::Stopped    => "Stopped".to_string(),
                        PrinterState::Unknown    => String::new(),
                    }
                } else {
                    state_reasons.join(", ")
                };

                let mut options = HashMap::new();
                if !location.is_empty() {
                    options.insert("location".to_string(), location.clone());
                }
                if !comment.is_empty() {
                    options.insert("comment".to_string(), comment.clone());
                }

                trace!(
                    "[Windows] Found printer: {} (status: {}, driver: {})",
                    name,
                    state_message,
                    driver
                );

                printers.push(PrinterInfo {
                    name,
                    is_default: (info.Attributes & PRINTER_ATTRIBUTE_DEFAULT) != 0,
                    state,
                    state_message,
                    state_reasons,
                    is_accepting_jobs: (info.Status & PRINTER_STATUS_OFFLINE) == 0,
                    make_and_model: driver,
                    device_uri: port,
                    uuid,
                    is_discovered: (info.Attributes & PRINTER_ATTRIBUTE_NETWORK) != 0,
                    is_temporary: false,
                    is_local: (info.Attributes & PRINTER_ATTRIBUTE_LOCAL) != 0,
                    options,
                });
            }
        }

        debug!("[Windows] Found {} printers", printers.len());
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
            trace!("[Windows] Printer exists: {}", printer_id);
        } else {
            warn!("[Windows] Printer not found: {}", printer_id);
        }

        exists
    }
}

impl PrinterDiscovery for WindowsBackend {
    fn list_printers(&self) -> Result<Vec<PrinterInfo>> {
        trace!("[Windows] list_printers() called");
        Self::list_local_printers()
    }

    fn find_by_name(&self, name: &str) -> Result<Option<PrinterInfo>> {
        trace!("[Windows] find_by_name() called: {}", name);
        let result = Self::list_local_printers()?
            .into_iter()
            .find(|p| p.name == name);

        if result.is_some() {
            trace!("[Windows] Printer found by name: {}", name);
        } else {
            warn!("[Windows] Printer not found by name: {}", name);
        }

        Ok(result)
    }
}

impl WindowsBackend {
    /// Open the printer and create a GDI device context. Returns `(h_printer, h_dc, width, height)`.
    unsafe fn open_printer_dc(
        printer_id: &str,
    ) -> Result<(PRINTER_HANDLE, windows::Win32::Graphics::Gdi::HDC, i32, i32)> {
        let printer_name_wide: Vec<u16> = printer_id
            .encode_utf16()
            .chain(std::iter::once(0))
            .collect();

        let mut h_printer = PRINTER_HANDLE::default();
        if !OpenPrinterW(PCWSTR(printer_name_wide.as_ptr()), &mut h_printer, None).is_ok() {
            error!("[Windows] Failed to open printer: {}", printer_id);
            return Err(PrinterError::NotFound(printer_id.to_string()));
        }

        let h_dc = CreateDCW(None, PCWSTR(printer_name_wide.as_ptr()), None, None);
        if h_dc.is_invalid() {
            error!("[Windows] Failed to create device context");
            let _ = ClosePrinter(h_printer);
            return Err(PrinterError::Platform("Failed to create DC".into()));
        }

        let width = GetDeviceCaps(Some(h_dc), HORZRES);
        let height = GetDeviceCaps(Some(h_dc), VERTRES);
        debug!("[Windows] Printer DC: {}x{} pixels", width, height);

        Ok((h_printer, h_dc, width, height))
    }

    /// Start a GDI print document. Returns the OS job id.
    unsafe fn start_doc(
        h_dc: windows::Win32::Graphics::Gdi::HDC,
        h_printer: PRINTER_HANDLE,
        doc_name: &str,
    ) -> Result<i32> {
        let doc_name_wide: Vec<u16> = doc_name.encode_utf16().chain(std::iter::once(0)).collect();
        let doc_info = DOCINFOW {
            cbSize: std::mem::size_of::<DOCINFOW>() as i32,
            lpszDocName: PCWSTR(doc_name_wide.as_ptr()),
            lpszOutput: PCWSTR::null(),
            lpszDatatype: PCWSTR::null(),
            fwType: 0,
        };
        let job_id = StartDocW(h_dc, &doc_info);
        if job_id <= 0 {
            error!("[Windows] Failed to start print document");
            let _ = DeleteDC(h_dc);
            let _ = ClosePrinter(h_printer);
            return Err(PrinterError::PrintFailed("Failed to start document".into()));
        }
        info!("[Windows] Print job started. OS job id: {}", job_id);
        Ok(job_id)
    }

    /// Paint a single RGBA bitmap frame to the DC via StretchDIBits.
    unsafe fn paint_rgba_frame(
        h_dc: windows::Win32::Graphics::Gdi::HDC,
        page_width: i32,
        page_height: i32,
        pixels: &[u8],
        bmp_width: i32,
        bmp_height: i32,
    ) -> Result<()> {
        let bmi = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: bmp_width,
                biHeight: -bmp_height, // top-down
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0 as u32,
                biSizeImage: 0,
                biXPelsPerMeter: 0,
                biYPelsPerMeter: 0,
                biClrUsed: 0,
                biClrImportant: 0,
            },
            bmiColors: [RGBQUAD::default(); 1],
        };
        let result = StretchDIBits(
            h_dc,
            0,
            0,
            page_width,
            page_height,
            0,
            0,
            bmp_width,
            bmp_height,
            Some(pixels.as_ptr() as *const _),
            &bmi,
            DIB_RGB_COLORS,
            SRCCOPY,
        );
        if result == 0 {
            return Err(PrinterError::Platform("StretchDIBits failed".into()));
        }
        Ok(())
    }

    fn print_pdf_file(&self, printer_id: &str, file_path: &Path) -> Result<JobId> {
        debug!("[Windows] Printing PDF: {}", file_path.display());

        let pdfium = Pdfium::new(
            Pdfium::bind_to_library(Pdfium::pdfium_platform_library_name())
                .or_else(|_| Pdfium::bind_to_system_library())
                .map_err(|e| {
                    error!("[Windows] PDFium init failed: {:?}", e);
                    PrinterError::Platform(format!("Pdfium init failed: {:?}", e))
                })?,
        );

        let document = pdfium.load_pdf_from_file(file_path, None).map_err(|e| {
            error!("[Windows] Failed to load PDF: {:?}", e);
            PrinterError::Platform(format!("Failed to load PDF: {:?}", e))
        })?;

        let page_count = document.pages().len();
        info!("[Windows] PDF loaded: {} pages", page_count);

        let (h_printer, h_dc, width, height) =
            unsafe { Self::open_printer_dc(printer_id)? };

        let doc_name = file_path
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("Print Job");
        let job_id = unsafe { Self::start_doc(h_dc, h_printer, doc_name)? };

        let mut success = true;
        for page_index in 0..page_count {
            let result = (|| unsafe {
                let page = document.pages().get(page_index).map_err(|e| {
                    PrinterError::Platform(format!("Failed to get page {}: {:?}", page_index, e))
                })?;

                if StartPage(h_dc) <= 0 {
                    return Err(PrinterError::Platform("Failed to start page".into()));
                }

                let bitmap = page
                    .render_with_config(
                        &PdfRenderConfig::new()
                            .set_target_width(width)
                            .set_target_height(height)
                            .rotate_if_landscape(PdfPageRenderRotation::None, false),
                    )
                    .map_err(|e| PrinterError::Platform(format!("Render failed: {:?}", e)))?;

                let bmp_width = bitmap.width() as i32;
                let bmp_height = bitmap.height() as i32;
                let pixels = bitmap.as_rgba_bytes();

                Self::paint_rgba_frame(h_dc, width, height, &pixels, bmp_width, bmp_height)?;

                if EndPage(h_dc) <= 0 {
                    return Err(PrinterError::Platform("Failed to end page".into()));
                }
                debug!("[Windows] Page {} done", page_index);
                Ok(())
            })();

            if result.is_err() {
                error!("[Windows] Error on page {}: {:?}", page_index, result);
                success = false;
                break;
            }
        }

        unsafe {
            if success {
                if EndDoc(h_dc) <= 0 {
                    error!("[Windows] Failed to end document");
                    let _ = DeleteDC(h_dc);
                    let _ = ClosePrinter(h_printer);
                    return Err(PrinterError::PrintFailed("Failed to end document".into()));
                }
            } else {
                warn!("[Windows] Aborting due to page errors");
                let _ = AbortDoc(h_dc);
            }
            let _ = DeleteDC(h_dc);
            let _ = ClosePrinter(h_printer);
        }

        if !success {
            return Err(PrinterError::PrintFailed(
                "Failed to print one or more pages".into(),
            ));
        }

        info!("[Windows] PDF print job completed. OS job id: {}", job_id);
        Ok(JobId::new(job_id.to_string()))
    }

    fn print_image_file(&self, printer_id: &str, file_path: &Path) -> Result<JobId> {
        debug!("[Windows] Printing image: {}", file_path.display());

        let img = image::open(file_path)
            .map_err(|e| {
                error!("[Windows] Failed to load image {:?}: {:?}", file_path, e);
                PrinterError::Platform(format!("Failed to load image: {:?}", e))
            })?
            .into_rgba8();

        let (h_printer, h_dc, page_width, page_height) =
            unsafe { Self::open_printer_dc(printer_id)? };

        let doc_name = file_path
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("Print Job");
        let job_id = unsafe { Self::start_doc(h_dc, h_printer, doc_name)? };

        // Scale the image to fit the printable area while preserving aspect ratio.
        let (img_w, img_h) = (img.width(), img.height());
        let scale = (page_width as f64 / img_w as f64)
            .min(page_height as f64 / img_h as f64);
        let scaled_w = (img_w as f64 * scale).round() as u32;
        let scaled_h = (img_h as f64 * scale).round() as u32;
        let scaled = image::imageops::resize(&img, scaled_w, scaled_h, image::imageops::FilterType::Lanczos3);
        let pixels = scaled.into_raw(); // Vec<u8> RGBA

        let mut success = true;
        let result = (|| unsafe {
            if StartPage(h_dc) <= 0 {
                return Err(PrinterError::Platform("Failed to start page".into()));
            }
            Self::paint_rgba_frame(
                h_dc,
                page_width,
                page_height,
                &pixels,
                scaled_w as i32,
                scaled_h as i32,
            )?;
            if EndPage(h_dc) <= 0 {
                return Err(PrinterError::Platform("Failed to end page".into()));
            }
            Ok(())
        })();

        if result.is_err() {
            error!("[Windows] Image render error: {:?}", result);
            success = false;
        }

        unsafe {
            if success {
                if EndDoc(h_dc) <= 0 {
                    error!("[Windows] Failed to end document");
                    let _ = DeleteDC(h_dc);
                    let _ = ClosePrinter(h_printer);
                    return Err(PrinterError::PrintFailed("Failed to end document".into()));
                }
            } else {
                let _ = AbortDoc(h_dc);
            }
            let _ = DeleteDC(h_dc);
            let _ = ClosePrinter(h_printer);
        }

        if !success {
            return Err(PrinterError::PrintFailed("Failed to print image".into()));
        }

        info!("[Windows] Image print job completed. OS job id: {}", job_id);
        Ok(JobId::new(job_id.to_string()))
    }
}

impl WindowsBackend {
    /// Query the default data type for a printer by reading PRINTER_INFO_2W.pDatatype.
    ///
    /// Returns `None` on any error so the check is always advisory (fail-open).
    ///
    /// Common values:
    ///   "NT EMF 1.008" -- proper GDI driver; converts GDI commands to printer language.
    ///   "RAW"          -- generic/passthrough driver; app must send printer-ready data.
    ///   "XPS_PASS"     -- XPS pipeline driver.
    unsafe fn query_default_datatype(printer_id: &str) -> Option<String> {
        let printer_name_wide: Vec<u16> = printer_id
            .encode_utf16()
            .chain(std::iter::once(0))
            .collect();

        let mut h_printer = PRINTER_HANDLE::default();
        if OpenPrinterW(PCWSTR(printer_name_wide.as_ptr()), &mut h_printer, None).is_err() {
            return None;
        }

        // Two-call pattern: first to get required buffer size.
        let mut needed: u32 = 0;
        let _ = GetPrinterW(h_printer, 2, None, &mut needed);
        if needed == 0 {
            let _ = ClosePrinter(h_printer);
            return None;
        }

        let mut buffer = vec![0u8; needed as usize];
        if GetPrinterW(h_printer, 2, Some(&mut buffer), &mut needed).is_err() {
            let _ = ClosePrinter(h_printer);
            return None;
        }

        let info = (buffer.as_ptr() as *const PRINTER_INFO_2W).read();
        let datatype = if !info.pDatatype.is_null() {
            info.pDatatype.to_string().ok()
        } else {
            None
        };

        let _ = ClosePrinter(h_printer);
        datatype
    }

    /// Check whether the printer driver is compatible with GDI rendering.
    ///
    /// A "RAW" default data type means the driver is a passthrough; it cannot
    /// convert GDI commands into the printer's native language.  This causes
    /// garbled output when we render PDFs/images via StretchDIBits.
    ///
    /// Returns `Err(DriverIncompatible)` for confirmed RAW drivers so the error
    /// propagates back to PCS with an actionable message.  Returns `Ok(())` for
    /// anything else (including failures to query -- fail-open).
    fn check_driver_compatibility(printer_id: &str) -> Result<()> {
        let datatype = unsafe { Self::query_default_datatype(printer_id) };

        match datatype.as_deref() {
            Some(dt) if dt.eq_ignore_ascii_case("RAW") => {
                // Query driver name for a better error message, and to distinguish
                // genuine pass-through drivers (e.g. Zebra ZPL) from Windows virtual
                // printers (Microsoft Print to PDF, XPS Document Writer) which also
                // report RAW but work fine with GDI via an internal XPS shim.
                let driver_name = unsafe {
                    let printer_name_wide: Vec<u16> = printer_id
                        .encode_utf16()
                        .chain(std::iter::once(0))
                        .collect();
                    let mut h_printer = PRINTER_HANDLE::default();
                    let driver_name = if OpenPrinterW(
                        PCWSTR(printer_name_wide.as_ptr()),
                        &mut h_printer,
                        None,
                    )
                    .is_ok()
                    {
                        let mut needed: u32 = 0;
                        let _ = GetPrinterW(h_printer, 2, None, &mut needed);
                        let mut buf = vec![0u8; needed as usize];
                        let name = if needed > 0
                            && GetPrinterW(h_printer, 2, Some(&mut buf), &mut needed).is_ok()
                        {
                            let info = (buf.as_ptr() as *const PRINTER_INFO_2W).read();
                            if !info.pDriverName.is_null() {
                                info.pDriverName.to_string().unwrap_or_default()
                            } else {
                                String::new()
                            }
                        } else {
                            String::new()
                        };
                        let _ = ClosePrinter(h_printer);
                        name
                    } else {
                        String::new()
                    };
                    driver_name
                };

                // Microsoft virtual printers (Print to PDF, XPS Document Writer)
                // report RAW but work with GDI via Windows' internal XPS shim.
                let is_ms_virtual = driver_name.to_ascii_lowercase().contains("microsoft")
                    || printer_id.to_ascii_lowercase().contains("microsoft");
                if is_ms_virtual {
                    debug!(
                        "[Windows] Driver '{}' reports RAW but is a Microsoft virtual printer -- skipping incompatibility check",
                        driver_name
                    );
                    return Ok(());
                }

                let msg = if driver_name.is_empty() {
                    format!(
                        "Printer '{}' uses a generic RAW driver (data type: RAW). \
                         Install the native driver for this printer model to enable \
                         correct GDI rendering.",
                        printer_id
                    )
                } else {
                    format!(
                        "Driver '{}' for printer '{}' has data type RAW. \
                         Generic/universal RAW drivers cannot convert GDI output to \
                         the printer's native language. Replace it with the native \
                         driver (e.g. the vendor-supplied model-specific driver).",
                        driver_name, printer_id
                    )
                };
                error!("[Windows] {}", msg);
                Err(PrinterError::DriverIncompatible(msg))
            }
            Some(dt) => {
                debug!("[Windows] Driver data type: {}", dt);
                Ok(())
            }
            None => {
                // Could not determine -- fail open, let the print attempt proceed.
                warn!("[Windows] Could not query driver data type for '{}' -- proceeding anyway", printer_id);
                Ok(())
            }
        }
    }
}

impl PrinterOperations for WindowsBackend {
    fn print_file(&self, printer_id: &str, file_path: &Path, mime_type: &str) -> Result<JobId> {
        info!(
            "[Windows] print_file() | printer=\"{}\" mime={} file={}",
            printer_id,
            mime_type,
            file_path.display()
        );

        if !file_path.exists() {
            error!("[Windows] File not found: {}", file_path.display());
            return Err(PrinterError::Io(std::io::Error::new(
                std::io::ErrorKind::NotFound,
                format!("File not found: {}", file_path.display()),
            )));
        }

        if !Self::printer_exists(printer_id) {
            error!("[Windows] Printer not found: {}", printer_id);
            return Err(PrinterError::NotFound(printer_id.to_string()));
        }

        // For GDI-rendered formats (PDF and images) verify the driver can
        // handle GDI output.  Label formats are sent via a different path
        // and don't go through GDI, so skip the check for them.
        match mime_type {
            "application/pdf" | "image/png" | "image/jpeg" => {
                Self::check_driver_compatibility(printer_id)?;
            }
            _ => {}
        }

        match mime_type {
            "image/png" | "image/jpeg" => self.print_image_file(printer_id, file_path),
            _ => self.print_pdf_file(printer_id, file_path),
        }
    }
}
