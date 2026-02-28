//! Application Configuration
//!
//! Defines configuration options for the application.
//! At startup, config is loaded from `resources/config.json` bundled with the app.
//! Edit that file to change the remote server addresses without recompiling.

use serde::{Deserialize, Serialize};
use std::path::Path;
use tracing::warn;

/// Application configuration settings.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AppConfig {
    /// Base URL of the authentication service (e.g. "https://main.ats.yoa-lab.com").
    pub auth_base_url: String,

    /// Base URL of the WebSocket / print-cloud service (e.g. "https://main.pcs.yoa-lab.com").
    pub ws_base_url: String,

    /// Maximum number of reconnection attempts (0 = infinite)
    pub max_reconnect_attempts: u32,

    /// Delay between reconnection attempts in seconds
    pub reconnect_delay_secs: u64,

    /// Heartbeat interval in seconds
    pub heartbeat_interval_secs: u64,

    /// Connection timeout in seconds
    pub connection_timeout_secs: u64,

    /// Timeout waiting for all binary frames before a file_transfer_end, in seconds
    pub file_transfer_timeout_secs: u64,

    /// How often the printer monitor polls for changes, in seconds
    pub printer_monitor_interval_secs: u64,

    /// How long the scale monitor waits between reconnect attempts, in milliseconds
    pub scale_reconnect_interval_ms: u64,
}

impl Default for AppConfig {
    fn default() -> Self {
        Self {
            auth_base_url: "https://main.ats.yoa-lab.com".to_string(),
            ws_base_url: "https://main.pcs.yoa-lab.com".to_string(),
            max_reconnect_attempts: 5,
            reconnect_delay_secs: 5,
            heartbeat_interval_secs: 30,
            connection_timeout_secs: 10,
            file_transfer_timeout_secs: 60,
            printer_monitor_interval_secs: 5,
            scale_reconnect_interval_ms: 5000,
        }
    }
}

impl AppConfig {
    /// Returns the auth service URL to open in the browser for login.
    pub fn auth_url(&self) -> String {
        self.auth_base_url.clone()
    }

    /// Returns the WebSocket URL derived from `ws_base_url`.
    /// Converts `https://` → `wss://` and `http://` → `ws://`, then appends `/ws`.
    pub fn ws_url(&self) -> String {
        let base = self.ws_base_url.trim_end_matches('/');
        if base.starts_with("https://") {
            format!("{}/ws", base.replacen("https://", "wss://", 1))
        } else if base.starts_with("http://") {
            format!("{}/ws", base.replacen("http://", "ws://", 1))
        } else {
            format!("{}/ws", base)
        }
    }

    /// Load config from a `config.json` file in the given resource directory.
    /// Falls back to `Default::default()` on any error so the app always starts.
    pub fn from_resource_dir(dir: &Path) -> Self {
        let path = dir.join("config.json");
        match std::fs::read_to_string(&path) {
            Ok(contents) => match serde_json::from_str::<Self>(&contents) {
                Ok(config) => {
                    return config;
                }
                Err(e) => {
                    warn!("Failed to parse config.json: {}. Using defaults.", e);
                }
            },
            Err(e) => {
                warn!(
                    "Could not read config.json from {:?}: {}. Using defaults.",
                    path, e
                );
            }
        }
        Self::default()
    }
}
