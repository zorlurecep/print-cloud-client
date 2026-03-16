//! Active File Transfer State
//!
//! Holds the in-progress binary transfer received from PCS via WebSocket binary frames.

use sha2::Sha256;
use std::path::PathBuf;
use std::sync::Arc;
use tokio::sync::Notify;

use crate::crypto::encryption::TransferDecryptor;

/// State for a single in-progress file transfer from PCS.
pub struct ActiveTransfer {
    pub transfer_id: String,
    pub job_id: String,
    pub printer_name: String,
    pub copies: u32,
    pub mime_type: String,
    pub expected_sha256: String,
    pub expected_size: u64,
    pub temp_path: PathBuf,
    pub file: tokio::fs::File,
    pub hasher: Sha256,
    pub bytes_written: u64,
    /// Notified once bytes_written reaches expected_size.
    pub all_bytes_written: Arc<Notify>,
    /// Present when the stream is encrypted. Each binary frame is decrypted
    /// inline in handle_binary_frame -- no full-file buffering.
    pub decryptor: Option<TransferDecryptor>,
}
