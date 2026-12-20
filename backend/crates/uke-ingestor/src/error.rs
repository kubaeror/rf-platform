//! Error type shared by the ingestor.

/// Errors produced by the ingestor.
#[derive(Debug, thiserror::Error)]
pub enum IngestError {
    /// Invalid or missing configuration.
    #[error("configuration error: {0}")]
    Config(String),

    /// An HTTP request failed or returned an unexpected response.
    #[error("http error: {0}")]
    Http(String),

    /// Reading from or writing to the raw archive failed.
    #[error("storage error: {0}")]
    Storage(String),

    /// The per-source fetch budget or minimum interval denied a request.
    #[error("fetch budget error: {0}")]
    Budget(String),

    /// The shared HTTP fetch cache failed.
    #[error("fetch cache error: {0}")]
    Cache(String),

    /// A database operation failed.
    #[error("database error: {0}")]
    Database(#[from] sqlx::Error),

    /// A source file could not be parsed.
    #[error("parse error: {0}")]
    Parse(String),

    /// PDF text extraction failed.
    #[error("pdf error: {0}")]
    Pdf(String),

    /// Parsed data failed validation.
    #[error("validation error: {0}")]
    Validation(String),

    /// A local I/O operation failed.
    #[error("io error: {0}")]
    Io(#[from] std::io::Error),

    /// Any other error.
    #[error(transparent)]
    Other(#[from] anyhow::Error),
}

/// Result alias used throughout the ingestor.
pub type Result<T> = std::result::Result<T, IngestError>;
