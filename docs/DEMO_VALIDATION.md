# Demo validation

Results from 2026-12-25 on Windows 11, Python 3.12.14, Node 24.21, Chrome (stable), against branch
`feat/product-demo-v3`. Re-run with the commands shown.

## Gates

| Gate | Command | Result |
|---|---|---|
| Backend tests | `cd backend && pytest -q` | **127 passed** |
| Frontend types | `cd frontend && npm run typecheck` | clean |
| Frontend build | `cd frontend && npm run build` | success, 15 routes |
| Demo walkthrough (browser) | `bash demo/run-demo.sh test` | **12 / 12 scenes passed** |
| Accessibility (axe, WCAG 2.1 A/AA) | same run, `e2e/accessibility.spec.ts` | **7 / 7 screens: no serious or critical violations** |
| RBAC end-to-end | `STANDLY_TEST_URL=http://localhost:3010 node frontend/scripts/verify-rbac.mjs` | all checks passed |
| Secret scan | see `.github/workflows/ci.yml` | no committed credentials |

## PRD §12 success criteria

| Criterion | Status | Proof |
|---|---|---|
| Standly can call an employee using Bolna | Implemented; **not exercised in this validation** (demo mode never dials) | `test_live_call_posts_to_bolna_with_auth` (mocked HTTP) |
| Natural Scrum conversation | Depends on the Bolna agent configuration; scripted transcripts only | `seeds/demo_scenarios.json` |
| Retrieve call outcomes | Webhook and pull-sync paths | `test_disconnected_then_completed_*`, `test_documented_bolna_payload_*` |
| Structured extraction | Yes | `test_extraction.py`, regressions §1 |
| Previous commitments remembered | Yes, in context and on the timeline | `test_open_ask_reaches_*`, walkthrough scene 5 |
| Incomplete commitments identified | Yes (delayed, blocked) | `test_commitment_status_is_shown_as_it_was_*` |
| Related blockers across employees | Yes; circular dependency cites both updates | `test_mutual_full_name_reference_*`, walkthrough scene 6 |
| Actionable team insight | Yes, with a recommended action and approval queue | walkthrough scene 8 |
| Tech Lead views results | Yes | walkthrough scenes 2–10 |

## Acceptance checks for this branch

| Check | Status |
|---|---|
| Commitments matched independently | ✅ regressions §2 |
| Circular dependencies cite both updates | ✅ `test_morning_dashboard_before_the_trio_is_called` |
| Recurring blockers identified across wording | ✅ `test_arjun_third_day_makes_the_blocker_high_severity` |
| Every insight has traceable evidence | ✅ regressions §4 |
| Review decisions persist (and survive new evidence) | ✅ `test_lifecycle_and_broker.py` |
| Reported ≠ verified | ✅ `test_simulated_rahul_call_runs_the_full_pipeline` |
| Consent, skip-today and window enforced | ✅ regressions §6, walkthrough "consent is enforced" |
| Simulated vs live clearly distinguished | ✅ regressions §10, DEMO banner, source badges |
| Demo data reproducible | ✅ `test_seed_is_deterministic`, `POST /api/demo/reset` |
| No fabricated statistics | ✅ The quality view shows labelled counts only; no benchmark numbers anywhere |

## Not validated here

- A real Bolna call and a real webhook delivery. The payload fixture is reconstructed from Bolna's documented
  schema. **Next step:** place one consented test call, sanitise the payload, and add it to `backend/tests/fixtures/`.
- Mobile layouts beyond a 390 px screenshot (`docs/assets/screenshots/13-mobile-dashboard.png`).
- Load, concurrency, and long-running retention behaviour.
- The CI workflow, until it runs on GitHub.
