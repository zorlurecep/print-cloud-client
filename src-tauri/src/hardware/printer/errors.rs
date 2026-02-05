use thiserror::Error;

#[derive(Error, Debug)]
pub enum PrinterError {
    #[error("Printer not found: {0}")]
    NotFound(String),

    #[error("Print operation failed: {0}")]
    PrintFailed(String),

    #[error("IO error: {0}")]
    Io(#[from] std::io::Error),

    #[error("Platform error: {0}")]
    Platform(String),

    #[error("Invalid configuration: {0}")]
    InvalidConfig(String),
}

pub type Result<T> = std::result::Result<T, PrinterError>;
