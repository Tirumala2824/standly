# Security policy

## Reporting a vulnerability

Please do not open a public issue. Use GitHub's **private vulnerability reporting** on this repository
(Security → Report a vulnerability). Include steps to reproduce and the impact. Expect an acknowledgement
within a few days.

## Supported versions

Only the `main` branch is maintained. The frontend baseline is **Next.js 16** (App Router) with React 19 and the Next.js Image Optimization endpoint disabled (`images: { unoptimized: true }`). Standly is a prototype and has not had an external security review.

## Current posture

| Area | What Standly does | Known limits |
|---|---|---|
| Secrets | Environment variables only; `.env` is git-ignored; CI scans for committed credentials | |
| Dependencies | CI runs `npm audit --audit-level=high` against `frontend/package-lock.json` and `pip-audit` against `backend/requirements.txt` on every push and pull request; Dependabot runs weekly security and version checks for `/frontend` (`npm`) and `/backend` (`pip`) | Low/moderate npm advisories do not fail CI unless upgraded to high/critical |
| Sessions | HMAC-signed HttpOnly cookie (SameSite=Lax, Secure over HTTPS), 12 h expiry. No hard-coded key; production refuses to start without `STANDLY_SESSION_SECRET` | No SSO, MFA, lockout, revocation list or CSRF token. **Prototype-grade: do not expose publicly** |
| Passcodes | scrypt with a per-account salt | Demo accounts have published passcodes and are never created in production mode |
| Authorization | Data-driven RBAC with role scope (all, team, self) on every read; lead-only decisions | Scope is matched by name and team text |
| Webhooks | Shared-secret header or HMAC, optional source-IP allowlist, pull-verify via Bolna's Get Execution API, dedupe on execution and raw status | Bolna does not sign webhooks; the static header is the weakest link, which is why pull-verify exists |
| Transcripts | PII-redacted before storage; deleted after `STANDLY_TRANSCRIPT_RETENTION_DAYS`; every view is audit-logged and visible to the engineer | Redaction is pattern-based (emails, phone numbers, long digit runs) |
| Logs | Ids and statuses only, never transcript text | |
| Demo mode | Never contacts Bolna, labels every call as simulated, uses non-dialable seed numbers | |

## Known issue: personal data in git history

Earlier commits of `seeds/seed.json` contain a real-looking mobile number for every seeded person. The
current tree uses placeholders. History has not been rewritten. See `docs/IMPLEMENTATION_AUDIT.md` (Risks)
for the remediation options; this is the owner's decision.
