//! Device key pair -- generation and encrypted file persistence.
//!
//! Private keys are stored in `<app_data>/device_keys.dat`, encrypted with
//! AES-256-GCM. The encryption key is derived from the machine ID using SHA-256,
//! which ties the key file to this specific device without requiring OS keychain
//! APIs (which need code-signing or GUI sessions on macOS).
//!
//! # File format (93 bytes total)
//!
//! ```text
//! [0]       version byte    = 0x01
//! [1..13]   AES-GCM nonce   12 bytes, random per write
//! [13..93]  ciphertext      80 bytes = 64 bytes plaintext + 16 bytes GCM tag
//! ```
//!
//! Plaintext layout (64 bytes):
//! ```text
//! [0..32]   Ed25519 private key bytes
//! [32..64]  X25519 private key bytes
//! ```
//!
//! # Key rotation
//!
//! Call [`delete_key_file`] followed by [`load_or_generate`] to rotate keys.
//! Rotation requests must be signed with the *old* private key so PCS can verify
//! that the rotation was authorised by the legitimate device owner.

use aes_gcm::{
    aead::{Aead, KeyInit},
    Aes256Gcm, Key, Nonce,
};
use base64::{engine::general_purpose::STANDARD as BASE64, Engine as _};
use ed25519_dalek::SigningKey;
use rand::rngs::OsRng;
use sha2::{Digest, Sha256};
use std::path::{Path, PathBuf};
use tracing::{debug, error, info, warn};
use x25519_dalek::{PublicKey as X25519PublicKey, StaticSecret as X25519StaticSecret};

// ---------------------------------------------------------------------------
// Constants
// ---------------------------------------------------------------------------

const KEY_FILE_NAME: &str = "device_keys.dat";
const FILE_VERSION: u8 = 0x01;

// ---------------------------------------------------------------------------
// Public types
// ---------------------------------------------------------------------------

/// The device's asymmetric identity -- held in memory for the lifetime of the app.
///
/// - `ed25519_signing_key`  -- signs all outbound WebSocket messages.
/// - `x25519_static_secret` -- decrypts inbound encrypted payloads (Phase 4).
/// - `*_public_key_b64`     -- Base64 public keys sent to PCS on first auth.
pub struct DeviceKeyPair {
    pub ed25519_signing_key: SigningKey,
    pub x25519_static_secret: X25519StaticSecret,
    /// Base64-encoded Ed25519 verifying (public) key -- 32 bytes.
    pub ed25519_public_key_b64: String,
    /// Base64-encoded X25519 public key -- 32 bytes.
    pub x25519_public_key_b64: String,
}

// ---------------------------------------------------------------------------
// Public API
// ---------------------------------------------------------------------------

/// Load the device key pair from the encrypted key file, generating and
/// persisting a new pair if none is found or the file is corrupted.
///
/// # Arguments
///
/// * `data_dir`   -- the app-specific data directory (e.g. `~/Library/Application Support/com.printcloud.client`)
/// * `machine_id` -- the stable machine UUID used to derive the file encryption key
pub fn load_or_generate(data_dir: &Path, machine_id: &str) -> Result<DeviceKeyPair, String> {
    let key_file = data_dir.join(KEY_FILE_NAME);
    let file_key = derive_file_key(machine_id);

    match load_from_file(&key_file, &file_key) {
        Ok(pair) => {
            info!(
                "[CRYPTO] Device key pair loaded from {} \
                 | ed25519_pub={} x25519_pub={}",
                KEY_FILE_NAME,
                pair.ed25519_public_key_b64,
                pair.x25519_public_key_b64
            );
            return Ok(pair);
        }
        Err(e) => {
            // Missing file is expected on first run; anything else is noteworthy.
            if e.contains("not found") || e.contains("No such file") {
                info!("[CRYPTO] No key file found -- generating new pair");
            } else {
                warn!(
                    "[CRYPTO] Key file unreadable ({}): {} -- generating new pair",
                    key_file.display(),
                    e
                );
            }
        }
    }

    let pair = generate()?;

    // Ensure the data directory exists before writing.
    if let Err(e) = std::fs::create_dir_all(data_dir) {
        error!(
            "[CRYPTO] Failed to create data directory {}: {} \
             -- keys will not survive a restart",
            data_dir.display(),
            e
        );
        return Ok(pair);
    }

    match save_to_file(&key_file, &file_key, &pair) {
        Ok(_) => {
            info!(
                "[CRYPTO] New device key pair saved to {} \
                 | ed25519_pub={} x25519_pub={}",
                KEY_FILE_NAME,
                pair.ed25519_public_key_b64,
                pair.x25519_public_key_b64
            );
        }
        Err(e) => {
            error!(
                "[CRYPTO] Failed to persist key pair to {}: {} \
                 -- keys will not survive a restart",
                key_file.display(),
                e
            );
        }
    }

    Ok(pair)
}

/// Delete the encrypted key file from the app data directory.
///
/// Used during key rotation: delete old keys, then call [`load_or_generate`]
/// to create and save a new pair, then send a signed rotation request to PCS.
pub fn delete_key_file(data_dir: &Path) -> Result<(), String> {
    let path = key_file_path(data_dir);
    match std::fs::remove_file(&path) {
        Ok(_) => {
            info!("[CRYPTO] Key file deleted: {}", path.display());
            Ok(())
        }
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            debug!("[CRYPTO] Key file already absent: {}", path.display());
            Ok(())
        }
        Err(e) => Err(format!("failed to delete key file: {}", e)),
    }
}

