use axum::{
    body::Body,
    extract::{ConnectInfo, State},
    http::{header, HeaderValue, Method, Request, StatusCode},
    middleware::Next,
    response::{IntoResponse, Response},
    Json,
};
use std::collections::HashMap;
use std::net::{IpAddr, SocketAddr};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use subtle::ConstantTimeEq;
use uuid::Uuid;

use crate::auth::sessions::{self, CSRF_COOKIE, SESSION_COOKIE};
use crate::config::{canonicalize_ip, IpCidr};
use crate::error::ErrorEnvelope;
use crate::state::AppState;

pub const CSRF_HEADER: &str = "x-csrf-token";
pub const REQUEST_ID_HEADER: &str = "x-request-id";
pub const DEFAULT_RATE_LIMITER_MAX_ENTRIES: usize = 10_000;
pub const DEFAULT_RATE_LIMITER_CLEANUP_INTERVAL: Duration = Duration::from_secs(60);

#[derive(Debug, Clone)]
pub struct RequestId(pub String);

#[derive(Debug)]
struct RateLimitBucket {
    count: u32,
    window_start: Instant,
    window: Duration,
    seq: u64,
}

#[derive(Debug)]
struct RateLimiterState {
    buckets: HashMap<String, RateLimitBucket>,
    last_cleanup: Instant,
    next_seq: u64,
}

#[derive(Debug, Clone)]
pub struct RateLimiter {
    state: Arc<Mutex<RateLimiterState>>,
    max_entries: usize,
    cleanup_interval: Duration,
}

impl Default for RateLimiter {
    fn default() -> Self {
        Self::new()
    }
}

impl RateLimiter {
    pub fn new() -> Self {
        Self::with_capacity(
            DEFAULT_RATE_LIMITER_MAX_ENTRIES,
            DEFAULT_RATE_LIMITER_CLEANUP_INTERVAL,
        )
    }

    pub fn with_capacity(max_entries: usize, cleanup_interval: Duration) -> Self {
        Self {
            state: Arc::new(Mutex::new(RateLimiterState {
                buckets: HashMap::new(),
                last_cleanup: Instant::now(),
                next_seq: 0,
            })),
            max_entries: max_entries.max(1),
            cleanup_interval,
        }
    }

