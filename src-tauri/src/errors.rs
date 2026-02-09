//! Application Error Types
//!
//! Centralized error definitions for the application.
//! Uses `thiserror` for ergonomic error handling.

use thiserror::Error;

/// Errors that can occur during connection operations.
#[derive(Error, Debug)]
pub enum ConnectionError {
    #[error("Failed to connect to server: {0}")]
    ConnectionFailed(String),

    #[error("Already connected")]
    AlreadyConnected,

    #[error("Not connected")]
    NotConnected,

    #[error("Authentication failed: {0}")]
    AuthenticationFailed(String),

    #[error("Connection lost: {0}")]
    ConnectionLost(String),

    #[error("Failed to send message: {0}")]
    SendFailed(String),

    #[error("WebSocket error: {0}")]
    WebSocketError(String),
}

/// Errors that can occur during print operations.
#[derive(Error, Debug)]
pub enum PrintError {
    #[error("Printer not found: {0}")]
    PrinterNotFound(String),

    #[error("Failed to list printers: {0}")]
    ListFailed(String),

    #[error("Print job failed: {0}")]
    JobFailed(String),

    #[error("Printer offline: {0}")]
    PrinterOffline(String),

    #[error("Invalid print data: {0}")]
    InvalidData(String),
}

/// Errors that can occur during scale operations.
#[derive(Error, Debug)]
pub enum ScaleError {
    #[error("Scale not found: {0}")]
    ScaleNotFound(String),

    #[error("Failed to read weight: {0}")]
    ReadFailed(String),

    #[error("Scale not ready")]
    NotReady,

    #[error("Communication error: {0}")]
    CommunicationError(String),
}

/// Errors that can occur during configuration operations.
#[derive(Error, Debug)]
pub enum ConfigError {
    #[error("Invalid configuration: {0}")]
    Invalid(String),

    #[error("Failed to load configuration: {0}")]
    LoadFailed(String),

    #[error("Failed to save configuration: {0}")]
    SaveFailed(String),
}

// Implement conversion to String for Tauri command responses
impl From<ConnectionError> for String {
    fn from(err: ConnectionError) -> Self {
        err.to_string()
    }
}

impl From<PrintError> for String {
    fn from(err: PrintError) -> Self {
        err.to_string()
    }
}

impl From<ScaleError> for String {
    fn from(err: ScaleError) -> Self {
        err.to_string()
    }
}

impl From<ConfigError> for String {
    fn from(err: ConfigError) -> Self {
        err.to_string()
    }
}
