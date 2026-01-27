//! Mock Printer Module
//!
//! A mock printer implementation for UI development and testing.
//! Does not interact with actual printers - just logs operations.

mod backend;
mod monitor;

pub use backend::MockPrinterBackend;
pub use monitor::MockPrinterMonitor;
