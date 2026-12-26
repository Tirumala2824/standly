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
use crate::error::ErrorEnvelope;
use crate::state::AppState;

pub const CSRF_HEADER: &str = "x-csrf-token";
pub const REQUEST_ID_HEADER: &str = "x-request-id";

#[derive(Debug, Clone)]
pub struct RequestId(pub String);

pub const DEFAULT_RATE_LIMIT_MAX_ENTRIES: usize = 10_000;
const PRUNE_EVERY_N_CHECKS: u64 = 256;

#[derive(Debug)]
struct RateLimiterInner {
    buckets: HashMap<String, (u32, Instant, Duration)>,
    checks: u64,
}

#[derive(Debug, Clone)]
pub struct RateLimiter {
    inner: Arc<Mutex<RateLimiterInner>>,
    max_entries: usize,
}

impl Default for RateLimiter {
    fn default() -> Self {
        Self::new()
    }
}

impl RateLimiter {
    pub fn new() -> Self {
        Self::with_max_entries(DEFAULT_RATE_LIMIT_MAX_ENTRIES)
    }

    pub fn with_max_entries(max_entries: usize) -> Self {
        Self {
            inner: Arc::new(Mutex::new(RateLimiterInner {
                buckets: HashMap::new(),
                checks: 0,
            })),
            max_entries: max_entries.max(1),
        }
    }

    pub fn len(&self) -> usize {
        self.inner
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .buckets
            .len()
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    pub fn check(&self, key: &str, max_per_window: u32, window: Duration) -> Result<(), u64> {
        if max_per_window == 0 {
            return Err(window.as_secs().max(1));
        }

        let mut inner = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        let now = Instant::now();
        inner.checks = inner.checks.wrapping_add(1);

        if inner.checks.is_multiple_of(PRUNE_EVERY_N_CHECKS) {
            inner.buckets.retain(|_, (_, started, entry_window)| {
                now.duration_since(*started) < *entry_window
            });
        }

        if let Some(entry) = inner.buckets.get_mut(key) {
            if now.duration_since(entry.1) >= window {
                *entry = (1, now, window);
                return Ok(());
            }
            if entry.0 >= max_per_window {
                let remaining = window
                    .saturating_sub(now.duration_since(entry.1))
                    .as_secs()
                    .max(1);
                return Err(remaining);
            }
            entry.0 += 1;
            return Ok(());
        }

        if inner.buckets.len() >= self.max_entries {
            inner.buckets.retain(|_, (_, started, entry_window)| {
                now.duration_since(*started) < *entry_window
            });
        }

        if inner.buckets.len() >= self.max_entries {
            if let Some(oldest_key) = inner
                .buckets
                .iter()
                .min_by_key(|(_, (_, started, _))| *started)
                .map(|(k, _)| k.clone())
            {
                inner.buckets.remove(&oldest_key);
            }
        }

        inner.buckets.insert(key.to_string(), (1, now, window));
        Ok(())
    }
}

pub fn extract_client_ip(
    headers: &axum::http::HeaderMap,
    proxy_hops: usize,
    peer_ip: Option<IpAddr>,
) -> String {
    if proxy_hops > 0 {
        if let Some(xff) = headers.get("x-forwarded-for").and_then(|v| v.to_str().ok()) {
            let parts: Vec<&str> = xff
                .split(',')
                .map(|s| s.trim())
                .filter(|s| !s.is_empty())
                .collect();
            if parts.len() >= proxy_hops {
                return parts[parts.len() - proxy_hops].to_string();
            }
        }
    }
    peer_ip
        .map(|ip| ip.to_string())
        .unwrap_or_else(|| "unknown".to_string())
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
        let peer_ip = req
            .extensions()
            .get::<ConnectInfo<SocketAddr>>()
            .map(|ci| ci.0.ip());
        let ip = extract_client_ip(req.headers(), state.config.proxy_hops, peer_ip);
        let key = format!("{bucket}:{ip}");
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
    use std::net::{IpAddr, Ipv4Addr};

    #[test]
    fn extract_client_ip_ignores_headers_when_proxy_hops_is_zero() {
        let mut headers = HeaderMap::new();
        headers.insert("x-real-ip", HeaderValue::from_static("203.0.113.50"));
        headers.insert(
            "x-forwarded-for",
            HeaderValue::from_static("198.51.100.10, 10.0.0.1"),
        );

        let peer = Some(IpAddr::V4(Ipv4Addr::new(192, 0, 2, 15)));
        assert_eq!(extract_client_ip(&headers, 0, peer), "192.0.2.15");
        assert_eq!(extract_client_ip(&headers, 0, None), "unknown");
    }

    #[test]
    fn extract_client_ip_uses_xff_with_proxy_hops_and_falls_back_to_peer_ip() {
        let mut headers = HeaderMap::new();
        headers.insert("x-real-ip", HeaderValue::from_static("203.0.113.50"));
        headers.insert(
            "x-forwarded-for",
            HeaderValue::from_static("198.51.100.10, 198.51.100.20"),
        );
        let peer = Some(IpAddr::V4(Ipv4Addr::new(192, 0, 2, 25)));

        assert_eq!(extract_client_ip(&headers, 1, peer), "198.51.100.20");
        assert_eq!(extract_client_ip(&headers, 2, peer), "198.51.100.10");
        // Fewer hops than configured -> falls back to peer IP, never X-Real-IP
        assert_eq!(extract_client_ip(&headers, 3, peer), "192.0.2.25");

        let mut x_real_only = HeaderMap::new();
        x_real_only.insert("x-real-ip", HeaderValue::from_static("203.0.113.50"));
        assert_eq!(extract_client_ip(&x_real_only, 1, peer), "192.0.2.25");
        assert_eq!(extract_client_ip(&x_real_only, 1, None), "unknown");
    }

    #[test]
    fn rate_limiter_enforces_max_entries_cap_and_evicts_oldest() {
        let limiter = RateLimiter::with_max_entries(4);
        let window = Duration::from_secs(60);

        for i in 0..20 {
            let key = format!("login:198.51.100.{i}");
            assert!(limiter.check(&key, 5, window).is_ok());
            assert!(
                limiter.len() <= 4,
                "rate limiter exceeded cap: {}",
                limiter.len()
            );
        }
        assert_eq!(limiter.len(), 4);
    }

    #[test]
    fn rate_limiter_prunes_expired_buckets_before_evicting_active() {
        let limiter = RateLimiter::with_max_entries(3);
        let short_window = Duration::from_millis(10);
        let long_window = Duration::from_secs(60);

        assert!(limiter.check("expired-1", 5, short_window).is_ok());
        assert!(limiter.check("expired-2", 5, short_window).is_ok());
        assert!(limiter.check("active-1", 1, long_window).is_ok());
        // Exhaust active-1
        assert!(limiter.check("active-1", 1, long_window).is_err());

        std::thread::sleep(Duration::from_millis(25));

        // Inserting a new key should prune expired entries first and keep active-1 intact
        assert!(limiter.check("active-2", 5, long_window).is_ok());
        assert_eq!(limiter.len(), 2);
        // active-1 is still rate-limited (was not evicted)
        assert!(limiter.check("active-1", 1, long_window).is_err());
    }
}
