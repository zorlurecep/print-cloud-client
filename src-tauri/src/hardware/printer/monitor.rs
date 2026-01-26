//! Printer Monitor Trait
//!
//! Defines the interface for monitoring printer changes (additions/removals).
//! Platform-specific implementations are in linux/, macos/, and windows/ subdirectories.

use async_trait::async_trait;
use serde::{Deserialize, Serialize};
use tauri::AppHandle;

use super::types::PrinterInfo;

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
    /// Debounce duration for events (to batch rapid changes)
    pub debounce_duration_ms: u64,
    /// Polling interval for fallback polling (if event-based monitoring fails)
    pub polling_interval_ms: u64,
}

impl Default for PrinterMonitorConfig {
    fn default() -> Self {
        Self {
            debounce_duration_ms: 500,
            polling_interval_ms: 3000,
        }
    }
}

/// Trait for printer monitor implementations.
///
/// This trait defines the interface for monitoring printer changes.
/// Different platforms have different mechanisms:
/// - Linux: inotify on CUPS config files
/// - macOS: FSEvents on CUPS directories
/// - Windows: Print Spooler Notification API
#[async_trait]
pub trait PrinterMonitorTrait: Send + Sync {
    /// Start the printer monitor.
    ///
    /// This spawns a background task that watches for printer changes
    /// and emits events to the Tauri frontend.
    async fn start(&self, app: AppHandle);

    /// Stop the printer monitor.
    async fn stop(&self);

    /// Get the current list of printers (from cache).
    async fn get_printers(&self) -> Vec<PrinterInfo>;

    /// Force a refresh and emit events if there are changes.
    async fn refresh(&self, app: &AppHandle);

    /// Check if the monitor is currently running.
    async fn is_running(&self) -> bool;
}
