//! SSRF guard for admin-supplied WebSDR receiver URLs.
//!
//! The guard is deliberately independent of the WebSDR source: any URL that
//! leaves this platform (receiver checks, future Discord webhooks) must pass the
//! same scheme and address checks.
//!
//! [`resolve_receiver_url`] is the security entry point: it checks the scheme
//! and host, then resolves the hostname and rejects every blocked address. The
//! returned addresses are pinned by the HTTP client for that request hop, so a
//! name cannot resolve differently between validation and fetch. Because the
//! URL host is left unchanged, `Host` and TLS SNI still match the receiver
//! name. The admin-curated receiver list and network egress controls remain
//! defence in depth. The synchronous structural helper is crate-private because
//! it is not a complete SSRF check on its own.

use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr};
use std::time::Duration;

use anyhow::{Context, bail};
use tokio::net::lookup_host;
use url::{Host, Url};

/// Upper bound for a DNS resolution triggered by the guard.
const DNS_TIMEOUT: Duration = Duration::from_secs(5);

/// A receiver URL together with the addresses the guard approved for it.
///
/// The HTTP client pins these addresses for the URL host, so the name is
/// resolved exactly once per request hop.
#[derive(Debug, Clone)]
pub struct ResolvedReceiverUrl {
    pub url: Url,
    pub addresses: Vec<SocketAddr>,
}

