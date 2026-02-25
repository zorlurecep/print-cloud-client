//! File Operations Module
//!
//! Handles fetching document content from various sources (base64 data URLs, HTTP, FTP, etc.)
//! Uses a trait-based approach for extensibility.

use async_trait::async_trait;

/// Trait for content providers that can fetch document content from various sources
#[async_trait]
pub trait ContentProvider: Send + Sync {
    /// Fetch the content from the source
    async fn fetch_content(&self) -> Result<Vec<u8>, String>;

    /// Get the MIME type of the content
    fn content_type(&self) -> &str;
}

/// File-on-disk content provider (used after binary streaming transfer)
pub struct StreamedFile {
    pub path: std::path::PathBuf,
}

#[async_trait]
impl ContentProvider for StreamedFile {
    async fn fetch_content(&self) -> Result<Vec<u8>, String> {
        tokio::fs::read(&self.path)
            .await
            .map_err(|e| format!("Failed to read streamed file: {}", e))
    }

    fn content_type(&self) -> &str {
        "application/pdf"
    }
}

/// Base64 data URL content provider
/// Handles content embedded in data URLs (e.g., data:application/pdf;base64,...)
pub struct Base64DataUrl {
    content_url: String,
}

impl Base64DataUrl {
    /// Create a new Base64DataUrl provider from a data URL string
    pub fn new(content_url: String) -> Result<Self, String> {
        if !content_url.starts_with("data:") {
            return Err("Invalid data URL: must start with 'data:'".to_string());
        }
        Ok(Self { content_url })
    }

    /// Create a Base64DataUrl from a PDF data URL string
    pub fn from_pdf(content_url: String) -> Result<Self, String> {
        // Validate it starts with the correct prefix
        if !content_url.starts_with("data:application/pdf;base64,") {
            return Err(
                "Invalid PDF data URL: must start with 'data:application/pdf;base64,'".to_string(),
            );
        }
        Ok(Self { content_url })
    }
}

#[async_trait]
impl ContentProvider for Base64DataUrl {
    async fn fetch_content(&self) -> Result<Vec<u8>, String> {
        use base64::Engine;
        use tracing::{debug, info};

        info!(
            "[DATA] Decoding base64 PDF | data URL total length={} chars",
            self.content_url.len()
        );

        // Extract base64 content from data URL
        let base64_content = self
            .content_url
            .strip_prefix("data:application/pdf;base64,")
            .ok_or_else(|| "Invalid data URL format".to_string())?;

        debug!("[DATA] Base64 payload: {} chars", base64_content.len());

        // Decode base64
        let engine = base64::engine::general_purpose::STANDARD;
        let bytes = engine
            .decode(base64_content)
            .map_err(|e| format!("Failed to decode base64 content: {}", e))?;

        info!(
            "[DATA] PDF decoded successfully | {} bytes ({:.1} KB)",
            bytes.len(),
            bytes.len() as f64 / 1024.0
        );

        Ok(bytes)
    }

    fn content_type(&self) -> &str {
        "application/pdf"
    }
}
