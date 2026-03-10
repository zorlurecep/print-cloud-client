//! Wire protocol types.
//!
//! All WebSocket messages sent or received by this application are defined here.
//! Canonical types are used everywhere -- Tauri commands, Tauri events, and WebSocket
//! messages all use the same structs. Consumers adapt to these types, not the other
//! way around.
//!
//! # Outgoing messages
//! [`OutgoingMessage`] is a tagged enum. Each variant serialises to a JSON object
//! with a `"type"` field (snake_case variant name) and a `"payload"` field:
//!
//! ```json
//! { "type": "printer_list", "payload": { "printers": [...] } }
//! ```
//!
//! Use [`OutgoingMessage::to_json`] to obtain the wire string.

use serde::{Deserialize, Serialize};

use crate::printer::PrinterInfo;

// ---------------------------------------------------------------------------
// Payload types
// ---------------------------------------------------------------------------

/// Authentication payload sent on connect.
///
/// Includes the device's Ed25519 and X25519 public keys so PCS can:
/// - Store and verify subsequent message signatures (Phase 2).
/// - Encrypt sensitive payloads (print job content) back to this device (Phase 3).
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AuthPayload {
    pub token: String,
    pub device_name: String,
    pub machine_id: String,
    /// Base64-encoded Ed25519 verifying (public) key -- 32 bytes.
    pub ed25519_public_key: String,
    /// Base64-encoded X25519 public key -- 32 bytes.
    pub x25519_public_key: String,
}

/// Printer list payload.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PrinterListPayload {
    pub printers: Vec<PrinterInfo>,
}

/// Canonical scale reading -- display-converted values ready for consumers.
/// Units are already normalised (g->kg at ≥1000 g, oz->lb at ≥16 oz).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ScaleReading {
    pub weight: f64,
    /// Display unit string: "g", "kg", "oz", "lb"
    pub unit: String,
    /// Status string: "STABLE" | "UNSTABLE" | "OVERLOAD" | "UNDERLOAD" | "FAULT" | "UNKNOWN"
    pub status: String,
    /// ISO-8601 timestamp
    pub timestamp: String,
}

/// Scale connection / streaming state snapshot.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ScaleConnectionState {
    pub connected: bool,
    pub streaming: bool,
    pub stream_id: Option<String>,
}

/// Scale error sent to consumers.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ScaleReadError {
    /// Machine-readable code: "DEVICE_NOT_CONNECTED" | "READ_ALREADY_PENDING" | "SCALE_TIMEOUT" | "READ_ERROR"
    pub code: String,
    pub message: String,
    pub stream_id: Option<String>,
}

/// Job status update sent back to PCS after a URL-based print job completes.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct JobStatusPayload {
    pub job_id: String,
    /// "PRINTING" | "COMPLETED" | "FAILED"
    pub status: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

/// File transfer acknowledgement.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FileTransferAck {
    pub transfer_id: String,
    /// "ok" | "hash_mismatch"
    pub status: String,
}

/// Log lines response.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LogsResponse {
    pub lines: Vec<String>,
    pub file: Option<String>,
    pub total_lines: usize,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

/// Diagnostics snapshot response.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DiagnosticsResponse {
    /// The full diagnostics snapshot, or None if collection failed.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub snapshot: Option<crate::printer::diagnostics::types::DiagnosticsSnapshot>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

// ---------------------------------------------------------------------------
// Outgoing message enum
// ---------------------------------------------------------------------------

/// Every message this application sends over the WebSocket.
///
/// Serialises to `{ "type": "<snake_case_variant>", ... }` via serde's
/// internally-tagged enum representation.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum OutgoingMessage {
    /// Authentication handshake sent after the server's `welcome`.
    Auth {
        payload: AuthPayload,
    },

    /// Full printer list pushed to the cloud.
    PrinterList {
        payload: PrinterListPayload,
    },

    /// Current scale connection / streaming state.
    ScaleStatus {
        payload: ScaleConnectionState,
    },

    /// A single weight reading (one-shot or stream frame).
    ScaleReading {
        payload: ScaleReading,
        /// Echo of the request_id from a `scale_read_request` (one-shot only).
        #[serde(skip_serializing_if = "Option::is_none")]
        request_id: Option<String>,
        /// Present for streaming frames; null / absent for one-shot reads.
        #[serde(skip_serializing_if = "Option::is_none")]
        stream_id: Option<String>,
    },

    /// Scale error response.
    ScaleError {
        payload: ScaleReadError,
        #[serde(skip_serializing_if = "Option::is_none")]
        request_id: Option<String>,
    },

    /// Acknowledgement for a completed binary file transfer.
    FileTransferAck {
        payload: FileTransferAck,
    },

    /// Response to a `get_logs` request.
    LogsResponse {
        payload: LogsResponse,
    },

    /// Response to a `get_diagnostics` request.
    DiagnosticsResponse {
        payload: DiagnosticsResponse,
    },

    /// Job status update -- sent after URL-based print jobs.
    JobStatus {
        payload: JobStatusPayload,
    },

    /// Keepalive sent every 300 s.
    Heartbeat,
}

impl OutgoingMessage {
    /// Serialise to the WebSocket wire format.
    ///
    /// Panics only if the type contains non-serialisable data, which cannot
    /// happen for these well-defined structs.
    pub fn to_json(&self) -> String {
        serde_json::to_string(self).expect("OutgoingMessage serialisation is infallible")
    }
}
