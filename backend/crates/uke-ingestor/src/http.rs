//! HTTP client with retries and text decoding.

use std::time::Duration;

use bytes::{Bytes, BytesMut};

use crate::config::Config;
use crate::error::{IngestError, Result};

/// HTTP client shared by the discovery clients.
///
/// Requests are retried with exponential backoff (1s, 2s, 4s) and every
/// request carries the configured user agent. Response bodies are streamed and
/// bounded by the configured download limit.
#[derive(Debug, Clone)]
pub struct HttpClient {
    client: reqwest::Client,
    max_retries: u32,
    max_download_bytes: u64,
}

impl HttpClient {
    /// Build a client from the ingestor configuration.
    pub fn new(config: &Config) -> Result<Self> {
        let client = reqwest::Client::builder()
            .user_agent(&config.user_agent)
            .timeout(config.http_timeout)
            .build()
            .map_err(|error| IngestError::Http(format!("failed to build HTTP client: {error}")))?;

        Ok(Self {
            client,
            max_retries: config.max_retries,
            max_download_bytes: config.max_download_bytes,
        })
    }

    /// Download a URL and return the response body.
    ///
    /// The declared `Content-Length` is checked before reading, and the body
    /// is streamed so a missing or lying header cannot exceed the configured
    /// download limit. Limit violations are not retried.
    pub async fn get_bytes(&self, url: &str) -> Result<Bytes> {
        let mut attempt = 0;

        loop {
            let error = match self.client.get(url).send().await {
                Ok(response) => {
                    let status = response.status();
                    if !status.is_success() {
                        IngestError::Http(format!("request to {url} returned HTTP {status}"))
                    } else {
                        if let Some(length) = response.content_length()
                            && length > self.max_download_bytes
                        {
                            return Err(IngestError::Http(format!(
                                "response from {url} declares {length} bytes, over the {} byte download limit",
                                self.max_download_bytes
                            )));
                        }

                        let mut response = response;
                        let mut body = BytesMut::new();
                        loop {
                            match response.chunk().await {
                                Ok(Some(chunk)) => {
                                    let new_length = body.len() as u64 + chunk.len() as u64;
                                    if new_length > self.max_download_bytes {
                                        return Err(IngestError::Http(format!(
                                            "response from {url} exceeded the {} byte download limit",
                                            self.max_download_bytes
                                        )));
                                    }
                                    body.extend_from_slice(&chunk);
                                }
                                Ok(None) => return Ok(body.freeze()),
                                Err(error) => {
                                    break IngestError::Http(format!(
                                        "failed to read body from {url}: {error}"
                                    ));
                                }
                            }
                        }
                    }
                }
                Err(error) => IngestError::Http(format!("request to {url} failed: {error}")),
            };

            if attempt >= self.max_retries {
                return Err(error);
            }

            let backoff = backoff(attempt);
            tracing::warn!(
                url,
                attempt,
                retry_in_secs = backoff.as_secs(),
                error = %error,
                "HTTP request failed; retrying"
            );
            tokio::time::sleep(backoff).await;
            attempt += 1;
        }
    }

    /// Download a URL and decode the body as text.
    ///
    /// UTF-8 and byte-order marks are handled directly; legacy UKE/PLK pages
    /// are decoded as Windows-1250 through `encoding_rs`.
    pub async fn get_text(&self, url: &str) -> Result<String> {
        let bytes = self.get_bytes(url).await?;
        Ok(decode_text(&bytes))
    }
}

fn backoff(attempt: u32) -> Duration {
    // 1s, 2s, 4s, then stay at 4s for any extra retries.
    Duration::from_secs(1 << attempt.min(2))
}

fn decode_text(bytes: &[u8]) -> String {
    if let Some((encoding, bom_len)) = encoding_rs::Encoding::for_bom(bytes) {
        let (text, _, _) = encoding.decode(&bytes[bom_len..]);
        return text.into_owned();
    }

    if let Ok(text) = std::str::from_utf8(bytes) {
        return text.to_string();
    }

    // Legacy UKE and PLK pages are served as Windows-1250. It is a
    // single-byte encoding, so decoding always succeeds.
    let (text, _, _) = encoding_rs::WINDOWS_1250.decode(bytes);
    text.into_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decodes_utf8_and_windows_1250() {
        assert_eq!(decode_text("Wykaz".as_bytes()), "Wykaz");

        let (encoded, _, _) = encoding_rs::WINDOWS_1250.encode("Wykaz pozwoleń");
        assert_eq!(decode_text(&encoded), "Wykaz pozwoleń");
    }

    #[test]
    fn strips_utf8_bom() {
        assert_eq!(decode_text(b"\xef\xbb\xbfWykaz"), "Wykaz");
    }

    #[test]
    fn backoff_is_exponential_and_capped() {
        assert_eq!(backoff(0), Duration::from_secs(1));
        assert_eq!(backoff(1), Duration::from_secs(2));
        assert_eq!(backoff(2), Duration::from_secs(4));
        assert_eq!(backoff(5), Duration::from_secs(4));
    }
}
