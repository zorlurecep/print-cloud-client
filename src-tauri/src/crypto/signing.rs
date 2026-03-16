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
//! - `id`        -- UUID v4, unique per message (prevents cross-message replay).
//! - `type`      -- message type string (e.g. `"auth"`, `"heartbeat"`).
//! - `timestamp` -- Unix milliseconds; PCS rejects messages outside a ±30 s window.
//! - `sha256`    -- payload integrity; protects against partial-body manipulation.
//!
//! # Extensibility
//!
//! [`sign_outgoing`] is the single call site for all outbound messages. Adding
//! encryption for a specific message type requires only changing the call site
//! for that type -- the signing envelope stays the same.

use base64::{engine::general_purpose::STANDARD as BASE64, Engine as _};
use ed25519_dalek::{Signer, SigningKey, Verifier, VerifyingKey};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use tracing::trace;
use uuid::Uuid;

use crate::protocol::OutgoingMessage;

// ---------------------------------------------------------------------------
// Wire types
// ---------------------------------------------------------------------------

/// Signature block attached to every outbound message.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MessageSignature {
    /// Envelope schema version -- always `1` for now.
    pub v: u8,
    /// Algorithm identifier -- `"ed25519"`.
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
    /// UUID v4 -- unique per message.  PCS uses this for replay detection.
    pub id: String,
    /// Snake_case message type (mirrors `OutgoingMessage` variant names).
    #[serde(rename = "type")]
    pub msg_type: String,
    /// Message payload -- same JSON object that was previously the top-level payload.
    pub payload: serde_json::Value,
    /// ISO 8601 timestamp when this message was signed.
    pub timestamp: String,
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
// Canonical JSON serialisation
// ---------------------------------------------------------------------------

