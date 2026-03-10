// hardware/printer/diagnostics/backends/windows.rs

use super::super::traits::DiagnosticsCollector as DiagnosticsCollectorTrait;
use super::super::types::*;
use chrono::Utc;
use std::collections::HashMap;
use std::fs;
use std::path::PathBuf;
use std::time::Instant;
use tracing::{debug, error, info, warn};
use windows::core::PCWSTR;
use windows::Win32::Graphics::Gdi::{
    CreateDCW, DeleteDC, GetDeviceCaps, BITSPIXEL, HORZRES, LOGPIXELSX, LOGPIXELSY, NUMCOLORS,
    VERTRES,
};
use windows::Win32::Graphics::Printing::{
    ClosePrinter, EnumPrintersW, GetPrinterW, OpenPrinterW, PRINTER_ENUM_LOCAL, PRINTER_HANDLE,
    PRINTER_INFO_2W,
};

/// Diagnostics collector for Windows
pub struct WindowsDiagnosticsCollector {
    /// Path to save diagnostics
    output_dir: PathBuf,
}

impl WindowsDiagnosticsCollector {
    /// Create a new diagnostics collector
    pub fn new(output_dir: PathBuf) -> Self {
        info!("[Diagnostics] Windows diagnostics collector initialized");
        Self { output_dir }
    }

    /// Collect system information
    fn collect_system_info(&self) -> Result<SystemInfo, String> {
        debug!("[Diagnostics] Collecting system information");

        let username = std::env::var("USERNAME").unwrap_or_else(|_| "unknown".to_string());

        Ok(SystemInfo {
            os_name: sysinfo::System::name().unwrap_or_else(|| "Windows".to_string()),
            os_version: sysinfo::System::os_version().unwrap_or_else(|| "Unknown".to_string()),
            kernel_version: sysinfo::System::kernel_version()
                .unwrap_or_else(|| "Unknown".to_string()),
            architecture: std::env::consts::ARCH.to_string(),
            username,
        })
    }

    /// Collect diagnostics for all printers
    fn collect_printer_diagnostics(&self) -> Vec<PrinterDiagnostics> {
        debug!("[Diagnostics] Collecting printer diagnostics");

        let mut diagnostics = Vec::new();

        match Self::enumerate_printers() {
            Ok(printers) => {
                info!(
                    "[Diagnostics] Found {} printers to diagnose",
                    printers.len()
                );
                for printer_name in printers {
                    match self.collect_single_printer_diagnostics(&printer_name) {
                        Ok(diag) => diagnostics.push(diag),
                        Err(err) => {
                            error!(
                                "[Diagnostics] Failed to collect diagnostics for {}: {}",
                                printer_name, err
                            );
                        }
                    }
                }
            }
            Err(err) => {
                error!("[Diagnostics] Failed to enumerate printers: {}", err);
            }
        }

        diagnostics
    }

    /// Enumerate all printers
    fn enumerate_printers() -> Result<Vec<String>, String> {
        unsafe {
            let mut needed: u32 = 0;
            let mut returned: u32 = 0;
            let flags = PRINTER_ENUM_LOCAL;

            // First call to get buffer size
            let _ = EnumPrintersW(
                flags,
                PCWSTR::null(),
                2,
                None,
                &mut needed,
                &mut returned,
            );

            if needed == 0 {
                return Ok(Vec::new());
            }

            // Allocate buffer and get printer list
            let mut buffer = vec![0u8; needed as usize];
            let result = EnumPrintersW(
                flags,
                PCWSTR::null(),
                2,
                Some(&mut buffer),
                &mut needed,
                &mut returned,
            );

            if result.is_err() {
                return Err(format!(
                    "EnumPrintersW failed: {:?}",
                    std::io::Error::last_os_error()
                ));
            }

            let mut printers = Vec::new();
            let info_array = buffer.as_ptr() as *const PRINTER_INFO_2W;

            for i in 0..returned {
                let info = &*info_array.add(i as usize);
                if !info.pPrinterName.is_null() {
                    let name = info.pPrinterName.to_string().unwrap_or_default();
                    if !name.is_empty() {
                        printers.push(name);
                    }
                }
            }

            Ok(printers)
        }
    }

