//! Payload decryption for inbound encrypted messages (Phase 4).
//!
//! PCS encrypts sensitive payloads (print job content) using hybrid ECIES:
//!
//! ```text
//! PCS side (Phase 3):
//!   1. Generates an ephemeral X25519 key pair.
//!   2. ECDH:    shared_secret = DH(ephemeral_priv, pcc_x25519_pub)
//!   3. Derive:  aes_key = HKDF-SHA256(shared_secret, "pcc-print-job-v1")
//!   4. Encrypt: ciphertext = AES-256-GCM(aes_key, nonce, plaintext)
//!   5. Sends { ephemeral_pub, nonce, ciphertext, tag } inside the message payload.
//!
//! PCC side (Phase 4 — this module):
//!   1. ECDH:    shared_secret = DH(pcc_x25519_priv, ephemeral_pub)
//!   2. Derive:  aes_key = HKDF-SHA256(shared_secret, "pcc-print-job-v1")
//!   3. Decrypt: plaintext = AES-256-GCM-Decrypt(aes_key, nonce, ciphertext, tag)
//! ```
//!
//! Forward secrecy: every job uses a fresh ephemeral key pair on the PCS side.
//! Compromise of the device's static X25519 private key does not expose past jobs.
//!
//! # Activation
//!
//! 1. Add `aes-gcm = "0.10"` and `hkdf = "0.12"` to `Cargo.toml`.
//! 2. Implement [`decrypt_print_job`] using those crates.
//! 3. Call it from `api/messages/printer.rs::handle_print_job` after receiving
//!    a `print_job` message whose payload contains an `enc` field.

use x25519_dalek::StaticSecret as X25519StaticSecret;

/// Encrypted payload envelope sent by PCS inside a `print_job` message.
/// The `enc` field replaces the plaintext `contentUrl` / `data` field.
#[derive(Debug, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EncryptedPayload {
    /// Algorithm identifier — `"x25519-aesgcm"`.
    pub alg: String,
    /// Base64-encoded ephemeral X25519 public key (32 bytes).
    pub ephemeral_pub: String,
    /// Base64-encoded AES-GCM nonce (12 bytes).
    pub nonce: String,
    /// Base64-encoded AES-GCM ciphertext.
    pub ciphertext: String,
    /// Base64-encoded AES-GCM authentication tag (16 bytes).
    pub tag: String,
}

/// Decrypt a print-job payload that was encrypted by PCS.
///
/// **Phase 4 stub** — returns `Err` with an explanatory message until implemented.
///
/// # Arguments
///
/// * `enc`         — the `enc` field from the inbound `print_job` payload.
/// * `static_secret` — the device's X25519 private key from the keychain.
///
/// # Returns
///
/// The plaintext print data bytes on success.
pub fn decrypt_print_job(
    _enc: &EncryptedPayload,
    _static_secret: &X25519StaticSecret,
) -> Result<Vec<u8>, String> {
    // TODO (Phase 4): implement ECDH + HKDF + AES-256-GCM decryption.
    Err("[CRYPTO] Print job decryption not yet implemented (Phase 4)".to_string())
}
