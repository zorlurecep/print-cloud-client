//! Mock Printer Monitor Implementation
//!
//! A mock implementation for UI development and testing.
//! Does not actually monitor for printer changes.

use async_trait::async_trait;
use log::info;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use tokio::sync::RwLock;

use tauri::{AppHandle, Emitter};

use crate::hardware::printer::monitor::{
    PrinterInfoEvent, PrinterListChangedEvent, PrinterMonitorTrait,
};
use crate::hardware::printer::types::{PrinterInfo, PrinterStatus};

/// Mock printer monitor for UI development.
///
/// This monitor doesn't actually watch for printer changes.
/// It just logs operations and maintains a static list of mock printers.
pub struct MockPrinterMonitor {
    /// Whether the monitor is running
    running: AtomicBool,
    /// Cached list of printers
    printers: Arc<RwLock<Vec<PrinterInfo>>>,
}

impl Default for MockPrinterMonitor {
    fn default() -> Self {
        Self::new()
    }
}

impl MockPrinterMonitor {
    /// Create a new mock printer monitor.
    pub fn new() -> Self {
        info!("[MockPrinterMonitor] Mock printer monitor initialized");
        Self {
            running: AtomicBool::new(false),
            printers: Arc::new(RwLock::new(Self::get_mock_printers())),
        }
    }

    /// Generate fake printers for testing.
    fn get_mock_printers() -> Vec<PrinterInfo> {
        vec![
            PrinterInfo {
                id: "mock-printer-1".to_string(),
                name: "Mock Office Printer".to_string(),
                driver: Some("Mock Driver v1.0".to_string()),
                uri: Some("mock://printer-1".to_string()),
                is_default: true,
                is_shared: false,
                status: PrinterStatus::Ready,
            },
            PrinterInfo {
                id: "mock-printer-2".to_string(),
                name: "Mock Network Printer".to_string(),
                driver: Some("Mock Driver v1.0".to_string()),
                uri: Some("mock://printer-2".to_string()),
                is_default: false,
                is_shared: true,
                status: PrinterStatus::Ready,
            },
            PrinterInfo {
                id: "mock-printer-3".to_string(),
                name: "Mock Color Printer".to_string(),
                driver: Some("Mock Color Driver v2.0".to_string()),
                uri: Some("mock://printer-3".to_string()),
                is_default: false,
                is_shared: false,
                status: PrinterStatus::Printing,
            },
            PrinterInfo {
                id: "mock-printer-offline".to_string(),
                name: "Mock Offline Printer".to_string(),
                driver: Some("Mock Driver v1.0".to_string()),
                uri: Some("mock://printer-offline".to_string()),
                is_default: false,
                is_shared: false,
                status: PrinterStatus::Offline,
            },
            PrinterInfo {
                id: "mock-printer-error".to_string(),
                name: "Mock Error Printer".to_string(),
                driver: Some("Mock Driver v1.0".to_string()),
                uri: Some("mock://printer-error".to_string()),
                is_default: false,
                is_shared: false,
                status: PrinterStatus::Error("Paper jam".to_string()),
            },
        ]
    }

    /// Emit the current printer list to the frontend.
    fn emit_printer_list(app: &AppHandle, printers: &[PrinterInfo]) {
        let event = PrinterListChangedEvent {
            printers: printers.iter().cloned().map(PrinterInfoEvent::from).collect(),
            added: Vec::new(),
            removed: Vec::new(),
        };

        if let Err(e) = app.emit("printer-list-changed", &event) {
            info!("[MockPrinterMonitor] Failed to emit printer-list-changed: {}", e);
        } else {
            info!(
                "[MockPrinterMonitor] Emitted printer-list-changed with {} printers",
                printers.len()
            );
        }
    }
}

#[async_trait]
impl PrinterMonitorTrait for MockPrinterMonitor {
    async fn start(&self, app: AppHandle) {
        info!("[MockPrinterMonitor] start() called");

        if self.running.swap(true, Ordering::SeqCst) {
            info!("[MockPrinterMonitor] Monitor already running");
            return;
        }

        info!("[MockPrinterMonitor] Mock monitor started (no actual monitoring)");

        // Emit initial printer list
        let printers = self.printers.read().await;
        Self::emit_printer_list(&app, &printers);
    }

    async fn stop(&self) {
        info!("[MockPrinterMonitor] stop() called");

        if !self.running.swap(false, Ordering::SeqCst) {
            info!("[MockPrinterMonitor] Monitor was not running");
            return;
        }

        info!("[MockPrinterMonitor] Mock monitor stopped");
    }

    async fn get_printers(&self) -> Vec<PrinterInfo> {
        info!("[MockPrinterMonitor] get_printers() called");

        let printers = self.printers.read().await;
        info!(
            "[MockPrinterMonitor] Returning {} cached printers",
            printers.len()
        );

        printers.clone()
    }

    async fn refresh(&self, app: &AppHandle) {
        info!("[MockPrinterMonitor] refresh() called");

        let printers = self.printers.read().await;
        Self::emit_printer_list(app, &printers);

        info!("[MockPrinterMonitor] Refresh complete");
    }

    async fn is_running(&self) -> bool {
        let running = self.running.load(Ordering::SeqCst);
        info!("[MockPrinterMonitor] is_running() = {}", running);
        running
    }
}
