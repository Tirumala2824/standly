# Standly implementation audit

Audited on 2026-12-25 against `main@f575f21`, the code as it stood before branch `feat/product-demo-v3`.
Each claim was checked by reading the code, running the test suite, or reproducing the behaviour
with a script. Line references point at `f575f21`. The last section records the state after the branch.

`docs/MVP_PLAN.md` (v3 draft) is a **proposal**. Several of its "fix first" findings had already been
partly addressed in code by the time of this audit, and one new bug turned up that the plan does not mention.

## Baseline facts

| Check | Result at `f575f21` |
|---|---|
| Backend tests | `pytest -q`: **60 passed** |
| Frontend build | `next build` succeeds (Next.js 14.2.15) |
| CI | None. There was no `.github/` directory |
| Seed data | 30-person "TechNova" org, 3 days (16–18 Dec). The PRD §11 trio (Rahul Mehta, Priya Nair, Arjun Rao) existed only in the unused `seeds/seed.original.json` |
| Tracked artifacts | 21 `__pycache__/*.pyc` files, a Chrome `debug.log` and `tsconfig.tsbuildinfo` were committed |

## Classification

### 1. Fully implemented and tested

| Capability | Evidence |
|---|---|
| Consent and calling-window guard before any call | `services/bolna_client.py:89-96`; `tests/test_bolna_client.py` |
| Dry-run calling without a Bolna key | `bolna_client.py:100-102` |
| Shared-secret header auth, optional IP allowlist, trusted-proxy hops | `services/webhooks.py:64-85`; `tests/test_webhooks.py:71-94` |
| Pull-verify of completed executions via Get Execution | `webhooks.py:205-213`; `test_pull_verify_*` |
| Webhook dedupe on event id, else execution id + status | `webhooks.py:186-197` |
| Bolna `extracted_data` → validated update, rule-2 check on model output | `services/extraction.py:149-223` |
| "need to <verb>" is not a blocker | `extraction.py:21-25`; `test_need_to_do_something_is_a_plan_not_a_blocker` |
| Completion matched only to the commitment it names (simple sentences) | `services/commitments.py:56-82` |
| Reported vs verified completion stored separately | `db.py:57-59`, `commitments.py:126-132` |
| Circular dependency needs a mutual reference; one-way is `uncertain` | `services/dependencies.py:60-94` |
| Recurring blockers clustered by topic overlap | `services/blockers.py` |
| Call counts scoped to an IST day and RBAC scope | `services/reports.py:116-144`; `test_call_counts_are_scoped_to_the_report_date_and_people` |
| Data-driven RBAC with role inheritance and scopes | `services/rbac.py`; `test_api_smoke` |
| No performance fields in schemas or reports | `schemas.py` docstring; `test_daily_report_has_no_performance_fields` |

### 2. Implemented but incomplete

| Capability | Gap |
|---|---|
| Insight review | Reviews were stored (`insight_reviews`), but the insights themselves were recomputed on every request, with an id hashed from their evidence (`reports.py:42-44`). A new day of evidence created a new id, and there was no lifecycle, no "resolved" decision, no edits, and no history view |
| Daily report | Call counts were date-scoped. There was no count for eligible engineers (consent), failed calls, skipped engineers, not-called-yet or active blockers, and no team filter |
| Commitment memory | `list_commitments` always showed the *current* status, so a past day showed later changes |
| Ask Standly (`routes/voice.py`) | Keyword routing with citations, but no "what changed", "how long" or "what first" intents. When nothing matched it showed top items rather than saying it had no answer |
| Verification | Manual verify existed, but recorded no method, verifier or time, and could verify a commitment that had not been reported done |
| Call operations UI | Status and execution id only. No live/simulated distinction, duration, processing state or errors |
| Transcript privacy | Transcripts were stored raw and forever. Views were not logged and nothing was redacted |
| Security defaults | Session key fell back to a hard-coded string (`rbac.py:101`). `/api/auth/accounts` listed every email publicly (`routes/auth.py:15-41`). `/api/rbac/roles` was unauthenticated |

### 3. Implemented but broken

| Bug | Reproduction | Impact |
|---|---|---|
| **Compound statements close unrelated commitments** | Open: login page, payment API, docs. Said: *"I finished the login page, but the payment API is still blocked on the gateway keys."* Result: **login page and payment API both `reported_done`** (`commitments.py:75-77`: one status applied to every commitment whose words appear anywhere in the sentence) | A false "done", the harmful error under rule 4 |
| **Bolna's final `completed` webhook dropped as a duplicate** | `STATUS_MAP` mapped `call-disconnected` → `completed` (`webhooks.py:35`), and the dedupe key used the *mapped* status (`webhooks.py:189`). Bolna sends `call-disconnected` before `completed` (docs: "All call statuses") | The first event processed a transcript before post-call extraction was final, then the real `completed` event (with `extracted_data`) was discarded |
| **First-name collisions create false dependency edges** | Seeded blocker "Sneha Rao - SMTP credentials unavailable" produced edges to **both** Sneha Iyer and Sneha Rao, and likewise for the two Karthiks (`dependencies.py:41-42` matched first names only) | 15 one-way insights at 18 Dec, several pointing at the wrong person. The same flaw could produce a false circular dependency |
| **Negated blockers stored as blockers** | "Nothing is pending from my side", "I'm not blocked on anything", "I can't wait to ship this" were all stored as blockers (`extraction.py:22-25`) | False recurring blockers and noisy reports |
| **Recurring blocker hidden until the person is re-called** | `unresolved = last_seen == newest update date across everyone` (`blockers.py:57`). On a morning when Arjun had not been called yet, his blocker vanished | The insight disappears exactly when the lead needs it |
| **README demo scenario missing from the seed** | README said to pick 16 Dec to see Rahul Mehta ↔ Priya Nair. The current seed had neither person, and computing 16–18 Dec produced **zero** circular dependencies | The headline demo could not run |
| **Seed rang a real-looking number** | All 30 seeded employees had the same mobile number `+91 98493 7xxxx` with consent on. With a Bolna key configured, "Call" on any seeded person would dial it | Privacy and safety risk. The number is in the public git history (see Risks) |
| Webhook day from UTC | `/api/calls/sync` took the update date from Bolna's UTC `created_at` (`bolna_client.py:187-188`) | Calls between 00:00 and 05:30 IST were filed under the previous day |

