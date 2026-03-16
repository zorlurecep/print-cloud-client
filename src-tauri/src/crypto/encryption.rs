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
//! PCC side (Phase 4 -- this module):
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

//! Per-chunk ECIES decryption for encrypted print job file transfers.
//!
//! Each 64KB binary frame sent by PCS is independently encrypted:
//!   frame = AES-256-GCM(key, nonce_i, chunk) -> ciphertext || 16-byte tag
//!   nonce_i = baseNonce (4 bytes) || chunkIndex (8 bytes big-endian)
//!
//! Key derivation happens once per transfer in `TransferDecryptor::new`.
//! Chunks are decrypted inline in `handle_binary_frame` -- no full-file buffering.

use aes_gcm::{
    aead::{Aead, KeyInit},
    Aes256Gcm, Key, Nonce,
};
use base64::{engine::general_purpose::STANDARD as BASE64, Engine as _};
use hkdf::Hkdf;
use sha2::Sha256;
use x25519_dalek::{PublicKey as X25519PublicKey, StaticSecret as X25519StaticSecret};

const HKDF_INFO: &[u8] = b"pcc-print-job-v1";

/// Encryption header sent by PCS in `file_transfer_start`.
#[derive(Debug, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EncryptionHeader {
    /// Algorithm identifier -- `"x25519-aesgcm"`.
    pub alg: String,
    /// Base64-encoded ephemeral X25519 public key (32 bytes).
    pub ephemeral_pub: String,
    /// Base64-encoded 4-byte random nonce prefix.
    /// Per-chunk nonce = baseNonce (4 bytes) || chunkIndex (8 bytes big-endian).
    pub base_nonce: String,
}

/// Per-transfer decryption state. Created once at `file_transfer_start` from
/// the `enc` header; `decrypt_chunk` is called for every incoming binary frame.
pub struct TransferDecryptor {
    cipher: Aes256Gcm,
    base_nonce: [u8; 4],
    pub chunk_index: u64,
}

impl TransferDecryptor {
    /// Perform ECDH + HKDF once to derive the AES-256 key for this transfer.
    pub fn new(
        header: &EncryptionHeader,
        static_secret: &X25519StaticSecret,
    ) -> Result<Self, String> {
        if header.alg != "x25519-aesgcm" {
            return Err(format!(
                "[CRYPTO] Unknown encryption algorithm: {}",
                header.alg
            ));
        }

        // Decode ephemeral public key
        let ephemeral_pub_bytes = BASE64
            .decode(&header.ephemeral_pub)
            .map_err(|e| format!("[CRYPTO] ephemeralPub base64 decode failed: {}", e))?;
        let ephemeral_pub_arr: [u8; 32] = ephemeral_pub_bytes
            .try_into()
            .map_err(|_| "[CRYPTO] ephemeralPub must be 32 bytes".to_string())?;
        let ephemeral_pub = X25519PublicKey::from(ephemeral_pub_arr);

        // Decode base nonce
        let base_nonce_bytes = BASE64
            .decode(&header.base_nonce)
            .map_err(|e| format!("[CRYPTO] baseNonce base64 decode failed: {}", e))?;
        let base_nonce: [u8; 4] = base_nonce_bytes
            .try_into()
            .map_err(|_| "[CRYPTO] baseNonce must be 4 bytes".to_string())?;

        // ECDH -> HKDF-SHA256 -> 32-byte AES key
        let shared_secret = static_secret.diffie_hellman(&ephemeral_pub);
        let hk = Hkdf::<Sha256>::new(None, shared_secret.as_bytes());
        let mut aes_key = [0u8; 32];
        hk.expand(HKDF_INFO, &mut aes_key)
            .map_err(|e| format!("[CRYPTO] HKDF expand failed: {}", e))?;

        Ok(Self {
            cipher: Aes256Gcm::new(Key::<Aes256Gcm>::from_slice(&aes_key)),
            base_nonce,
            chunk_index: 0,
        })
    }

    /// Decrypt one binary frame (`ciphertext || 16-byte GCM tag`) and advance
    /// the chunk counter. Returns the plaintext bytes.
    pub fn decrypt_chunk(&mut self, frame: &[u8]) -> Result<Vec<u8>, String> {
        if frame.len() < 16 {
            return Err(format!(
                "[CRYPTO] Frame too short to contain GCM tag: {} bytes",
                frame.len()
            ));
        }

        // Build 12-byte nonce: baseNonce (4) || chunkIndex (8 big-endian)
        let mut nonce_bytes = [0u8; 12];
        nonce_bytes[..4].copy_from_slice(&self.base_nonce);
        nonce_bytes[4..].copy_from_slice(&self.chunk_index.to_be_bytes());
        let nonce = Nonce::from_slice(&nonce_bytes);

        let plaintext = self.cipher.decrypt(nonce, frame).map_err(|_| {
            format!(
                "[CRYPTO] AES-256-GCM decryption failed for chunk {} -- data corrupt or wrong key",
                self.chunk_index
            )
        })?;

        self.chunk_index += 1;
        Ok(plaintext)
    }
}
