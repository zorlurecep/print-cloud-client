// hardware/printer/diagnostics/backends/mod.rs

#[cfg(target_os = "macos")]
pub mod macos;

#[cfg(target_os = "windows")]
pub mod windows;

pub mod mock;