    /// Collect diagnostics for a single printer
    fn collect_single_printer_diagnostics(
        &self,
        printer_name: &str,
    ) -> Result<PrinterDiagnostics, String> {
        debug!(
            "[Diagnostics] Collecting diagnostics for: {}",
            printer_name
        );

        let basic = self.collect_basic_info(printer_name)?;
        let connection = self.parse_connection_info(printer_name)?;
        let driver = self.extract_driver_info(printer_name)?;
        let capabilities = self.extract_capabilities(printer_name)?;
        let configuration = self.collect_configuration(printer_name)?;

        Ok(PrinterDiagnostics {
            basic,
            connection,
            driver,
            capabilities,
            configuration,
        })
    }

    /// Collect basic printer information
    fn collect_basic_info(&self, printer_name: &str) -> Result<BasicPrinterInfo, String> {
        unsafe {
            let mut h_printer = Default::default();
            let printer_name_wide = Self::to_wide_string(printer_name);

            let result = OpenPrinterW(PCWSTR(printer_name_wide.as_ptr()), &mut h_printer, None);
            if result.is_err() {
                return Err(format!(
                    "Failed to open printer: {:?}",
                    std::io::Error::last_os_error()
                ));
            }

            let printer_info = Self::get_printer_info_2(h_printer)?;

            let state = match printer_info.Status {
                0 => "idle",
                1 => "paused",
                2 => "error",
                4 => "pending_deletion",
                8 => "paper_jam",
                16 => "paper_out",
                32 => "manual_feed",
                64 => "paper_problem",
                128 => "offline",
                256 => "io_active",
                512 => "busy",
                1024 => "printing",
                2048 => "output_bin_full",
                4096 => "not_available",
                8192 => "waiting",
                16384 => "processing",
                32768 => "initializing",
                65536 => "warming_up",
                131072 => "toner_low",
                262144 => "no_toner",
                524288 => "page_punt",
                1048576 => "user_intervention",
                2097152 => "out_of_memory",
                4194304 => "door_open",
                _ => "unknown",
            }
            .to_string();

            let is_default = printer_info.Attributes & 0x00000004 != 0; // PRINTER_ATTRIBUTE_DEFAULT

            let info = BasicPrinterInfo {
                name: printer_name.to_string(),
                state,
                state_message: if !printer_info.pComment.is_null() {
                    printer_info.pComment.to_string().unwrap_or_default()
                } else {
                    String::new()
                },
                is_default,
                is_accepting_jobs: printer_info.Attributes & 0x00000001 != 0, // PRINTER_ATTRIBUTE_QUEUED
                make_and_model: if !printer_info.pDriverName.is_null() {
                    printer_info.pDriverName.to_string().unwrap_or_default()
                } else {
                    String::new()
                },
                location: if !printer_info.pLocation.is_null() {
                    printer_info.pLocation.to_string().unwrap_or_default()
                } else {
                    String::new()
                },
                info: if !printer_info.pComment.is_null() {
                    printer_info.pComment.to_string().unwrap_or_default()
                } else {
                    String::new()
                },
            };

            let _ = ClosePrinter(h_printer);

            Ok(info)
        }
    }

    /// Parse connection information
    fn parse_connection_info(&self, printer_name: &str) -> Result<ConnectionInfo, String> {
        unsafe {
            let mut h_printer = Default::default();
            let printer_name_wide = Self::to_wide_string(printer_name);

            let result = OpenPrinterW(PCWSTR(printer_name_wide.as_ptr()), &mut h_printer, None);
            if result.is_err() {
                return Err(format!(
                    "Failed to open printer: {:?}",
                    std::io::Error::last_os_error()
                ));
            }

            let printer_info = Self::get_printer_info_2(h_printer)?;

            let device_uri = if !printer_info.pPortName.is_null() {
                printer_info.pPortName.to_string().unwrap_or_default()
            } else {
                String::new()
            };

            let (protocol, is_network, is_local, host, port) =
                Self::parse_port_name(&device_uri);

            let connection = ConnectionInfo {
                device_uri,
                protocol,
                host,
                port,
                is_network,
                is_local,
            };

            let _ = ClosePrinter(h_printer);

            Ok(connection)
        }
    }

