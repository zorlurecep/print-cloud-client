use crate::hardware::printer::{
    JobId, PrinterDiscovery, PrinterError, PrinterInfo, PrinterOperations, PrinterState, Result,
};
use std::path::Path;

pub struct MockBackend;

impl MockBackend {
    pub fn new() -> Self {
        Self
    }
}

impl PrinterDiscovery for MockBackend {
    fn list_printers(&self) -> Result<Vec<PrinterInfo>> {
        Ok(vec![]) // TODO: Add mock data
    }

    fn find_by_name(&self, _name: &str) -> Result<Option<PrinterInfo>> {
        Ok(None) // TODO: Implement
    }
}

impl PrinterOperations for MockBackend {
    fn print_file(&self, _printer_id: &str, _pdf_path: &Path) -> Result<JobId> {
        Err(PrinterError::Platform(
            "Mock backend: not implemented".into(),
        ))
    }
}
