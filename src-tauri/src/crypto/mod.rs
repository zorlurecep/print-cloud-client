//! Cryptographic primitives for device identity, message signing, and payload encryption.
//!
//! # Architecture
//!
//! Every PCC instance has a persistent asymmetric identity backed by the OS keychain:
//!
//! - **Ed25519 key pair** -- used to sign every outbound WebSocket message.
//!   PCS stores the public key on first auth and verifies all subsequent messages.
//!   An attacker who steals the JWT cannot send any message without the private key.
//!
//! - **X25519 key pair** -- used to receive encrypted payloads from PCS.
//!   PCS encrypts sensitive data (print job content) with the device's X25519 public key
//!   so only this specific PCC can decrypt it. (Activated in Phase 3/4.)
//!
//! # Message signing wire format
//!
//! All outbound messages are wrapped in a [`signing::SignedMessage`] envelope:
//!
//! ```json
//! {
//!   "id":        "<uuid-v4>",
//!   "type":      "<snake_case_message_type>",
//!   "payload":   { ... },
//!   "timestamp": 1709500000000,
//!   "sig": {
//!     "v":   1,
//!     "alg": "ed25519",
//!     "val": "<base64-signature>"
//!   }
//! }
//! ```
//!
//! The signature covers `id|type|timestamp|base64(sha256(canonical_payload_json))`.
//! PCS validates: correct signature AND timestamp within ±30 seconds (replay protection).
//!
//! # Extensibility
//!
//! The [`signing::sign_outgoing`] helper is the single point where signing is applied.
//! To encrypt a message type in addition to signing, replace the codec entry in the
//! message registry -- no structural changes required.

pub mod encryption;
pub mod keys;
pub mod signing;
pub mod token_store;
