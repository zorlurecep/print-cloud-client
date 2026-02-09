use crate::hardware::printer::{
    JobId, PrinterDiscovery, PrinterError, PrinterInfo, PrinterOperations, PrinterState, Result,
};
use pdfium_render::prelude::*;
use std::collections::hash_map::DefaultHasher;
use std::collections::HashMap;
use std::hash::{Hash, Hasher};
use std::path::Path;
use windows::core::PCWSTR;
use windows::Win32::{
    Foundation::*,
    Graphics::{Gdi::*, Printing::*},
    Storage::Xps::*,
};

pub struct WindowsBackend;

impl WindowsBackend {
    pub fn new() -> Self {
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

                let (state, message) = if (info.Status
                    & (PRINTER_STATUS_PAUSED | PRINTER_STATUS_OFFLINE | PRINTER_STATUS_ERROR))
                    != 0
                {
                    (PrinterState::Stopped, "Stopped/Offline")
                } else if (info.Status & (PRINTER_STATUS_PRINTING | PRINTER_STATUS_BUSY)) != 0 {
                    (PrinterState::Processing, "Processing")
                } else {
                    (PrinterState::Idle, "Ready")
                };

                let mut options = HashMap::new();
                if !location.is_empty() {
                    options.insert("location".to_string(), location);
                }
                if !comment.is_empty() {
                    options.insert("comment".to_string(), comment);
                }

                printers.push(PrinterInfo {
                    name,
                    is_default: (info.Attributes & PRINTER_ATTRIBUTE_DEFAULT) != 0,
                    state,
                    state_message: message.to_string(),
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

        Ok(printers)
    }

    fn printer_exists(printer_id: &str) -> bool {
        Self::list_local_printers()
            .ok()
            .map(|printers| {
                printers
                    .iter()
                    .any(|p| p.id() == printer_id || p.name == printer_id)
            })
            .unwrap_or(false)
    }
}

impl PrinterDiscovery for WindowsBackend {
    fn list_printers(&self) -> Result<Vec<PrinterInfo>> {
        Self::list_local_printers()
    }

    fn find_by_name(&self, name: &str) -> Result<Option<PrinterInfo>> {
        Ok(Self::list_local_printers()?
            .into_iter()
            .find(|p| p.name == name))
    }
}

impl PrinterOperations for WindowsBackend {
    fn print_file(&self, printer_id: &str, pdf_path: &Path) -> Result<JobId> {
        // Validate file exists
        if !pdf_path.exists() {
            return Err(PrinterError::Io(std::io::Error::new(
                std::io::ErrorKind::NotFound,
                format!("File not found: {}", pdf_path.display()),
            )));
        }

        // Validate printer exists
        if !Self::printer_exists(printer_id) {
            return Err(PrinterError::NotFound(printer_id.to_string()));
        }

        // Initialize pdfium
        let pdfium = Pdfium::bind_to_library(Pdfium::pdfium_platform_library_name())
            .or_else(|_| Pdfium::bind_to_system_library())
            .map_err(|e| PrinterError::Platform(format!("Pdfium init failed: {:?}", e)))?;

        let pdfium = Pdfium::new(pdfium);

        // Load PDF
        let document = pdfium
            .load_pdf_from_file(pdf_path, None)
            .map_err(|e| PrinterError::Platform(format!("Failed to load PDF: {:?}", e)))?;

        let page_count = document.pages().len();

        // Open printer and create DC
        let (h_printer, h_dc) = unsafe {
            let printer_name_wide: Vec<u16> = printer_id
                .encode_utf16()
                .chain(std::iter::once(0))
                .collect();

            let mut h_printer = PRINTER_HANDLE::default();
            let result = OpenPrinterW(PCWSTR(printer_name_wide.as_ptr()), &mut h_printer, None);

            if !result.is_ok() {
                return Err(PrinterError::NotFound(printer_id.to_string()));
            }

            let h_dc = CreateDCW(None, PCWSTR(printer_name_wide.as_ptr()), None, None);

            if h_dc.is_invalid() {
                let _ = ClosePrinter(h_printer);
                return Err(PrinterError::Platform("Failed to create DC".into()));
            }

            (h_printer, h_dc)
        };

        // Get printer capabilities
        let (width, height) = unsafe {
            (
                GetDeviceCaps(Some(h_dc), HORZRES),
                GetDeviceCaps(Some(h_dc), VERTRES),
            )
        };

        // Start print job
        let job_id = unsafe {
            let doc_name = pdf_path
                .file_name()
                .and_then(|n| n.to_str())
                .unwrap_or("Print Job");

            let doc_name_wide: Vec<u16> =
                doc_name.encode_utf16().chain(std::iter::once(0)).collect();

            let doc_info = DOCINFOW {
                cbSize: std::mem::size_of::<DOCINFOW>() as i32,
                lpszDocName: PCWSTR(doc_name_wide.as_ptr()),
                lpszOutput: PCWSTR::null(),
                lpszDatatype: PCWSTR::null(),
                fwType: 0,
            };

            let job_id = StartDocW(h_dc, &doc_info);
            if job_id <= 0 {
                let _ = DeleteDC(h_dc);
                let _ = ClosePrinter(h_printer);
                return Err(PrinterError::PrintFailed("Failed to start document".into()));
            }

            job_id
        };

        // Print each page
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
                    .map_err(|e| {
                        PrinterError::Platform(format!("Failed to render page: {:?}", e))
                    })?;

                let bmp_width = bitmap.width() as i32;
                let bmp_height = bitmap.height() as i32;
                let pixels = bitmap.as_rgba_bytes();

                let mut bmi = BITMAPINFO {
                    bmiHeader: BITMAPINFOHEADER {
                        biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                        biWidth: bmp_width,
                        biHeight: -bmp_height,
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
                    width,
                    height,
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
                    return Err(PrinterError::Platform("Failed to paint bitmap".into()));
                }

                if EndPage(h_dc) <= 0 {
                    return Err(PrinterError::Platform("Failed to end page".into()));
                }

                Ok(())
            })();

            if result.is_err() {
                success = false;
                break;
            }
        }

        // End or abort
        unsafe {
            if success {
                if EndDoc(h_dc) <= 0 {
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
            return Err(PrinterError::PrintFailed(
                "Failed to print one or more pages".into(),
            ));
        }

        Ok(JobId::new(job_id.to_string()))
    }
}
