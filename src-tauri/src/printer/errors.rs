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

    /// File content does not match the declared MIME type (corrupt transfer or wrong label).
    #[error("format_mismatch: {0}")]
    FormatMismatch(String),

    /// Windows driver is a generic/raw driver that cannot perform GDI rendering.
    /// The message includes the driver name so the caller can surface it to the user.
    #[error("driver_incompatible: {0}")]
    DriverIncompatible(String),
}

pub type Result<T> = std::result::Result<T, PrinterError>;
