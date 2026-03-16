pub use crate::api::file_ops::ContentProvider;

use crate::api::transfer::ActiveTransfer;
use crate::crypto::encryption::{EncryptionHeader, TransferDecryptor};
use crate::protocol::{FileTransferAck, OutgoingMessage};
use crate::state::AppState;
use sha2::{Digest, Sha256};
use std::sync::Arc;
use tauri::{AppHandle, Manager};
use tokio::io::AsyncWriteExt;
use tokio::sync::Notify;
use tracing::{debug, error, info, warn};

use super::printer::process_print_job;
use crate::api::file_ops::{mime_to_ext, StreamedFile};

pub async fn handle_binary_frame(app: &AppHandle, bytes: Vec<u8>) -> Result<(), String> {
    let state = app.state::<AppState>();
    let mut guard = state.active_transfer.lock().await;

    if let Some(ref mut transfer) = *guard {
        // Decrypt the frame if the transfer is encrypted, otherwise use raw bytes.
        let data = if let Some(ref mut dec) = transfer.decryptor {
            dec.decrypt_chunk(&bytes).map_err(|e| {
                error!(
                    "[TRANSFER] Chunk decryption failed | transferId={} chunk={} err={}",
                    transfer.transfer_id, dec.chunk_index, e
                );
                e
            })?
        } else {
            bytes
        };

        let chunk_len = data.len() as u64;

        transfer.file.write_all(&data).await.map_err(|e| {
            error!(
                "[TRANSFER] Write failed | transferId={} bytesWritten={} chunk={} err={}",
                transfer.transfer_id, transfer.bytes_written, chunk_len, e
            );
            format!("Write error: {}", e)
        })?;

        // SHA-256 and bytes_written always track plaintext.
        transfer.hasher.update(&data);
        transfer.bytes_written += chunk_len;

        const LOG_INTERVAL: u64 = 4 * 1024 * 1024;
        let written = transfer.bytes_written;
        let expected = transfer.expected_size;
        if written / LOG_INTERVAL != (written - chunk_len) / LOG_INTERVAL {
            let pct = if expected > 0 {
                format!("{:.0}%", (written as f64 / expected as f64) * 100.0)
            } else {
                "?%".to_string()
            };
            debug!(
                "[TRANSFER] Progress | transferId={} written={} / {} ({})",
                transfer.transfer_id, written, expected, pct
            );
        }

        if expected > 0 && written >= expected {
            transfer.all_bytes_written.notify_one();
        }
    } else {
        warn!(
            "[TRANSFER] Received binary frame with no active transfer -- dropping {} bytes",
            bytes.len()
        );
    }

    Ok(())
}

pub async fn handle_file_transfer_start(
    app: &AppHandle,
    message: serde_json::Value,
) -> Result<(), String> {
    let payload = message.get("payload");

    let transfer_id = payload
        .and_then(|p| p.get("transferId"))
        .and_then(|v| v.as_str())
        .ok_or("file_transfer_start: missing transferId")?
        .to_string();
    let job_id = payload
        .and_then(|p| p.get("jobId"))
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_string();
    let printer_name = payload
        .and_then(|p| p.get("printerName"))
        .and_then(|v| v.as_str())
        .ok_or("file_transfer_start: missing printerName")?
        .to_string();
    let copies = payload
        .and_then(|p| p.get("copies"))
        .and_then(|v| v.as_u64())
        .unwrap_or(1) as u32;
    let mime_type = payload
        .and_then(|p| p.get("mimeType"))
        .and_then(|v| v.as_str())
        .unwrap_or("application/pdf")
        .to_string();
    let expected_sha256 = payload
        .and_then(|p| p.get("sha256"))
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_string();
    let expected_size = payload
        .and_then(|p| p.get("fileSize"))
        .and_then(|v| v.as_u64())
        .unwrap_or(0);

    let enc_header: Option<EncryptionHeader> = payload
        .and_then(|p| p.get("enc"))
        .and_then(|v| serde_json::from_value(v.clone()).ok());

    let ext = mime_to_ext(&mime_type);
    let temp_path = std::env::temp_dir().join(format!("pcc_transfer_{}{}", transfer_id, ext));

    let file = tokio::fs::File::create(&temp_path).await.map_err(|e| {
        error!(
            "[TRANSFER] Failed to create temp file {:?}: {}",
            temp_path, e
        );
        format!("Failed to create temp file: {}", e)
    })?;

    info!(
        "[TRANSFER] Starting | transferId={} jobId={} printer=\"{}\" expectedSize={} tempFile={:?}",
        transfer_id, job_id, printer_name, expected_size, temp_path
    );

    let state = app.state::<AppState>();
    let mut guard = state.active_transfer.lock().await;
    // Derive the AES key from the enc header once now -- ECDH + HKDF run here,
    // not per-chunk. Each binary frame will be decrypted inline in handle_binary_frame.
    let decryptor = if let Some(ref header) = enc_header {
        let static_secret = &app.state::<AppState>().device_key_pair.x25519_static_secret;
        match TransferDecryptor::new(header, static_secret) {
            Ok(d) => {
                info!("[TRANSFER] Encrypted transfer -- decrypting chunks inline");
                Some(d)
            }
            Err(e) => {
                error!("[TRANSFER] Failed to initialise decryptor: {}", e);
                let _ = tokio::fs::remove_file(&temp_path).await;
                return Err(e);
            }
        }
    } else {
        None
    };

    *guard = Some(ActiveTransfer {
        transfer_id,
        job_id,
        printer_name,
        copies,
        mime_type,
        expected_sha256,
        expected_size,
        temp_path,
        file,
        hasher: Sha256::new(),
        bytes_written: 0,
        all_bytes_written: Arc::new(Notify::new()),
        decryptor,
    });

    Ok(())
}

