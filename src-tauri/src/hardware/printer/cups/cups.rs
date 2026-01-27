//! CUPS Wrapper Module
//!
//! Safe Rust wrappers around the CUPS printing library FFI.
//! Used by both macOS and Linux printer backends.

mod api;

pub use api::{CupsApi, CupsPrinter, CupsPrinterState};

mod api;

pub use api::{CupsApi, CupsPrinter, CupsPrinterState};
