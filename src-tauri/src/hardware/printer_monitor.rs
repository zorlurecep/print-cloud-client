//! Printer Monitor Service
//!
//! Monitors for printer changes (additions/removals) and emits events.
//! Uses file system watching on CUPS config directory for Linux/macOS,
//! providing instant notifications without polling.

use std::collections::HashSet;
use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use log::{debug, info, warn};
use notify::{Config, Event, RecommendedWatcher, RecursiveMode, Watcher};
use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Emitter};
use tokio::sync::{mpsc, RwLock};

use super::{NativePrinterBackend, PrinterBackend, PrinterInfo};

/// Event payload for printer list changes.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PrinterListChangedEvent {
    /// Current list of installed printers
    pub printers: Vec<PrinterInfo>,
    /// Printers that were added since last check
    pub added: Vec<PrinterInfo>,
    /// IDs of printers that were removed since last check
    pub removed: Vec<String>,
}

/// Event payload for individual printer events.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PrinterEvent {
    pub printer: PrinterInfo,
}

/// Printer monitor configuration.
#[derive(Debug, Clone)]
pub struct PrinterMonitorConfig {
    /// Debounce duration for file system events (to batch rapid changes)
    pub debounce_duration_ms: u64,
}

impl Default for PrinterMonitorConfig {
    fn default() -> Self {
        Self {
            debounce_duration_ms: 500,
        }
    }
}

/// Printer monitor service.
///
/// Runs in the background and emits events when the printer list changes.
/// Uses file system watching for instant notifications.
pub struct PrinterMonitor {
    /// Configuration
    config: PrinterMonitorConfig,
    /// Last known printer IDs (for change detection)
    last_printer_ids: Arc<RwLock<HashSet<String>>>,
    /// Last known printer list
    last_printers: Arc<RwLock<Vec<PrinterInfo>>>,
    /// Whether the monitor is running
    is_running: Arc<RwLock<bool>>,
    /// Channel to signal stop
    stop_tx: Arc<RwLock<Option<mpsc::Sender<()>>>>,
}

impl PrinterMonitor {
    /// Create a new printer monitor with default configuration.
    pub fn new() -> Self {
        Self::with_config(PrinterMonitorConfig::default())
    }

    /// Create a new printer monitor with custom configuration.
    pub fn with_config(config: PrinterMonitorConfig) -> Self {
        Self {
            config,
            last_printer_ids: Arc::new(RwLock::new(HashSet::new())),
            last_printers: Arc::new(RwLock::new(Vec::new())),
            is_running: Arc::new(RwLock::new(false)),
            stop_tx: Arc::new(RwLock::new(None)),
        }
    }

