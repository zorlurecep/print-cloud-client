//! Transfer temp file cleanup
//!
//! Scans the OS temp directory for leftover `pcc_transfer_*` files and deletes
//! any that are older than the configured retention window.  Runs once at
//! startup and then on a periodic interval.

use std::time::{Duration, SystemTime};
use tauri::{AppHandle, Manager};
use tracing::{debug, info, warn};

use crate::state::AppState;

/// Delete all `pcc_transfer_*` files in the OS temp dir that are older than
/// `retention`.  Returns the number of files removed.
pub async fn run_cleanup(retention: Duration) -> usize {
    let temp_dir = std::env::temp_dir();
    debug!(
        "[TRANSFER_CLEANUP] Scanning {:?} for pcc_transfer_* files older than {:?}",
        temp_dir, retention
    );
    let cutoff = SystemTime::now()
        .checked_sub(retention)
        .unwrap_or(SystemTime::UNIX_EPOCH);

    let entries = match std::fs::read_dir(&temp_dir) {
        Ok(e) => e,
        Err(e) => {
            warn!(
                "[TRANSFER_CLEANUP] Could not read temp dir {:?}: {}",
                temp_dir, e
            );
            return 0;
        }
    };

    let mut removed = 0usize;
    for entry in entries.flatten() {
        let name = entry.file_name();
        let name_str = name.to_string_lossy();
        if !name_str.starts_with("pcc_transfer_") {
            continue;
        }
        let path = entry.path();
        let modified = match entry.metadata().and_then(|m| m.modified()) {
            Ok(t) => t,
            Err(_) => continue,
        };
        if modified < cutoff {
            match tokio::fs::remove_file(&path).await {
                Ok(()) => {
                    debug!("[TRANSFER_CLEANUP] Removed stale temp file {:?}", path);
                    removed += 1;
                }
                Err(e) => {
                    warn!("[TRANSFER_CLEANUP] Failed to remove {:?}: {}", path, e);
                }
            }
        }
    }

    if removed > 0 {
        info!(
            "[TRANSFER_CLEANUP] Removed {} stale transfer temp file(s)",
            removed
        );
    }

    removed
}

/// Spawn a background task that runs cleanup once at startup and then every
/// `interval` thereafter.
pub fn start_cleanup_task(app: AppHandle) {
    tauri::async_runtime::spawn(async move {
        let (retention_hours, interval_minutes) = {
            let state = app.state::<AppState>();
            let cfg = state.config.read().await;
            (
                cfg.transfer_retention_hours,
                cfg.transfer_cleanup_interval_minutes,
            )
        };

        let retention = Duration::from_secs(retention_hours * 3600);
        let interval = Duration::from_secs(interval_minutes * 60);

        info!(
            "[TRANSFER_CLEANUP] Started | tempDir={:?} retentionHours={} intervalMinutes={}",
            std::env::temp_dir(),
            retention_hours,
            interval_minutes
        );

        // Startup pass
        run_cleanup(retention).await;

        loop {
            tokio::time::sleep(interval).await;
            run_cleanup(retention).await;
        }
    });
}