    /// Parse Windows port name to extract connection details
    fn parse_port_name(port_name: &str) -> (String, bool, bool, Option<String>, Option<u16>) {
        let port_upper = port_name.to_uppercase();

        // Network ports
        if port_upper.starts_with("IP_") || port_name.contains(":") {
            // IP_192.168.1.100 or 192.168.1.100:9100
            let host = if port_upper.starts_with("IP_") {
                Some(port_name[3..].to_string())
            } else {
                port_name.split(':').next().map(|s| s.to_string())
            };

            let port = port_name
                .split(':')
                .nth(1)
                .and_then(|p| p.parse::<u16>().ok())
                .or(Some(9100));

            ("TCP/IP".to_string(), true, false, host, port)
        } else if port_upper.starts_with("WSD") {
            // Web Services on Devices
            ("WSD".to_string(), true, false, None, None)
        } else if port_upper.starts_with("HTTP") {
            // HTTP/HTTPS
            let protocol = if port_upper.starts_with("HTTPS") {
                "HTTPS"
            } else {
                "HTTP"
            };
            (protocol.to_string(), true, false, None, None)
        } else if port_upper.starts_with("LPT") || port_upper.starts_with("COM") {
            // Local parallel or serial port
            (
                port_name.to_string(),
                false,
                true,
                None,
                None,
            )
        } else if port_upper.starts_with("USB") {
            // USB printer
            ("USB".to_string(), false, true, None, None)
        } else if port_upper.starts_with("FILE") {
            // Print to file
            ("FILE".to_string(), false, true, None, None)
        } else {
            // Unknown or custom port
            (port_name.to_string(), false, false, None, None)
        }
    }

    /// Extract driver information
    fn extract_driver_info(&self, printer_name: &str) -> Result<DriverInfo, String> {
        unsafe {
            let mut h_printer = Default::default();
            let printer_name_wide = Self::to_wide_string(printer_name);

            let result = OpenPrinterW(PCWSTR(printer_name_wide.as_ptr()), &mut h_printer, None);
            if result.is_err() {
                return Err(format!(
                    "Failed to open printer: {:?}",
                    std::io::Error::last_os_error()
                ));
            }

            let printer_info = Self::get_printer_info_2(h_printer)?;

            let driver_name = if !printer_info.pDriverName.is_null() {
                printer_info.pDriverName.to_string().unwrap_or_default()
            } else {
                "Unknown".to_string()
            };

            let manufacturer = driver_name
                .split_whitespace()
                .next()
                .unwrap_or("Unknown")
                .to_string();

            let driver_type = if driver_name.to_lowercase().contains("postscript")
                || driver_name.to_lowercase().contains("ps")
            {
                "PostScript".to_string()
            } else if driver_name.to_lowercase().contains("pcl") {
                "PCL".to_string()
            } else if driver_name.to_lowercase().contains("xps") {
                "XPS".to_string()
            } else if driver_name.to_lowercase().contains("v4") {
                "v4 Print Driver".to_string()
            } else {
                "GDI".to_string()
            };

            let driver_info = DriverInfo {
                name: driver_name.clone(),
                manufacturer,
                model_name: driver_name.clone(),
                version: None, // Windows doesn't easily expose driver version through this API
                driver_type,
                driver_path: if !printer_info.pDriverName.is_null() {
                    Some(printer_info.pDriverName.to_string().unwrap_or_default())
                } else {
                    None
                },
                filter_chain: Vec::new(), // Not applicable to Windows in the same way
            };

            let _ = ClosePrinter(h_printer);

            Ok(driver_info)
        }
    }

