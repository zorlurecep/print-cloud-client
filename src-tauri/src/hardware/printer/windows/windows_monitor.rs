//! Windows Printer Monitor Implementation
//!
//! Uses the Windows Print Spooler Notification API to detect printer changes.

use std::collections::HashSet;
use std::sync::Arc;
use std::time::Duration;

use async_trait::async_trait;
use log::{debug, info, warn};
use tauri::{AppHandle, Emitter};
use tokio::sync::{mpsc, RwLock};

use crate::hardware::printer::backend::PrinterBackend;
use crate::hardware::printer::monitor::{
    PrinterEvent, PrinterListChangedEvent, PrinterMonitorConfig, PrinterMonitorTrait,
};
use crate::hardware::printer::types::PrinterInfo;
use crate::hardware::printer::windows::WindowsPrinterBackend;

/// Windows printer monitor using the Print Spooler Notification API.
pub struct WindowsPrinterMonitor {
    config: PrinterMonitorConfig,
    last_printer_ids: Arc<RwLock<HashSet<String>>>,
    last_printers: Arc<RwLock<Vec<PrinterInfo>>>,
    is_running: Arc<RwLock<bool>>,
    stop_tx: Arc<RwLock<Option<mpsc::Sender<()>>>>,
}

impl WindowsPrinterMonitor {
    /// Create a new Windows printer monitor with default configuration.
    pub fn new() -> Self {
        Self::with_config(PrinterMonitorConfig::default())
    }

    /// Create a new Windows printer monitor with custom configuration.
    pub fn with_config(config: PrinterMonitorConfig) -> Self {
        Self {
            config,
            last_printer_ids: Arc::new(RwLock::new(HashSet::new())),
            last_printers: Arc::new(RwLock::new(Vec::new())),
            is_running: Arc::new(RwLock::new(false)),
            stop_tx: Arc::new(RwLock::new(None)),
        }
    }

    /// Check for printer changes and emit events if needed.
    async fn check_and_emit_changes(
        app: &AppHandle,
        backend: &WindowsPrinterBackend,
        last_printer_ids: &Arc<RwLock<HashSet<String>>>,
        last_printers: &Arc<RwLock<Vec<PrinterInfo>>>,
    ) {
        let current_printers = match backend.list_printers().await {
            Ok(printers) => printers,
            Err(e) => {
                warn!("Failed to list printers: {}", e);
                return;
            }
        };

        let current_ids: HashSet<String> = current_printers.iter().map(|p| p.id.clone()).collect();

        let last_ids = last_printer_ids.read().await;

        if current_ids != *last_ids {
            let added_ids: HashSet<_> = current_ids.difference(&last_ids).collect();
            let removed_ids: Vec<String> = last_ids.difference(&current_ids).cloned().collect();

            let added: Vec<PrinterInfo> = current_printers
                .iter()
                .filter(|p| added_ids.contains(&p.id))
                .cloned()
                .collect();

            drop(last_ids);

            for printer in &added {
                info!("Printer added: {} ({})", printer.name, printer.id);
            }
            for id in &removed_ids {
                info!("Printer removed: {}", id);
            }

            *last_printer_ids.write().await = current_ids;
            *last_printers.write().await = current_printers.clone();

            Self::emit_change_events(app, current_printers, added, removed_ids);
        }
    }

    /// Emit change events to the frontend.
    fn emit_change_events(
        app: &AppHandle,
        printers: Vec<PrinterInfo>,
        added: Vec<PrinterInfo>,
        removed: Vec<String>,
    ) {
        let event = PrinterListChangedEvent {
            printers: printers.clone(),
            added: added.clone(),
            removed: removed.clone(),
        };

        if let Err(e) = app.emit("printer-list-changed", &event) {
            warn!("Failed to emit printer-list-changed event: {}", e);
        }

        for printer in added {
            if let Err(e) = app.emit("printer-added", PrinterEvent { printer }) {
                warn!("Failed to emit printer-added event: {}", e);
            }
        }

        for id in removed {
            if let Err(e) = app.emit("printer-removed", &id) {
                warn!("Failed to emit printer-removed event: {}", e);
            }
        }
    }

    /// Internal method to scan printers and emit events.
    async fn scan_and_emit(&self, app: &AppHandle, is_initial: bool) {
        let backend = WindowsPrinterBackend::new();

        let current_printers = match backend.list_printers().await {
            Ok(printers) => printers,
            Err(e) => {
                warn!("Failed to list printers: {}", e);
                return;
            }
        };

        let current_ids: HashSet<String> = current_printers.iter().map(|p| p.id.clone()).collect();

        let old_ids = {
            let mut last_ids = self.last_printer_ids.write().await;
            let old = last_ids.clone();
            *last_ids = current_ids.clone();
            old
        };

        *self.last_printers.write().await = current_printers.clone();

        let added: Vec<PrinterInfo> = if is_initial {
            current_printers.clone()
        } else {
            let added_ids: HashSet<_> = current_ids.difference(&old_ids).collect();
            current_printers
                .iter()
                .filter(|p| added_ids.contains(&p.id))
                .cloned()
                .collect()
        };

        let removed: Vec<String> = if is_initial {
            Vec::new()
        } else {
            old_ids.difference(&current_ids).cloned().collect()
        };

        Self::emit_change_events(app, current_printers, added, removed);
    }

