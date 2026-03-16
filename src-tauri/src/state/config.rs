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

    /// Expected token lifetime in seconds (used to compute when to proactively refresh).
    /// Set this to match TOKEN_EXPIRY_HOURS * 3600 on the auth service.
    /// PCC will refresh when the token is 80% through its lifetime.
    pub token_ttl_secs: u64,

    /// How long to keep transfer temp files (pcc_transfer_*) before cleaning them up, in hours.
    pub transfer_retention_hours: u64,

    /// How often to run the transfer temp file cleanup task, in minutes.
    pub transfer_cleanup_interval_minutes: u64,
}

impl Default for AppConfig {
    fn default() -> Self {
        // Every value is baked in at compile time by build.rs reading resources/config.json
        // and emitting cargo:rustc-env=PCC_* variables consumed by option_env!() here.
        // Changing config.json requires a rebuild; the hard-coded literals below are the
        // production fallbacks used only if config.json was absent at build time.
        Self {
            auth_base_url: option_env!("PCC_AUTH_BASE_URL")
                .unwrap_or("https://main.ats.yoa-lab.com")
                .to_string(),
            ws_base_url: option_env!("PCC_WS_BASE_URL")
                .unwrap_or("https://main.pcs.yoa-lab.com")
                .to_string(),
            max_reconnect_attempts: option_env!("PCC_MAX_RECONNECT_ATTEMPTS")
                .and_then(|v| v.parse().ok())
                .unwrap_or(0),
            reconnect_delay_secs: option_env!("PCC_RECONNECT_DELAY_SECS")
                .and_then(|v| v.parse().ok())
                .unwrap_or(5),
            heartbeat_interval_secs: option_env!("PCC_HEARTBEAT_INTERVAL_SECS")
                .and_then(|v| v.parse().ok())
                .unwrap_or(300),
            connection_timeout_secs: option_env!("PCC_CONNECTION_TIMEOUT_SECS")
                .and_then(|v| v.parse().ok())
                .unwrap_or(10),
            file_transfer_timeout_secs: option_env!("PCC_FILE_TRANSFER_TIMEOUT_SECS")
                .and_then(|v| v.parse().ok())
                .unwrap_or(60),
            printer_monitor_interval_secs: option_env!("PCC_PRINTER_MONITOR_INTERVAL_SECS")
                .and_then(|v| v.parse().ok())
                .unwrap_or(5),
            scale_reconnect_interval_ms: option_env!("PCC_SCALE_RECONNECT_INTERVAL_MS")
                .and_then(|v| v.parse().ok())
                .unwrap_or(5000),
            token_ttl_secs: option_env!("PCC_TOKEN_TTL_SECS")
                .and_then(|v| v.parse().ok())
                .unwrap_or(3600),
            transfer_retention_hours: option_env!("PCC_TRANSFER_RETENTION_HOURS")
                .and_then(|v| v.parse().ok())
                .unwrap_or(1),
            transfer_cleanup_interval_minutes: option_env!("PCC_TRANSFER_CLEANUP_INTERVAL_MINUTES")
                .and_then(|v| v.parse().ok())
                .unwrap_or(15),
        }
    }
}

impl AppConfig {
    /// Returns the auth service URL to open in the browser for login.
    pub fn auth_url(&self) -> String {
        self.auth_base_url.clone()
    }

    /// Returns the HTTP base URL for PCS derived from `ws_base_url`.
    /// Converts `wss://` -> `https://` and `ws://` -> `http://`, stripping trailing slashes.
    /// Used for REST calls to PCS (e.g. `/.well-known/pubkey`).
    pub fn pcs_http_url(&self) -> String {
        let base = self.ws_base_url.trim_end_matches('/');
        if base.starts_with("wss://") {
            base.replacen("wss://", "https://", 1)
        } else if base.starts_with("ws://") {
            base.replacen("ws://", "http://", 1)
        } else {
            base.to_string()
        }
    }

    /// Returns the WebSocket URL derived from `ws_base_url`.
    /// Converts `https://` -> `wss://` and `http://` -> `ws://`, then appends `/ws`.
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

#[cfg(test)]
mod tests {
    use super::*;
    fn default_config() -> AppConfig {
        AppConfig::default()
    }

    // --- ws_url() conversion ---

    #[test]
    fn ws_url_converts_https_to_wss() {
        let mut cfg = default_config();
        cfg.ws_base_url = "https://example.com".to_string();
        assert_eq!(cfg.ws_url(), "wss://example.com/ws");
    }

    #[test]
    fn ws_url_converts_http_to_ws() {
        let mut cfg = default_config();
        cfg.ws_base_url = "http://localhost:3000".to_string();
        assert_eq!(cfg.ws_url(), "ws://localhost:3000/ws");
    }

    #[test]
    fn ws_url_strips_trailing_slash() {
        let mut cfg = default_config();
        cfg.ws_base_url = "https://example.com/".to_string();
        assert_eq!(cfg.ws_url(), "wss://example.com/ws");
    }

    #[test]
    fn ws_url_no_scheme_passthrough() {
        let mut cfg = default_config();
        cfg.ws_base_url = "localhost:3000".to_string();
        assert_eq!(cfg.ws_url(), "localhost:3000/ws");
    }

    // --- from_resource_dir() ---

    #[test]
    fn from_resource_dir_loads_valid_json() {
        let dir = tempfile::tempdir().unwrap();
        let json = serde_json::json!({
            "auth_base_url": "https://auth.test",
            "ws_base_url": "https://ws.test",
            "max_reconnect_attempts": 3,
            "reconnect_delay_secs": 2,
            "heartbeat_interval_secs": 15,
            "connection_timeout_secs": 5,
            "file_transfer_timeout_secs": 30,
            "printer_monitor_interval_secs": 10,
            "scale_reconnect_interval_ms": 2000
        });
        std::fs::write(dir.path().join("config.json"), json.to_string()).unwrap();

        let cfg = AppConfig::from_resource_dir(dir.path());
        assert_eq!(cfg.auth_base_url, "https://auth.test");
        assert_eq!(cfg.max_reconnect_attempts, 3);
        assert_eq!(cfg.file_transfer_timeout_secs, 30);
    }

    #[test]
    fn from_resource_dir_falls_back_on_bad_json() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("config.json"), "not valid json").unwrap();
        let cfg = AppConfig::from_resource_dir(dir.path());
        // Should not panic and should return defaults
        assert_eq!(
            cfg.max_reconnect_attempts,
            AppConfig::default().max_reconnect_attempts
        );
    }

    #[test]
    fn from_resource_dir_falls_back_when_file_missing() {
        let dir = tempfile::tempdir().unwrap();
        // Don't write any config.json
        let cfg = AppConfig::from_resource_dir(dir.path());
        assert_eq!(
            cfg.heartbeat_interval_secs,
            AppConfig::default().heartbeat_interval_secs
        );
    }
}
