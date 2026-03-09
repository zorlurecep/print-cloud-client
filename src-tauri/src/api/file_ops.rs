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
    pub mime_type: String,
}

#[async_trait]
impl ContentProvider for StreamedFile {
    async fn fetch_content(&self) -> Result<Vec<u8>, String> {
        tokio::fs::read(&self.path)
            .await
            .map_err(|e| format!("Failed to read streamed file: {}", e))
    }

    fn content_type(&self) -> &str {
        &self.mime_type
    }
}

/// Map a MIME type string to its canonical file extension (including the dot).
pub fn mime_to_ext(mime_type: &str) -> &'static str {
    match mime_type {
        "application/pdf" | "application/postscript" => ".pdf",
        "image/png" => ".png",
        "image/jpeg" => ".jpg",
        "application/zpl" | "application/octet-stream" | "text/plain" => ".zpl",
        _ => ".bin",
    }
}

/// Base64 data URL content provider.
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
        use tracing::debug;

        let base64_content = self
            .content_url
            .strip_prefix("data:application/pdf;base64,")
            .ok_or_else(|| "Invalid data URL format".to_string())?;

        let engine = base64::engine::general_purpose::STANDARD;
        let bytes = engine
            .decode(base64_content)
            .map_err(|e| format!("Failed to decode base64 content: {}", e))?;

        debug!(
            "[DATA] PDF decoded | {:.1} KB",
            bytes.len() as f64 / 1024.0
        );

        Ok(bytes)
    }

    fn content_type(&self) -> &str {
        "application/pdf"
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // --- Base64DataUrl::from_pdf validation ---

    #[test]
    fn from_pdf_accepts_valid_prefix() {
        let url = "data:application/pdf;base64,AAAA".to_string();
        assert!(Base64DataUrl::from_pdf(url).is_ok());
    }

    #[test]
    fn from_pdf_rejects_wrong_mime() {
        let url = "data:image/png;base64,AAAA".to_string();
        assert!(Base64DataUrl::from_pdf(url).is_err());
    }

    #[test]
    fn from_pdf_rejects_plain_string() {
        assert!(Base64DataUrl::from_pdf("hello".to_string()).is_err());
    }

    // --- fetch_content ---

    #[tokio::test]
    async fn fetch_content_decodes_base64() {
        use base64::Engine;
        let payload = b"Hello PDF";
        let encoded = base64::engine::general_purpose::STANDARD.encode(payload);
        let url = format!("data:application/pdf;base64,{}", encoded);
        let provider = Base64DataUrl::from_pdf(url).unwrap();
        let bytes = provider.fetch_content().await.unwrap();
        assert_eq!(bytes, payload);
    }

    #[tokio::test]
    async fn fetch_content_fails_on_bad_base64() {
        let url = "data:application/pdf;base64,!!!not_base64!!!".to_string();
        let provider = Base64DataUrl::from_pdf(url).unwrap();
        assert!(provider.fetch_content().await.is_err());
    }
}
