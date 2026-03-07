//! Ed25519 message signing for outbound WebSocket messages.
//!
//! Every message sent by PCC is wrapped in a [`SignedMessage`] envelope that
//! contains a detached Ed25519 signature. PCS verifies the signature against the
//! device's registered public key before processing any message.
//!
//! # Signature input
//!
//! The bytes fed to Ed25519 are the UTF-8 encoding of:
//!
//! ```text
//! "{id}|{type}|{timestamp}|{base64(sha256(canonical_payload_json))}"
//! ```
//!
//! - `id`        — UUID v4, unique per message (prevents cross-message replay).
//! - `type`      — message type string (e.g. `"auth"`, `"heartbeat"`).
//! - `timestamp` — Unix milliseconds; PCS rejects messages outside a ±30 s window.
//! - `sha256`    — payload integrity; protects against partial-body manipulation.
//!
//! # Extensibility
//!
//! [`sign_outgoing`] is the single call site for all outbound messages. Adding
//! encryption for a specific message type requires only changing the call site
//! for that type — the signing envelope stays the same.

use base64::{engine::general_purpose::STANDARD as BASE64, Engine as _};
use ed25519_dalek::{Signer, SigningKey};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use tracing::{trace, warn};
use uuid::Uuid;

use crate::protocol::OutgoingMessage;

// ---------------------------------------------------------------------------
// Wire types
// ---------------------------------------------------------------------------

/// Signature block attached to every outbound message.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MessageSignature {
    /// Envelope schema version — always `1` for now.
    pub v: u8,
    /// Algorithm identifier — `"ed25519"`.
    pub alg: String,
    /// Base64-encoded 64-byte Ed25519 signature.
    pub val: String,
}

/// The signed wire envelope wrapping every outbound WebSocket message.
///
/// Replaces the bare `{ "type": "...", "payload": { ... } }` format with a
/// structure that PCS can authenticate before parsing the payload.
#[derive(Debug, Serialize, Deserialize)]
pub struct SignedMessage {
    /// UUID v4 — unique per message.  PCS uses this for replay detection.
    pub id: String,
    /// Snake_case message type (mirrors `OutgoingMessage` variant names).
    #[serde(rename = "type")]
    pub msg_type: String,
    /// Message payload — same JSON object that was previously the top-level payload.
    pub payload: serde_json::Value,
    /// Unix timestamp in milliseconds when this message was signed.
    pub timestamp: u64,
    /// Detached Ed25519 signature over `id|type|timestamp|base64(sha256(payload))`.
    pub sig: MessageSignature,
}

impl SignedMessage {
    /// Serialize to the WebSocket wire format.
    pub fn to_json(&self) -> String {
        serde_json::to_string(self).expect("SignedMessage serialisation is infallible")
    }
}

// ---------------------------------------------------------------------------
// Public API
// ---------------------------------------------------------------------------

/// Sign an [`OutgoingMessage`] and return the JSON wire string.
///
/// This is the **only** function that should be called when sending a message.
/// It extracts the type and payload from the message, signs the envelope, and
/// returns the final JSON ready to send over the WebSocket.
///
/// To add payload encryption for a specific message type in the future,
/// encrypt the payload here before passing it to [`sign_message`].
pub fn sign_outgoing(msg: &OutgoingMessage, signing_key: &SigningKey) -> String {
    // Serialise to a generic Value so we can split type from payload.
    let value =
        serde_json::to_value(msg).expect("OutgoingMessage serialisation is infallible");

    let msg_type = value
        .get("type")
        .and_then(|v| v.as_str())
        .unwrap_or("unknown")
        .to_string();

    // Heartbeat has no `payload` field — use an empty object as the canonical value.
    let payload = value
        .get("payload")
        .cloned()
        .unwrap_or_else(|| serde_json::Value::Object(serde_json::Map::new()));

    sign_message(&msg_type, payload, signing_key).to_json()
}

/// Build and sign a [`SignedMessage`] from raw parts.
///
/// Prefer [`sign_outgoing`] for typed messages. Use this directly only when
/// you have a raw type+payload (e.g. the token-refresh signature).
pub fn sign_message(
    msg_type: &str,
    payload: serde_json::Value,
    signing_key: &SigningKey,
) -> SignedMessage {
    let id = Uuid::new_v4().to_string();
    let timestamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0);

    // Canonical payload JSON — deterministic because serde_json preserves insertion order.
    let payload_json =
        serde_json::to_string(&payload).expect("payload serialisation is infallible");

    // SHA-256 of payload JSON, then Base64-encoded.
    let payload_hash = BASE64.encode(Sha256::digest(payload_json.as_bytes()));

    // Signing input: pipe-delimited fields.
    let signing_input = format!("{}|{}|{}|{}", id, msg_type, timestamp, payload_hash);

    let signature = signing_key.sign(signing_input.as_bytes());
    let sig_b64 = BASE64.encode(signature.to_bytes());

    trace!(
        "[CRYPTO] Message signed | type=\"{}\" id={} ts={}",
        msg_type, id, timestamp
    );

    SignedMessage {
        id,
        msg_type: msg_type.to_string(),
        payload,
        timestamp,
        sig: MessageSignature {
            v: 1,
            alg: "ed25519".to_string(),
            val: sig_b64,
        },
    }
}

// ---------------------------------------------------------------------------
// Incoming message verification (Phase 2 activation point)
// ---------------------------------------------------------------------------

/// Verify the Ed25519 signature on an incoming message from PCS.
///
/// **Phase 1 status:** PCS does not sign outbound messages yet.  This function
/// logs a `debug` when no signature is present (expected) and a `warn` when a
/// signature is present but cannot be verified (should not happen).
///
/// In Phase 2, when PCS starts signing, change the missing-signature branch to
/// return `Err(...)` and pass in the actual bundled PCS verifying key.
pub fn verify_incoming(raw_json: &serde_json::Value) -> Result<(), String> {
    let sig_field = raw_json.get("sig");

    if sig_field.is_none() {
        // Expected in Phase 1 — PCS does not sign yet.
        trace!(
            "[CRYPTO] Incoming message has no signature \
             (expected until Phase 2 — PCS signing not yet active)"
        );
        return Ok(());
    }

    // Signature present but we have no PCS verifying key yet — log and accept.
    // Phase 2: replace this block with actual verification against the bundled key.
    warn!(
        "[CRYPTO] Incoming message has an unexpected 'sig' field — \
         Phase 2 verification is not yet active. Accepting message."
    );
    Ok(())
}
