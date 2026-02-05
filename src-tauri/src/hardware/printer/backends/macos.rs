use crate::hardware::printer::{
    JobId, PrinterDiscovery, PrinterError, PrinterInfo, PrinterOperations, Result,
};
use std::path::Path;

pub struct MacOSBackend;

impl MacOSBackend {
    pub fn new() -> Self {
        Self
    }
}

impl PrinterDiscovery for MacOSBackend {
    fn list_printers(&self) -> Result<Vec<PrinterInfo>> {
        // TODO: Port your existing macOS implementation
        Ok(vec![])
    }

    fn find_by_name(&self, _name: &str) -> Result<Option<PrinterInfo>> {
        // TODO: Port your existing macOS implementation
        Ok(None)
    }
}

impl PrinterOperations for MacOSBackend {
    fn print_file(&self, _printer_id: &str, _pdf_path: &Path) -> Result<JobId> {
        // TODO: Port your existing macOS implementation
        Err(PrinterError::Platform(
            "macOS backend: not implemented yet".into(),
        ))
    }
}
