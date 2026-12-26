# API reference

The primary public API is served by **`backend-rs`** (Rust / Axum on port `8000`). All endpoints except
`/api/health`, `/api/ready`, `/api/auth/login`, `/api/auth/accounts` (demo mode only), and `/api/webhooks/bolna` require a
session cookie (`POST /api/auth/login`) or `Authorization: Bearer <token>` header. Cookie-authenticated mutating requests
must also include `X-CSRF-Token` matching the `standly_csrf` cookie. Every HTTP response includes an `X-Request-Id` header
(echoing the incoming `X-Request-Id` when valid, or generating a UUID4) correlated with structured `tracing` logs. Data is
filtered to the caller's RBAC scope. **Lead** means the `commitments:verify` permission (Team Lead and above).

> Note: The internal Python **`ai-service`** (port `8001`) exposes `/health`, `/internal/extract-standup`,
> `GET /internal/skills`, `GET /internal/skills/{skill_id}`, and `POST /internal/skills/{skill_id}/execute`
> (authenticated via `X-Standly-Internal-Token`). The legacy Python prototype (`backend/`) also remains in the repo for reference.

## Health and readiness
| Method | Path | Notes |
|---|---|---|
| GET | `/api/health` | Unauthenticated liveness probe; returns `200` with `{status, mode}` |
| GET | `/api/ready` | Unauthenticated readiness probe; checks SQLite (`SELECT 1`) and `ai-service` health, returning `200` when ready or `503` when degraded |

## Auth and directory
| Method | Path | Notes |
|---|---|---|
| POST | `/api/auth/login` | `{email, passcode}` sets HttpOnly `standly_session` cookie (default 12 h) and `standly_csrf` cookie |
| POST | `/api/auth/logout` | Revokes the current session |
| GET | `/api/auth/me` | Current user, role, permissions |
| GET | `/api/auth/directory` | People visible to this role, plus hidden-role reasons |
| GET | `/api/auth/accounts` | **Demo mode only.** Demo accounts with their published passcodes |
| GET | `/api/auth/sessions` | List active sessions for the current user |
| DELETE | `/api/auth/sessions/{session_id}` | Revoke a specific session owned by the current user |
| POST | `/api/auth/sessions/revoke-all` | Revoke all active sessions for the current user |
| POST | `/api/auth/change-passcode` | `{current_passcode, new_passcode}` updates the current user's Argon2id passcode hash |
| GET/POST/DELETE | `/api/rbac/roles`, `/api/rbac/roles/{id}` | Read needs a session; changes need `roles:manage` |
| GET | `/api/rbac/audit` | Role coverage (`audit:read`) |

## Accounts
| Method | Path | Notes |
|---|---|---|
| GET | `/api/accounts` | List user accounts (`accounts:manage` or `roles:manage`) |
| POST | `/api/accounts` | Create an account with Argon2id-hashed passcode (`accounts:manage` or `roles:manage`) |
| PATCH | `/api/accounts/{account_id}` | Update account name, title, team, role, or active status (`accounts:manage` or `roles:manage`) |
| DELETE | `/api/accounts/{account_id}` | Deactivate account and immediately revoke all active sessions (`accounts:manage` or `roles:manage`) |
| POST | `/api/accounts/{account_id}/reset-passcode` | Admin passcode reset with immediate session revocation (`accounts:manage` or `roles:manage`) |

## Connectors
| Method | Path | Notes |
|---|---|---|
| GET | `/api/connectors/catalog` | List available connector types (`bolna`, `slack`, `github`, `linear_jira`, `webhook`) and schemas |
| GET | `/api/connectors` | List configured connectors with masked secrets (`connectors:manage`) |
| POST | `/api/connectors` | Create a connector; secrets are encrypted at rest with ChaCha20-Poly1305 (`connectors:manage`) |
| PATCH | `/api/connectors/{id}` | Update connector configuration, enabled flag, or secrets (`connectors:manage`) |
| DELETE | `/api/connectors/{id}` | Delete a configured connector (`connectors:manage`) |
| POST | `/api/connectors/{id}/test` | Run live or mock health check against a connector (`connectors:manage`) |
| POST | `/api/connectors/{id}/dispatch` | Dispatch an explicit payload through a connector (`connectors:manage`) |

## AI skills
| Method | Path | Notes |
|---|---|---|
| GET | `/api/skills` | List registered skills from `ai-service` (`GET /internal/skills`) |
| GET | `/api/skills/{skill_id}` | Describe a skill's metadata and input/output JSON schemas (`GET /internal/skills/{skill_id}`) |
| POST | `/api/skills/{skill_id}/run` | Execute a skill via `ai-service` (`POST /internal/skills/{skill_id}/execute`), audit-logged (`skills:run`) |