// ---------------------------------------------------------------------------
// Internal helpers
// ---------------------------------------------------------------------------

fn key_file_path(data_dir: &Path) -> PathBuf {
    data_dir.join(KEY_FILE_NAME)
}

/// Derive a 256-bit AES key from the machine ID + a fixed application salt.
///
/// The salt makes the key file specific to this application even if two apps
/// share the same machine ID format. SHA-256 output is 32 bytes -- exactly the
/// AES-256-GCM key size.
fn derive_file_key(machine_id: &str) -> [u8; 32] {
    let mut hasher = Sha256::new();
    hasher.update(machine_id.as_bytes());
    hasher.update(b"|pcc-device-keys-v1|");
    hasher.finalize().into()
}

/// Generate a fresh Ed25519 + X25519 key pair using the OS CSPRNG.
fn generate() -> Result<DeviceKeyPair, String> {
    let ed25519_signing_key = SigningKey::generate(&mut OsRng);
    let x25519_static_secret = X25519StaticSecret::random_from_rng(OsRng);

    let ed25519_public_key_b64 =
        BASE64.encode(ed25519_signing_key.verifying_key().as_bytes());
    let x25519_public_key_b64 =
        BASE64.encode(X25519PublicKey::from(&x25519_static_secret).as_bytes());

    debug!(
        "[CRYPTO] Generated key pair \
         | ed25519_pub={} x25519_pub={}",
        ed25519_public_key_b64, x25519_public_key_b64
    );

    Ok(DeviceKeyPair {
        ed25519_signing_key,
        x25519_static_secret,
        ed25519_public_key_b64,
        x25519_public_key_b64,
    })
}

/// Attempt to load and decrypt the key pair from the key file.
fn load_from_file(path: &Path, file_key: &[u8; 32]) -> Result<DeviceKeyPair, String> {
    let data = std::fs::read(path).map_err(|e| e.to_string())?;

    // Validate minimum length: 1 (version) + 12 (nonce) + 80 (ciphertext+tag)
    if data.len() < 93 {
        return Err(format!("key file too short: {} bytes", data.len()));
    }

    // Check version byte.
    if data[0] != FILE_VERSION {
        return Err(format!("unsupported key file version: 0x{:02x}", data[0]));
    }

    let nonce_bytes: &[u8; 12] = data[1..13].try_into().unwrap();
    let ciphertext = &data[13..];

    let cipher = Aes256Gcm::new(Key::<Aes256Gcm>::from_slice(file_key));
    let nonce = Nonce::from_slice(nonce_bytes);

    let plaintext = cipher
        .decrypt(nonce, ciphertext)
        .map_err(|_| "AES-GCM decryption failed (wrong machine_id or corrupted file)".to_string())?;

    if plaintext.len() != 64 {
        return Err(format!(
            "unexpected plaintext length after decryption: {} bytes",
            plaintext.len()
        ));
    }

    let ed25519_bytes: [u8; 32] = plaintext[0..32].try_into().unwrap();
    let x25519_bytes: [u8; 32] = plaintext[32..64].try_into().unwrap();

    let ed25519_signing_key = SigningKey::from_bytes(&ed25519_bytes);
    let x25519_static_secret = X25519StaticSecret::from(x25519_bytes);

    let ed25519_public_key_b64 =
        BASE64.encode(ed25519_signing_key.verifying_key().as_bytes());
    let x25519_public_key_b64 =
        BASE64.encode(X25519PublicKey::from(&x25519_static_secret).as_bytes());

    Ok(DeviceKeyPair {
        ed25519_signing_key,
        x25519_static_secret,
        ed25519_public_key_b64,
        x25519_public_key_b64,
    })
}

/// Encrypt and write the key pair to the key file.
fn save_to_file(path: &Path, file_key: &[u8; 32], pair: &DeviceKeyPair) -> Result<(), String> {
    use rand::RngCore;

    // Build plaintext: 32 bytes Ed25519 || 32 bytes X25519
    let mut plaintext = [0u8; 64];
    plaintext[0..32].copy_from_slice(&pair.ed25519_signing_key.to_bytes());
    plaintext[32..64].copy_from_slice(&pair.x25519_static_secret.to_bytes());

    // Generate a fresh random nonce for this write.
    let mut nonce_bytes = [0u8; 12];
    OsRng.fill_bytes(&mut nonce_bytes);

    let cipher = Aes256Gcm::new(Key::<Aes256Gcm>::from_slice(file_key));
    let nonce = Nonce::from_slice(&nonce_bytes);

    let ciphertext = cipher
        .encrypt(nonce, plaintext.as_ref())
        .map_err(|e| format!("AES-GCM encryption failed: {}", e))?;

    // Write: version || nonce || ciphertext+tag
    let mut file_data = Vec::with_capacity(1 + 12 + ciphertext.len());
    file_data.push(FILE_VERSION);
    file_data.extend_from_slice(&nonce_bytes);
    file_data.extend_from_slice(&ciphertext);

    std::fs::write(path, &file_data).map_err(|e| format!("file write error: {}", e))?;

    debug!("[CRYPTO] Key file written: {} ({} bytes)", path.display(), file_data.len());
    Ok(())
}
