# Roadmap

Ordered by what unblocks a real pilot. "Done" means it is on `feat/product-demo-v3` with tests.

## Done

- Per-clause commitment matching, negation-aware blockers, full-name entity resolution with aliases
- Bolna status mapping and dedupe fixed; pull-verify; processing status; missed-webhook sync
- Persisted insights with lifecycle and review history; approval queue; promises; live-broker context
- Date- and team-scoped reporting; lead verification; corrections as labelled data
- Privacy: redaction, retention, audit log, self-service export, consent and deletion requests
- Demo mode, deterministic seed, Playwright walkthrough, accessibility scan, CI

## Next (P0: first real calls)

1. Run one consented live call; capture and sanitise a real Bolna payload as a fixture.
2. Configure Bolna post-call extraction (`standup` category) and measure field-level agreement with leads' corrections.
3. Wire an LLM extraction callable (validated, rules fallback), using redacted transcripts only.
4. Scheduled morning calls per team timezone, with Bolna `calling_guardrails` and retries.

## Then (P1: pilot readiness)

- SSO, CSRF protection, rate limits; production deployment behind TLS (`docs/DEPLOYMENT.md`)
- A webhook queue and a repository layer; decide on Zoho Catalyst after the spikes in `docs/MVP_PLAN.md`
- Mid-call broker using Bolna custom functions (a live ask during the call instead of in the next call's context)
- Delivering approved relays by message (Cliq, SMS) with per-person opt-in

## Later

- Artifact verification (GitHub PR merged, Zoho Sprints item done), shown as live only once connected and tested
- Per-team thresholds learned from review labels; glossary suggestions
- Multilingual calls (Hindi, Hinglish, Tamil, Telugu, Kannada) through Bolna
- Weekly coordination report focused on handoffs and blocker types, never ranked people

## Never

Performance scoring, per-person reliability rankings, sentiment tracking of employees, disciplinary
recommendations, fully autonomous escalation.
