//! Printer Module
//!
//! Platform-independent printer operations with OS-specific implementations.
//!
//! # Architecture
//!
//! This module provides two main traits:
//! - `PrinterBackend`: For printer operations (listing, printing, etc.)
//! - `PrinterMonitorTrait`: For monitoring printer changes (additions/removals)
//!
//! Each platform has its own implementation:
//! - Linux: Uses CUPS and inotify
//! - macOS: Uses CUPS and FSEvents
//! - Windows: Uses Print Spooler and Notification API
//! - Mock: For UI development (no actual printer interaction)
//!
//! # Features
//!
//! - `mock-printer`: Use mock printer driver instead of native OS drivers.
//!   Useful for UI development without needing actual printers.
//!
//! # Usage
//!
//! ```rust,ignore
//! use crate::hardware::printer::{NativePrinterBackend, PrinterMonitor, PrinterBackend};
//!
//! let backend = NativePrinterBackend::new();
//! let printers = backend.list_printers().await?;
//!
//! let monitor = PrinterMonitor::new();
//! monitor.start(app_handle).await;
//! ```

// Common types and traits
#[path = "printer_backend.rs"]
pub mod backend;
#[path = "printer_monitor.rs"]
pub mod monitor;
pub mod types;

// Mock implementation (always compiled, used when mock-printer feature is enabled)
#[path = "mock/mock.rs"]
pub mod mock;

// CUPS wrapper for macOS and Linux (only when not using mock)
#[cfg(all(
    any(target_os = "macos", target_os = "linux"),
    not(feature = "mock-printer")
))]
#[path = "cups/cups.rs"]
pub mod cups;

// Platform-specific implementations (only when not using mock)
#[cfg(all(target_os = "linux", not(feature = "mock-printer")))]
#[path = "linux/linux.rs"]
pub mod linux;

#[cfg(all(target_os = "macos", not(feature = "mock-printer")))]
#[path = "macos/macos.rs"]
pub mod macos;

#[cfg(all(target_os = "windows", not(feature = "mock-printer")))]
#[path = "windows/windows.rs"]
pub mod windows;

// Re-export common types
pub use backend::PrinterBackend;
pub use monitor::{PrinterEvent, PrinterListChangedEvent, PrinterMonitorConfig, PrinterMonitorTrait};
pub use types::{PrintJob, PrintResult, PrinterInfo, PrinterStatus};

// =============================================================================
// Type aliases for the active printer implementation
// =============================================================================

// When mock-printer feature is enabled, use mock implementations on all platforms
#[cfg(feature = "mock-printer")]
pub type NativePrinterBackend = mock::MockPrinterBackend;

#[cfg(feature = "mock-printer")]
pub type PrinterMonitor = mock::MockPrinterMonitor;

// When mock-printer is NOT enabled, use native platform implementations

/// Native printer backend for Linux (CUPS)
#[cfg(all(target_os = "linux", not(feature = "mock-printer")))]
pub type NativePrinterBackend = linux::LinuxPrinterBackend;

/// Native printer backend for macOS (CUPS)
#[cfg(all(target_os = "macos", not(feature = "mock-printer")))]
pub type NativePrinterBackend = macos::MacOSPrinterBackend;

/// Native printer backend for Windows (Print Spooler)
#[cfg(all(target_os = "windows", not(feature = "mock-printer")))]
pub type NativePrinterBackend = windows::WindowsPrinterBackend;

/// Printer monitor for Linux (inotify)
#[cfg(all(target_os = "linux", not(feature = "mock-printer")))]
pub type PrinterMonitor = linux::LinuxPrinterMonitor;

/// Printer monitor for macOS (FSEvents)
#[cfg(all(target_os = "macos", not(feature = "mock-printer")))]
pub type PrinterMonitor = macos::MacOSPrinterMonitor;

/// Printer monitor for Windows (Print Spooler Notifications)
#[cfg(all(target_os = "windows", not(feature = "mock-printer")))]
pub type PrinterMonitor = windows::WindowsPrinterMonitor;

// Fallback for unsupported platforms (compile error)
#[cfg(not(any(
    feature = "mock-printer",
    target_os = "linux",
    target_os = "macos",
    target_os = "windows"
)))]
compile_error!("Unsupported platform for printer module. Only Linux, macOS, and Windows are supported.");
