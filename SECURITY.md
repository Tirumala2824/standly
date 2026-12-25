# Security Policy

## Security Architecture

Standly enforces defense-in-depth across all three services:

- **Password Storage**: Passcodes are hashed with **Argon2id** (`argon2` crate) using per-user cryptographic salts. Legacy Python `scrypt` hashes are verified in constant time and transparently upgraded to Argon2id on login.
- **Session Management**: Sessions are backed by server-side revocable tokens stored as SHA-256 digests in `auth_sessions`. Cookies use `HttpOnly`, `SameSite=Lax`, and `Secure` in production. Deactivating an account or resetting/changing a passcode immediately revokes active sessions.
- **CSRF Protection**: All cookie-authenticated state-changing requests (`POST`, `PATCH`, `PUT`, `DELETE`) require a matching `X-CSRF-Token` header verified in constant time against the `standly_csrf` cookie (double-submit pattern).
- **Rate Limiting**: Sliding-window per-IP rate limiting protects `/api/auth/login` and `/api/webhooks/*`, returning `429 Too Many Requests` with `Retry-After`.
- **Connector Secrets**: Integration credentials are encrypted at rest with **ChaCha20-Poly1305** (or referenced via `env:VAR_NAME`), never returned in plaintext by any API endpoint, and masked in all responses.
- **Service-to-Service Auth**: The Python `ai-service` requires `X-Standly-Internal-Token` (constant-time verified) on every non-health route.
- **PII & Transcript Privacy**: Phone numbers, email addresses, and sensitive tokens are redacted before persistence. Structured HTTP logs never emit request bodies, raw transcripts, or secrets.
- **Production Fail-Fast**: When `STANDLY_MODE=production`, the Rust API refuses to start if required secrets are missing/weak and never seeds demo accounts.
- **Frontend Framework Baseline**: The frontend runs on **Next.js 16** (App Router) with React 19 and the unused Next.js Image Optimization endpoint disabled (`images: { unoptimized: true }`).
- **Automated Dependency Auditing**: CI runs `npm audit --audit-level=high` against `frontend/package-lock.json` and `pip-audit -r requirements.txt` against `backend/requirements.txt` on every push and pull request. Dependabot runs weekly security and version update checks for `/frontend` (`npm`) and `/backend` (`pip`).

## Reporting a Vulnerability

Please do not open a public GitHub issue for security vulnerabilities. Report vulnerabilities privately to the repository maintainer with steps to reproduce and affected service(s).
