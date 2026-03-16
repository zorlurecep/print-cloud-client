// printer/monitor.rs

use super::{PrinterBackend, PrinterInfo, Result};
use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tauri::Emitter;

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
    ///
    /// Whenever the printer list changes (state, accepting-jobs, state-message,
    /// state-reasons, additions, removals, default change):
    ///   - Emits a `printer_status` Tauri event for each changed/added printer
    ///   - Emits a `printer_list` Tauri event with the full updated list
    ///   - Sends `PrinterList` to the cloud if the WebSocket is authenticated
    pub fn start_monitoring(&self, app_handle: tauri::AppHandle) -> std::thread::JoinHandle<()> {
        let backend = Arc::clone(&self.backend);
        let known_printers = Arc::clone(&self.known_printers);
        let interval = self.poll_interval;

        std::thread::spawn(move || loop {
            match backend.list_printers() {
                Ok(current_printers) => {
                    if let Ok(mut known) = known_printers.lock() {
                        if printer_list_changed(&known, &current_printers) {
                            log_printer_diff(&known, &current_printers);
                            emit_status_changes(&app_handle, &known, &current_printers);
                            if let Err(e) = app_handle.emit("printer_list", &current_printers) {
                                tracing::warn!("[Monitor] Failed to emit printer_list: {}", e);
                            }
                            send_printer_list_to_cloud(&app_handle, current_printers.clone());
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

// ---------------------------------------------------------------------------
// Helpers
// ---------------------------------------------------------------------------

/// Emit a `printer_status` Tauri event for every printer that was added or
/// whose state-related fields changed since the last poll.
fn emit_status_changes(
    app_handle: &tauri::AppHandle,
    known: &[PrinterInfo],
    current: &[PrinterInfo],
) {
    let known_map: HashMap<&str, &PrinterInfo> =
        known.iter().map(|p| (p.name.as_str(), p)).collect();

    for p in current {
        let should_emit = match known_map.get(p.name.as_str()) {
            None => true, // newly appeared
            Some(old) => {
                old.state != p.state
                    || old.is_accepting_jobs != p.is_accepting_jobs
                    || old.state_message != p.state_message
                    || old.state_reasons != p.state_reasons
            }
        };
        if should_emit {
            if let Err(e) = app_handle.emit("printer_status", p) {
                tracing::warn!(
                    "[Monitor] Failed to emit printer_status for {}: {}",
                    p.name,
                    e
                );
            }
        }
    }
}

/// Send the full printer list to the cloud when the WebSocket is authenticated.
fn send_printer_list_to_cloud(app_handle: &tauri::AppHandle, printers: Vec<PrinterInfo>) {
    let app = app_handle.clone();
    tauri::async_runtime::spawn(async move {
        use tauri::Manager;
        let state = app.state::<crate::state::AppState>();
        if !matches!(
            state.get_connection_status().await,
            crate::state::ConnectionStatus::Connected
        ) {
            tracing::debug!("[Monitor] WS not connected -- skipping printer list send");
            return;
        }
        let msg = crate::protocol::OutgoingMessage::PrinterList {
            payload: crate::protocol::PrinterListPayload { printers },
        };
        if let Err(e) = state.send_signed_message(msg).await {
            tracing::warn!("[Monitor] Failed to send printer list to cloud: {}", e);
        } else {
            tracing::info!("[Monitor] Sent updated printer list to cloud");
        }
    });
}

/// Returns true if the two printer lists differ in any meaningful way:
/// additions, removals, default/state/accepting-jobs/message/reasons changes.
pub(crate) fn printer_list_changed(known: &[PrinterInfo], current: &[PrinterInfo]) -> bool {
    if known.len() != current.len() {
        return true;
    }
    let known_map: HashMap<&str, &PrinterInfo> =
        known.iter().map(|p| (p.name.as_str(), p)).collect();
    for p in current {
        match known_map.get(p.name.as_str()) {
            None => return true,
            Some(old) => {
                if old.state != p.state
                    || old.is_default != p.is_default
                    || old.is_accepting_jobs != p.is_accepting_jobs
                    || old.state_message != p.state_message
                    || old.state_reasons != p.state_reasons
                {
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
                    "[Monitor] Printer \"{}\" state: {:?} -> {:?}",
                    p.name,
                    old.state,
                    p.state
                );
            }
            if old.is_default != p.is_default {
                tracing::info!(
                    "[Monitor] Printer \"{}\" default: {} -> {}",
                    p.name,
                    old.is_default,
                    p.is_default
                );
            }
            if old.is_accepting_jobs != p.is_accepting_jobs {
                tracing::info!(
                    "[Monitor] Printer \"{}\" accepting_jobs: {} -> {}",
                    p.name,
                    old.is_accepting_jobs,
                    p.is_accepting_jobs
                );
            }
            if old.state_message != p.state_message && !p.state_message.is_empty() {
                tracing::info!(
                    "[Monitor] Printer \"{}\" state_message: {:?} -> {:?}",
                    p.name,
                    old.state_message,
                    p.state_message
                );
            }
            if old.state_reasons != p.state_reasons {
                tracing::info!(
                    "[Monitor] Printer \"{}\" state_reasons: {:?} -> {:?}",
                    p.name,
                    old.state_reasons,
                    p.state_reasons
                );
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::printer::types::{PrinterInfo, PrinterState};
    use std::collections::HashMap;

    fn make_printer(name: &str, state: PrinterState, is_default: bool) -> PrinterInfo {
        PrinterInfo {
            name: name.to_string(),
            is_default,
            state,
            state_message: String::new(),
            state_reasons: vec![],
            is_accepting_jobs: true,
            make_and_model: String::new(),
            device_uri: String::new(),
            uuid: None,
            is_discovered: false,
            is_temporary: false,
            is_local: false,
            options: HashMap::new(),
        }
    }

    // --- printer_list_changed ---

    #[test]
    fn identical_lists_not_changed() {
        let list = vec![make_printer("HP", PrinterState::Idle, false)];
        assert!(!printer_list_changed(&list, &list.clone()));
    }

    #[test]
    fn empty_to_nonempty_is_changed() {
        let current = vec![make_printer("HP", PrinterState::Idle, false)];
        assert!(printer_list_changed(&[], &current));
    }

    #[test]
    fn nonempty_to_empty_is_changed() {
        let known = vec![make_printer("HP", PrinterState::Idle, false)];
        assert!(printer_list_changed(&known, &[]));
    }

    #[test]
    fn printer_added_is_changed() {
        let known = vec![make_printer("HP", PrinterState::Idle, false)];
        let current = vec![
            make_printer("HP", PrinterState::Idle, false),
            make_printer("Epson", PrinterState::Idle, false),
        ];
        assert!(printer_list_changed(&known, &current));
    }

    #[test]
    fn printer_removed_is_changed() {
        let known = vec![
            make_printer("HP", PrinterState::Idle, false),
            make_printer("Epson", PrinterState::Idle, false),
        ];
        let current = vec![make_printer("HP", PrinterState::Idle, false)];
        assert!(printer_list_changed(&known, &current));
    }

    #[test]
    fn state_change_is_detected() {
        let known = vec![make_printer("HP", PrinterState::Idle, false)];
        let current = vec![make_printer("HP", PrinterState::Stopped, false)];
        assert!(printer_list_changed(&known, &current));
    }

    #[test]
    fn default_change_is_detected() {
        let known = vec![make_printer("HP", PrinterState::Idle, false)];
        let current = vec![make_printer("HP", PrinterState::Idle, true)];
        assert!(printer_list_changed(&known, &current));
    }

    #[test]
    fn accepting_jobs_change_is_detected() {
        let known = vec![make_printer("HP", PrinterState::Idle, false)];
        let mut changed = make_printer("HP", PrinterState::Idle, false);
        changed.is_accepting_jobs = false;
        assert!(printer_list_changed(&known, &[changed]));
    }

    #[test]
    fn state_message_change_is_detected() {
        let known = vec![make_printer("HP", PrinterState::Idle, false)];
        let mut changed = make_printer("HP", PrinterState::Idle, false);
        changed.state_message = "toner-low".to_string();
        assert!(printer_list_changed(&known, &[changed]));
    }

    #[test]
    fn state_reasons_change_is_detected() {
        let known = vec![make_printer("HP", PrinterState::Idle, false)];
        let mut changed = make_printer("HP", PrinterState::Idle, false);
        changed.state_reasons = vec!["toner-low".to_string()];
        assert!(printer_list_changed(&known, &[changed]));
    }

    #[test]
    fn state_reasons_cleared_is_detected() {
        let mut with_reason = make_printer("HP", PrinterState::Stopped, false);
        with_reason.state_reasons = vec!["media-jam".to_string()];
        let cleared = make_printer("HP", PrinterState::Idle, false);
        assert!(printer_list_changed(&[with_reason], &[cleared]));
    }

    #[test]
    fn name_swap_same_count_is_changed() {
        let known = vec![make_printer("HP", PrinterState::Idle, false)];
        let current = vec![make_printer("Epson", PrinterState::Idle, false)];
        assert!(printer_list_changed(&known, &current));
    }

    // --- PrinterMonitor::poll ---

    #[test]
    fn poll_updates_known_printers() {
        use std::sync::Mutex;

        struct StubBackend(Mutex<Vec<PrinterInfo>>);

        impl crate::printer::traits::PrinterDiscovery for StubBackend {
            fn list_printers(&self) -> crate::printer::errors::Result<Vec<PrinterInfo>> {
                Ok(self.0.lock().unwrap().clone())
            }
            fn find_by_name(&self, _: &str) -> crate::printer::errors::Result<Option<PrinterInfo>> {
                Ok(None)
            }
        }

        impl crate::printer::traits::PrinterOperations for StubBackend {
            fn print_file(
                &self,
                _: &str,
                _: &std::path::Path,
            ) -> crate::printer::errors::Result<crate::printer::types::JobId> {
                Err(crate::printer::errors::PrinterError::NotFound(
                    "stub".into(),
                ))
            }
        }

        let printers = vec![make_printer("HP", PrinterState::Idle, true)];
        let backend = Arc::new(StubBackend(Mutex::new(printers.clone())));
        let monitor = PrinterMonitor::new(backend, Duration::from_secs(60));

        assert!(monitor.get_known_printers().unwrap().is_empty());
        monitor.poll().unwrap();
        let known = monitor.get_known_printers().unwrap();
        assert_eq!(known.len(), 1);
        assert_eq!(known[0].name, "HP");
    }
}