    /// Extract printer capabilities
    fn extract_capabilities(&self, printer_name: &str) -> Result<PrinterCapabilities, String> {
        let mut capabilities = PrinterCapabilities {
            paper_sizes: Vec::new(),
            supports_color: false,
            color_modes: Vec::new(),
            supports_duplex: false,
            duplex_modes: Vec::new(),
            resolutions: Vec::new(),
            media_types: Vec::new(),
        };

        unsafe {
            let printer_name_wide = Self::to_wide_string(printer_name);

            // Create a device context to query capabilities
            let h_dc = CreateDCW(None, PCWSTR(printer_name_wide.as_ptr()), None, None);
            if h_dc.is_invalid() {
                warn!("[Diagnostics] Failed to create DC for printer: {}", printer_name);
                return Ok(capabilities);
            }

            // Check color support using GetDeviceCaps
            let num_colors = GetDeviceCaps(Some(h_dc), NUMCOLORS);
            let bits_pixel = GetDeviceCaps(Some(h_dc), BITSPIXEL);

            if bits_pixel > 1 || num_colors > 2 {
                capabilities.supports_color = true;
                capabilities.color_modes.push("Color".to_string());
                capabilities.color_modes.push("Monochrome".to_string());
            } else {
                capabilities.color_modes.push("Monochrome".to_string());
            }

            // Get basic resolution info
            let x_res = GetDeviceCaps(Some(h_dc), LOGPIXELSX);
            let y_res = GetDeviceCaps(Some(h_dc), LOGPIXELSY);
            if x_res > 0 && y_res > 0 {
                capabilities.resolutions.push(format!("{}x{}dpi", x_res, y_res));
            }

            // Get paper size info
            let width = GetDeviceCaps(Some(h_dc), HORZRES);
            let height = GetDeviceCaps(Some(h_dc), VERTRES);
            if width > 0 && height > 0 {
                // Try to identify common paper sizes based on dimensions
                let aspect_ratio = width as f32 / height as f32;
                if (aspect_ratio - 0.77).abs() < 0.05 {  // ~8.5/11
                    capabilities.paper_sizes.push("Letter".to_string());
                } else if (aspect_ratio - 0.71).abs() < 0.05 {  // A4
                    capabilities.paper_sizes.push("A4".to_string());
                } else {
                    capabilities.paper_sizes.push("Custom".to_string());
                }
            }

            // Basic duplex detection (most modern printers support it)
            // This is a simplified approach - a real implementation would need more sophisticated detection
            capabilities.duplex_modes.push("one-sided".to_string());

            // Clean up
            let _ = DeleteDC(h_dc);
        }

        Ok(capabilities)
    }

    /// Collect current printer configuration
    fn collect_configuration(&self, printer_name: &str) -> Result<HashMap<String, String>, String> {
        let mut config = HashMap::new();

        unsafe {
            let mut h_printer = Default::default();
            let printer_name_wide = Self::to_wide_string(printer_name);

            let result = OpenPrinterW(PCWSTR(printer_name_wide.as_ptr()), &mut h_printer, None);
            if result.is_err() {
                return Ok(config);
            }

            if let Ok(printer_info) = Self::get_printer_info_2(h_printer) {
                config.insert("status".to_string(), printer_info.Status.to_string());
                config.insert("attributes".to_string(), printer_info.Attributes.to_string());
                config.insert("priority".to_string(), printer_info.Priority.to_string());
                config.insert(
                    "default_priority".to_string(),
                    printer_info.DefaultPriority.to_string(),
                );

                if !printer_info.pServerName.is_null() {
                    if let Ok(server_name) = printer_info.pServerName.to_string() {
                        config.insert("server_name".to_string(), server_name);
                    }
                }

                if !printer_info.pShareName.is_null() {
                    if let Ok(share_name) = printer_info.pShareName.to_string() {
                        config.insert("share_name".to_string(), share_name);
                    }
                }
            }

            let _ = ClosePrinter(h_printer);
        }

        Ok(config)
    }

