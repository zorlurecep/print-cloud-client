//! Persistent encrypted storage for the auth token.
//!
//! Uses the same AES-256-GCM scheme as `device_keys.dat`, with a different
//! salt so the two files cannot be cross-decrypted. The file lives at
//! `<app_data>/auth_token.dat` and is deleted when the user logs out or
//! when authentication fails with a non-recoverable error.
//!
//! # File format
//!
//! ```text
//! [0]       version byte   = 0x01
//! [1..13]   AES-GCM nonce  12 bytes, random per write
//! [13..]    ciphertext      UTF-8 token bytes + 16-byte GCM tag
//! ```

use aes_gcm::{
    aead::{Aead, KeyInit},
    Aes256Gcm, Key, Nonce,
};
use sha2::{Digest, Sha256};
use std::path::Path;
use tracing::{debug, info, warn};

const TOKEN_FILE_NAME: &str = "auth_token.dat";
const FILE_VERSION: u8 = 0x01;

/// Persist the token to `<data_dir>/auth_token.dat`, encrypted with a key
/// derived from the machine ID.
pub fn save_token(data_dir: &Path, machine_id: &str, token: &str) {
    use rand::RngCore;

    let file_key = derive_file_key(machine_id);
    let path = data_dir.join(TOKEN_FILE_NAME);

    let mut nonce_bytes = [0u8; 12];
    rand::rngs::OsRng.fill_bytes(&mut nonce_bytes);

    let cipher = Aes256Gcm::new(Key::<Aes256Gcm>::from_slice(&file_key));
    let nonce = Nonce::from_slice(&nonce_bytes);

    let ciphertext = match cipher.encrypt(nonce, token.as_bytes()) {
        Ok(ct) => ct,
        Err(e) => {
            warn!("[TOKEN-STORE] Failed to encrypt token: {}", e);
            return;
        }
    };

    let mut file_data = Vec::with_capacity(1 + 12 + ciphertext.len());
    file_data.push(FILE_VERSION);
    file_data.extend_from_slice(&nonce_bytes);
    file_data.extend_from_slice(&ciphertext);

    if let Err(e) = std::fs::write(&path, &file_data) {
        warn!("[TOKEN-STORE] Failed to write auth_token.dat: {}", e);
    } else {
        debug!("[TOKEN-STORE] Token saved ({} bytes)", file_data.len());
    }
}

/// Load and decrypt the token from `<data_dir>/auth_token.dat`.
/// Returns `None` if the file is absent, corrupted, or was written by a
/// different machine (wrong machine_id → GCM tag mismatch).
pub fn load_token(data_dir: &Path, machine_id: &str) -> Option<String> {
    let path = data_dir.join(TOKEN_FILE_NAME);
    let data = std::fs::read(&path).ok()?;

    if data.len() < 1 + 12 + 16 {
        warn!("[TOKEN-STORE] auth_token.dat too short, ignoring");
        return None;
    }

    if data[0] != FILE_VERSION {
        warn!(
            "[TOKEN-STORE] Unsupported auth_token.dat version: 0x{:02x}",
            data[0]
        );
        return None;
    }

    let file_key = derive_file_key(machine_id);
    let nonce_bytes: &[u8; 12] = data[1..13].try_into().ok()?;
    let ciphertext = &data[13..];

    let cipher = Aes256Gcm::new(Key::<Aes256Gcm>::from_slice(&file_key));
    let nonce = Nonce::from_slice(nonce_bytes);

    let plaintext = match cipher.decrypt(nonce, ciphertext) {
        Ok(pt) => pt,
        Err(_) => {
            warn!("[TOKEN-STORE] auth_token.dat decryption failed (wrong machine or corrupted)");
            return None;
        }
    };

    match String::from_utf8(plaintext) {
        Ok(token) => {
            info!("[TOKEN-STORE] Loaded saved token (length={})", token.len());
            Some(token)
        }
        Err(_) => {
            warn!("[TOKEN-STORE] auth_token.dat contains invalid UTF-8");
            None
        }
    }
}

/// Delete the token file (called on logout or auth failure).
pub fn delete_token(data_dir: &Path) {
    let path = data_dir.join(TOKEN_FILE_NAME);
    match std::fs::remove_file(&path) {
        Ok(_) => info!("[TOKEN-STORE] Token file deleted"),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
        Err(e) => warn!("[TOKEN-STORE] Failed to delete token file: {}", e),
    }
}

fn derive_file_key(machine_id: &str) -> [u8; 32] {
    let mut hasher = Sha256::new();
    hasher.update(machine_id.as_bytes());
    hasher.update(b"|pcc-auth-token-v1|");
    hasher.finalize().into()
}
