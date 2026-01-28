//! Printer API Commands
//!
//! Tauri commands for printer operations.

use log::{debug, info};
use serde::{Deserialize, Serialize};

use crate::hardware::{NativePrinterBackend, PrintJob, PrinterBackend, PrinterInfo, PrinterStatus};

/// Printer info for frontend serialization.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PrinterInfoResponse {
    pub id: String,
    pub name: String,
    pub driver: Option<String>,
    pub uri: Option<String>,
    pub is_default: bool,
    pub is_shared: bool,
    pub status: String,
}

impl From<PrinterInfo> for PrinterInfoResponse {
    fn from(info: PrinterInfo) -> Self {
        Self {
            id: info.id,
            name: info.name,
            driver: info.driver,
            uri: info.uri,
            is_default: info.is_default,
            is_shared: info.is_shared,
            status: match info.status {
                PrinterStatus::Ready => "ready".to_string(),
                PrinterStatus::Printing => "printing".to_string(),
                PrinterStatus::Offline => "offline".to_string(),
                PrinterStatus::Error(e) => format!("error: {}", e),
                PrinterStatus::Unknown => "unknown".to_string(),
            },
        }
    }
}

/// Print job result for frontend.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PrintJobResponse {
    pub job_id: String,
    pub success: bool,
    pub error: Option<String>,
}

/// List all available printers.
#[tauri::command]
pub async fn list_printers() -> Result<Vec<PrinterInfoResponse>, String> {
    info!("Listing printers");
    let backend = NativePrinterBackend::new();

    match backend.list_printers().await {
        Ok(printers) => {
            debug!("Found {} printers", printers.len());
            Ok(printers.into_iter().map(Into::into).collect())
        }
        Err(e) => {
            let error_msg = e.to_string();
            debug!("Failed to list printers: {}", error_msg);
            Err(error_msg)
        }
    }
}

/// Get the default printer.
#[tauri::command]
pub async fn get_default_printer() -> Result<Option<PrinterInfoResponse>, String> {
    info!("Getting default printer");
    let backend = NativePrinterBackend::new();

    match backend.get_default_printer().await {
        Ok(printer) => Ok(printer.map(Into::into)),
        Err(e) => Err(e.to_string()),
    }
}

/// Send a test print job to a printer.
#[tauri::command]
pub async fn test_print(printer_id: String) -> Result<PrintJobResponse, String> {
    info!("Sending test print to printer: {}", printer_id);
    let backend = NativePrinterBackend::new();

    let job_id = format!("test-{}", chrono::Utc::now().timestamp_millis());
    let test_content = format!(
        "Print Cloud Client - Test Page\n\
         ================================\n\n\
         Printer: {}\n\
         Date: {}\n\n\
         This is a test print from Print Cloud Client.\n\
         If you can read this, the printer is working correctly.\n",
        printer_id,
        chrono::Local::now().format("%Y-%m-%d %H:%M:%S")
    );

    let job = PrintJob::new(
        &job_id,
        &printer_id,
        "Print Cloud - Test Page",
        test_content.into_bytes(),
        "text/plain",
    );

    match backend.print(job).await {
        Ok(result) => Ok(PrintJobResponse {
            job_id: result.job_id,
            success: result.success,
            error: result.error,
        }),
        Err(e) => Err(e.to_string()),
    }
}
