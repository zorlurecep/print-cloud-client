//! Printer Monitor Service
//!
//! Monitors for printer changes (additions/removals) and emits events.
//!
//! Platform-specific implementations:
//! - Linux: inotify on CUPS config files (event-based)
//! - macOS: FSEvents on CUPS directories with polling fallback (event-based)
//! - Windows: Print Spooler Notification API (event-based)

use std::collections::HashSet;
use std::sync::Arc;
use std::time::Duration;

use log::{debug, info, warn};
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
    /// Polling interval for fallback polling (macOS uses this as primary mechanism)
    pub polling_interval_ms: u64,
}

impl Default for PrinterMonitorConfig {
    fn default() -> Self {
        Self {
            debounce_duration_ms: 500,
            polling_interval_ms: 3000, // Poll every 3 seconds as fallback
        }
    }
}

/// Printer monitor service.
///
/// Runs in the background and emits events when the printer list changes.
/// Uses native OS APIs for event-based notifications (no polling).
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

        info!("Starting printer monitor");

        // Do initial scan
        self.scan_and_emit(&app, true).await;

        // Create stop channel
        let (stop_tx, stop_rx) = mpsc::channel::<()>(1);
        *self.stop_tx.write().await = Some(stop_tx);

        // Clone for the async task
        let debounce_ms = self.config.debounce_duration_ms;
        #[allow(unused_variables)]
        let polling_ms = self.config.polling_interval_ms; // Used on macOS
        let last_printer_ids = Arc::clone(&self.last_printer_ids);
        let last_printers = Arc::clone(&self.last_printers);
        let is_running = Arc::clone(&self.is_running);

        // Start platform-specific watcher
        #[cfg(target_os = "linux")]
        self.start_unix_watcher(app, stop_rx, debounce_ms, last_printer_ids, last_printers, is_running);

        // macOS: Use FSEvents directory watching (more reliable than watching specific files)
        #[cfg(target_os = "macos")]
        self.start_macos_watcher(app, stop_rx, debounce_ms, polling_ms, last_printer_ids, last_printers, is_running);

        #[cfg(target_os = "windows")]
        self.start_windows_watcher(app, stop_rx, debounce_ms, last_printer_ids, last_printers, is_running);

        #[cfg(not(any(target_os = "linux", target_os = "macos", target_os = "windows")))]
        {
            warn!("Printer monitoring not supported on this platform. Use manual refresh.");
        }
    }

    /// Linux implementation using inotify file system watching.
    #[cfg(target_os = "linux")]
    fn start_unix_watcher(
        &self,
        app: AppHandle,
        mut stop_rx: mpsc::Receiver<()>,
        debounce_ms: u64,
        last_printer_ids: Arc<RwLock<HashSet<String>>>,
        last_printers: Arc<RwLock<Vec<PrinterInfo>>>,
        is_running: Arc<RwLock<bool>>,
    ) {
        tauri::async_runtime::spawn(async move {
            // Create channel for file system events
            let (fs_tx, mut fs_rx) = mpsc::channel::<()>(100);

            // Set up file system watcher
            let watcher_result = Self::setup_unix_watcher(fs_tx);

            let _watcher = match watcher_result {
                Ok(w) => {
                    info!("File system watcher started (event-based, no polling)");
                    w
                }
                Err(e) => {
                    warn!(
                        "Failed to set up file system watcher: {}. Auto-detection disabled.",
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
                        Self::check_and_emit_changes(
                            &app,
                            &backend,
                            &last_printer_ids,
                            &last_printers,
                        ).await;
                    }
                }

                if !*is_running.read().await {
                    info!("Printer monitor stopped");
                    break;
                }
            }
        });
    }

    /// Set up the Linux inotify file system watcher.
    #[cfg(target_os = "linux")]
    fn setup_unix_watcher(tx: mpsc::Sender<()>) -> Result<notify::RecommendedWatcher, notify::Error> {
        use notify::{Config, Event, RecommendedWatcher, RecursiveMode, Watcher};
        use std::path::Path;

        let config = Config::default();

        let mut watcher = RecommendedWatcher::new(
            move |result: Result<Event, notify::Error>| {
                match result {
                    Ok(event) => {
                        debug!("File system event: {:?}", event.kind);
                        let _ = tx.blocking_send(());
                    }
                    Err(e) => {
                        warn!("File system watcher error: {}", e);
                    }
                }
            },
            config,
        )?;

        // CUPS configuration paths (Linux)
        let watch_paths = [
            "/etc/cups/printers.conf",
            "/etc/cups/ppd",
        ];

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

    /// macOS implementation using FSEvents directory watching.
    ///
    /// Watches the CUPS configuration directory for any changes.
    /// Falls back to polling if FSEvents fails (e.g., due to sandboxing).
    #[cfg(target_os = "macos")]
    fn start_macos_watcher(
        &self,
        app: AppHandle,
        mut stop_rx: mpsc::Receiver<()>,
        debounce_ms: u64,
        polling_ms: u64,
        last_printer_ids: Arc<RwLock<HashSet<String>>>,
        last_printers: Arc<RwLock<Vec<PrinterInfo>>>,
        is_running: Arc<RwLock<bool>>,
    ) {
        tauri::async_runtime::spawn(async move {
            // Try to set up FSEvents watcher
            let (fs_tx, mut fs_rx) = mpsc::channel::<()>(100);
            let watcher_result = Self::setup_macos_watcher(fs_tx);

            let backend = NativePrinterBackend::new();

            match watcher_result {
                Ok(_watcher) => {
                    info!("macOS FSEvents watcher started (event-based, no polling)");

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
                                tokio::time::sleep(Duration::from_millis(200)).await;

                                debug!("macOS FSEvents change detected, checking printers");
                                Self::check_and_emit_changes(
                                    &app,
                                    &backend,
                                    &last_printer_ids,
                                    &last_printers,
                                ).await;
                            }
                        }

                        if !*is_running.read().await {
                            info!("Printer monitor stopped");
                            break;
                        }
                    }
                }
                Err(e) => {
                    // Fall back to polling if FSEvents fails
                    warn!(
                        "FSEvents watcher failed: {}. Falling back to polling ({}ms interval)",
                        e, polling_ms
                    );

                    let poll_duration = Duration::from_millis(polling_ms);

                    loop {
                        tokio::select! {
                            _ = stop_rx.recv() => {
                                info!("Printer monitor received stop signal");
                                break;
                            }
                            _ = tokio::time::sleep(poll_duration) => {
                                if !*is_running.read().await {
                                    info!("Printer monitor stopped");
                                    break;
                                }

                                debug!("Polling for printer changes (fallback)");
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
        });
    }

    /// Set up macOS FSEvents watcher for CUPS directories.
    #[cfg(target_os = "macos")]
    fn setup_macos_watcher(tx: mpsc::Sender<()>) -> Result<notify::RecommendedWatcher, notify::Error> {
        use notify::{Config, Event, RecommendedWatcher, RecursiveMode, Watcher};
        use std::path::Path;

        // Use FSEvents-optimized config
        let config = Config::default();

        let mut watcher = RecommendedWatcher::new(
            move |result: Result<Event, notify::Error>| {
                match result {
                    Ok(event) => {
                        debug!("macOS FSEvents: {:?}", event.kind);
                        let _ = tx.blocking_send(());
                    }
                    Err(e) => {
                        warn!("macOS FSEvents error: {}", e);
                    }
                }
            },
            config,
        )?;

        // Watch CUPS directories (use directory watching, more reliable than file watching)
        // On macOS, /etc is a symlink to /private/etc
        let watch_dirs = [
            "/private/etc/cups",      // CUPS config directory (actual path on macOS)
            "/Library/Printers",      // Printer drivers and PPDs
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
            return Err(notify::Error::generic("No CUPS directories could be watched"));
        }

        Ok(watcher)
    }

    /// Windows implementation using Print Spooler Notification API.
    #[cfg(target_os = "windows")]
    fn start_windows_watcher(
        &self,
        app: AppHandle,
        mut stop_rx: mpsc::Receiver<()>,
        debounce_ms: u64,
        last_printer_ids: Arc<RwLock<HashSet<String>>>,
        last_printers: Arc<RwLock<Vec<PrinterInfo>>>,
        is_running: Arc<RwLock<bool>>,
    ) {
        use windows::Win32::Graphics::Printing::{
            FindClosePrinterChangeNotification, FindFirstPrinterChangeNotification,
            FindNextPrinterChangeNotification, OpenPrinterW, PRINTER_CHANGE_ADD_PRINTER,
            PRINTER_CHANGE_DELETE_PRINTER,
        };
        use windows::Win32::Foundation::{CloseHandle, HANDLE, INVALID_HANDLE_VALUE, WAIT_OBJECT_0};
        use windows::Win32::System::Threading::WaitForSingleObject;
        use windows::core::PCWSTR;

        tauri::async_runtime::spawn(async move {
            // Open handle to local print server (NULL = local server)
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

            // Check if handle is valid
            if change_handle.is_invalid() || change_handle == INVALID_HANDLE_VALUE {
                warn!("Failed to register for printer notifications. Auto-detection disabled.");
                let _ = unsafe { CloseHandle(printer_handle) };
                return;
            }

            info!("Windows Print Spooler notification registered (event-based, no polling)");

            let mut last_event_time = std::time::Instant::now();

            loop {
                // Check for stop signal (non-blocking)
                match stop_rx.try_recv() {
                    Ok(_) => {
                        info!("Printer monitor received stop signal");
                        break;
                    }
                    Err(mpsc::error::TryRecvError::Empty) => {}
                    Err(mpsc::error::TryRecvError::Disconnected) => break,
                }

                if !*is_running.blocking_read() {
                    break;
                }

                // Wait for printer change event (with timeout to allow checking stop signal)
                let wait_result = unsafe { WaitForSingleObject(change_handle, 1000) };

                if wait_result == WAIT_OBJECT_0 {
                    // Event signaled - printer change detected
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
                        // Debounce
                        let now = std::time::Instant::now();
                        if now.duration_since(last_event_time) >= Duration::from_millis(debounce_ms)
                        {
                            last_event_time = now;

                            debug!("Windows printer change detected (flags: 0x{:x})", change_flags);

                            // Use blocking task for async operations
                            let app_clone = app.clone();
                            let ids_clone = Arc::clone(&last_printer_ids);
                            let printers_clone = Arc::clone(&last_printers);

                            tauri::async_runtime::spawn(async move {
                                let backend = NativePrinterBackend::new();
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
                // WAIT_TIMEOUT is normal - just continue loop
            }

            // Cleanup
            unsafe {
                let _ = FindClosePrinterChangeNotification(change_handle);
                let _ = CloseHandle(printer_handle);
            }
            info!("Printer monitor stopped");
        });
    }

    /// Check for printer changes and emit events if needed.
    async fn check_and_emit_changes(
        app: &AppHandle,
        backend: &NativePrinterBackend,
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

        // Compare with last known state
        let last_ids = last_printer_ids.read().await;

        if current_ids != *last_ids {
            // Find added and removed printers
            let added_ids: HashSet<_> = current_ids.difference(&last_ids).collect();
            let removed_ids: Vec<String> = last_ids.difference(&current_ids).cloned().collect();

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
