//! Connection Trait Definition
//!
//! Defines the interface that all connection implementations must follow.

use async_trait::async_trait;
use tauri::AppHandle;

/// Connection trait that abstracts the underlying connection implementation.
///
/// This trait provides a unified interface for different connection types
/// (WebSocket, REST API, JSON-RPC, etc.). The frontend interacts with this
/// interface without knowing the specific implementation details.
#[async_trait]
pub trait Connection: Send + Sync {
    /// Connect to the server at the given URL.
    async fn connect(&self, url: &str, app: &AppHandle) -> Result<String, String>;

    /// Disconnect from the server.
    async fn disconnect(&self, app: &AppHandle) -> Result<String, String>;

    /// Send a message to the server.
    async fn send_message(&self, message: String) -> Result<String, String>;

    /// Get the current connection status.
    async fn get_status(&self) -> String;
}
