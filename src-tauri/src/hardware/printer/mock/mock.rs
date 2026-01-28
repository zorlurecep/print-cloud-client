//! Mock Printer Module
//!
//! A mock printer implementation for UI development and testing.
//! Does not interact with actual printers - just logs operations.

#[path = "mock_backend.rs"]
mod backend;
#[path = "mock_monitor.rs"]
mod monitor;

pub use backend::MockPrinterBackend;
pub use monitor::MockPrinterMonitor;
