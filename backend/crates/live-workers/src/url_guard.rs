//! SSRF guard for admin-supplied WebSDR receiver URLs.
//!
//! The guard is deliberately independent of the WebSDR source: any URL that
//! leaves this platform (receiver checks, future Discord webhooks) must pass the
//! same scheme and address checks.
//!
//! [`validate_receiver_url`] is the security entry point: it checks the scheme
//! and host, then resolves the hostname and rejects every blocked address. The
//! synchronous structural helper is crate-private because it is not a complete
//! SSRF check on its own.
//!
//! DNS rebinding remains a documented residual risk: the guard resolves a name
//! and the HTTP client resolves it again when connecting. The admin-curated
//! receiver list is the primary control.

use std::net::IpAddr;
use std::time::Duration;

use anyhow::{Context, bail};
use tokio::net::lookup_host;
use url::{Host, Url};

/// Upper bound for a DNS resolution triggered by the guard.
const DNS_TIMEOUT: Duration = Duration::from_secs(5);

/// Parse and structurally validate a receiver URL.
///
/// Only `http` and `https` are accepted. When `allow_private` is false, literal
/// loopback/private/link-local/multicast/unspecified addresses and `localhost`
/// hostnames are rejected. Other hostnames are **not** resolved here; this is
/// only the deterministic, I/O-free part of the guard.
///
/// This is crate-private because it is not a complete SSRF check on its own.
/// Use [`validate_receiver_url`] for the full check.
pub(crate) fn validate_receiver_url_syntax(raw: &str, allow_private: bool) -> anyhow::Result<Url> {
    let url = Url::parse(raw.trim()).with_context(|| format!("invalid receiver URL {raw:?}"))?;

    match url.scheme() {
        "http" | "https" => {}
        scheme => bail!("receiver URL scheme {scheme:?} is not allowed; use http or https"),
    }

    let host = url
        .host()
        .with_context(|| format!("receiver URL {raw:?} has no host"))?;

    if allow_private {
        return Ok(url);
    }

    match host {
        Host::Ipv4(address) => ensure_allowed(IpAddr::V4(address))?,
        Host::Ipv6(address) => ensure_allowed(IpAddr::V6(address))?,
        Host::Domain(domain) => ensure_not_localhost(domain)?,
    }

    Ok(url)
}

/// Validate a redirect target with the same rules as the initial receiver URL.
///
/// The hostname is resolved and every answer is checked, so a redirect to a
/// name that points at a private address is rejected before the next request.
pub async fn validate_redirect_target(raw: &str, allow_private: bool) -> anyhow::Result<Url> {
    validate_receiver_url(raw, allow_private)
        .await
        .context("redirect target is not allowed")
}

/// Validate a URL and resolve its hostname, rejecting any blocked address.
///
/// This is the full check used before a receiver is stored and before every
/// request hop.
pub async fn validate_receiver_url(raw: &str, allow_private: bool) -> anyhow::Result<Url> {
    let url = validate_receiver_url_syntax(raw, allow_private)?;
    resolve_receiver_host(&url, allow_private).await?;
    Ok(url)
}

/// Resolve the URL host and reject the URL if any answer is a blocked address.
///
/// A hostname is rejected when it is `localhost`, when resolution fails, or when
/// any resolved address is loopback/private/link-local/multicast/unspecified.
/// Literal IP hosts are checked without DNS. When `allow_private` is true the
/// check is a no-op, which is intended for local development only.
async fn resolve_receiver_host(url: &Url, allow_private: bool) -> anyhow::Result<()> {
    if allow_private {
        return Ok(());
    }

    let host = url
        .host()
        .with_context(|| format!("receiver URL {url} has no host"))?;

    match host {
        Host::Ipv4(address) => ensure_allowed(IpAddr::V4(address)),
        Host::Ipv6(address) => ensure_allowed(IpAddr::V6(address)),
        Host::Domain(domain) => {
            ensure_not_localhost(domain)?;

            let port = url
                .port_or_known_default()
                .context("receiver URL has no usable port")?;
            let addresses = tokio::time::timeout(DNS_TIMEOUT, lookup_host((domain, port)))
                .await
                .with_context(|| format!("resolving {domain:?} timed out"))?
                .with_context(|| format!("resolving {domain:?}"))?;

            ensure_resolved_addresses_allowed(domain, addresses)
        }
    }
}

fn ensure_resolved_addresses_allowed(
    domain: &str,
    addresses: impl IntoIterator<Item = std::net::SocketAddr>,
) -> anyhow::Result<()> {
    let mut resolved = false;
    for address in addresses {
        resolved = true;
        ensure_allowed(address.ip()).with_context(|| {
            format!("{domain:?} resolved to a blocked address {}", address.ip())
        })?;
    }
    if !resolved {
        bail!("{domain:?} did not resolve to any address");
    }
    Ok(())
}

/// Whether an address is in one of the categories the SSRF guard blocks.
pub fn is_disallowed_ip(address: IpAddr) -> bool {
    match address {
        IpAddr::V4(address) => {
            address.is_loopback()
                || address.is_private()
                || address.is_link_local()
                || address.is_multicast()
                || address.is_unspecified()
        }
        IpAddr::V6(address) => {
            // `::ffff:127.0.0.1` must be treated as 127.0.0.1, not as an
            // unrelated global IPv6 address.
            if let Some(mapped) = address.to_ipv4_mapped() {
                return is_disallowed_ip(IpAddr::V4(mapped));
            }

            let segments = address.segments();
            address.is_loopback()
                || address.is_unspecified()
                || address.is_multicast()
                // Unique local addresses: fc00::/7.
                || (segments[0] & 0xfe00) == 0xfc00
                // Link-local unicast: fe80::/10.
                || (segments[0] & 0xffc0) == 0xfe80
        }
    }
}

