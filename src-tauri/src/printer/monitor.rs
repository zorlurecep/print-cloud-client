// hardware/printer/monitor.rs

use super::{PrinterBackend, PrinterInfo, Result};
use std::collections::{HashMap, HashSet};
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
    /// Create a new printer monitor with the given backend and poll interval.
    pub fn new(backend: Arc<dyn PrinterBackend>, poll_interval: Duration) -> Self {
        Self {
            backend,
            known_printers: Arc::new(Mutex::new(Vec::new())),
            poll_interval,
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

    /// Start monitoring in a background thread.
    /// Logs are emitted only when the printer list actually changes.
    pub fn start_monitoring(&self) -> std::thread::JoinHandle<()> {
        let backend = Arc::clone(&self.backend);
        let known_printers = Arc::clone(&self.known_printers);
        let interval = self.poll_interval;

        std::thread::spawn(move || loop {
            match backend.list_printers() {
                Ok(current_printers) => {
                    if let Ok(mut known) = known_printers.lock() {
                        if printer_list_changed(&known, &current_printers) {
                            log_printer_diff(&known, &current_printers);
                            *known = current_printers;
                        }
                    }
                }
                Err(e) => {
                    tracing::error!("[Monitor] Failed to poll printers: {}", e);
                }
            }

            std::thread::sleep(interval);
        })
    }
}

/// Returns true if the two printer lists differ in any meaningful way
/// (additions, removals, or state/default changes).
fn printer_list_changed(known: &[PrinterInfo], current: &[PrinterInfo]) -> bool {
    if known.len() != current.len() {
        return true;
    }
    let known_map: HashMap<&str, (&super::types::PrinterState, bool)> = known
        .iter()
        .map(|p| (p.name.as_str(), (&p.state, p.is_default)))
        .collect();
    for p in current {
        match known_map.get(p.name.as_str()) {
            None => return true,
            Some((state, default)) => {
                if **state != p.state || *default != p.is_default {
                    return true;
                }
            }
        }
    }
    false
}

/// Emit INFO-level log lines describing what changed between two printer lists.
fn log_printer_diff(known: &[PrinterInfo], current: &[PrinterInfo]) {
    let known_names: HashSet<&str> = known.iter().map(|p| p.name.as_str()).collect();
    let current_names: HashSet<&str> = current.iter().map(|p| p.name.as_str()).collect();

    for name in current_names.difference(&known_names) {
        tracing::info!("[Monitor] Printer added: \"{}\"", name);
    }
    for name in known_names.difference(&current_names) {
        tracing::info!("[Monitor] Printer removed: \"{}\"", name);
    }

    let known_map: HashMap<&str, &PrinterInfo> =
        known.iter().map(|p| (p.name.as_str(), p)).collect();
    for p in current {
        if let Some(old) = known_map.get(p.name.as_str()) {
            if old.state != p.state {
                tracing::info!(
                    "[Monitor] Printer \"{}\" state changed: {:?} → {:?}",
                    p.name,
                    old.state,
                    p.state
                );
            }
            if old.is_default != p.is_default {
                tracing::info!(
                    "[Monitor] Printer \"{}\" default changed: {} → {}",
                    p.name,
                    old.is_default,
                    p.is_default
                );
            }
        }
    }
}
