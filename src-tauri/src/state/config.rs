//! Application Configuration
//!
//! Defines configuration options for the application.

use serde::{Deserialize, Serialize};

/// Application configuration settings.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AppConfig {
    /// WebSocket server URL
    pub server_url: String,

    /// Maximum number of reconnection attempts (0 = infinite)
    pub max_reconnect_attempts: u32,

    /// Delay between reconnection attempts in seconds
    pub reconnect_delay_secs: u64,

    /// Heartbeat interval in seconds
    pub heartbeat_interval_secs: u64,

    /// Connection timeout in seconds
    pub connection_timeout_secs: u64,
}

impl Default for AppConfig {
    fn default() -> Self {
        Self {
            server_url: "ws://localhost:3000/ws".to_string(),
            max_reconnect_attempts: 5,
            reconnect_delay_secs: 5,
            heartbeat_interval_secs: 30,
            connection_timeout_secs: 10,
        }
    }
}

impl AppConfig {
    /// Create a new configuration with a custom server URL.
    pub fn with_server_url(server_url: impl Into<String>) -> Self {
        Self {
            server_url: server_url.into(),
            ..Default::default()
        }
    }
}
