//! Active File Transfer State
//!
//! Holds the in-progress binary transfer received from PCS via WebSocket binary frames.

use std::path::PathBuf;
use sha2::Sha256;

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
}
