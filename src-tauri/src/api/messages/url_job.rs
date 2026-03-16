//! URL-based print job handler.
//!
//! Handles `print_url_job` messages from PCS. Instead of receiving a binary
//! stream, the desktop client fetches the file directly from the provided HTTPS
//! URL (e.g. a presigned S3 URL), verifies the SHA-256 hash, and prints it
//! using the same local printer pipeline as binary-streamed jobs.

use crate::api::file_ops::{mime_to_ext, StreamedFile};
use crate::protocol::{JobStatusPayload, OutgoingMessage};
use crate::state::AppState;
use sha2::{Digest, Sha256};
use tauri::{AppHandle, Manager};
use tracing::{error, info, warn};

pub async fn handle_print_url_job(
    app: &AppHandle,
    message: serde_json::Value,
) -> Result<(), String> {
    let payload = message.get("payload");

    let job_id = payload
        .and_then(|p| p.get("jobId"))
        .and_then(|v| v.as_str())
        .ok_or("print_url_job: missing jobId")?
        .to_string();
    let file_url = payload
        .and_then(|p| p.get("fileUrl"))
        .and_then(|v| v.as_str())
        .ok_or("print_url_job: missing fileUrl")?
        .to_string();
    let printer_name = payload
        .and_then(|p| p.get("printerName"))
        .and_then(|v| v.as_str())
        .ok_or("print_url_job: missing printerName")?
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
    let document_name = payload
        .and_then(|p| p.get("documentName"))
        .and_then(|v| v.as_str())
        .unwrap_or("document")
        .to_string();

    // Defense-in-depth: only HTTPS is allowed regardless of what PCS sent.
    if !file_url.starts_with("https://") {
        error!("[URL-JOB] Rejected non-HTTPS URL | jobId={}", job_id);
        return Err(format!(
            "print_url_job: fileUrl must use HTTPS (got: {})",
            &file_url[..file_url.len().min(40)]
        ));
    }

    info!(
        "[URL-JOB] Starting | jobId={} printer=\"{}\" copies={} doc=\"{}\"",
        job_id, printer_name, copies, document_name
    );

    // Notify PCS that processing has begun.
    send_job_status(app, &job_id, "PRINTING", None).await?;

    // Fetch file from URL. reqwest is already a dependency (used for key discovery).
    let client = reqwest::Client::new();
    let response = match client.get(&file_url).send().await {
        Ok(r) => r,
        Err(e) => {
            error!("[URL-JOB] Fetch failed | jobId={} err={}", job_id, e);
            send_job_status(app, &job_id, "FAILED", Some(&format!("fetch_error: {}", e))).await?;
            return Err(format!("Failed to fetch file: {}", e));
        }
    };

    if !response.status().is_success() {
        let http_status = response.status();
        error!(
            "[URL-JOB] Non-2xx response | jobId={} status={}",
            job_id, http_status
        );
        send_job_status(
            app,
            &job_id,
            "FAILED",
            Some(&format!("http_{}", http_status.as_u16())),
        )
        .await?;
        return Err(format!("URL fetch returned HTTP {}", http_status));
    }

    let bytes = match response.bytes().await {
        Ok(b) => b,
        Err(e) => {
            error!(
                "[URL-JOB] Failed to read response body | jobId={} err={}",
                job_id, e
            );
            send_job_status(app, &job_id, "FAILED", Some(&format!("read_error: {}", e))).await?;
            return Err(format!("Failed to read response body: {}", e));
        }
    };

    info!(
        "[URL-JOB] Downloaded | jobId={} size={} ({:.1} KB)",
        job_id,
        bytes.len(),
        bytes.len() as f64 / 1024.0
    );

    // Verify SHA-256 integrity if the hash was provided in the signed message.
    if !expected_sha256.is_empty() {
        let actual_hash = format!("{:x}", Sha256::digest(&bytes));
        if actual_hash != expected_sha256 {
            error!(
                "[URL-JOB] Hash mismatch | jobId={} expected={} got={}",
                job_id, expected_sha256, actual_hash
            );
            send_job_status(app, &job_id, "FAILED", Some("hash_mismatch")).await?;
            return Err(format!("Hash mismatch for URL job {}", job_id));
        }
        info!("[URL-JOB] Hash verified | jobId={}", job_id);
    } else {
        warn!(
            "[URL-JOB] No SHA-256 provided -- skipping integrity check | jobId={}",
            job_id
        );
    }

    // Write to a temp file and hand off to the shared print pipeline.
    let ext = mime_to_ext(&mime_type);
    let temp_path =
        std::env::temp_dir().join(format!("pcc_url_job_{}{}", uuid::Uuid::new_v4(), ext));

    if let Err(e) = tokio::fs::write(&temp_path, &bytes).await {
        error!(
            "[URL-JOB] Failed to write temp file | jobId={} err={}",
            job_id, e
        );
        send_job_status(app, &job_id, "FAILED", Some(&format!("write_error: {}", e))).await?;
        return Err(format!("Failed to write temp file: {}", e));
    }

    info!(
        "[URL-JOB] Temp file ready | jobId={} path={:?}",
        job_id, temp_path
    );

    let content_provider = StreamedFile {
        path: temp_path.clone(),
        mime_type: mime_type.clone(),
    };
    let print_result =
        super::printer::process_print_job(app, &printer_name, Box::new(content_provider)).await;
    let _ = tokio::fs::remove_file(&temp_path).await;

    match print_result {
        Ok(()) => {
            info!("[URL-JOB] Completed | jobId={}", job_id);
            send_job_status(app, &job_id, "COMPLETED", None).await?;
            Ok(())
        }
        Err(e) => {
            error!("[URL-JOB] Print failed | jobId={} err={}", job_id, e);
            send_job_status(app, &job_id, "FAILED", Some(&e)).await?;
            Err(e)
        }
    }
}

async fn send_job_status(
    app: &AppHandle,
    job_id: &str,
    status: &str,
    error: Option<&str>,
) -> Result<(), String> {
    let state = app.state::<AppState>();
    let msg = OutgoingMessage::JobStatus {
        payload: JobStatusPayload {
            job_id: job_id.to_string(),
            status: status.to_string(),
            error: error.map(|e| e.to_string()),
        },
    };
    state.send_signed_message(msg).await.map_err(|e| {
        error!(
            "[URL-JOB] Failed to send job_status ({}) | jobId={} err={}",
            status, job_id, e
        );
        e
    })
}