    /// Start the Print Spooler notification watcher.
    #[cfg(target_os = "windows")]
    fn start_spooler_watcher(
        app: AppHandle,
        mut stop_rx: mpsc::Receiver<()>,
        debounce_ms: u64,
        last_printer_ids: Arc<RwLock<HashSet<String>>>,
        last_printers: Arc<RwLock<Vec<PrinterInfo>>>,
        is_running: Arc<RwLock<bool>>,
    ) {
        use windows::core::PCWSTR;
        use windows::Win32::Foundation::{CloseHandle, HANDLE, INVALID_HANDLE_VALUE, WAIT_OBJECT_0};
        use windows::Win32::Graphics::Printing::{
            FindClosePrinterChangeNotification, FindFirstPrinterChangeNotification,
            FindNextPrinterChangeNotification, OpenPrinterW, PRINTER_CHANGE_ADD_PRINTER,
            PRINTER_CHANGE_DELETE_PRINTER,
        };
        use windows::Win32::System::Threading::WaitForSingleObject;

        tauri::async_runtime::spawn(async move {
            // Open handle to local print server
            let mut printer_handle = HANDLE::default();
            let result = unsafe { OpenPrinterW(PCWSTR::null(), &mut printer_handle, None) };

            if result.is_err() {
                warn!(
                    "Failed to open printer handle: {:?}. Auto-detection disabled.",
                    result.err()
                );
                return;
            }

            // Register for printer add/delete notifications
            let change_handle = unsafe {
                FindFirstPrinterChangeNotification(
                    printer_handle,
                    PRINTER_CHANGE_ADD_PRINTER | PRINTER_CHANGE_DELETE_PRINTER,
                    0,
                    None,
                )
            };

            if change_handle.is_invalid() || change_handle == INVALID_HANDLE_VALUE {
                warn!("Failed to register for printer notifications. Auto-detection disabled.");
                let _ = unsafe { CloseHandle(printer_handle) };
                return;
            }

            info!("Windows Print Spooler notification registered (event-based)");

            let mut last_event_time = std::time::Instant::now();

            loop {
                // Check for stop signal
                match stop_rx.try_recv() {
                    Ok(_) => {
                        info!("Windows printer monitor received stop signal");
                        break;
                    }
                    Err(mpsc::error::TryRecvError::Empty) => {}
                    Err(mpsc::error::TryRecvError::Disconnected) => break,
                }

                if !*is_running.blocking_read() {
                    break;
                }

                // Wait for printer change event (1 second timeout)
                let wait_result = unsafe { WaitForSingleObject(change_handle, 1000) };

                if wait_result == WAIT_OBJECT_0 {
                    let mut change_flags = 0u32;
                    let next_result = unsafe {
                        FindNextPrinterChangeNotification(
                            change_handle,
                            Some(&mut change_flags),
                            None,
                            None,
                        )
                    };

                    if next_result.as_bool() {
                        let now = std::time::Instant::now();
                        if now.duration_since(last_event_time) >= Duration::from_millis(debounce_ms)
                        {
                            last_event_time = now;

                            debug!(
                                "Windows printer change detected (flags: 0x{:x})",
                                change_flags
                            );

                            let app_clone = app.clone();
                            let ids_clone = Arc::clone(&last_printer_ids);
                            let printers_clone = Arc::clone(&last_printers);

                            tauri::async_runtime::spawn(async move {
                                let backend = WindowsPrinterBackend::new();
                                Self::check_and_emit_changes(
                                    &app_clone,
                                    &backend,
                                    &ids_clone,
                                    &printers_clone,
                                )
                                .await;
                            });
                        }
                    }
                }
            }

            // Cleanup
            unsafe {
                let _ = FindClosePrinterChangeNotification(change_handle);
                let _ = CloseHandle(printer_handle);
            }
            info!("Windows printer monitor stopped");
        });
    }

    /// Fallback: stub for non-Windows platforms (should never be called).
    #[cfg(not(target_os = "windows"))]
    fn start_spooler_watcher(
        _app: AppHandle,
        _stop_rx: mpsc::Receiver<()>,
        _debounce_ms: u64,
        _last_printer_ids: Arc<RwLock<HashSet<String>>>,
        _last_printers: Arc<RwLock<Vec<PrinterInfo>>>,
        _is_running: Arc<RwLock<bool>>,
    ) {
        warn!("Windows printer monitor called on non-Windows platform");
    }
}

impl Default for WindowsPrinterMonitor {
    fn default() -> Self {
        Self::new()
    }
}

#[async_trait]
impl PrinterMonitorTrait for WindowsPrinterMonitor {
    async fn start(&self, app: AppHandle) {
        {
            let mut is_running = self.is_running.write().await;
            if *is_running {
                warn!("Windows printer monitor is already running");
                return;
            }
            *is_running = true;
        }

        info!("Starting Windows printer monitor");

        self.scan_and_emit(&app, true).await;

        let (stop_tx, stop_rx) = mpsc::channel::<()>(1);
        *self.stop_tx.write().await = Some(stop_tx);

        let debounce_ms = self.config.debounce_duration_ms;
        let last_printer_ids = Arc::clone(&self.last_printer_ids);
        let last_printers = Arc::clone(&self.last_printers);
        let is_running = Arc::clone(&self.is_running);

        Self::start_spooler_watcher(
            app,
            stop_rx,
            debounce_ms,
            last_printer_ids,
            last_printers,
            is_running,
        );
    }

    async fn stop(&self) {
        info!("Stopping Windows printer monitor");
        *self.is_running.write().await = false;

        if let Some(tx) = self.stop_tx.write().await.take() {
            let _ = tx.send(()).await;
        }
    }

    async fn get_printers(&self) -> Vec<PrinterInfo> {
        self.last_printers.read().await.clone()
    }

    async fn refresh(&self, app: &AppHandle) {
        self.scan_and_emit(app, false).await;
    }

    async fn is_running(&self) -> bool {
        *self.is_running.read().await
    }
}
