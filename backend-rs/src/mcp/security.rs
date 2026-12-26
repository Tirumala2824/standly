use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};
use url::Url;

/// Returns true if the IP address is loopback, private, link-local, CGNAT,
/// multicast, broadcast, unspecified, or otherwise non-publicly-routable.
pub fn is_blocked_ip(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v4) => is_blocked_ipv4(v4),
        IpAddr::V6(v6) => is_blocked_ipv6(v6),
    }
}

fn is_blocked_ipv4(ip: Ipv4Addr) -> bool {
    let octets = ip.octets();
    let is_cgnat = octets[0] == 100 && (octets[1] & 0b1100_0000) == 64; // 100.64.0.0/10
    let is_benchmark = octets[0] == 198 && (octets[1] == 18 || octets[1] == 19); // 198.18.0.0/15
    let is_this_network = octets[0] == 0; // 0.0.0.0/8

    ip.is_loopback()
        || ip.is_private()
        || ip.is_link_local()
        || ip.is_broadcast()
        || ip.is_documentation()
        || ip.is_multicast()
        || ip.is_unspecified()
        || is_cgnat
        || is_benchmark
        || is_this_network
}

fn is_blocked_ipv6(ip: Ipv6Addr) -> bool {
    if let Some(v4) = ip.to_ipv4_mapped() {
        return is_blocked_ipv4(v4);
    }
    let seg0 = ip.segments()[0];
    let is_unique_local = (seg0 & 0xfe00) == 0xfc00; // fc00::/7
    let is_link_local = (seg0 & 0xffc0) == 0xfe80; // fe80::/10

    ip.is_loopback() || ip.is_unspecified() || ip.is_multicast() || is_unique_local || is_link_local
}

fn is_blocked_hostname(host: &str) -> bool {
    let lower = host.trim_end_matches('.').to_ascii_lowercase();
    lower == "localhost"
        || lower.ends_with(".localhost")
        || lower.ends_with(".local")
        || lower.ends_with(".internal")
        || lower == "metadata.google.internal"
}

/// Synchronous URL and static SSRF validation for remote MCP endpoints.
/// In production mode, enforces `https://` and blocks loopback/private/link-local hosts.
pub fn validate_mcp_endpoint_sync(raw_url: &str, is_production: bool) -> Result<Url, String> {
    let trimmed = raw_url.trim();
    if trimmed.is_empty() {
        return Err("endpoint_url is required".into());
    }
    let parsed = Url::parse(trimmed).map_err(|e| format!("invalid endpoint_url: {e}"))?;

    match parsed.scheme() {
        "https" => {}
        "http" if !is_production => {}
        "http" => {
            return Err(
                "MCP endpoint_url must use https:// in production mode (insecure http:// is blocked)"
                    .into(),
            );
        }
        other => {
            return Err(format!(
                "unsupported endpoint_url scheme '{other}' (expected https://)"
            ));
        }
    }

    let host = parsed
        .host_str()
        .filter(|h| !h.is_empty())
        .ok_or_else(|| "endpoint_url must include a hostname".to_string())?;

    if !parsed.username().is_empty() || parsed.password().is_some() {
        return Err("endpoint_url must not embed credentials in URL".into());
    }

    if is_production {
        if is_blocked_hostname(host) {
            return Err(format!(
                "SSRF protection: host '{host}' is blocked in production mode"
            ));
        }
        let unbracketed = host.trim_start_matches('[').trim_end_matches(']');
        if let Ok(ip) = unbracketed.parse::<IpAddr>() {
            if is_blocked_ip(ip) {
                return Err(format!(
                    "SSRF protection: private or loopback IP '{ip}' is blocked in production mode"
                ));
            }
        }
    }

    Ok(parsed)
}

/// Full async validation including DNS resolution checks in production mode
/// to prevent DNS-based SSRF to loopback or private IP ranges.
pub async fn validate_mcp_endpoint_async(
    raw_url: &str,
    is_production: bool,
) -> Result<Url, String> {
    let parsed = validate_mcp_endpoint_sync(raw_url, is_production)?;
    if !is_production {
        return Ok(parsed);
    }

    let host = parsed.host_str().unwrap_or("");
    let port = parsed.port_or_known_default().unwrap_or(443);
    let unbracketed = host.trim_start_matches('[').trim_end_matches(']');

    // IP literals were already validated synchronously above.
    if unbracketed.parse::<IpAddr>().is_ok() {
        return Ok(parsed);
    }

    let addrs = tokio::net::lookup_host((unbracketed, port))
        .await
        .map_err(|e| format!("DNS resolution failed for MCP host '{host}': {e}"))?;

    let mut resolved_any = false;
    for sock_addr in addrs {
        resolved_any = true;
        if is_blocked_ip(sock_addr.ip()) {
            return Err(format!(
                "SSRF protection: host '{host}' resolved to blocked private/loopback IP {}",
                sock_addr.ip()
            ));
        }
    }

    if !resolved_any {
        return Err(format!("DNS resolution returned no addresses for '{host}'"));
    }

    Ok(parsed)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn production_rejects_http_and_private_targets() {
        assert!(validate_mcp_endpoint_sync("http://mcp.example.com/mcp", true).is_err());
        assert!(validate_mcp_endpoint_sync("https://127.0.0.1:8443/mcp", true).is_err());
        assert!(validate_mcp_endpoint_sync("https://localhost/mcp", true).is_err());
        assert!(validate_mcp_endpoint_sync("https://[::1]/mcp", true).is_err());
        assert!(validate_mcp_endpoint_sync("https://[::ffff:127.0.0.1]/mcp", true).is_err());
        assert!(validate_mcp_endpoint_sync("https://10.0.0.1/mcp", true).is_err());
        assert!(validate_mcp_endpoint_sync("https://172.16.5.4/mcp", true).is_err());
        assert!(validate_mcp_endpoint_sync("https://192.168.1.10/mcp", true).is_err());
        assert!(validate_mcp_endpoint_sync("https://169.254.169.254/latest", true).is_err());
        assert!(validate_mcp_endpoint_sync("https://mcp.example.com/mcp", true).is_ok());
    }

    #[test]
    fn local_mode_allows_http_loopback_for_dev_and_tests() {
        assert!(validate_mcp_endpoint_sync("http://127.0.0.1:9000/mcp", false).is_ok());
        assert!(validate_mcp_endpoint_sync("http://localhost:9000/mcp", false).is_ok());
        assert!(validate_mcp_endpoint_sync("https://mcp.example.com/mcp", false).is_ok());
        assert!(validate_mcp_endpoint_sync("ftp://mcp.example.com/mcp", false).is_err());
    }
}
