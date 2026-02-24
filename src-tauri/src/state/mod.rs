//! Application State
//!
//! This module manages the global application state.
//! State is shared across Tauri commands using `tauri::State`.

mod config;

pub use config::AppConfig;

use std::sync::Arc;
use tokio::sync::{Mutex, RwLock};

use crate::api::transfer::ActiveTransfer;
use crate::connection::Connection;
use crate::hardware::printer::{PrinterBackend, PrinterMonitor};
use crate::scale::types::ScaleState;

/// Backend mode for printer operations
#[derive(Debug, Clone, PartialEq)]
pub enum PrinterBackendMode {
    /// Use the platform-specific backend (macOS, Windows, etc.)
    Platform,
    /// Use the mock backend for testing
    Mock,
}

/// Connection status state machine.
#[derive(Debug, Clone, PartialEq)]
pub enum ConnectionStatus {
    /// Not connected to the server
    Disconnected,

    /// Currently attempting to connect
    Connecting,

    /// Connected and authenticating
    Authenticating,

    /// Successfully connected and authenticated
    Connected,

    /// Connection lost, attempting to reconnect
    Reconnecting { attempt: u32 },

    /// Connection error occurred
    Error(String),
}

impl Default for ConnectionStatus {
    fn default() -> Self {
        Self::Disconnected
    }
}

impl std::fmt::Display for ConnectionStatus {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Disconnected => write!(f, "disconnected"),
            Self::Connecting => write!(f, "connecting"),
            Self::Authenticating => write!(f, "authenticating"),
            Self::Connected => write!(f, "connected"),
            Self::Reconnecting { attempt } => write!(f, "reconnecting (attempt {})", attempt),
            Self::Error(msg) => write!(f, "error: {}", msg),
        }
    }
}

/// Global application state.
///
/// This struct holds all shared state that needs to be accessed
/// across different parts of the application.
pub struct AppState {
    /// The connection implementation (WebSocket, REST, etc.)
    pub connection: Arc<dyn Connection>,

    /// Current connection status
    pub connection_status: RwLock<ConnectionStatus>,

    /// Authentication token (if authenticated)
    pub auth_token: RwLock<Option<String>>,

    /// Application configuration
    pub config: RwLock<AppConfig>,

    /// Printer monitor for detecting printer changes
    pub printer_monitor: PrinterMonitor,

    /// Current printer backend mode (platform or mock)
    pub printer_backend_mode: RwLock<PrinterBackendMode>,

    /// Printer backend instance (single instance, reused)
    pub printer_backend: RwLock<Box<dyn PrinterBackend>>,

    /// Scale connection and streaming state
    pub scale: Arc<RwLock<ScaleState>>,

    /// In-progress binary file transfer (at most one at a time)
    pub active_transfer: Arc<Mutex<Option<ActiveTransfer>>>,
}

impl AppState {
    /// Create a new AppState with the given connection and default config.
    #[allow(dead_code)]
    pub fn new(connection: Arc<dyn Connection>) -> Self {
        let printer_backend = crate::hardware::printer::create_backend();

        Self {
            connection,
            connection_status: RwLock::new(ConnectionStatus::default()),
            auth_token: RwLock::new(None),
            config: RwLock::new(AppConfig::default()),
            printer_monitor: PrinterMonitor::new(crate::hardware::printer::create_backend()),
            printer_backend_mode: RwLock::new(PrinterBackendMode::Platform),
            printer_backend: RwLock::new(printer_backend),
            scale: Arc::new(RwLock::new(ScaleState::default())),
            active_transfer: Arc::new(Mutex::new(None)),
        }
    }

    /// Create a new AppState with custom configuration.
    pub fn with_config(connection: Arc<dyn Connection>, config: AppConfig) -> Self {
        let printer_backend = crate::hardware::printer::create_backend();

        Self {
            connection,
            connection_status: RwLock::new(ConnectionStatus::default()),
            auth_token: RwLock::new(None),
            config: RwLock::new(config),
            printer_monitor: PrinterMonitor::new(crate::hardware::printer::create_backend()),
            printer_backend_mode: RwLock::new(PrinterBackendMode::Platform),
            printer_backend: RwLock::new(printer_backend),
            scale: Arc::new(RwLock::new(ScaleState::default())),
            active_transfer: Arc::new(Mutex::new(None)),
        }
    }

    /// Update the connection status.
    pub async fn set_connection_status(&self, status: ConnectionStatus) {
        let mut current = self.connection_status.write().await;
        *current = status;
    }

    /// Get the current connection status.
    pub async fn get_connection_status(&self) -> ConnectionStatus {
        self.connection_status.read().await.clone()
    }

    /// Set the authentication token.
    pub async fn set_auth_token(&self, token: Option<String>) {
        let mut current = self.auth_token.write().await;
        *current = token;
    }

    /// Get the authentication token.
    pub async fn get_auth_token(&self) -> Option<String> {
        self.auth_token.read().await.clone()
    }

    /// Get the WebSocket URL from config.
    pub async fn get_ws_url(&self) -> String {
        self.config.read().await.ws_url()
    }

    /// Get the auth URL from config.
    pub async fn get_auth_url(&self) -> String {
        self.config.read().await.auth_url()
    }

    /// Toggle the printer backend mode between Platform and Mock.
    pub async fn toggle_printer_backend(&self) -> PrinterBackendMode {
        let mut mode = self.printer_backend_mode.write().await;
        let new_mode = match *mode {
            PrinterBackendMode::Platform => PrinterBackendMode::Mock,
            PrinterBackendMode::Mock => PrinterBackendMode::Platform,
        };
        *mode = new_mode.clone();

        // Swap the actual backend instance
        let mut backend = self.printer_backend.write().await;
        *backend = match new_mode {
            PrinterBackendMode::Platform => crate::hardware::printer::create_backend(),
            PrinterBackendMode::Mock => {
                Box::new(crate::hardware::printer::backends::mock::MockBackend::new())
            }
        };

        new_mode
    }

    /// Get the current printer backend mode.
    pub async fn get_printer_backend_mode(&self) -> PrinterBackendMode {
        self.printer_backend_mode.read().await.clone()
    }
}
