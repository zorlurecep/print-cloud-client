//! Connection Module
//!
//! This module handles connections to the cloud service.
//! It provides a trait-based abstraction allowing different
//! connection implementations (WebSocket, REST, JSON-RPC, etc.).

pub mod commands;
mod traits;
mod websocket;

pub use traits::Connection;
pub use websocket::WebSocketConnection;
