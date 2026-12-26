//! Shared outbound SSRF guard for built-in connectors.
//!
//! Enforces scheme restrictions (`https://` in production, `mock://` only in local/demo),
//! optional host allowlists, DNS resolution prior to connection, private/loopback/link-local/
//! metadata IP blocking, IP pinning to prevent DNS rebinding, and redirect suppression.

use reqwest::{redirect::Policy, Client, Url};
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr};
use std::time::Duration;

use crate::config::RunMode;

/// Returns true if an IPv4 address is loopback, RFC 1918 private, link-local/metadata,
/// CGNAT, unspecified, broadcast, multicast, documentation, or reserved.
pub fn is_blocked_ipv4(ip: Ipv4Addr) -> bool {
    let o = ip.octets();
    ip.is_loopback()
        || ip.is_private()
        || ip.is_link_local()
        || ip.is_unspecified()
        || ip.is_broadcast()
        || ip.is_multicast()
        || ip.is_documentation()
        || o[0] == 0 // 0.0.0.0/8 ("this network")
        || (o[0] == 100 && (o[1] & 0xc0) == 64) // 100.64.0.0/10 CGNAT
        || (o[0] == 192 && o[1] == 0 && o[2] == 0) // 192.0.0.0/24 IETF protocol assignments
        || (o[0] == 198 && (o[1] & 0xfe) == 18) // 198.18.0.0/15 benchmarking
        || o[0] >= 240 // 240.0.0.0/4 reserved
}

/// Returns true if an IPv6 address is loopback, unspecified, multicast, unique-local,
/// link-local, documentation, or embeds a blocked IPv4 address.
pub fn is_blocked_ipv6(ip: Ipv6Addr) -> bool {
    if let Some(v4) = ip.to_ipv4_mapped() {
        return is_blocked_ipv4(v4);
    }
    if let Some(v4) = ip.to_ipv4() {
        if !ip.is_loopback() && !ip.is_unspecified() {
            return is_blocked_ipv4(v4);
        }
    }
    let seg = ip.segments();
    ip.is_loopback()
        || ip.is_unspecified()
        || ip.is_multicast()
        || (seg[0] & 0xfe00) == 0xfc00 // fc00::/7 unique local
        || (seg[0] & 0xffc0) == 0xfe80 // fe80::/10 link-local
        || (seg[0] == 0x2001 && seg[1] == 0x0db8) // 2001:db8::/32 documentation
        || seg[0] == 0x2002 // 6to4
        || (seg[0] == 0x2001 && seg[1] == 0x0000) // Teredo
}

pub fn is_blocked_ip(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v4) => is_blocked_ipv4(v4),
        IpAddr::V6(v6) => is_blocked_ipv6(v6),
    }
}

fn is_blocked_hostname(host: &str) -> bool {
    let h = host.trim_end_matches('.').to_ascii_lowercase();
    h == "localhost"
        || h.ends_with(".localhost")
        || h.ends_with(".local")
        || h.ends_with(".internal")
        || h == "metadata.google.internal"
        || h == "metadata"
}

fn host_matches_allowlist(host: &str, allowed_hosts: &[String]) -> bool {
    if allowed_hosts.is_empty() || allowed_hosts.iter().any(|h| h == "*") {
        return true;
    }
    let normalized = host.trim_end_matches('.').to_ascii_lowercase();
    allowed_hosts.iter().any(|pattern| {
        let p = pattern.trim().to_ascii_lowercase();
        if let Some(suffix) = p.strip_prefix("*.") {
            normalized == suffix || normalized.ends_with(&format!(".{suffix}"))
        } else {
            normalized == p
        }
    })
}

/// Static (pre-DNS) validation of a connector target URL.
/// Returns `Ok(true)` if the URL is a `mock://` target allowed in local/demo mode,
/// or `Ok(false)` if it is a valid HTTP(S) target ready for DNS resolution.
/// Never echoes the raw URL or secret credentials in error messages.
pub fn validate_url_static(
    raw_url: &str,
    mode: &RunMode,
    allowed_hosts: &[String],
) -> Result<bool, String> {
    let trimmed = raw_url.trim();
    if trimmed.is_empty() {
        return Err("SSRF blocked: target URL is empty".into());
    }

    if trimmed.starts_with("mock://") {
        if *mode == RunMode::Production {
            return Err("SSRF blocked: mock:// URLs are not permitted in production mode".into());
        }
        return Ok(true);
    }

    let parsed = Url::parse(trimmed).map_err(|_| "SSRF blocked: invalid target URL".to_string())?;
    let scheme = parsed.scheme();
    if *mode == RunMode::Production {
        if scheme != "https" {
            return Err("SSRF blocked: production connectors require https:// URLs".into());
        }
    } else if scheme != "https" && scheme != "http" {
        return Err("SSRF blocked: target URL must use https:// or http://".into());
    }

    if !parsed.username().is_empty() || parsed.password().is_some() {
        return Err("SSRF blocked: embedded credentials in target URL are not permitted".into());
    }

    let host = parsed
        .host_str()
        .ok_or_else(|| "SSRF blocked: target URL is missing a host".to_string())?;

    if is_blocked_hostname(host) {
        return Err("SSRF blocked: target host is a forbidden local or internal hostname".into());
    }

    if let Ok(ip) = host.trim_matches(['[', ']']).parse::<IpAddr>() {
        if is_blocked_ip(ip) {
            return Err(
                "SSRF blocked: target IP address is loopback, private, link-local, or reserved"
                    .into(),
            );
        }
    }

    if !host_matches_allowlist(host, allowed_hosts) {
        return Err("SSRF blocked: target host is not in connector allowed_hosts manifest".into());
    }

    Ok(false)
}