/// Parse and structurally validate a receiver URL.
///
/// Only `http` and `https` are accepted, and URLs with a username or password
/// are rejected. When `allow_private` is false, literal
/// loopback/private/CGNAT/link-local/multicast/reserved/unspecified addresses
/// (including IPv4-compatible, IPv4-mapped, NAT64, 6to4, and Teredo transition
/// forms) and `localhost` hostnames are rejected. Both the well-known NAT64
/// prefix `64:ff9b::/96` and the local-use prefix `64:ff9b:1::/48` are blocked.
/// Other hostnames are **not** resolved here; this is only the deterministic,
/// I/O-free part of the guard.
///
/// This is crate-private because it is not a complete SSRF check on its own.
/// Use [`validate_receiver_url`] for the full check.
pub(crate) fn validate_receiver_url_syntax(raw: &str, allow_private: bool) -> anyhow::Result<Url> {
    let url = Url::parse(raw.trim()).with_context(|| format!("invalid receiver URL {raw:?}"))?;

    match url.scheme() {
        "http" | "https" => {}
        scheme => bail!("receiver URL scheme {scheme:?} is not allowed; use http or https"),
    }

    // Credentials in the URL would be forwarded to the receiver and can hide a
    // different authority from an operator reading the stored value. Receiver
    // URLs never need them.
    if !url.username().is_empty() || url.password().is_some() {
        bail!("receiver URL must not include a username or password");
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

/// Resolve a redirect target with the same rules as the initial receiver URL.
///
/// The hostname is resolved and every answer is checked, so a redirect to a
/// name that points at a private address is rejected before the next request.
pub async fn resolve_redirect_target(
    raw: &str,
    allow_private: bool,
) -> anyhow::Result<ResolvedReceiverUrl> {
    resolve_receiver_url(raw, allow_private)
        .await
        .context("redirect target is not allowed")
}

/// Validate a redirect target and return only its URL.
pub async fn validate_redirect_target(raw: &str, allow_private: bool) -> anyhow::Result<Url> {
    Ok(resolve_redirect_target(raw, allow_private).await?.url)
}

/// Validate a URL and resolve its hostname, rejecting any blocked address.
///
/// This is the full check used before a receiver is stored. The returned
/// addresses are pinned by the HTTP client at each request hop.
pub async fn resolve_receiver_url(
    raw: &str,
    allow_private: bool,
) -> anyhow::Result<ResolvedReceiverUrl> {
    let url = validate_receiver_url_syntax(raw, allow_private)?;
    let addresses = resolve_receiver_addresses(&url, allow_private).await?;
    Ok(ResolvedReceiverUrl { url, addresses })
}

/// Validate a URL and return only its normalized form.
pub async fn validate_receiver_url(raw: &str, allow_private: bool) -> anyhow::Result<Url> {
    Ok(resolve_receiver_url(raw, allow_private).await?.url)
}

/// Resolve the URL host and reject it if any answer is a blocked address.
///
/// A hostname is rejected when it is `localhost`, when resolution fails, or when
/// any resolved address is loopback/private/CGNAT/link-local/multicast/
/// reserved/unspecified. Literal IP hosts are checked without DNS.
///
/// When `allow_private` is true, a domain is not resolved here and an empty
/// address list is returned, which preserves local development behavior. A
/// literal IP still returns its address so the client can pin it.
async fn resolve_receiver_addresses(
    url: &Url,
    allow_private: bool,
) -> anyhow::Result<Vec<SocketAddr>> {
    let host = url
        .host()
        .with_context(|| format!("receiver URL {url} has no host"))?;
    let port = url
        .port_or_known_default()
        .context("receiver URL has no usable port")?;

    match host {
        Host::Ipv4(address) => Ok(vec![SocketAddr::new(IpAddr::V4(address), port)]),
        Host::Ipv6(address) => Ok(vec![SocketAddr::new(IpAddr::V6(address), port)]),
        Host::Domain(domain) => {
            if allow_private {
                return Ok(Vec::new());
            }

            ensure_not_localhost(domain)?;

            let addresses: Vec<SocketAddr> =
                tokio::time::timeout(DNS_TIMEOUT, lookup_host((domain, port)))
                    .await
                    .with_context(|| format!("resolving {domain:?} timed out"))?
                    .with_context(|| format!("resolving {domain:?}"))?
                    .collect();

            ensure_resolved_addresses_allowed(domain, addresses.iter().copied())?;
            Ok(addresses)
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
        IpAddr::V4(address) => is_disallowed_ipv4(address),
        IpAddr::V6(address) => is_disallowed_ipv6(address),
    }
}

fn is_disallowed_ipv4(address: Ipv4Addr) -> bool {
    let octets = address.octets();

    address.is_loopback()
        || address.is_private()
        || address.is_link_local()
        || address.is_broadcast()
        || address.is_multicast()
        || address.is_unspecified()
        // 0.0.0.0/8: "this network" and IPv4-compatible spellings.
        || octets[0] == 0
        // 100.64.0.0/10: carrier-grade NAT. A receiver there is reachable only
        // from the operator's provider network and can be an internal target.
        || (octets[0] == 100 && (64..=127).contains(&octets[1]))
        // 192.0.0.0/24: IETF protocol assignments.
        || (octets[0] == 192 && octets[1] == 0 && octets[2] == 0)
        // 198.18.0.0/15: benchmarking.
        || (octets[0] == 198 && matches!(octets[1], 18 | 19))
        // 240.0.0.0/4: reserved, including 255.255.255.255.
        || octets[0] >= 240
}

fn is_disallowed_ipv6(address: Ipv6Addr) -> bool {
    if address.is_loopback()
        || address.is_unspecified()
        || address.is_multicast()
        || address.is_unique_local()
        || address.is_unicast_link_local()
    {
        return true;
    }

    // `::ffff:127.0.0.1` and the deprecated IPv4-compatible `::127.0.0.1`
    // must be treated as their embedded IPv4 address.
    if let Some(mapped) = address.to_ipv4() {
        return is_disallowed_ipv4(mapped);
    }

    let segments = address.segments();

    // NAT64 64:ff9b::/96 embeds an IPv4 address in the low 32 bits. The
    // local-use 64:ff9b:1::/48 prefix (RFC 8215) is operator-specific and is
    // blocked entirely rather than trying to decode its embedded IPv4.
    if segments[0] == 0x0064 && segments[1] == 0xff9b {
        if segments[2] == 0 && segments[3..6] == [0, 0, 0] {
            return is_disallowed_ipv4(embedded_ipv4(segments[6], segments[7]));
        }
        if segments[2] == 1 {
            return true;
        }
    }

    // 6to4 2002::/16 embeds the IPv4 endpoint in segments 1 and 2.
    if segments[0] == 0x2002 {
        return is_disallowed_ipv4(embedded_ipv4(segments[1], segments[2]));
    }

    // Teredo 2001:0000::/32 tunnels arbitrary IPv4 hosts. The client IPv4 is
    // the bitwise complement of the low 32 bits; blocking the whole prefix is
    // simpler and cannot block a legitimate public receiver.
    segments[0] == 0x2001 && segments[1] == 0x0000
}

fn embedded_ipv4(high: u16, low: u16) -> Ipv4Addr {
    Ipv4Addr::new((high >> 8) as u8, high as u8, (low >> 8) as u8, low as u8)
}

fn ensure_allowed(address: IpAddr) -> anyhow::Result<()> {
    if is_disallowed_ip(address) {
        bail!(
            "address {address} is not allowed \
             (loopback/private/CGNAT/link-local/multicast/reserved/unspecified)"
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

    #[tokio::test]
    async fn websdr_guard_rejects_a_redirect_to_a_blocked_target() {
        let current = Url::parse("https://receiver.example/start").expect("current URL");

        for location in [
            "http://127.0.0.1/",
            "http://100.64.0.1/",
            "http://[::127.0.0.1]/",
            "http://[64:ff9b::a00:1]/",
            "http://[64:ff9b:1::a00:1]/",
            "http://[2002:0a00:0001::]/",
            "http://[2001:0000::1]/",
        ] {
            let target = current.join(location).expect("redirect target URL");
            assert!(
                validate_redirect_target(target.as_str(), false)
                    .await
                    .is_err(),
                "redirect to {location} must be rejected"
            );
        }
    }

    #[tokio::test]
    async fn websdr_guard_rejects_url_credentials() {
        for raw in [
            "http://user:pass@example.com/sdr",
            "http://user@example.com/sdr",
            "https://:pass@example.com/sdr",
        ] {
            assert!(
                validate_receiver_url(raw, false).await.is_err(),
                "{raw} must be rejected"
            );
            // Credentials are never acceptable, even in local development.
            assert!(
                validate_receiver_url(raw, true).await.is_err(),
                "{raw} must be rejected even with WEBSDR_ALLOW_PRIVATE"
            );
        }
    }

    #[test]
    fn syntax_guard_rejects_every_blocked_address_category() {
        for raw in [
            "http://127.1.2.3/",
            "http://192.168.1.1/",
            "http://172.16.0.1/",
            "http://172.31.255.255/",
            "http://100.64.0.1/",
            "http://100.127.255.254/",
            "http://169.254.1.1/",
            "http://192.0.0.1/",
            "http://198.18.0.1/",
            "http://224.0.0.1/",
            "http://240.0.0.1/",
            "http://255.255.255.255/",
            "http://0.0.0.0/",
            "http://[::1]/",
            "http://[fc00::1]/",
            "http://[fd12:3456::1]/",
            "http://[fe80::1]/",
            "http://[ff02::1]/",
            "http://[::]/",
            "http://[::ffff:127.0.0.1]/",
            "http://[::ffff:10.0.0.1]/",
            "http://[::127.0.0.1]/",
            "http://[::10.0.0.1]/",
            "http://[64:ff9b::a00:1]/",
            "http://[64:ff9b::7f00:1]/",
            "http://[64:ff9b:1::a00:1]/",
            "http://[64:ff9b:1::808:808]/",
            "http://[2002:0a00:0001::]/",
            "http://[2002:7f00:0001::]/",
            "http://[2001:0000::1]/",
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
            "http://100.63.255.255/",
            "http://100.128.0.0/",
            "http://[2001:4860:4860::8888]/",
            "http://[64:ff9b::808:808]/",
            "http://[2002:0808:0808::]/",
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
    async fn resolve_receiver_url_returns_the_literal_ip_address() {
        let target = resolve_receiver_url("http://127.0.0.1:8073/", true)
            .await
            .expect("literal IP is allowed in dev mode");
        assert_eq!(
            target.addresses,
            vec!["127.0.0.1:8073".parse().expect("socket address")]
        );
    }

    #[tokio::test]
    async fn resolve_receiver_url_still_rejects_private_literal_ips() {
        assert!(
            resolve_receiver_url("http://127.0.0.1:8073/", false)
                .await
                .is_err()
        );
    }

    #[tokio::test]
    async fn resolve_host_rechecks_a_parsed_url() {
        let public = Url::parse("http://8.8.8.8/").expect("url");
        assert!(resolve_receiver_url(public.as_str(), false).await.is_ok());

        let private = Url::parse("http://10.1.2.3/").expect("url");
        assert!(resolve_receiver_url(private.as_str(), false).await.is_err());

        let allowed_private = Url::parse("http://10.1.2.3/").expect("url");
        assert!(
            resolve_receiver_url(allowed_private.as_str(), true)
                .await
                .is_ok()
        );
    }
}
