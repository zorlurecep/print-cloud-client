// hardware/printer/backends/mock.rs

use crate::hardware::printer::{
    JobId, PrinterDiscovery, PrinterError, PrinterInfo, PrinterOperations, PrinterState, Result,
};
use std::collections::HashMap;
use std::path::Path;
use std::sync::atomic::{AtomicU32, Ordering};
use tracing::{info, warn};

/// Counter for generating unique job IDs
static JOB_COUNTER: AtomicU32 = AtomicU32::new(1000);

/// Mock printer backend for UI development and testing.
///
/// Returns fake printer data and logs all operations.
/// Does not interact with actual printers.
pub struct MockBackend;

impl MockBackend {
    pub fn new() -> Self {
        info!("[MockBackend] Mock printer backend initialized");
        Self
    }

    /// Generate fake printers for testing
    fn get_mock_printers() -> Vec<PrinterInfo> {
        vec![
            PrinterInfo {
                name: "Mock Office Printer".to_string(),
                is_default: true,
                state: PrinterState::Idle,
                state_message: "Ready to print".to_string(),
                is_accepting_jobs: true,
                make_and_model: "Mock Printer Model 3000".to_string(),
                device_uri: "mock://office-printer".to_string(),
                uuid: Some("mock-uuid-001".to_string()),
                is_discovered: true,
                is_temporary: false,
                is_local: true,
                options: HashMap::new(),
            },
            PrinterInfo {
                name: "Mock Network Printer".to_string(),
                is_default: false,
                state: PrinterState::Idle,
                state_message: "Ready".to_string(),
                is_accepting_jobs: true,
                make_and_model: "Mock Network Printer Pro".to_string(),
                device_uri: "mock://network-printer".to_string(),
                uuid: Some("mock-uuid-002".to_string()),
                is_discovered: true,
                is_temporary: false,
                is_local: false,
                options: {
                    let mut opts = HashMap::new();
                    opts.insert("ColorModel".to_string(), "RGB".to_string());
                    opts.insert("Duplex".to_string(), "DuplexNoTumble".to_string());
                    opts
                },
            },
            PrinterInfo {
                name: "Mock Color Printer".to_string(),
                is_default: false,
                state: PrinterState::Processing,
                state_message: "Printing document...".to_string(),
                is_accepting_jobs: true,
                make_and_model: "Mock ColorJet 5000".to_string(),
                device_uri: "mock://color-printer".to_string(),
                uuid: Some("mock-uuid-003".to_string()),
                is_discovered: true,
                is_temporary: false,
                is_local: true,
                options: {
                    let mut opts = HashMap::new();
                    opts.insert("ColorModel".to_string(), "CMYK".to_string());
                    opts.insert("Resolution".to_string(), "600dpi".to_string());
                    opts
                },
            },
            PrinterInfo {
                name: "Mock Offline Printer".to_string(),
                is_default: false,
                state: PrinterState::Stopped,
                state_message: "Printer is offline".to_string(),
                is_accepting_jobs: false,
                make_and_model: "Mock Printer Basic".to_string(),
                device_uri: "mock://offline-printer".to_string(),
                uuid: Some("mock-uuid-004".to_string()),
                is_discovered: false,
                is_temporary: true,
                is_local: true,
                options: HashMap::new(),
            },
            PrinterInfo {
                name: "Mock Error Printer".to_string(),
                is_default: false,
                state: PrinterState::Stopped,
                state_message: "Paper jam - please clear".to_string(),
                is_accepting_jobs: false,
                make_and_model: "Mock Printer Standard".to_string(),
                device_uri: "mock://error-printer".to_string(),
                uuid: Some("mock-uuid-005".to_string()),
                is_discovered: true,
                is_temporary: false,
                is_local: true,
                options: HashMap::new(),
            },
        ]
    }
}

impl PrinterDiscovery for MockBackend {
    fn list_printers(&self) -> Result<Vec<PrinterInfo>> {
        info!("[MockBackend] list_printers() called");

        let printers = Self::get_mock_printers();

        info!("[MockBackend] Returning {} mock printers", printers.len());
        for printer in &printers {
            info!(
                "[MockBackend]   - {} (uuid: {}, state: {:?})",
                printer.name,
                printer.uuid.as_ref().unwrap_or(&"none".to_string()),
                printer.state
            );
        }

        Ok(printers)
    }

    fn find_by_name(&self, name: &str) -> Result<Option<PrinterInfo>> {
        info!("[MockBackend] find_by_name() called: {}", name);

        let printers = Self::get_mock_printers();
        let found = printers.into_iter().find(|p| p.name == name);

        match &found {
            Some(printer) => {
                info!(
                    "[MockBackend] Found printer: {} (uuid: {})",
                    printer.name,
                    printer.uuid.as_ref().unwrap_or(&"none".to_string())
                );
            }
            None => {
                info!("[MockBackend] Printer not found: {}", name);
            }
        }

        Ok(found)
    }
}

impl PrinterOperations for MockBackend {
    fn print_file(&self, printer_id: &str, pdf_path: &Path) -> Result<JobId> {
        info!("[MockBackend] print_file() called");
        info!("[MockBackend]   Printer ID: {}", printer_id);
        info!("[MockBackend]   PDF Path: {}", pdf_path.display());

        // Check if printer exists
        let printers = Self::get_mock_printers();
        let printer = printers
            .iter()
            .find(|p| p.id() == printer_id || p.name == printer_id)
            .ok_or_else(|| {
                warn!("[MockBackend] Printer not found: {}", printer_id);
                PrinterError::NotFound(printer_id.to_string())
            })?;

        // Simulate different behaviors based on printer state
        match printer.state {
            PrinterState::Stopped => {
                warn!(
                    "[MockBackend] Print failed: Printer '{}' is stopped: {}",
                    printer.name,
                    printer.state_message
                );
                return Err(PrinterError::PrintFailed(format!(
                    "Printer is stopped: {}",
                    printer.state_message
                )));
            }
            PrinterState::Unknown => {
                warn!(
                    "[MockBackend] Print failed: Printer '{}' is in unknown state",
                    printer.name
                );
                return Err(PrinterError::PrintFailed(
                    "Printer is in unknown state".to_string(),
                ));
            }
            _ => {}
        }

        if !printer.is_accepting_jobs {
            warn!(
                "[MockBackend] Print failed: Printer '{}' is not accepting jobs",
                printer.name
            );
            return Err(PrinterError::PrintFailed(
                "Printer is not accepting jobs".to_string(),
            ));
        }

        // Generate mock job ID
        let job_id = JOB_COUNTER.fetch_add(1, Ordering::SeqCst);
        let job_id = JobId::new(format!("mock-job-{}", job_id));

        info!("[MockBackend] Print job accepted. Job ID: {}", job_id);

        Ok(job_id)
    }
}
