// hardware/printer/diagnostics/backends/macos.rs

use super::super::traits::DiagnosticsCollector as DiagnosticsCollectorTrait;
use super::super::types::*;
use chrono::Utc;
use cups_rs::{enum_destinations, Destination};
use std::collections::HashMap;
use std::fs;
use std::path::PathBuf;
use std::time::Instant;
use tracing::{debug, error, info, warn};

/// Diagnostics collector for macOS
pub struct MacOSDiagnosticsCollector {
    /// Path to save diagnostics
    output_dir: PathBuf,
}

impl MacOSDiagnosticsCollector {
    /// Create a new diagnostics collector
    pub fn new(output_dir: PathBuf) -> Self {
        info!("[Diagnostics] MacOS diagnostics collector initialized");
        Self { output_dir }
    }

    /// Collect system information
    fn collect_system_info(&self) -> Result<SystemInfo, String> {
        debug!("[Diagnostics] Collecting system information");

        let username = std::env::var("USER").unwrap_or_else(|_| "unknown".to_string());

        Ok(SystemInfo {
            os_name: sysinfo::System::name().unwrap_or_else(|| "Unknown".to_string()),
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
            Ok(destinations) => {
                info!(
                    "[Diagnostics] Found {} printers to diagnose",
                    destinations.len()
                );
                for dest in destinations {
                    match self.collect_single_printer_diagnostics(&dest) {
                        Ok(diag) => diagnostics.push(diag),
                        Err(err) => {
                            error!(
                                "[Diagnostics] Failed to collect diagnostics for {}: {}",
                                dest.name, err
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
    fn enumerate_printers() -> Result<Vec<Destination>, String> {
        let mut destinations = Vec::new();

        enum_destinations(
            0, // All printers
            0,
            None,
            0,
            0,
            &mut |_: u32, dest: &Destination, dests: &mut Vec<Destination>| {
                dests.push(dest.clone());
                true
            },
            &mut destinations,
        )
        .map_err(|e| format!("CUPS enumeration failed: {:?}", e))?;

        Ok(destinations)
    }

    /// Collect diagnostics for a single printer
    fn collect_single_printer_diagnostics(
        &self,
        dest: &Destination,
    ) -> Result<PrinterDiagnostics, String> {
        debug!("[Diagnostics] Collecting diagnostics for: {}", dest.name);

        let basic = self.collect_basic_info(dest);
        let connection = self.parse_connection_info(dest);
        let driver = self.extract_driver_info(dest);
        let capabilities = self.extract_capabilities(dest);
        let configuration = self.collect_configuration(dest);

        Ok(PrinterDiagnostics {
            basic,
            connection,
            driver,
            capabilities,
            configuration,
        })
    }

    /// Collect basic printer information
    fn collect_basic_info(&self, dest: &Destination) -> BasicPrinterInfo {
        let options: HashMap<String, String> = dest
            .options
            .iter()
            .map(|(k, v)| (k.clone(), v.clone()))
            .collect();

        let state = format!("{:?}", dest.state());

        BasicPrinterInfo {
            name: dest.name.clone(),
            state: state.to_lowercase(),
            state_message: options
                .get("printer-state-message")
                .cloned()
                .unwrap_or_default(),
            is_default: dest.is_default,
            is_accepting_jobs: options
                .get("printer-is-accepting-jobs")
                .map(|v| v == "true")
                .unwrap_or(true),
            make_and_model: options
                .get("printer-make-and-model")
                .cloned()
                .unwrap_or_default(),
            location: options.get("printer-location").cloned().unwrap_or_default(),
            info: options.get("printer-info").cloned().unwrap_or_default(),
        }
    }

    /// Parse connection information from device URI
    fn parse_connection_info(&self, dest: &Destination) -> ConnectionInfo {
        let device_uri = dest
            .options
            .iter()
            .find(|(k, _)| k.as_str() == "device-uri")
            .map(|(_, v)| v.clone())
            .unwrap_or_default();

        let protocol = device_uri
            .split("://")
            .next()
            .unwrap_or("unknown")
            .to_string();

        let is_network = matches!(
            protocol.as_str(),
            "ipp" | "ipps" | "http" | "https" | "socket" | "lpd" | "dnssd"
        );

        let is_local = matches!(protocol.as_str(), "usb" | "file" | "parallel");

        let (host, port) = if is_network {
            Self::parse_network_uri(&device_uri)
        } else {
            (None, None)
        };

        ConnectionInfo {
            device_uri,
            protocol,
            host,
            port,
            is_network,
            is_local,
        }
    }

    /// Parse host and port from network URI
    fn parse_network_uri(uri: &str) -> (Option<String>, Option<u16>) {
        // Parse URIs like: ipp://hostname:631/printers/name
        if let Some(after_protocol) = uri.split("://").nth(1) {
            if let Some(host_port) = after_protocol.split('/').next() {
                let parts: Vec<&str> = host_port.split(':').collect();
                let host = parts.first().map(|h| h.to_string());
                let port = parts
                    .get(1)
                    .and_then(|p| p.parse::<u16>().ok())
                    .or(Some(631)); // Default IPP port
                return (host, port);
            }
        }
        (None, None)
    }

    /// Extract driver information from CUPS destination
    fn extract_driver_info(&self, dest: &Destination) -> DriverInfo {
        let options: HashMap<String, String> = dest
            .options
            .iter()
            .map(|(k, v)| (k.clone(), v.clone()))
            .collect();

        let make_and_model = options
            .get("printer-make-and-model")
            .cloned()
            .unwrap_or_else(|| "Unknown".to_string());

        // Try to extract manufacturer from make_and_model
        let manufacturer = make_and_model
            .split_whitespace()
            .next()
            .unwrap_or("Unknown")
            .to_string();

        // PPD path (macOS specific, but useful for debugging)
        let ppd_path = format!("/etc/cups/ppd/{}.ppd", dest.name);
        let driver_path = if std::path::Path::new(&ppd_path).exists() {
            Some(ppd_path.clone())
        } else {
            None
        };

        // Parse PPD file for version and filter chain
        let (version, filter_chain) = if let Some(ref path) = driver_path {
            Self::parse_ppd_file(path)
        } else {
            (None, Vec::new())
        };

        // Determine driver type from make_and_model or other hints
        let driver_type = if make_and_model.to_lowercase().contains("postscript")
            || make_and_model.to_lowercase().contains("ps")
        {
            "PostScript".to_string()
        } else if make_and_model.to_lowercase().contains("pcl") {
            "PCL".to_string()
        } else if make_and_model.to_lowercase().contains("airprint") {
            "AirPrint".to_string()
        } else {
            "Unknown".to_string()
        };

        DriverInfo {
            name: make_and_model.clone(),
            manufacturer,
            model_name: make_and_model,
            version,
            driver_type,
            driver_path,
            filter_chain,
        }
    }

    /// Parse PPD file to extract version and filter chain
    fn parse_ppd_file(ppd_path: &str) -> (Option<String>, Vec<String>) {
        let mut version = None;
        let mut filter_chain = Vec::new();

        match fs::read_to_string(ppd_path) {
            Ok(content) => {
                for line in content.lines() {
                    let trimmed = line.trim();

                    // Extract FileVersion (e.g., *FileVersion: "8.4506")
                    if trimmed.starts_with("*FileVersion:") {
                        version = trimmed
                            .split(':')
                            .nth(1)
                            .map(|v| v.trim().trim_matches('"').to_string());
                    }

                    // Extract cupsFilter (e.g., *cupsFilter: "application/vnd.cups-postscript 0 kyofilter_F")
                    if trimmed.starts_with("*cupsFilter:") || trimmed.starts_with("*cupsFilter2:") {
                        if let Some(filter_spec) = trimmed.split(':').nth(1) {
                            let filter = filter_spec.trim().trim_matches('"').to_string();
                            if !filter.is_empty() {
                                filter_chain.push(filter);
                            }
                        }
                    }
                }
            }
            Err(e) => {
                warn!("[Diagnostics] Failed to read PPD file {}: {}", ppd_path, e);
            }
        }

        (version, filter_chain)
    }

    /// Extract printer capabilities
    fn extract_capabilities(&self, dest: &Destination) -> PrinterCapabilities {
        let mut capabilities = PrinterCapabilities {
            paper_sizes: Vec::new(),
            supports_color: false,
            color_modes: Vec::new(),
            supports_duplex: false,
            duplex_modes: Vec::new(),
            resolutions: Vec::new(),
            media_types: Vec::new(),
        };

        // Extract from destination options
        for (key, value) in &dest.options {
            match key.as_str() {
                "media-supported" | "PageSize" => {
                    if !capabilities.paper_sizes.contains(value) {
                        capabilities.paper_sizes.push(value.clone());
                    }
                }
                "ColorModel" | "print-color-mode" => {
                    if !capabilities.color_modes.contains(value) {
                        capabilities.color_modes.push(value.clone());
                    }
                    if value.to_lowercase().contains("color") {
                        capabilities.supports_color = true;
                    }
                }
                "Duplex" | "sides" => {
                    if !capabilities.duplex_modes.contains(value) {
                        capabilities.duplex_modes.push(value.clone());
                    }
                    if value != "one-sided" && value != "None" {
                        capabilities.supports_duplex = true;
                    }
                }
                "Resolution" | "printer-resolution" => {
                    if !capabilities.resolutions.contains(value) {
                        capabilities.resolutions.push(value.clone());
                    }
                }
                "MediaType" | "media-type" => {
                    if !capabilities.media_types.contains(value) {
                        capabilities.media_types.push(value.clone());
                    }
                }
                _ => {}
            }
        }

        capabilities
    }

    /// Collect current printer configuration
    fn collect_configuration(&self, dest: &Destination) -> HashMap<String, String> {
        dest.options
            .iter()
            .map(|(k, v)| (k.clone(), v.clone()))
            .collect()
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
impl DiagnosticsCollectorTrait for MacOSDiagnosticsCollector {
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