## Team
| Method | Path | Notes |
|---|---|---|
| GET | `/api/employees` | Includes team, timezone, language, skip status, last call |
| POST | `/api/employees` | `team:manage`. Consent defaults to false; the change is audit-logged |
| PATCH | `/api/employees/{id}` | Name, phone, role, consent, window, timezone (IANA), language, `skip_date` |
| POST | `/api/employees/{id}/skip-today` | `calls:initiate` |
| GET | `/api/employees/{id}/calls` | Call history for one engineer |

## Calls and webhooks
| Method | Path | Notes |
|---|---|---|
| POST | `/api/calls/initiate` | `{employee_id}`. 409 without consent, when skipping today, or outside the window. Returns `source`: `live` or `simulated` |
| GET | `/api/calls?date=` | Status, provider status, source, duration, processing status and errors, retry eligibility |
| GET | `/api/calls/{id}` | Conversation explorer: redacted transcript (the view is audit-logged), update, commitment events, promises, corrections, webhook events |
| GET | `/api/calls/context/{employee_id}` | Exactly what the next call would send to Bolna as `user_data`. Sends nothing |
| POST | `/api/calls/sync` | Pull pending live calls from Bolna (recovers missed webhooks) |
| POST | `/api/webhooks/bolna` | Bolna events. Auth: `X-Standly-Webhook-Secret` or `X-Standly-Signature` (HMAC-SHA256), plus the optional IP allowlist. Returns `processed`, `duplicate`, `ignored`, `unknown_call`, `already_processed` or `unverified`; 401 when unauthenticated; 503 when Bolna is unreachable for pull-verify (event not consumed) |

## Updates and commitments
| Method | Path | Notes |
|---|---|---|
| GET | `/api/updates?employee_id=&date=` | Structured updates |
| PATCH | `/api/updates/{id}` | Correct blockers, dependencies, plan, yesterday or status. By the engineer or a lead in scope; stored as labelled corrections |
| GET | `/api/updates/{id}/corrections` | |
| GET | `/api/commitments?as_of=&employee_id=&include_events=` | Status as it was on `as_of`; `verification_label` |
| GET | `/api/commitments/{id}/events` | Timeline with business date and actor |
| POST | `/api/commitments/{id}/verify` | Lead. 409 unless reported done. Stores method, verifier and time |
| POST | `/api/commitments/{id}/status` | Lead correction of a wrong match |

## Intelligence
| Method | Path | Notes |
|---|---|---|
| GET | `/api/reports/daily?date=&team=` | Scoped summary (eligible, completed, pending, failed, not called, skipped, active blockers, new insights, awaiting verification), definitions, insights, team |
| GET | `/api/reports/daily.md?date=&team=` | Shareable Markdown brief. Work content only |
| GET | `/api/insights?as_of=` | Persisted insights with `state`, `review_history`, `first_seen_date`, `is_new`, `needs_review` |
| GET | `/api/insights/{id}?as_of=` | Plus linked actions |
| POST | `/api/insights/{id}/review` | Lead. `{decision, reason?, note?, edited_summary?, as_of}`. Decisions: `accepted`, `deferred`, `dismissed`, `resolved`, `clarification_requested`, `edited` |
| GET | `/api/actions?state=` | Approval queue. `executes` says exactly what approval does |
| POST | `/api/actions/{id}/decision` | Lead. `{decision: approved\|rejected}` |
| GET | `/api/promises?as_of=` | Owner, beneficiary, subject, due, state (`past_due` derived), evidence |
| POST | `/api/promises/{id}/state` | Lead. `open`, `delivered` or `cancelled` |
| GET | `/api/dependencies/graph?as_of=` | Stored edges with evidence, nodes by team, open promises |
| POST | `/api/aliases` | Lead. Glossary alias, `{alias, employee_id, speaker_id?}` |
| GET | `/api/quality` | Lead. Review outcomes per insight kind and correction counts |
| GET | `/api/timeline?date=` | Day's important events |
| POST | `/api/voice/query` | Ask Standly: `{question, date?}` returns `{lead, spoken, items, sources[], intent, grounded}` |
| GET | `/api/voice/status` | Provider mode: `live`, `dry_run` or `simulated` |

## Self-service
| Method | Path | Notes |
|---|---|---|
| GET | `/api/me` | My updates, commitments, promises, who viewed my transcripts |
| POST | `/api/me/consent` | `{consent}`, audit-logged |
| POST | `/api/me/skip-today` | |
| GET | `/api/me/export` | JSON export, audit-logged |
| POST | `/api/me/deletion-request` | 202. Recorded for an administrator; nothing is deleted automatically |

## Demo (STANDLY_MODE=demo)
| Method | Path | Notes |
|---|---|---|
| GET | `/api/demo/status` | Mode, clock, whether Bolna is live, scenarios. Available in every mode |
| GET | `/api/demo/scenarios/{id}` | Scripted transcript |
| POST | `/api/demo/simulate-call` | `{employee_id, scenario_id \| transcript}` creates a simulated call and extracted update (`201 Created`). 404 outside demo mode |
| POST | `/api/demo/reset` | Lead. Reseed. 404 outside demo mode |