    pub fn len(&self) -> usize {
        let inner = self.state.lock().unwrap_or_else(|e| e.into_inner());
        inner.buckets.len()
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    pub fn check(&self, key: &str, max_per_window: u32, window: Duration) -> Result<(), u64> {
        if max_per_window == 0 {
            return Err(window.as_secs().max(1));
        }

        let mut inner = self.state.lock().unwrap_or_else(|e| e.into_inner());
        let now = Instant::now();

        if now.duration_since(inner.last_cleanup) >= self.cleanup_interval {
            inner
                .buckets
                .retain(|_, b| now.duration_since(b.window_start) < b.window);
            inner.last_cleanup = now;
        }

        if let Some(entry) = inner.buckets.get_mut(key) {
            if now.duration_since(entry.window_start) >= window {
                entry.count = 1;
                entry.window_start = now;
                entry.window = window;
                let seq = inner.next_seq;
                inner.next_seq = inner.next_seq.wrapping_add(1);
                if let Some(e) = inner.buckets.get_mut(key) {
                    e.seq = seq;
                }
                return Ok(());
            }
            if entry.count >= max_per_window {
                let remaining = window
                    .saturating_sub(now.duration_since(entry.window_start))
                    .as_secs()
                    .max(1);
                return Err(remaining);
            }
            entry.count += 1;
            return Ok(());
        }

        if inner.buckets.len() >= self.max_entries {
            inner
                .buckets
                .retain(|_, b| now.duration_since(b.window_start) < b.window);
            inner.last_cleanup = now;
        }

        while inner.buckets.len() >= self.max_entries {
            let oldest_key = inner
                .buckets
                .iter()
                .min_by_key(|(_, b)| (b.window_start, b.seq))
                .map(|(k, _)| k.clone());
            match oldest_key {
                Some(k) => {
                    inner.buckets.remove(&k);
                }
                None => break,
            }
        }

        let seq = inner.next_seq;
        inner.next_seq = inner.next_seq.wrapping_add(1);
        inner.buckets.insert(
            key.to_string(),
            RateLimitBucket {
                count: 1,
                window_start: now,
                window,
                seq,
            },
        );
        Ok(())
    }
}

/// Resolves the canonical client IP anchored to the verified TCP peer address.
///
/// - Returns `None` when no TCP peer address (`ConnectInfo<SocketAddr>`) is available.
/// - Ignores `x-real-ip` and `x-forwarded-for` whenever `proxy_hops == 0` or the peer IP
///   does not match any CIDR in `trusted_proxies`.
/// - When `proxy_hops > 0` and the peer IP matches `trusted_proxies`, extracts the
///   client IP `proxy_hops` entries from the right of `x-forwarded-for`, falling back to
///   the verified TCP peer IP if the header is absent, shorter than `proxy_hops`, or malformed.
pub fn extract_client_ip(
    headers: &axum::http::HeaderMap,
    peer_addr: Option<SocketAddr>,
    proxy_hops: usize,
    trusted_proxies: &[IpCidr],
) -> Option<IpAddr> {
    let peer_ip = canonicalize_ip(peer_addr?.ip());

    if proxy_hops == 0 || !trusted_proxies.iter().any(|cidr| cidr.contains(peer_ip)) {
        return Some(peer_ip);
    }

    let parts: Vec<&str> = headers
        .get_all("x-forwarded-for")
        .iter()
        .filter_map(|v| v.to_str().ok())
        .flat_map(|raw| raw.split(','))
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .collect();

    if parts.len() >= proxy_hops {
        let candidate = parts[parts.len() - proxy_hops];
        if let Ok(parsed) = candidate.parse::<IpAddr>() {
            return Some(canonicalize_ip(parsed));
        }
    }

    Some(peer_ip)
}

/// Adds `X-Request-Id`, structured request latency/status logs (never logging bodies/secrets),
/// and security response headers.
pub async fn observability_and_security_headers(mut req: Request<Body>, next: Next) -> Response {
    let request_id = req
        .headers()
        .get(REQUEST_ID_HEADER)
        .and_then(|v| v.to_str().ok())
        .filter(|s| !s.is_empty() && s.len() <= 128)
        .map(|s| s.to_string())
        .unwrap_or_else(|| Uuid::new_v4().to_string());

    req.extensions_mut().insert(RequestId(request_id.clone()));

    let method = req.method().clone();
    let path = req.uri().path().to_string();
    let started = Instant::now();

    let mut resp = next.run(req).await;
    let status = resp.status().as_u16();
    let duration_ms = started.elapsed().as_secs_f64() * 1000.0;

    tracing::info!(
        request_id = %request_id,
        method = %method,
        path = %path,
        status = status,
        duration_ms = format_args!("{duration_ms:.2}"),
        "http_request"
    );

    let headers = resp.headers_mut();
    if let Ok(v) = HeaderValue::from_str(&request_id) {
        headers.insert(REQUEST_ID_HEADER, v);
    }
    headers.insert(
        header::X_CONTENT_TYPE_OPTIONS,
        HeaderValue::from_static("nosniff"),
    );
    headers.insert(header::X_FRAME_OPTIONS, HeaderValue::from_static("DENY"));
    headers.insert(
        header::REFERRER_POLICY,
        HeaderValue::from_static("strict-origin-when-cross-origin"),
    );
    headers.insert(
        header::CONTENT_SECURITY_POLICY,
        HeaderValue::from_static("default-src 'none'; frame-ancestors 'none'"),
    );
    resp
}

/// Rate limiting on `/api/auth/login` and `/api/webhooks/*`.
pub async fn rate_limit_middleware(
    State(state): State<AppState>,
    req: Request<Body>,
    next: Next,
) -> Response {
    let path = req.uri().path();
    let limit = if path == "/api/auth/login" && req.method() == Method::POST {
        Some(("login", state.config.login_rate_limit_per_min))
    } else if path.starts_with("/api/webhooks/") {
        Some(("webhook", state.config.webhook_rate_limit_per_min))
    } else {
        None
    };

    if let Some((bucket, max_req)) = limit {
        let peer_addr = req
            .extensions()
            .get::<ConnectInfo<SocketAddr>>()
            .map(|ci| ci.0);
        let client_ip = extract_client_ip(
            req.headers(),
            peer_addr,
            state.config.proxy_hops,
            &state.config.trusted_proxies,
        );
        let key = match client_ip {
            Some(ip) => format!("{bucket}:{ip}"),
            None => format!("{bucket}:unknown"),
        };
        if let Err(retry_after) = state
            .rate_limiter
            .check(&key, max_req, Duration::from_secs(60))
        {
            let mut resp = (
                StatusCode::TOO_MANY_REQUESTS,
                Json(ErrorEnvelope {
                    detail: "Too many requests; please retry shortly".into(),
                    code: "rate_limited".into(),
                }),
            )
                .into_response();
            if let Ok(v) = HeaderValue::from_str(&retry_after.to_string()) {
                resp.headers_mut().insert(header::RETRY_AFTER, v);
            }
            return resp;
        }
    }

    next.run(req).await
}

/// Double-submit CSRF protection on mutating cookie-authenticated requests.
pub async fn csrf_middleware(req: Request<Body>, next: Next) -> Response {
    let method = req.method();
    let is_mutating = matches!(
        *method,
        Method::POST | Method::PUT | Method::PATCH | Method::DELETE
    );
    if !is_mutating {
        return next.run(req).await;
    }

    let path = req.uri().path();
    if path == "/api/auth/login" || path.starts_with("/api/webhooks/") {
        return next.run(req).await;
    }

    // Only enforce CSRF when authenticated via ambient session cookie (not Bearer token).
    let has_session_cookie = sessions::extract_cookie(req.headers(), SESSION_COOKIE).is_some();
    if !has_session_cookie {
        return next.run(req).await;
    }

    let csrf_cookie = sessions::extract_cookie(req.headers(), CSRF_COOKIE);
    let csrf_header = req
        .headers()
        .get(CSRF_HEADER)
        .and_then(|v| v.to_str().ok())
        .map(|s| s.trim().to_string());

    let valid = match (csrf_cookie, csrf_header) {
        (Some(c), Some(h)) if !c.is_empty() && c.len() == h.len() => {
            c.as_bytes().ct_eq(h.as_bytes()).into()
        }
        _ => false,
    };

    if !valid {
        return (
            StatusCode::FORBIDDEN,
            Json(ErrorEnvelope {
                detail: "CSRF verification failed: missing or invalid X-CSRF-Token header".into(),
                code: "csrf_failed".into(),
            }),
        )
            .into_response();
    }

    next.run(req).await
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::http::HeaderMap;

    #[test]
    fn test_extract_client_ip_ignores_headers_when_proxy_hops_zero() {
        let mut headers = HeaderMap::new();
        headers.insert("x-real-ip", "198.51.100.99".parse().unwrap());
        headers.insert("x-forwarded-for", "203.0.113.10".parse().unwrap());
        let peer: SocketAddr = "192.0.2.10:54321".parse().unwrap();
        let trusted = vec![IpCidr::parse("192.0.2.0/24").unwrap()];

        let ip = extract_client_ip(&headers, Some(peer), 0, &trusted);
        assert_eq!(ip, Some("192.0.2.10".parse().unwrap()));
    }

    #[test]
    fn test_extract_client_ip_ignores_headers_from_untrusted_peer() {
        let mut headers = HeaderMap::new();
        headers.insert("x-real-ip", "198.51.100.99".parse().unwrap());
        headers.insert("x-forwarded-for", "203.0.113.10".parse().unwrap());
        let peer: SocketAddr = "198.51.100.2:12345".parse().unwrap();
        let trusted = vec![IpCidr::parse("10.0.0.0/8").unwrap()];

        let ip = extract_client_ip(&headers, Some(peer), 1, &trusted);
        assert_eq!(ip, Some("198.51.100.2".parse().unwrap()));
    }

    #[test]
    fn test_extract_client_ip_uses_xff_for_trusted_proxy_and_falls_back_to_peer() {
        let trusted = vec![IpCidr::parse("10.0.0.0/8").unwrap()];
        let peer: SocketAddr = "10.0.0.5:443".parse().unwrap();

        let mut valid = HeaderMap::new();
        valid.insert(
            "x-forwarded-for",
            "198.51.100.1, 203.0.113.42".parse().unwrap(),
        );
        assert_eq!(
            extract_client_ip(&valid, Some(peer), 1, &trusted),
            Some("203.0.113.42".parse().unwrap())
        );
        assert_eq!(
            extract_client_ip(&valid, Some(peer), 2, &trusted),
            Some("198.51.100.1".parse().unwrap())
        );
        // Shorter than proxy_hops -> fall back to peer IP
        assert_eq!(
            extract_client_ip(&valid, Some(peer), 3, &trusted),
            Some("10.0.0.5".parse().unwrap())
        );

        // Malformed XFF -> fall back to peer IP
        let mut malformed = HeaderMap::new();
        malformed.insert("x-forwarded-for", "not-an-ip".parse().unwrap());
        malformed.insert("x-real-ip", "203.0.113.99".parse().unwrap());
        assert_eq!(
            extract_client_ip(&malformed, Some(peer), 1, &trusted),
            Some("10.0.0.5".parse().unwrap())
        );

        // Absent peer -> None (no 127.0.0.1 fallback)
        assert_eq!(extract_client_ip(&valid, None, 1, &trusted), None);
    }

    #[test]
    fn test_rate_limiter_evicts_expired_entries() {
        let limiter = RateLimiter::with_capacity(100, Duration::from_millis(10));
        let window = Duration::from_millis(20);

        for i in 0..10 {
            assert!(limiter.check(&format!("k:{i}"), 5, window).is_ok());
        }
        assert_eq!(limiter.len(), 10);

        std::thread::sleep(Duration::from_millis(35));

        assert!(limiter.check("fresh", 5, Duration::from_secs(60)).is_ok());
        assert_eq!(
            limiter.len(),
            1,
            "expired entries should be evicted on cleanup interval"
        );
    }

    #[test]
    fn test_rate_limiter_enforces_hard_capacity_under_rotating_keys() {
        let max_entries = 25;
        let limiter = RateLimiter::with_capacity(max_entries, Duration::from_secs(60));
        let window = Duration::from_secs(60);

        for i in 0..500 {
            assert!(limiter.check(&format!("rotating:{i}"), 10, window).is_ok());
            assert!(
                limiter.len() <= max_entries,
                "RateLimiter exceeded max_entries: {} > {}",
                limiter.len(),
                max_entries
            );
        }
        assert_eq!(limiter.len(), max_entries);
    }
}