### 4. Proposed in documentation only (`docs/MVP_PLAN.md`)

Zoho Catalyst deployment (AppSail, Data Store, Stratus, Signals, Circuits, Cache), scheduled calling
per team timezone, Bolna batch calls and mid-call custom functions, inbound call-in, Cliq or SMS
fallback, a Zoho Sprints or GitHub verification connector, QuickML LLM extraction, per-org few-shot
learning, org glossary from NER, multi-tenant orgs, Catalyst Authentication, DPDP consent ledger,
cost and latency metrics.

### 5. Missing and recommended

All of these are now addressed on the branch (see below), except the last three, which remain open:
stable insight identity and lifecycle, an approval queue, a promise model, per-clause matching, entity
resolution, a demo mode that cannot place real calls, CI, end-to-end tests, accessibility checks,
transcript retention, an audit log, engineer self-service, **a real LLM extraction path**
(an `llm` callable is supported but nothing is wired), **scheduling**, and **a captured real Bolna payload fixture**.

## What changed on `feat/product-demo-v3`

| Area | Now | Evidence |
|---|---|---|
| Commitment matching | Matched clause by clause. Ties and unmatched follow-ups change nothing and leave a review note. Status for past days is replayed from the event log | `services/commitments.py`; `tests/test_regressions.py` §2 |
| Blockers | Negation-aware; real blockers still detected | §1 parametrised tests |
| People | Resolved by full name, then glossary alias, then unique first name. Shared first names are flagged `ambiguous_dependency` and get no edge | `services/people.py`; §3 |
| Webhooks | All 15 documented statuses mapped. Dedupe on the raw provider status, and only `completed` is processed. Voicemail and empty transcripts become `no_response`. Duration and errors stored, processing failures recorded without consuming the event | `services/webhooks.py`; `tests/test_security_privacy.py` |
| Insights | Persisted with subject-based stable ids, first and last seen dates, review history, and a lifecycle covering accepted, deferred, dismissed, resolved, clarification requested and lead edits. Dismissed insights reopen on new evidence | `services/insights.py`; `tests/test_lifecycle_and_broker.py` |
| Approvals | `actions` table: coordinate_sync, follow_up_question, relay_eta. Nothing executes. An approved question or relay is added to the target's next call context once | `services/actions.py` |
| Broker / promises | Open asks in call context (subject only, never the quote). "I can share X with Y by 3 PM" becomes a promise with owner, beneficiary, due time and evidence | `services/broker.py` |
| Reports | Eligible, completed, pending, failed, not called, skipped, active blockers, new insights, awaiting verification. Scoped by day, RBAC and team | `services/reports.py`; §7 |
| Verification | Lead only, and only after "reported done". Method, verifier and time stored. Corrections stored as labels | `commitments.verify/correct_status` |
| Privacy | PII redaction before storage, retention purge (default 30 days), audit log of transcript views, a self-service transcript-view log | `services/privacy.py` |
| Security | No hard-coded session key; production refuses to start without secrets; demo accounts never seeded in production; account listing only in demo mode; role policy needs a session | `services/rbac.py`, `routes/auth.py` |
| Demo | `STANDLY_MODE=demo` pins the clock, never contacts Bolna, labels every call `simulated`, and simulates calls through the real HMAC-signed webhook path | `services/demo.py`, `demo/run-demo.sh` |
| Seed | Non-dialable placeholders; PRD trio restored on 16–17 Dec; one engineer without consent | `seeds/seed.json` |
| Tests | Backend 60 → 127. Playwright walkthrough (12 scenes) and axe WCAG 2.1 AA scan (7 screens) | `docs/DEMO_VALIDATION.md` |

## Risks that remain

1. **A phone number in public git history.** Earlier commits of `seeds/seed.json` contain a real-looking
   mobile number for 30 seeded people. It is removed from the current tree, but history was not rewritten,
   per instructions. Remediation plan: confirm whose number it is; if it is personal, rotate or monitor it,
   then decide whether to rewrite history (`git filter-repo`, with force-push and collaborator re-clones) or
   accept the exposure. This is the owner's decision.
2. **Prototype authentication.** Signed cookies and scrypt passcodes, with no SSO, MFA, lockout or CSRF tokens
   (SameSite=Lax only). Do not expose it publicly (see `SECURITY.md`).
3. **Rules-first extraction.** No LLM is wired in. Rules handle the seeded and scripted English; Hinglish and
   speech-to-text noise will be weaker until Bolna extraction or an LLM path is configured.
4. **No real Bolna payload fixture.** The test fixture is reconstructed from Bolna's documented schema.
   Capture and sanitise a real one after the first live call.
5. **SQLite and in-request processing.** Webhook processing runs inside the request. At team scale, move it
   to a queue (see `docs/ARCHITECTURE.md`).
6. **The synthetic org is noisy.** 14 recurring blockers and 13 one-way waits on one day make the review queue
   long. Real-world precision is unmeasured until leads label real data (`/api/quality`).