pub async fn handle_file_transfer_end(
    app: &AppHandle,
    message: serde_json::Value,
) -> Result<(), String> {
    let transfer_id_msg = message
        .get("payload")
        .and_then(|p| p.get("transferId"))
        .and_then(|v| v.as_str())
        .ok_or("file_transfer_end: missing transferId")?
        .to_string();

    let state = app.state::<AppState>();

    let notify = {
        let guard = state.active_transfer.lock().await;
        match &*guard {
            None => {
                warn!("[TRANSFER] file_transfer_end with no active transfer");
                return Ok(());
            }
            Some(t) if t.expected_size > 0 && t.bytes_written < t.expected_size => {
                debug!(
                    "[TRANSFER] Unexpected: binary frames not yet complete | transferId={} written={} / {}",
                    t.transfer_id, t.bytes_written, t.expected_size
                );
                Some(Arc::clone(&t.all_bytes_written))
            }
            Some(_) => None,
        }
    };

    if let Some(notify) = notify {
        let transfer_timeout_secs = app
            .state::<AppState>()
            .config
            .read()
            .await
            .file_transfer_timeout_secs;
        if tokio::time::timeout(
            tokio::time::Duration::from_secs(transfer_timeout_secs),
            notify.notified(),
        )
        .await
        .is_err()
        {
            let timed_out = state.active_transfer.lock().await.take();
            if let Some(t) = timed_out {
                let _ = tokio::fs::remove_file(&t.temp_path).await;
            }
            return Err(format!(
                "[TRANSFER] Timed out waiting for binary frames | transferId={}",
                transfer_id_msg
            ));
        }
    }

    let transfer = state.active_transfer.lock().await.take();
    let transfer = match transfer {
        Some(t) => t,
        None => {
            warn!("[TRANSFER] file_transfer_end with no active transfer");
            return Ok(());
        }
    };

    if transfer.transfer_id != transfer_id_msg {
        warn!(
            "[TRANSFER] transferId mismatch: got={} have={}",
            transfer_id_msg, transfer.transfer_id
        );
    }

    let ActiveTransfer {
        transfer_id,
        printer_name,
        mime_type,
        expected_sha256,
        temp_path,
        mut file,
        hasher,
        bytes_written,
        ..
    } = transfer;

    file.flush()
        .await
        .map_err(|e| format!("Flush failed: {}", e))?;
    drop(file);

    // SHA-256 is always of the plaintext (decrypted inline per chunk).
    let actual_hash = format!("{:x}", hasher.finalize());

    info!(
        "[TRANSFER] End | transferId={} bytes={} expectedHash={} actualHash={}",
        transfer_id, bytes_written, expected_sha256, actual_hash
    );

    let status = if expected_sha256.is_empty() || actual_hash == expected_sha256 {
        "ok"
    } else {
        error!(
            "[TRANSFER] Hash mismatch | transferId={} expected={} got={}",
            transfer_id, expected_sha256, actual_hash
        );
        let _ = tokio::fs::remove_file(&temp_path).await;
        "hash_mismatch"
    };

    let ack = OutgoingMessage::FileTransferAck {
        payload: FileTransferAck {
            transfer_id: transfer_id.clone(),
            status: status.to_string(),
        },
    };
    state.send_signed_message(ack).await.map_err(|e| {
        error!("[TRANSFER] Failed to send ACK: {}", e);
        e
    })?;

    info!(
        "[TRANSFER] ACK sent | transferId={} status={}",
        transfer_id, status
    );

    if status == "ok" {
        let content_provider = StreamedFile {
            path: temp_path.clone(),
            mime_type,
        };
        let print_result = process_print_job(app, &printer_name, Box::new(content_provider)).await;
        let _ = tokio::fs::remove_file(&temp_path).await;
        if let Err(e) = print_result {
            error!("[TRANSFER] Print failed after successful transfer: {}", e);
        }
    }

    Ok(())
}
