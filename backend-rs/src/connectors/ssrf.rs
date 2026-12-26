//! Shared outbound SSRF guard for built-in connectors.
//!
//! Enforces scheme restrictions (`https://` for all live URLs, `mock://` only in local/demo),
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
/// link-local, site-local, discard-only, documentation, or embeds a blocked IPv4 address.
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
    // NAT64 well-known prefix 64:ff9b::/96 (RFC 6052) embedding an IPv4 address
    if seg[0] == 0x0064
        && seg[1] == 0xff9b
        && seg[2] == 0
        && seg[3] == 0
        && seg[4] == 0
        && seg[5] == 0
    {
        let embedded = Ipv4Addr::new(
            (seg[6] >> 8) as u8,
            seg[6] as u8,
            (seg[7] >> 8) as u8,
            seg[7] as u8,
        );
        if is_blocked_ipv4(embedded) {
            return true;
        }
    }
    ip.is_loopback()
        || ip.is_unspecified()
        || ip.is_multicast()
        || (seg[0] & 0xfe00) == 0xfc00 // fc00::/7 unique local
        || (seg[0] & 0xffc0) == 0xfe80 // fe80::/10 link-local
        || (seg[0] & 0xffc0) == 0xfec0 // fec0::/10 deprecated site-local
        || (seg[0] == 0x0100 && seg[1] == 0 && seg[2] == 0 && seg[3] == 0) // 100::/64 discard-only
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
/// or `Ok(false)` if it is a valid `https://` target ready for DNS resolution.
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
    if parsed.scheme() != "https" {
        return Err("SSRF blocked: target URL must use https://".into());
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

/// Builds an outbound connector `reqwest::Client` with an 8-second timeout,
/// redirects disabled (`Policy::none()`), and optional DNS IP pinning.
pub fn build_outbound_client(
    pinned: Option<(&str, &[SocketAddr])>,
) -> Result<Client, reqwest::Error> {
    let mut builder = Client::builder()
        .timeout(Duration::from_secs(8))
        .user_agent("Standly/1.0")
        .redirect(Policy::none());
    if let Some((host, addrs)) = pinned {
        builder = builder.resolve_to_addrs(host, addrs);
    }
    builder.build()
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

    let client = if let Ok(ip) = host.trim_matches(['[', ']']).parse::<IpAddr>() {
        if is_blocked_ip(ip) {
            return Err(
                "SSRF blocked: target IP address is loopback, private, link-local, or reserved"
                    .into(),
            );
        }
        build_outbound_client(None)
            .map_err(|_| "SSRF blocked: failed to build outbound HTTP client".to_string())?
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
        build_outbound_client(Some((host, &resolved)))
            .map_err(|_| "SSRF blocked: failed to build pinned HTTP client".to_string())?
    };

    Ok(Some(client))
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::{
        http::{header, StatusCode},
        routing::get,
        Router,
    };
    use std::sync::{
        atomic::{AtomicUsize, Ordering},
        Arc,
    };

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
            "192.0.2.1",
            "198.51.100.1",
            "203.0.113.1",
            "224.0.0.1",
            "255.255.255.255",
            "::1",
            "::",
            "fe80::1",
            "fec0::1",
            "fc00::1",
            "fd12:3456::1",
            "ff02::1",
            "2001:db8::1",
            "100::1",
            "::ffff:127.0.0.1",
            "::ffff:169.254.169.254",
            "::ffff:10.0.0.5",
            "::ffff:192.168.1.10",
            "64:ff9b::127.0.0.1",
            "64:ff9b::169.254.169.254",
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
    fn enforces_https_and_mock_rules_across_all_modes() {
        assert!(validate_url_static("mock://test", &RunMode::Local, &[]).unwrap());
        assert!(validate_url_static("mock://test", &RunMode::Demo, &[]).unwrap());
        assert!(validate_url_static("mock://test", &RunMode::Production, &[]).is_err());

        // Plaintext http:// is rejected in all modes (Local, Demo, Production)
        for mode in [&RunMode::Local, &RunMode::Demo, &RunMode::Production] {
            assert!(validate_url_static("http://example.com/hook", mode, &[]).is_err());
            assert!(
                validate_url_static("http://hooks.slack.com/services/T0/B0/X", mode, &[]).is_err()
            );
            assert!(validate_url_static("ftp://example.com/file", mode, &[]).is_err());
            assert!(!validate_url_static("https://example.com/hook", mode, &[]).unwrap());
        }

        // Embedded credentials are rejected
        assert!(
            validate_url_static("https://user:pass@example.com/hook", &RunMode::Local, &[])
                .is_err()
        );
        assert!(
            validate_url_static("https://user@example.com/hook", &RunMode::Local, &[]).is_err()
        );

        // Literal loopback/private/IPv6/IPv4-mapped IPv6 are rejected even over https://
        for target in [
            "https://127.0.0.1:8443/probe",
            "https://169.254.169.254/latest",
            "https://10.0.0.1/internal",
            "https://[::1]/internal",
            "https://[::ffff:127.0.0.1]/internal",
            "https://localhost/internal",
            "https://metadata.google.internal/computeMetadata/v1/",
        ] {
            assert!(
                validate_url_static(target, &RunMode::Local, &[]).is_err(),
                "expected {target} to be rejected"
            );
        }

        // Host allowlist enforcement (Slack webhook)
        let slack_allow = vec!["hooks.slack.com".to_string()];
        assert!(!validate_url_static(
            "https://hooks.slack.com/services/T0/B0/X",
            &RunMode::Local,
            &slack_allow
        )
        .unwrap());
        assert!(validate_url_static(
            "https://evil.example.com/services/T0/B0/X",
            &RunMode::Local,
            &slack_allow
        )
        .is_err());
        assert!(validate_url_static(
            "https://hooks.slack.com.evil.com/services/T0/B0/X",
            &RunMode::Local,
            &slack_allow
        )
        .is_err());
    }

    #[tokio::test]
    async fn outbound_client_does_not_follow_302_redirects() {
        let target_hits = Arc::new(AtomicUsize::new(0));
        let target_hits_clone = target_hits.clone();

        let app = Router::new()
            .route(
                "/redirect-start",
                get(|| async { (StatusCode::FOUND, [(header::LOCATION, "/redirect-target")]) }),
            )
            .route(
                "/redirect-target",
                get(move || {
                    let counter = target_hits_clone.clone();
                    async move {
                        counter.fetch_add(1, Ordering::SeqCst);
                        (StatusCode::OK, "reached")
                    }
                }),
            );

        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        tokio::spawn(async move {
            axum::serve(listener, app).await.unwrap();
        });

        let client = build_outbound_client(None).unwrap();
        let resp = client
            .get(format!("http://{addr}/redirect-start"))
            .send()
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::FOUND);
        assert_eq!(
            target_hits.load(Ordering::SeqCst),
            0,
            "outbound client must never follow 3xx redirects"
        );
    }
}
