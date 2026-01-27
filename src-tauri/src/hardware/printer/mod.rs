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
pub mod backend;
pub mod monitor;
pub mod types;

// CUPS wrapper for macOS and Linux
#[cfg(any(target_os = "macos", target_os = "linux"))]
pub mod cups;

// Platform-specific implementations
#[cfg(target_os = "linux")]
pub mod linux;

#[cfg(target_os = "macos")]
pub mod macos;

#[cfg(target_os = "windows")]
pub mod windows;

// Re-export common types
pub use backend::PrinterBackend;
pub use monitor::{PrinterEvent, PrinterListChangedEvent, PrinterMonitorConfig, PrinterMonitorTrait};
pub use types::{PrintJob, PrintResult, PrinterInfo, PrinterStatus};

// Re-export platform-specific implementations with unified names

/// Native printer backend for the current platform.
///
/// This is a type alias that resolves to the appropriate platform-specific
/// implementation at compile time.
#[cfg(target_os = "linux")]
pub type NativePrinterBackend = linux::LinuxPrinterBackend;

#[cfg(target_os = "macos")]
pub type NativePrinterBackend = macos::MacOSPrinterBackend;

#[cfg(target_os = "windows")]
pub type NativePrinterBackend = windows::WindowsPrinterBackend;

/// Printer monitor for the current platform.
///
/// This is a type alias that resolves to the appropriate platform-specific
/// implementation at compile time.
#[cfg(target_os = "linux")]
pub type PrinterMonitor = linux::LinuxPrinterMonitor;

#[cfg(target_os = "macos")]
pub type PrinterMonitor = macos::MacOSPrinterMonitor;

#[cfg(target_os = "windows")]
pub type PrinterMonitor = windows::WindowsPrinterMonitor;

// Fallback for unsupported platforms (compile error)
#[cfg(not(any(target_os = "linux", target_os = "macos", target_os = "windows")))]
compile_error!("Unsupported platform for printer module. Only Linux, macOS, and Windows are supported.");
