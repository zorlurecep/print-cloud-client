//! Application State
//!
//! This module manages the global application state.
//! State is shared across Tauri commands using `tauri::State`.

mod config;

pub use config::AppConfig;

use std::path::PathBuf;
use std::sync::Arc;
use tokio::sync::{Mutex, RwLock};

use crate::api::transfer::ActiveTransfer;
use crate::connection::Connection;
use crate::crypto::keys::DeviceKeyPair;
use crate::printer::{PrinterBackend, PrinterMonitor};
use crate::protocol::OutgoingMessage;
use crate::scale::types::ScaleState;
use ed25519_dalek::VerifyingKey;

/// Shared token store for the auth bridge server.
/// The server is started once and this store is polled by `poll_for_token`.
pub type AuthBridgeTokenStore = Arc<Mutex<Option<String>>>;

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

    /// Unix timestamp (seconds) when the current token was issued or last refreshed.
    /// Used to proactively refresh before the JWT exp claim is hit.
    pub token_issued_at: RwLock<Option<u64>>,

    /// Application configuration
    pub config: RwLock<AppConfig>,

    /// Printer monitor for detecting printer changes
    pub printer_monitor: PrinterMonitor,

    /// Printer backend -- single shared instance used for all printer operations
    pub printer_backend: Arc<dyn PrinterBackend>,

    /// Scale connection and streaming state
    pub scale: Arc<RwLock<ScaleState>>,

    /// In-progress binary file transfer (at most one at a time)
    pub active_transfer: Arc<Mutex<Option<ActiveTransfer>>>,

    /// Token store shared with the auth bridge server (started once at app init).
    pub auth_bridge_token: AuthBridgeTokenStore,

    /// Device asymmetric key pair -- Ed25519 for signing, X25519 for decryption.
    /// Generated once on first run and persisted in the OS keychain.
    pub device_key_pair: Arc<DeviceKeyPair>,

    /// Current PCS Ed25519 verifying key used to authenticate inbound WS messages.
    /// Initialised from the compiled-in constant; updated at startup by fetching
    /// `{pcs_http_url}/.well-known/pubkey` so key rotation doesn't require a rebuild.
    pub pcs_verifying_key: RwLock<VerifyingKey>,

    /// App data directory, used for persisting the auth token across restarts.
    /// None only in tests or environments where the path cannot be resolved.
    pub data_dir: Option<PathBuf>,

    /// Stable machine UUID, used as the binding key for encrypted files.
    pub machine_id: String,
}

impl AppState {
    /// Create a new AppState with custom configuration.
    pub fn with_config(
        connection: Arc<dyn Connection>,
        config: AppConfig,
        device_key_pair: DeviceKeyPair,
        pcs_verifying_key: VerifyingKey,
        data_dir: PathBuf,
        machine_id: String,
    ) -> Self {
        let backend = crate::printer::create_backend();

        let poll_interval = std::time::Duration::from_secs(config.printer_monitor_interval_secs);


        Self {
            connection,
            connection_status: RwLock::new(ConnectionStatus::default()),
            auth_token: RwLock::new(None),
            token_issued_at: RwLock::new(None),
            config: RwLock::new(config),
            printer_monitor: PrinterMonitor::new(Arc::clone(&backend), poll_interval),
            printer_backend: backend,
            scale: Arc::new(RwLock::new(ScaleState::default())),
            active_transfer: Arc::new(Mutex::new(None)),
            auth_bridge_token: Arc::new(Mutex::new(None)),
            device_key_pair: Arc::new(device_key_pair),
            pcs_verifying_key: RwLock::new(pcs_verifying_key),
            data_dir: Some(data_dir),
            machine_id,
        }
    }

    /// Replace the in-memory PCS verifying key with a freshly fetched one.
    pub async fn update_pcs_verifying_key(&self, key: VerifyingKey) {
        *self.pcs_verifying_key.write().await = key;
    }

    /// Return a copy of the current PCS verifying key.
    pub async fn get_pcs_verifying_key(&self) -> VerifyingKey {
        *self.pcs_verifying_key.read().await
    }

    /// Update the connection status.
    pub async fn set_connection_status(&self, status: ConnectionStatus) {
        #[cfg(not(debug_assertions))]
        crate::tray::update_tray_status(&status.to_string());
        let mut current = self.connection_status.write().await;
        *current = status;
    }

    /// Get the current connection status.
    pub async fn get_connection_status(&self) -> ConnectionStatus {
        self.connection_status.read().await.clone()
    }

    /// Set the authentication token and record when it was issued.
    /// Automatically persists to / removes `auth_token.dat` in the app data directory.
    pub async fn set_auth_token(&self, token: Option<String>) {
        let has_token = token.is_some();

        if let Some(ref dir) = self.data_dir {
            match &token {
                Some(t) => crate::crypto::token_store::save_token(dir, &self.machine_id, t),
                None => crate::crypto::token_store::delete_token(dir),
            }
        }

        {
            let mut current = self.auth_token.write().await;
            *current = token;
        }
        let mut issued = self.token_issued_at.write().await;
        *issued = if has_token {
            Some(
                std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .map(|d| d.as_secs())
                    .unwrap_or(0),
            )
        } else {
            None
        };
    }

    /// Get the authentication token.
    pub async fn get_auth_token(&self) -> Option<String> {
        self.auth_token.read().await.clone()
    }

    /// Seconds since the current token was issued (or refreshed). None if no token.
    pub async fn token_age_secs(&self) -> Option<u64> {
        let issued = *self.token_issued_at.read().await;
        issued.map(|t| {
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_secs().saturating_sub(t))
                .unwrap_or(0)
        })
    }

    /// Get the auth service base URL from config.
    pub async fn get_auth_base_url(&self) -> String {
        self.config.read().await.auth_base_url.clone()
    }

    /// Returns true if the token is past 80% of its expected TTL and should be refreshed proactively.
    pub async fn should_proactive_refresh(&self) -> bool {
        let token_ttl_secs = self.config.read().await.token_ttl_secs;
        let threshold = (token_ttl_secs as f64 * 0.8) as u64;
        match self.token_age_secs().await {
            Some(age) => age >= threshold,
            None => false,
        }
    }

    /// Get the WebSocket URL from config.
    pub async fn get_ws_url(&self) -> String {
        self.config.read().await.ws_url()
    }

    /// Get the auth URL from config.
    pub async fn get_auth_url(&self) -> String {
        self.config.read().await.auth_url()
    }

    /// Sign `msg` with the device Ed25519 key and send it over the WebSocket.
    ///
    /// This is the **only** method that should be used to send outbound messages.
    /// It wraps the message in a [`crate::crypto::signing::SignedMessage`] envelope
    /// before handing the JSON string to the transport layer.
    ///
    /// To add payload encryption for a specific message type in the future,
    /// encrypt the payload inside [`crate::crypto::signing::sign_outgoing`] before
    /// the signature is computed -- no call-site changes required.
    pub async fn send_signed_message(&self, msg: OutgoingMessage) -> Result<(), String> {
        let json =
            crate::crypto::signing::sign_outgoing(&msg, &self.device_key_pair.ed25519_signing_key);
        self.connection.send_message(json).await.map(|_| ())
    }
}
