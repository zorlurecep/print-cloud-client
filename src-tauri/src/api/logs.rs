//! Log file utilities for the get_logs WebSocket handler.

use std::path::PathBuf;
use tauri::AppHandle;

/// Resolve the application log directory.
///
/// Uses the same path as the log writer initialised in `lib.rs`
/// (`dirs::data_dir()/<bundle-id>/logs`) rather than Tauri's `app_log_dir()`
/// which resolves to a different OS path on macOS.
pub fn get_log_dir(_app: &AppHandle) -> PathBuf {
    crate::app_log_dir()
}

/// Read the most recent log file and return up to `max_lines` trailing lines.
///
/// Returns `(lines, filename)` on success.
pub fn read_recent_logs(
    app: &AppHandle,
    max_lines: usize,
) -> Result<(Vec<String>, String), String> {
    let log_dir = get_log_dir(app);

    // Find the most recently modified log file matching our naming pattern
    let entries = std::fs::read_dir(&log_dir)
        .map_err(|e| format!("Cannot read log directory {:?}: {}", log_dir, e))?;

    let mut candidates: Vec<(std::time::SystemTime, PathBuf)> = entries
        .filter_map(|e| e.ok())
        .filter(|e| {
            let name = e.file_name();
            let name_str = name.to_string_lossy();
            // rolling::daily produces "print-cloud-client.log.YYYY-MM-DD"
            // (date appended as suffix, not .log extension)
            name_str.starts_with("print-cloud-client")
        })
        .filter_map(|e| {
            let modified = e.metadata().ok()?.modified().ok()?;
            Some((modified, e.path()))
        })
        .collect();

    if candidates.is_empty() {
        return Err(format!("No log files found in {:?}", log_dir));
    }

    // Sort descending by modification time -- most recent first
    candidates.sort_by(|a, b| b.0.cmp(&a.0));
    let (_, path) = &candidates[0];
    let filename = path
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| "unknown".to_string());

    let contents = std::fs::read_to_string(path)
        .map_err(|e| format!("Cannot read log file {:?}: {}", path, e))?;

    let all_lines: Vec<String> = contents.lines().map(str::to_owned).collect();
    let total = all_lines.len();
    let start = total.saturating_sub(max_lines);
    let lines = all_lines[start..].to_vec();

    Ok((lines, filename))
}