fn ensure_allowed(address: IpAddr) -> anyhow::Result<()> {
    if is_disallowed_ip(address) {
        bail!(
            "address {address} is not allowed \
             (loopback/private/link-local/multicast/unspecified)"
        );
    }
    Ok(())
}

fn ensure_not_localhost(domain: &str) -> anyhow::Result<()> {
    let domain = domain.trim_end_matches('.');
    if domain.eq_ignore_ascii_case("localhost")
        || domain.to_ascii_lowercase().ends_with(".localhost")
    {
        bail!("receiver URL host {domain:?} is local");
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn websdr_guard_rejects_private_and_loopback_targets() {
        for raw in [
            "http://127.0.0.1:8073/",
            "http://10.0.0.1/",
            "http://169.254.169.254/",
            "file:///etc/passwd",
        ] {
            assert!(
                validate_receiver_url(raw, false).await.is_err(),
                "{raw} must be rejected"
            );
        }
        assert!(
            validate_receiver_url("https://8.8.8.8/sdr", false)
                .await
                .is_ok()
        );
    }

    #[tokio::test]
    async fn websdr_guard_rechecks_redirect_hops() {
        assert!(
            validate_redirect_target("http://127.0.0.1/", false)
                .await
                .is_err()
        );
        assert!(
            validate_redirect_target("https://8.8.8.8/", false)
                .await
                .is_ok()
        );
    }

    #[test]
    fn syntax_guard_rejects_every_blocked_address_category() {
        for raw in [
            "http://127.1.2.3/",
            "http://192.168.1.1/",
            "http://172.16.0.1/",
            "http://172.31.255.255/",
            "http://169.254.1.1/",
            "http://224.0.0.1/",
            "http://0.0.0.0/",
            "http://[::1]/",
            "http://[fc00::1]/",
            "http://[fd12:3456::1]/",
            "http://[fe80::1]/",
            "http://[ff02::1]/",
            "http://[::]/",
            "http://[::ffff:127.0.0.1]/",
            "http://[::ffff:10.0.0.1]/",
            "http://2130706433/",
            "http://0x7f000001/",
            "http://0177.0.0.1/",
            "http://localhost/",
            "http://LOCALHOST:8073/",
            "http://localhost./",
            "http://sdr.localhost/",
        ] {
            assert!(
                validate_receiver_url_syntax(raw, false).is_err(),
                "{raw} must be rejected"
            );
        }
    }

    #[test]
    fn syntax_guard_rejects_non_http_schemes_and_missing_hosts() {
        for raw in [
            "file:///etc/passwd",
            "ftp://example.com/receiver",
            "ws://example.com/socket",
            "http://",
            "https://",
            "not a url",
        ] {
            assert!(
                validate_receiver_url_syntax(raw, false).is_err(),
                "{raw} must be rejected"
            );
        }
    }

    #[test]
    fn syntax_guard_accepts_public_addresses_and_hostnames() {
        for raw in [
            "https://example.com/sdr",
            "http://example.com:8073/",
            "https://8.8.8.8/",
            "http://[2001:4860:4860::8888]/",
            "HTTPS://Example.COM/sdr",
        ] {
            assert!(
                validate_receiver_url_syntax(raw, false).is_ok(),
                "{raw} must be accepted"
            );
        }
    }

    #[tokio::test]
    async fn guard_allows_private_targets_only_with_the_dev_flag() {
        for raw in [
            "http://127.0.0.1:8073/",
            "http://localhost:8073/",
            "http://192.168.1.20/",
            "http://[::1]/",
        ] {
            assert!(
                validate_receiver_url(raw, true).await.is_ok(),
                "{raw} must be allowed with WEBSDR_ALLOW_PRIVATE"
            );
            assert!(
                validate_receiver_url(raw, false).await.is_err(),
                "{raw} must be rejected without WEBSDR_ALLOW_PRIVATE"
            );
        }

        // The dev flag must never relax the scheme check.
        assert!(
            validate_receiver_url("file:///etc/passwd", true)
                .await
                .is_err()
        );
    }

    #[tokio::test]
    async fn public_guard_rejects_literal_blocked_addresses_without_dns() {
        assert!(
            validate_receiver_url("http://127.0.0.1:8073/", false)
                .await
                .is_err()
        );
        assert!(
            validate_receiver_url("http://127.0.0.1:8073/", true)
                .await
                .is_ok()
        );
    }

    #[test]
    fn resolved_addresses_reject_any_private_answer() {
        use std::net::SocketAddr;

        let public = [SocketAddr::from(([8, 8, 8, 8], 80))];
        assert!(ensure_resolved_addresses_allowed("receiver.example", public).is_ok());

        // A single blocked answer rejects the hostname even when another
        // answer is public.
        let mixed = [
            SocketAddr::from(([8, 8, 8, 8], 80)),
            SocketAddr::from(([10, 0, 0, 1], 80)),
        ];
        assert!(ensure_resolved_addresses_allowed("receiver.example", mixed).is_err());

        assert!(ensure_resolved_addresses_allowed("empty.example", []).is_err());
    }

    #[tokio::test]
    async fn resolve_host_rechecks_a_parsed_url() {
        let public = Url::parse("http://8.8.8.8/").expect("url");
        assert!(resolve_receiver_host(&public, false).await.is_ok());

        let private = Url::parse("http://10.1.2.3/").expect("url");
        assert!(resolve_receiver_host(&private, false).await.is_err());

        let allowed_private = Url::parse("http://10.1.2.3/").expect("url");
        assert!(resolve_receiver_host(&allowed_private, true).await.is_ok());
    }
}
