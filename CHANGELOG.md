# Changelog

## Unreleased — `feat/product-demo-v3`

### Fixed
- One follow-up sentence could mark several commitments reported done ("finished the login page, but the
  payment API is still blocked"). Matching is now per clause; ties and unmatched follow-ups change nothing.
- Bolna's `call-disconnected` was treated as `completed` and shared its dedupe key, so the final `completed`
  webhook (with post-call extraction) was dropped as a duplicate.
- A shared first name created dependency edges to every person with that name.
- "Not blocked", "nothing is pending" and "can't wait to" were stored as blockers.
- A recurring blocker disappeared until the person was called again.
- Commitment status for past dates showed later changes.
- `/api/calls/sync` filed early-morning IST calls under the previous UTC day.
- The README demo scenario (Rahul Mehta / Priya Nair) was missing from the seed.

### Added
- Persisted insights with stable ids, lifecycle, review history and lead edits; an approval queue.
- Live-broker slice: teammates' asks in call context, promises with owner, beneficiary and due time, approved relays.
- Date-, team- and scope-correct daily report; Markdown brief export.
- Lead verification with method and verifier; status and update corrections stored as labels; person aliases.
- Engineer self-service: record, corrections, skip today, consent, export, deletion request, transcript view log.
- Demo mode with a pinned clock and simulated calls through the real signed-webhook pipeline; reset.
- Dashboard: attention view, review queue, dependency map, commitment timeline, call operations,
  conversation explorer, brief, My Standly.
- Playwright walkthrough, axe accessibility scan, GitHub Actions CI.

### Security
- Removed the hard-coded session key fallback; production mode requires secrets.
- Demo accounts are never created in production; the account listing exists only in demo mode.
- Transcripts are PII-redacted, retained for 30 days by default, and every view is audit-logged.
- Seeded phone numbers replaced with non-dialable placeholders.

## 2.0.0 — workshop prototype
Initial FastAPI + Next.js prototype from PRD v2.0.