/// Produce a canonical JSON string that matches JavaScript's `JSON.stringify` output.
///
/// Rules (mirror PCS `canonicalJSON` in crypto.service.ts):
/// - Object keys sorted alphabetically at every nesting level.
/// - Float numbers that are whole values (e.g. `0.0`, `1.0`) are serialised
///   without a decimal point (`"0"`, `"1"`), matching JS `JSON.stringify` behaviour.
///   serde_json would otherwise emit `"0.0"`, producing a different hash.
fn canonical_json(value: &serde_json::Value) -> String {
    match value {
        serde_json::Value::Object(map) => {
            let mut keys: Vec<&str> = map.keys().map(String::as_str).collect();
            keys.sort_unstable();
            let pairs: Vec<String> = keys
                .iter()
                .map(|k| {
                    format!(
                        "{}:{}",
                        serde_json::to_string(k).unwrap(),
                        canonical_json(&map[*k])
                    )
                })
                .collect();
            format!("{{{}}}", pairs.join(","))
        }
        serde_json::Value::Array(arr) => {
            let items: Vec<String> = arr.iter().map(canonical_json).collect();
            format!("[{}]", items.join(","))
        }
        serde_json::Value::Number(n) => {
            // Normalise whole-number floats to integer form ("0" not "0.0")
            // so the hash matches JavaScript's JSON.stringify output.
            if let Some(f) = n.as_f64() {
                if f.fract() == 0.0 && f.is_finite() {
                    return format!("{}", f as i64);
                }
            }
            n.to_string()
        }
        other => serde_json::to_string(other).unwrap(),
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
    let mut value = serde_json::to_value(msg).expect("OutgoingMessage serialisation is infallible");

    let msg_type = value
        .get("type")
        .and_then(|v| v.as_str())
        .unwrap_or("unknown")
        .to_string();

    // Heartbeat has no `payload` field -- use an empty object as the canonical value.
    let payload = value
        .get("payload")
        .cloned()
        .unwrap_or_else(|| serde_json::Value::Object(serde_json::Map::new()));

    // Collect any extra envelope-level fields beyond "type" and "payload"
    // (e.g. request_id, stream_id on ScaleReading).  These are not signed but
    // are passed through so PCS can read them for correlation.
    let extras: Vec<(String, serde_json::Value)> =
        if let serde_json::Value::Object(ref mut map) = value {
            map.remove("type");
            map.remove("payload");
            map.iter().map(|(k, v)| (k.clone(), v.clone())).collect()
        } else {
            vec![]
        };

    let signed = sign_message(&msg_type, payload, signing_key);

    if extras.is_empty() {
        return signed.to_json();
    }

    // Merge extra fields into the signed envelope JSON.
    let mut envelope =
        serde_json::to_value(&signed).expect("SignedMessage serialisation is infallible");
    if let serde_json::Value::Object(ref mut map) = envelope {
        for (k, v) in extras {
            map.insert(k, v);
        }
    }
    serde_json::to_string(&envelope).expect("envelope serialisation is infallible")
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
    let timestamp = chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Millis, true);

    // Canonical payload JSON -- keys sorted alphabetically (BTreeMap), floats normalised
    // to match JavaScript's JSON.stringify behaviour (whole-number floats -> integer form,
    // e.g. 0.0 -> "0" not "0.0").  PCS verifies using the same canonical serialisation.
    let payload_json = canonical_json(&payload);

    // SHA-256 of payload JSON, then Base64-encoded.
    let payload_hash = BASE64.encode(Sha256::digest(payload_json.as_bytes()));

    // Signing input: pipe-delimited fields.
    let signing_input = format!("{}|{}|{}|{}", id, msg_type, timestamp, payload_hash);

    let signature = signing_key.sign(signing_input.as_bytes());
    let sig_b64 = BASE64.encode(signature.to_bytes());

    trace!(
        "[CRYPTO] Message signed | type=\"{}\" id={} ts={}",
        msg_type,
        id,
        timestamp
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
// PCS compiled-in verifying key (fallback / initial value)
// ---------------------------------------------------------------------------

/// Base64-encoded Ed25519 public key for the Print Cloud Service.
///
/// Used as the initial value in `AppState.pcs_verifying_key` before the startup
/// fetch from `/.well-known/pubkey` completes. Rotate by deploying PCS with a new
/// `PCS_ED25519_PRIVATE_KEY` -- PCC will pick it up on next start via the endpoint.
pub const PCS_ED25519_PUBLIC_KEY_B64: &str = "Q3GxkHXVA8fmo/xp9F3tnaAqrerW/atUwVlkzOpfaYk=";

/// Decode the compiled-in PCS verifying key. Used at startup to seed `AppState`.
pub fn compiled_pcs_verifying_key() -> Result<VerifyingKey, String> {
    let bytes = BASE64
        .decode(PCS_ED25519_PUBLIC_KEY_B64)
        .map_err(|e| format!("PCS public key base64 decode failed: {}", e))?;
    let arr: [u8; 32] = bytes
        .try_into()
        .map_err(|_| "PCS public key must be 32 bytes".to_string())?;
    VerifyingKey::from_bytes(&arr).map_err(|e| format!("Invalid PCS verifying key: {}", e))
}

/// Decode an arbitrary base64 Ed25519 public key (e.g. fetched from `/.well-known/pubkey`).
pub fn decode_verifying_key(b64: &str) -> Result<VerifyingKey, String> {
    let bytes = BASE64
        .decode(b64)
        .map_err(|e| format!("Public key base64 decode failed: {}", e))?;
    let arr: [u8; 32] = bytes
        .try_into()
        .map_err(|_| "Public key must be 32 bytes".to_string())?;
    VerifyingKey::from_bytes(&arr).map_err(|e| format!("Invalid Ed25519 key: {}", e))
}

// ---------------------------------------------------------------------------
// Incoming message verification
// ---------------------------------------------------------------------------

/// Verify the Ed25519 signature on an incoming message from PCS.
///
/// Enforces:
/// - Presence of a `sig` field with `v=1, alg="ed25519"`.
/// - ±30 second timestamp window (replay protection).
/// - Valid Ed25519 signature against `verifying_key` (from `AppState.pcs_verifying_key`).
pub fn verify_incoming(
    raw_json: &serde_json::Value,
    verifying_key: &VerifyingKey,
) -> Result<(), String> {
    let sig_obj = match raw_json.get("sig") {
        Some(s) => s,
        None => {
            return Err("missing 'sig' field".to_string());
        }
    };

    let v = sig_obj.get("v").and_then(|v| v.as_u64()).unwrap_or(0);
    let alg = sig_obj.get("alg").and_then(|v| v.as_str()).unwrap_or("");
    let val = sig_obj.get("val").and_then(|v| v.as_str()).unwrap_or("");

    if v != 1 || alg != "ed25519" || val.is_empty() {
        return Err(format!("invalid sig header: v={v} alg={alg}"));
    }

    // Extract envelope fields needed for signing input reconstruction.
    let id = raw_json.get("id").and_then(|v| v.as_str()).unwrap_or("");
    let msg_type = raw_json.get("type").and_then(|v| v.as_str()).unwrap_or("");
    let timestamp_raw = raw_json
        .get("timestamp")
        .and_then(|v| v.as_str())
        .unwrap_or_default()
        .to_string();

    // Replay protection: parse ISO 8601 timestamp, enforce ±30 s window.
    let msg_time = chrono::DateTime::parse_from_rfc3339(&timestamp_raw)
        .map(|dt| dt.timestamp_millis())
        .map_err(|e| format!("bad timestamp '{}': {}", timestamp_raw, e))?;
    let now_ms = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0);
    let delta_ms = (now_ms - msg_time).abs();
    if delta_ms > 30_000 {
        return Err(format!("timestamp out of window (delta={}ms)", delta_ms));
    }

    // Reconstruct signing input.
    let payload = raw_json
        .get("payload")
        .cloned()
        .unwrap_or(serde_json::Value::Object(serde_json::Map::new()));
    let payload_json = serde_json::to_string(&payload).unwrap_or_default();
    let payload_hash = BASE64.encode(Sha256::digest(payload_json.as_bytes()));
    let signing_input = format!("{}|{}|{}|{}", id, msg_type, timestamp_raw, payload_hash);

    // Decode signature and public key.
    let sig_bytes = BASE64
        .decode(val)
        .map_err(|e| format!("sig base64 decode failed: {}", e))?;
    let sig_arr: [u8; 64] = sig_bytes
        .try_into()
        .map_err(|_| "signature must be 64 bytes".to_string())?;
    let signature = ed25519_dalek::Signature::from_bytes(&sig_arr);

    verifying_key
        .verify(signing_input.as_bytes(), &signature)
        .map_err(|e| format!("Ed25519 verify failed: {}", e))?;

    trace!(
        "[CRYPTO] Incoming PCS message verified | type=\"{}\" id={}",
        msg_type,
        id
    );
    Ok(())
}

#[cfg(test)]
mod canonical_json_tests {
    use super::canonical_json;

    #[test]
    fn whole_float_serializes_as_integer() {
        let v = serde_json::json!({"weight": 0.0_f64, "unit": "g"});
        assert_eq!(canonical_json(&v), r#"{"unit":"g","weight":0}"#);
    }

    #[test]
    fn fractional_float_keeps_decimal() {
        let v = serde_json::json!({"weight": 150.5_f64});
        assert_eq!(canonical_json(&v), r#"{"weight":150.5}"#);
    }

    #[test]
    fn keys_sorted_alphabetically() {
        let v = serde_json::json!({"z": 1, "a": 2, "m": 3});
        assert_eq!(canonical_json(&v), r#"{"a":2,"m":3,"z":1}"#);
    }
}
