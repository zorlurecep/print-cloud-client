// src/api/printer.rs

use crate::hardware::printer::PrinterInfo;
use serde::{Deserialize, Serialize};

#[derive(Debug, Serialize, Deserialize)]
pub struct PrinterResponse {
    pub name: String,
    pub is_default: bool,
    pub state: String,
    pub uuid: Option<String>,
}

impl From<PrinterInfo> for PrinterResponse {
    fn from(info: PrinterInfo) -> Self {
        Self {
            name: info.name,
            is_default: info.is_default,
            state: format!("{:?}", info.state),
            uuid: info.uuid,
        }
    }
}

#[tauri::command]
pub async fn list_printers() -> Result<Vec<PrinterResponse>, String> {
    // TODO: Use proper state management after we implement PrinterMonitor
    let backend = crate::hardware::printer::create_backend();

    match backend.list_printers() {
        Ok(printers) => Ok(printers.into_iter().map(Into::into).collect()),
        Err(e) => Err(e.to_string()),
    }
}

#[tauri::command]
pub async fn get_default_printer() -> Result<Option<PrinterResponse>, String> {
    // TODO: Use proper state management
    let backend = crate::hardware::printer::create_backend();

    match backend.list_printers() {
        Ok(printers) => {
            let default = printers.into_iter().find(|p| p.is_default);
            Ok(default.map(Into::into))
        }
        Err(e) => Err(e.to_string()),
    }
}

#[tauri::command]
pub async fn test_print() -> Result<String, String> {
    // TODO: Implement test print with hardcoded PDF
    Err("Not implemented yet".into())
}
