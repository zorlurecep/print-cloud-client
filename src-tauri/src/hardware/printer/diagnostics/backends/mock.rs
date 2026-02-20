// hardware/printer/diagnostics/backends/mock.rs

use super::super::traits::DiagnosticsCollector;
use super::super::types::*;
use chrono::Utc;
use std::path::PathBuf;
use tracing::info;

/// Mock diagnostics collector for testing
pub struct MockDiagnosticsCollector {
    output_dir: PathBuf,
}

impl MockDiagnosticsCollector {
    pub fn new(output_dir: PathBuf) -> Self {
        info!("[Diagnostics] Mock diagnostics collector initialized");
        Self { output_dir }
    }
}

impl DiagnosticsCollector for MockDiagnosticsCollector {
    fn collect(&self) -> Result<DiagnosticsSnapshot, String> {
        info!("[Diagnostics] Mock: Collecting diagnostics");

        Ok(DiagnosticsSnapshot {
            metadata: DiagnosticsMetadata {
                version: "1.0-mock".to_string(),
                timestamp: Utc::now(),
                collection_duration_ms: 0,
                hostname: "mock-host".to_string(),
            },
            system: SystemInfo {
                os_name: "MockOS".to_string(),
                os_version: "1.0".to_string(),
                kernel_version: "1.0.0".to_string(),
                architecture: "mock64".to_string(),
                username: "mockuser".to_string(),
            },
            printers: vec![PrinterDiagnostics {
                basic: BasicPrinterInfo {
                    name: "Mock Printer".to_string(),
                    state: "idle".to_string(),
                    state_message: "Ready".to_string(),
                    is_default: true,
                    is_accepting_jobs: true,
                    make_and_model: "Mock Printer 3000".to_string(),
                    location: "Test Lab".to_string(),
                    info: "Mock printer for testing".to_string(),
                },
                connection: ConnectionInfo {
                    device_uri: "mock://printer".to_string(),
                    protocol: "mock".to_string(),
                    host: None,
                    port: None,
                    is_network: false,
                    is_local: true,
                },
                driver: DriverInfo {
                    name: "Mock Driver".to_string(),
                    manufacturer: "Mock Corp".to_string(),
                    model_name: "MP3000".to_string(),
                    version: Some("1.0".to_string()),
                    driver_type: "PostScript".to_string(),
                    driver_path: None,
                    filter_chain: vec![
                        "application/vnd.cups-postscript 0 mock_filter".to_string(),
                    ],
                },
                capabilities: PrinterCapabilities {
                    paper_sizes: vec!["Letter".to_string(), "A4".to_string()],
                    supports_color: true,
                    color_modes: vec!["Color".to_string(), "Grayscale".to_string()],
                    supports_duplex: true,
                    duplex_modes: vec!["DuplexNoTumble".to_string()],
                    resolutions: vec!["600dpi".to_string()],
                    media_types: vec!["Plain".to_string()],
                },
                configuration: vec![("PageSize".to_string(), "Letter".to_string())]
                    .into_iter()
                    .collect(),
            }],
        })
    }

    fn save(&self, snapshot: &DiagnosticsSnapshot) -> Result<PathBuf, String> {
        info!("[Diagnostics] Mock: Saving diagnostics (not actually saving)");
        let timestamp = snapshot.metadata.timestamp.format("%Y%m%d_%H%M%S");
        let filename = format!("diagnostics_{}.json", timestamp);
        Ok(self.output_dir.join(filename))
    }

    fn diagnostics_output_dir(&self) -> &PathBuf {
        &self.output_dir
    }
}
