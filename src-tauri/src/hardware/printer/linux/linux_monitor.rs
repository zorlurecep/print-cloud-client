//! Linux Printer Monitor Implementation
//!
//! Uses inotify to watch CUPS configuration files for changes.

use std::collections::HashSet;
use std::sync::Arc;
use std::time::Duration;

use async_trait::async_trait;
use log::{debug, info, warn};
use notify::{Config, Event, RecommendedWatcher, RecursiveMode, Watcher};
use std::path::Path;
use tauri::{AppHandle, Emitter};
use tokio::sync::{mpsc, RwLock};

use crate::hardware::printer::backend::PrinterBackend;
use crate::hardware::printer::linux::LinuxPrinterBackend;
use crate::hardware::printer::monitor::{
    PrinterEvent, PrinterListChangedEvent, PrinterMonitorConfig, PrinterMonitorTrait,
};
use crate::hardware::printer::types::PrinterInfo;

/// Linux printer monitor using inotify.
pub struct LinuxPrinterMonitor {
    config: PrinterMonitorConfig,
    last_printer_ids: Arc<RwLock<HashSet<String>>>,
    last_printers: Arc<RwLock<Vec<PrinterInfo>>>,
    is_running: Arc<RwLock<bool>>,
    stop_tx: Arc<RwLock<Option<mpsc::Sender<()>>>>,
}

impl LinuxPrinterMonitor {
    /// Create a new Linux printer monitor with default configuration.
    pub fn new() -> Self {
        Self::with_config(PrinterMonitorConfig::default())
    }

    /// Create a new Linux printer monitor with custom configuration.
    pub fn with_config(config: PrinterMonitorConfig) -> Self {
        Self {
            config,
            last_printer_ids: Arc::new(RwLock::new(HashSet::new())),
            last_printers: Arc::new(RwLock::new(Vec::new())),
            is_running: Arc::new(RwLock::new(false)),
            stop_tx: Arc::new(RwLock::new(None)),
        }
    }

    /// Set up the inotify file system watcher for CUPS config files.
    fn setup_watcher(tx: mpsc::Sender<()>) -> Result<RecommendedWatcher, notify::Error> {
        let config = Config::default();

        let mut watcher = RecommendedWatcher::new(
            move |result: Result<Event, notify::Error>| match result {
                Ok(event) => {
                    debug!("inotify event: {:?}", event.kind);
                    let _ = tx.blocking_send(());
                }
                Err(e) => {
                    warn!("inotify error: {}", e);
                }
            },
            config,
        )?;

        // CUPS configuration paths on Linux
        let watch_paths = ["/etc/cups/printers.conf", "/etc/cups/ppd"];

        for path_str in watch_paths {
            let path = Path::new(path_str);
            if path.exists() {
                match watcher.watch(path, RecursiveMode::NonRecursive) {
                    Ok(_) => info!("Watching: {}", path_str),
                    Err(e) => debug!("Cannot watch {}: {}", path_str, e),
                }
            }
        }

        Ok(watcher)
    }

    /// Check for printer changes and emit events if needed.
    async fn check_and_emit_changes(
        app: &AppHandle,
        backend: &LinuxPrinterBackend,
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
        let backend = LinuxPrinterBackend::new();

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
}

impl Default for LinuxPrinterMonitor {
    fn default() -> Self {
        Self::new()
    }
}

#[async_trait]
impl PrinterMonitorTrait for LinuxPrinterMonitor {
    async fn start(&self, app: AppHandle) {
        {
            let mut is_running = self.is_running.write().await;
            if *is_running {
                warn!("Linux printer monitor is already running");
                return;
            }
            *is_running = true;
        }

        info!("Starting Linux printer monitor (inotify)");

        self.scan_and_emit(&app, true).await;

        let (stop_tx, stop_rx) = mpsc::channel::<()>(1);
        *self.stop_tx.write().await = Some(stop_tx);

        let debounce_ms = self.config.debounce_duration_ms;
        let last_printer_ids = Arc::clone(&self.last_printer_ids);
        let last_printers = Arc::clone(&self.last_printers);
        let is_running = Arc::clone(&self.is_running);

        tauri::async_runtime::spawn(async move {
            let (fs_tx, mut fs_rx) = mpsc::channel::<()>(100);
            let mut stop_rx = stop_rx;

            let _watcher = match Self::setup_watcher(fs_tx) {
                Ok(w) => {
                    info!("inotify watcher started (event-based)");
                    w
                }
                Err(e) => {
                    warn!("Failed to set up inotify watcher: {}. Auto-detection disabled.", e);
                    return;
                }
            };

            let backend = LinuxPrinterBackend::new();
            let mut last_event_time = std::time::Instant::now();

            loop {
                tokio::select! {
                    _ = stop_rx.recv() => {
                        info!("Linux printer monitor received stop signal");
                        break;
                    }
                    Some(_) = fs_rx.recv() => {
                        let now = std::time::Instant::now();
                        if now.duration_since(last_event_time) < Duration::from_millis(debounce_ms) {
                            continue;
                        }
                        last_event_time = now;

                        tokio::time::sleep(Duration::from_millis(100)).await;

                        debug!("inotify change detected, checking printers");
                        Self::check_and_emit_changes(
                            &app,
                            &backend,
                            &last_printer_ids,
                            &last_printers,
                        ).await;
                    }
                }

                if !*is_running.read().await {
                    info!("Linux printer monitor stopped");
                    break;
                }
            }
        });
    }

    async fn stop(&self) {
        info!("Stopping Linux printer monitor");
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