    /// Get PRINTER_INFO_2 structure
    unsafe fn get_printer_info_2(h_printer: PRINTER_HANDLE) -> Result<PRINTER_INFO_2W, String> {
        let mut needed: u32 = 0;

        // First call to get buffer size
        let _ = GetPrinterW(h_printer, 2, None, &mut needed);

        if needed == 0 {
            return Err("Failed to get printer info size".to_string());
        }

        // Allocate buffer and get printer info
        let mut buffer = vec![0u8; needed as usize];
        let result = GetPrinterW(h_printer, 2, Some(&mut buffer), &mut needed);

        if result.is_err() {
            return Err(format!(
                "GetPrinterW failed: {:?}",
                std::io::Error::last_os_error()
            ));
        }

        let info = (buffer.as_ptr() as *const PRINTER_INFO_2W).read();
        Ok(info)
    }

    /// Convert string to wide string (UTF-16)
    fn to_wide_string(s: &str) -> Vec<u16> {
        s.encode_utf16().chain(std::iter::once(0)).collect()
    }

    /// Clean up old diagnostics files, keeping only the most recent N files
    fn cleanup_old_diagnostics(&self, keep_count: usize) {
        if let Ok(entries) = fs::read_dir(&self.output_dir) {
            let mut files: Vec<_> = entries
                .filter_map(|e| e.ok())
                .filter(|e| {
                    e.path()
                        .file_name()
                        .and_then(|n| n.to_str())
                        .map(|n| n.starts_with("diagnostics_") && n.ends_with(".json"))
                        .unwrap_or(false)
                })
                .collect();

            // Sort by modified time (newest first)
            files.sort_by(|a, b| {
                let time_a = a.metadata().and_then(|m| m.modified()).ok();
                let time_b = b.metadata().and_then(|m| m.modified()).ok();
                time_b.cmp(&time_a)
            });

            // Delete files beyond keep_count
            for file in files.iter().skip(keep_count) {
                if let Err(e) = fs::remove_file(file.path()) {
                    warn!(
                        "[Diagnostics] Failed to delete old diagnostics file: {}",
                        e
                    );
                }
            }
        }
    }
}

// Implement the DiagnosticsCollector trait
impl DiagnosticsCollectorTrait for WindowsDiagnosticsCollector {
    fn collect(&self) -> Result<DiagnosticsSnapshot, String> {
        info!("[Diagnostics] Starting diagnostics collection");
        let start = Instant::now();

        let hostname = hostname::get()
            .map(|h| h.to_string_lossy().to_string())
            .unwrap_or_else(|_| "unknown".to_string());

        let system = self.collect_system_info()?;
        let printers = self.collect_printer_diagnostics();

        let duration = start.elapsed();

        let snapshot = DiagnosticsSnapshot {
            metadata: DiagnosticsMetadata {
                version: "1.0".to_string(),
                timestamp: Utc::now(),
                collection_duration_ms: duration.as_millis() as u64,
                hostname,
            },
            system,
            printers,
        };

        info!(
            "[Diagnostics] Collection complete in {}ms",
            duration.as_millis()
        );

        Ok(snapshot)
    }

    fn save(&self, snapshot: &DiagnosticsSnapshot) -> Result<PathBuf, String> {
        // Create output directory if it doesn't exist
        fs::create_dir_all(&self.output_dir)
            .map_err(|e| format!("Failed to create output directory: {}", e))?;

        // Generate filename with timestamp
        let timestamp = snapshot.metadata.timestamp.format("%Y%m%d_%H%M%S");
        let filename = format!("diagnostics_{}.json", timestamp);
        let filepath = self.output_dir.join(filename);

        // Serialize to JSON with pretty printing
        let json = serde_json::to_string_pretty(snapshot)
            .map_err(|e| format!("Failed to serialize diagnostics: {}", e))?;

        // Write to file
        fs::write(&filepath, json)
            .map_err(|e| format!("Failed to write diagnostics file: {}", e))?;

        info!("[Diagnostics] Saved diagnostics to: {}", filepath.display());

        // Clean up old diagnostics files (keep last 10)
        self.cleanup_old_diagnostics(10);

        Ok(filepath)
    }

    fn diagnostics_output_dir(&self) -> &PathBuf {
        &self.output_dir
    }
}
