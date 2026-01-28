//! macOS Printer Monitor Implementation
//!
//! Uses FSEvents to watch CUPS directories for changes.
//! Falls back to polling if FSEvents fails (e.g., due to sandboxing).

use std::collections::HashSet;
use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use async_trait::async_trait;
use log::{debug, info, warn};
use notify::{Config, Event, RecommendedWatcher, RecursiveMode, Watcher};
use tauri::{AppHandle, Emitter};
use tokio::sync::{mpsc, RwLock};

use crate::hardware::printer::backend::PrinterBackend;
use crate::hardware::printer::macos::MacOSPrinterBackend;
use crate::hardware::printer::monitor::{
    PrinterEvent, PrinterInfoEvent, PrinterListChangedEvent, PrinterMonitorConfig,
    PrinterMonitorTrait,
};
use crate::hardware::printer::types::PrinterInfo;

/// macOS printer monitor using FSEvents.
pub struct MacOSPrinterMonitor {
    config: PrinterMonitorConfig,
    last_printer_ids: Arc<RwLock<HashSet<String>>>,
    last_printers: Arc<RwLock<Vec<PrinterInfo>>>,
    is_running: Arc<RwLock<bool>>,
    stop_tx: Arc<RwLock<Option<mpsc::Sender<()>>>>,
}

impl MacOSPrinterMonitor {
    /// Create a new macOS printer monitor with default configuration.
    pub fn new() -> Self {
        Self::with_config(PrinterMonitorConfig::default())
    }

    /// Create a new macOS printer monitor with custom configuration.
    pub fn with_config(config: PrinterMonitorConfig) -> Self {
        Self {
            config,
            last_printer_ids: Arc::new(RwLock::new(HashSet::new())),
            last_printers: Arc::new(RwLock::new(Vec::new())),
            is_running: Arc::new(RwLock::new(false)),
            stop_tx: Arc::new(RwLock::new(None)),
        }
    }

    /// Set up FSEvents watcher for CUPS directories.
    fn setup_watcher(tx: mpsc::Sender<()>) -> Result<RecommendedWatcher, notify::Error> {
        let config = Config::default();

        let mut watcher = RecommendedWatcher::new(
            move |result: Result<Event, notify::Error>| match result {
                Ok(event) => {
                    debug!("FSEvents: {:?}", event.kind);
                    let _ = tx.blocking_send(());
                }
                Err(e) => {
                    warn!("FSEvents error: {}", e);
                }
            },
            config,
        )?;

        // Watch CUPS directories on macOS
        // /etc is a symlink to /private/etc on macOS
        let watch_dirs = [
            "/private/etc/cups",  // CUPS config directory
            "/Library/Printers", // Printer drivers and PPDs
        ];

        let mut watched_any = false;
        for dir_str in watch_dirs {
            let path = Path::new(dir_str);
            if path.exists() && path.is_dir() {
                match watcher.watch(path, RecursiveMode::Recursive) {
                    Ok(_) => {
                        info!("Watching directory: {}", dir_str);
                        watched_any = true;
                    }
                    Err(e) => {
                        warn!("Cannot watch {}: {}", dir_str, e);
                    }
                }
            } else {
                debug!("Directory does not exist: {}", dir_str);
            }
        }

        if !watched_any {
            return Err(notify::Error::generic(
                "No CUPS directories could be watched",
            ));
        }

        Ok(watcher)
    }