    /// Get the CUPS configuration paths to watch.
    #[cfg(any(target_os = "linux", target_os = "macos"))]
    fn get_watch_paths() -> Vec<&'static str> {
        vec![
            "/etc/cups/printers.conf",
            "/etc/cups/ppd",
            // macOS also uses these
            "/private/etc/cups/printers.conf",
            "/private/etc/cups/ppd",
        ]
    }

    #[cfg(target_os = "windows")]
    fn get_watch_paths() -> Vec<&'static str> {
        // On Windows, we'd watch the spooler directory, but this is less reliable
        // For Windows, we might need a different approach (WMI events)
        vec![]
    }

    #[cfg(not(any(target_os = "linux", target_os = "macos", target_os = "windows")))]
    fn get_watch_paths() -> Vec<&'static str> {
        vec![]
    }

    /// Start the printer monitor.
    ///
    /// This spawns a background task that watches for printer changes.
    pub async fn start(&self, app: AppHandle) {
        // Check if already running
        {
            let mut is_running = self.is_running.write().await;
            if *is_running {
                warn!("Printer monitor is already running");
                return;
            }
            *is_running = true;
        }

        info!("Starting printer monitor (file system watching)");

        // Do initial scan
        self.scan_and_emit(&app, true).await;

        // Create stop channel
        let (stop_tx, mut stop_rx) = mpsc::channel::<()>(1);
        *self.stop_tx.write().await = Some(stop_tx);

        // Clone for the async task
        let debounce_ms = self.config.debounce_duration_ms;
        let last_printer_ids = Arc::clone(&self.last_printer_ids);
        let last_printers = Arc::clone(&self.last_printers);
        let is_running = Arc::clone(&self.is_running);

        // Spawn file system watcher task
        tauri::async_runtime::spawn(async move {
            // Create channel for file system events
            let (fs_tx, mut fs_rx) = mpsc::channel::<()>(100);

            // Set up file system watcher
            let watcher_result = Self::setup_watcher(fs_tx.clone());

            let _watcher = match watcher_result {
                Ok(w) => {
                    info!("File system watcher started successfully (event-based, no polling)");
                    w
                }
                Err(e) => {
                    warn!(
                        "Failed to set up file system watcher: {}. Auto-detection disabled, use manual refresh.",
                        e
                    );
                    return;
                }
            };

            let backend = NativePrinterBackend::new();
            let mut last_event_time = std::time::Instant::now();

            loop {
                tokio::select! {
                    _ = stop_rx.recv() => {
                        info!("Printer monitor received stop signal");
                        break;
                    }
                    Some(_) = fs_rx.recv() => {
                        // Debounce: wait for events to settle
                        let now = std::time::Instant::now();
                        if now.duration_since(last_event_time) < Duration::from_millis(debounce_ms) {
                            continue;
                        }
                        last_event_time = now;

                        // Small delay to let CUPS finish writing
                        tokio::time::sleep(Duration::from_millis(100)).await;

                        debug!("File system change detected, checking printers");

                        // Get current printers
                        let current_printers = match backend.list_printers().await {
                            Ok(printers) => printers,
                            Err(e) => {
                                warn!("Failed to list printers: {}", e);
                                continue;
                            }
                        };

                        let current_ids: HashSet<String> =
                            current_printers.iter().map(|p| p.id.clone()).collect();

                        // Compare with last known state
                        let last_ids = last_printer_ids.read().await;

                        if current_ids != *last_ids {
                            // Find added and removed printers
                            let added_ids: HashSet<_> = current_ids.difference(&last_ids).collect();
                            let removed_ids: Vec<String> =
                                last_ids.difference(&current_ids).cloned().collect();

                            let added: Vec<PrinterInfo> = current_printers
                                .iter()
                                .filter(|p| added_ids.contains(&p.id))
                                .cloned()
                                .collect();

                            drop(last_ids);

                            // Log changes
                            for printer in &added {
                                info!("Printer added: {} ({})", printer.name, printer.id);
                            }
                            for id in &removed_ids {
                                info!("Printer removed: {}", id);
                            }

                            // Update last known state
                            *last_printer_ids.write().await = current_ids;
                            *last_printers.write().await = current_printers.clone();

                            // Emit events
                            Self::emit_change_events(
                                &app,
                                current_printers,
                                added,
                                removed_ids,
                            );
                        }
                    }
                }

                // Check if we should stop
                if !*is_running.read().await {
                    info!("Printer monitor stopped");
                    break;
                }
            }
        });
    }

    /// Set up the file system watcher.
    fn setup_watcher(tx: mpsc::Sender<()>) -> Result<RecommendedWatcher, notify::Error> {
        // Use default config - no polling, pure event-based
        let config = Config::default();

        let mut watcher = RecommendedWatcher::new(
            move |result: Result<Event, notify::Error>| {
                match result {
                    Ok(event) => {
                        debug!("File system event: {:?}", event.kind);
                        // Send notification (ignore if channel is full)
                        let _ = tx.blocking_send(());
                    }
                    Err(e) => {
                        warn!("File system watcher error: {}", e);
                    }
                }
            },
            config,
        )?;

        // Watch CUPS directories
        for path_str in Self::get_watch_paths() {
            let path = Path::new(path_str);
            if path.exists() {
                match watcher.watch(path, RecursiveMode::NonRecursive) {
                    Ok(_) => info!("Watching: {}", path_str),
                    Err(e) => debug!("Cannot watch {} (may not exist): {}", path_str, e),
                }
            }
        }

        Ok(watcher)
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

        // Emit individual events for added printers
        for printer in added {
            if let Err(e) = app.emit("printer-added", PrinterEvent { printer }) {
                warn!("Failed to emit printer-added event: {}", e);
            }
        }

        // Emit individual events for removed printers
        for id in removed {
            if let Err(e) = app.emit("printer-removed", &id) {
                warn!("Failed to emit printer-removed event: {}", e);
            }
        }
    }

    /// Stop the printer monitor.
    pub async fn stop(&self) {
        info!("Stopping printer monitor");
        *self.is_running.write().await = false;

        // Send stop signal
        if let Some(tx) = self.stop_tx.write().await.take() {
            let _ = tx.send(()).await;
        }
    }

    /// Get the current list of printers (from cache).
    pub async fn get_printers(&self) -> Vec<PrinterInfo> {
        self.last_printers.read().await.clone()
    }

    /// Force a refresh and emit events if there are changes.
    pub async fn refresh(&self, app: &AppHandle) {
        self.scan_and_emit(app, false).await;
    }

    /// Internal method to scan printers and emit events.
    async fn scan_and_emit(&self, app: &AppHandle, is_initial: bool) {
        let backend = NativePrinterBackend::new();

        let current_printers = match backend.list_printers().await {
            Ok(printers) => printers,
            Err(e) => {
                warn!("Failed to list printers: {}", e);
                return;
            }
        };

        let current_ids: HashSet<String> = current_printers.iter().map(|p| p.id.clone()).collect();

        // Update state
        let old_ids = {
            let mut last_ids = self.last_printer_ids.write().await;
            let old = last_ids.clone();
            *last_ids = current_ids.clone();
            old
        };

        *self.last_printers.write().await = current_printers.clone();

        // Calculate changes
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

impl Default for PrinterMonitor {
    fn default() -> Self {
        Self::new()
    }
}