/// Validates the target URL, resolves DNS immediately before connecting, rejects any blocked IP,
/// and returns a `reqwest::Client` pinned to the validated `SocketAddr`s with redirects disabled.
/// Returns `Ok(None)` when the target is an allowed `mock://` URL in local/demo mode.
pub async fn resolve_and_build_client(
    raw_url: &str,
    mode: &RunMode,
    allowed_hosts: &[String],
) -> Result<Option<Client>, String> {
    let is_mock = validate_url_static(raw_url, mode, allowed_hosts)?;
    if is_mock {
        return Ok(None);
    }

    let parsed =
        Url::parse(raw_url.trim()).map_err(|_| "SSRF blocked: invalid target URL".to_string())?;
    let host = parsed
        .host_str()
        .ok_or_else(|| "SSRF blocked: target URL is missing a host".to_string())?;
    let port = parsed
        .port_or_known_default()
        .ok_or_else(|| "SSRF blocked: target URL is missing a valid port".to_string())?;

    let addrs: Vec<SocketAddr> = if let Ok(ip) = host.trim_matches(['[', ']']).parse::<IpAddr>() {
        if is_blocked_ip(ip) {
            return Err(
                "SSRF blocked: target IP address is loopback, private, link-local, or reserved"
                    .into(),
            );
        }
        vec![SocketAddr::new(ip, port)]
    } else {
        let resolved: Vec<SocketAddr> = tokio::net::lookup_host((host, port))
            .await
            .map_err(|_| "SSRF blocked: failed to resolve target host DNS".to_string())?
            .collect();
        if resolved.is_empty() {
            return Err("SSRF blocked: target host DNS resolved to no addresses".into());
        }
        for addr in &resolved {
            if is_blocked_ip(addr.ip()) {
                return Err(
                    "SSRF blocked: resolved IP address is loopback, private, link-local, or reserved"
                        .into(),
                );
            }
        }
        resolved
    };

    let client = Client::builder()
        .timeout(Duration::from_secs(8))
        .user_agent("Standly/1.0")
        .redirect(Policy::none())
        .resolve_to_addrs(host, &addrs)
        .build()
        .map_err(|_| "SSRF blocked: failed to build pinned HTTP client".to_string())?;

    Ok(Some(client))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn blocks_loopback_private_link_local_and_metadata_ips() {
        for raw in [
            "127.0.0.1",
            "127.0.1.1",
            "10.0.0.1",
            "172.16.0.1",
            "172.31.255.254",
            "192.168.1.1",
            "169.254.169.254",
            "0.0.0.0",
            "100.64.0.1",
            "::1",
            "::",
            "fe80::1",
            "fc00::1",
            "fd12:3456::1",
            "::ffff:127.0.0.1",
            "::ffff:169.254.169.254",
            "::ffff:10.0.0.5",
        ] {
            let ip: IpAddr = raw.parse().unwrap();
            assert!(is_blocked_ip(ip), "expected {raw} to be blocked");
        }

        for raw in ["8.8.8.8", "1.1.1.1", "93.184.216.34", "2606:2800:220:1::1"] {
            let ip: IpAddr = raw.parse().unwrap();
            assert!(!is_blocked_ip(ip), "expected {raw} to be allowed");
        }
    }

    #[test]
    fn enforces_scheme_and_mock_rules_by_mode() {
        assert!(validate_url_static("mock://test", &RunMode::Local, &[]).unwrap());
        assert!(validate_url_static("mock://test", &RunMode::Demo, &[]).unwrap());
        assert!(validate_url_static("mock://test", &RunMode::Production, &[]).is_err());
        assert!(validate_url_static("http://example.com/hook", &RunMode::Production, &[]).is_err());
        assert!(
            !validate_url_static("https://example.com/hook", &RunMode::Production, &[]).unwrap()
        );
        assert!(validate_url_static("http://127.0.0.1:8000", &RunMode::Local, &[]).is_err());
        assert!(
            validate_url_static("http://169.254.169.254/latest", &RunMode::Local, &[]).is_err()
        );
        assert!(validate_url_static("http://10.0.0.1/internal", &RunMode::Local, &[]).is_err());
    }
}
