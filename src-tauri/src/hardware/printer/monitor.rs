// hardware/printer/monitor.rs

use super::{PrinterBackend, PrinterInfo, Result};
use std::sync::{Arc, Mutex};
use std::time::Duration;

/// Platform-agnostic printer monitor
/// Polls the backend for printer changes and maintains a known printers list
pub struct PrinterMonitor {
    backend: Arc<dyn PrinterBackend>,
    known_printers: Arc<Mutex<Vec<PrinterInfo>>>,
    poll_interval: Duration,
}

impl PrinterMonitor {
    /// Create a new printer monitor with the given backend
    pub fn new(backend: Box<dyn PrinterBackend>) -> Self {
        Self {
            backend: Arc::from(backend),
            known_printers: Arc::new(Mutex::new(Vec::new())),
            poll_interval: Duration::from_secs(5),
        }
    }

    /// Get the current list of known printers
    pub fn get_known_printers(&self) -> Result<Vec<PrinterInfo>> {
        let printers = self
            .known_printers
            .lock()
            .map_err(|e| super::PrinterError::Platform(format!("Lock error: {}", e)))?;
        Ok(printers.clone())
    }

    /// Manually trigger a poll for printer changes
    pub fn poll(&self) -> Result<()> {
        let current_printers = self.backend.list_printers()?;

        let mut known = self
            .known_printers
            .lock()
            .map_err(|e| super::PrinterError::Platform(format!("Lock error: {}", e)))?;

        *known = current_printers;

        Ok(())
    }

    /// Start monitoring in a background thread
    /// Returns a join handle that can be used to stop monitoring
    pub fn start_monitoring(&self) -> std::thread::JoinHandle<()> {
        let backend = Arc::clone(&self.backend);
        let known_printers = Arc::clone(&self.known_printers);
        let interval = self.poll_interval;

        std::thread::spawn(move || loop {
            if let Ok(current_printers) = backend.list_printers() {
                if let Ok(mut known) = known_printers.lock() {
                    *known = current_printers;
                }
            }

            std::thread::sleep(interval);
        })
    }
}
