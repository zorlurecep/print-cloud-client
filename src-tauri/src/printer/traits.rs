use super::errors::Result;
use super::types::{JobId, PrinterInfo};
use std::path::Path;

pub trait PrinterDiscovery: Send + Sync {
    fn list_printers(&self) -> Result<Vec<PrinterInfo>>;

    fn find_by_name(&self, name: &str) -> Result<Option<PrinterInfo>>;
}

pub trait PrinterOperations: Send + Sync {
    fn print_file(&self, printer_id: &str, file_path: &Path, mime_type: &str) -> Result<JobId>;
}

pub trait PrinterBackend: PrinterDiscovery + PrinterOperations + Send + Sync {}

impl<T> PrinterBackend for T where T: PrinterDiscovery + PrinterOperations + Send + Sync {}