    /// Check for printer changes and emit events if needed.
    async fn check_and_emit_changes(
        app: &AppHandle,
        backend: &MacOSPrinterBackend,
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

        debug!(
            "Comparing printer lists: current={} printers, last={} printers",
            current_ids.len(),
            last_ids.len()
        );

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
        } else {
            debug!("No printer changes detected");
        }
    }

    /// Emit change events to the frontend.
    fn emit_change_events(
        app: &AppHandle,
        printers: Vec<PrinterInfo>,
        added: Vec<PrinterInfo>,
        removed: Vec<String>,
    ) {
        info!(
            "Emitting printer-list-changed event: {} printers, {} added, {} removed",
            printers.len(),
            added.len(),
            removed.len()
        );

        // Convert PrinterInfo to PrinterInfoEvent for proper serialization
        let printers_event: Vec<PrinterInfoEvent> =
            printers.into_iter().map(Into::into).collect();
        let added_event: Vec<PrinterInfoEvent> = added.into_iter().map(Into::into).collect();

        let event = PrinterListChangedEvent {
            printers: printers_event.clone(),
            added: added_event.clone(),
            removed: removed.clone(),
        };

        match app.emit("printer-list-changed", &event) {
            Ok(_) => info!("Successfully emitted printer-list-changed event"),
            Err(e) => warn!("Failed to emit printer-list-changed event: {}", e),
        }

        for printer in added_event {
            info!("Emitting printer-added event for: {}", printer.name);
            if let Err(e) = app.emit("printer-added", PrinterEvent { printer }) {
                warn!("Failed to emit printer-added event: {}", e);
            }
        }

        for id in removed {
            info!("Emitting printer-removed event for: {}", id);
            if let Err(e) = app.emit("printer-removed", &id) {
                warn!("Failed to emit printer-removed event: {}", e);
            }
        }
    }

    /// Internal method to scan printers and emit events.
    async fn scan_and_emit(&self, app: &AppHandle, is_initial: bool) {
        let backend = MacOSPrinterBackend::new();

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

    /// Start with FSEvents-based monitoring plus supplemental polling for USB devices.
    /// USB device connections don't always trigger FSEvents in CUPS directories,
    /// so we poll periodically to catch these changes.
    async fn start_fsevents(
        app: AppHandle,
        mut stop_rx: mpsc::Receiver<()>,
        debounce_ms: u64,
        last_printer_ids: Arc<RwLock<HashSet<String>>>,
        last_printers: Arc<RwLock<Vec<PrinterInfo>>>,
        is_running: Arc<RwLock<bool>>,
    ) {
        let (fs_tx, mut fs_rx) = mpsc::channel::<()>(100);

        let _watcher = match Self::setup_watcher(fs_tx) {
            Ok(w) => {
                info!("macOS FSEvents watcher started (event-based)");
                w
            }
            Err(e) => {
                warn!("FSEvents setup failed: {}. Using polling fallback.", e);
                return;
            }
        };

        let backend = MacOSPrinterBackend::new();
        let mut last_event_time = std::time::Instant::now();

        // Supplemental poll interval to catch USB device connections
        // that don't trigger FSEvents (5 seconds)
        let usb_poll_interval = Duration::from_secs(5);
        let mut usb_poll_timer = tokio::time::interval(usb_poll_interval);
        usb_poll_timer.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);

        loop {
            tokio::select! {
                _ = stop_rx.recv() => {
                    info!("macOS printer monitor received stop signal");
                    break;
                }
                Some(_) = fs_rx.recv() => {
                    let now = std::time::Instant::now();
                    if now.duration_since(last_event_time) < Duration::from_millis(debounce_ms) {
                        continue;
                    }
                    last_event_time = now;

                    // Longer delay for macOS to let CUPS finish writing
                    tokio::time::sleep(Duration::from_millis(200)).await;

                    debug!("FSEvents change detected, checking printers");
                    Self::check_and_emit_changes(
                        &app,
                        &backend,
                        &last_printer_ids,
                        &last_printers,
                    ).await;
                }
                _ = usb_poll_timer.tick() => {
                    // Supplemental poll to catch USB device connections
                    // that don't trigger FSEvents
                    debug!("Supplemental USB poll, checking printers");
                    Self::check_and_emit_changes(
                        &app,
                        &backend,
                        &last_printer_ids,
                        &last_printers,
                    ).await;
                }
            }

            if !*is_running.read().await {
                info!("macOS printer monitor stopped");
                break;
            }
        }
    }

    /// Start with polling-based monitoring (fallback).
    async fn start_polling(
        app: AppHandle,
        mut stop_rx: mpsc::Receiver<()>,
        polling_ms: u64,
        last_printer_ids: Arc<RwLock<HashSet<String>>>,
        last_printers: Arc<RwLock<Vec<PrinterInfo>>>,
        is_running: Arc<RwLock<bool>>,
    ) {
        info!("Starting macOS printer polling (interval: {}ms)", polling_ms);

        let backend = MacOSPrinterBackend::new();
        let poll_duration = Duration::from_millis(polling_ms);

        loop {
            tokio::select! {
                _ = stop_rx.recv() => {
                    info!("macOS printer monitor received stop signal");
                    break;
                }
                _ = tokio::time::sleep(poll_duration) => {
                    if !*is_running.read().await {
                        info!("macOS printer monitor stopped");
                        break;
                    }

                    debug!("Polling for printer changes");
                    Self::check_and_emit_changes(
                        &app,
                        &backend,
                        &last_printer_ids,
                        &last_printers,
                    ).await;
                }
            }
        }
    }
}

impl Default for MacOSPrinterMonitor {
    fn default() -> Self {
        Self::new()
    }
}

#[async_trait]
impl PrinterMonitorTrait for MacOSPrinterMonitor {
    async fn start(&self, app: AppHandle) {
        {
            let mut is_running = self.is_running.write().await;
            if *is_running {
                warn!("macOS printer monitor is already running");
                return;
            }
            *is_running = true;
        }

        info!("Starting macOS printer monitor");

        self.scan_and_emit(&app, true).await;

        let (stop_tx, stop_rx) = mpsc::channel::<()>(1);
        *self.stop_tx.write().await = Some(stop_tx);

        let debounce_ms = self.config.debounce_duration_ms;
        let polling_ms = self.config.polling_interval_ms;
        let last_printer_ids = Arc::clone(&self.last_printer_ids);
        let last_printers = Arc::clone(&self.last_printers);
        let is_running = Arc::clone(&self.is_running);

        // Try FSEvents first, then fall back to polling
        let (fs_tx, _) = mpsc::channel::<()>(1);
        let can_use_fsevents = Self::setup_watcher(fs_tx).is_ok();

        if can_use_fsevents {
            tauri::async_runtime::spawn(Self::start_fsevents(
                app,
                stop_rx,
                debounce_ms,
                last_printer_ids,
                last_printers,
                is_running,
            ));
        } else {
            warn!("FSEvents not available, using polling");
            tauri::async_runtime::spawn(Self::start_polling(
                app,
                stop_rx,
                polling_ms,
                last_printer_ids,
                last_printers,
                is_running,
            ));
        }
    }

    async fn stop(&self) {
        info!("Stopping macOS printer monitor");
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
