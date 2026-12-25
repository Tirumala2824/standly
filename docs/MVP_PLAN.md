# Standly MVP Blueprint (v3.0 draft)

> From workshop prototype to a product teams pay for, built on **Bolna** (voice) and **Zoho Catalyst** (platform).
> Status: proposal. It revises PRD v2.0 §9 (out of scope) and needs sign-off before code changes. See §9.

---

## 0. Summary

**Where we are.** The prototype is clean: thin routes, pure services, 34 passing tests, evidence on every
insight, consent and calling-window guards, data-driven RBAC. But the parts that make it "intelligent" are
regex and token overlap, and the voice layer is a commodity. A competitor can rebuild today's Standly in a week.

**The bet.** Calling people is not the defensible part. What happens *between* calls is.

> **Standly doesn't just collect standups. It resolves the blockers between people,
> and every resolution makes the next one more accurate.**

Five moats, all built on the same data:

| # | Moat | One line |
|---|------|----------|
| M1 | **Live Standup Broker** | Calls are ordered by who waits on whom. Mid-call, the agent relays teammates' asks and gets ETAs. |
| M2 | **Promise Graph** | Every commitment has an owner, a beneficiary and a history. Over months this becomes the org's coordination map. |
| M3 | **Verification Engine** | "Reported done" is checked against Zoho Sprints / Git artifacts, not taken on faith. |
| M4 | **Review Flywheel** | Every Tech Lead accept/dismiss/edit is a label. Precision improves per org, and a new competitor starts at zero. |
| M5 | **Trust + Locality + Distribution** | Engineer-first privacy, Indian-language voice, India data residency on Zoho, reach into Zoho Sprints/Cliq customers. |

**Fix first** (they block an MVP regardless of strategy):
1. Live Bolna webhooks are rejected: we require an HMAC header that Bolna does not send.
2. No LLM is wired in; extraction is regex only.
3. One follow-up answer overwrites *every* open commitment.

---

## 1. Prototype audit

Each gap below was checked in the code. The two marked ✔ were reproduced with a script.

| Area | Today | Why it is not MVP |
|------|-------|-------------------|
| Webhook auth | HMAC over body via `x-standly-signature` / `x-bolna-signature` ([routes/webhooks.py:15](../backend/app/routes/webhooks.py#L15)) | Bolna's docs describe static custom headers and IP allowlisting, not HMAC signing. Every live webhook gets a 401; the demo depends on `/api/calls/sync` polling. |
| Extraction | Rules only. The `llm` parameter exists, but no caller passes one ([services/webhooks.py:69](../backend/app/services/webhooks.py#L69)) | ✔ `"I need to finish the docs today."` is stored as a **blocker**, because the `BLOCKER` regex matches "need" ([extraction.py:21-24](../backend/app/services/extraction.py#L21-L24)). |
| Commitment matching | Follow-up status is applied to all unresolved commitments ([commitments.py:55-88](../backend/app/services/commitments.py#L55-L88)) | ✔ Three open commitments. The engineer says "finished the login page". **All three** become `reported_done`. |
| People matching | First-name regex ([dependencies.py:41-42](../backend/app/services/dependencies.py#L41-L42)) | Indian teams often share first names (the demo org already has a Rahul Mehta and a Rahul Sharma). Nicknames, Hinglish spellings and STT errors are missed. |
| Report counts | `calls_completed` / `calls_pending` count across all time and all teams ([reports.py:111-114](../backend/app/services/reports.py#L111-L114)) | The daily summary is wrong once there is more than one day or team. |
| Insights | Computed on every request; id = hash of evidence ([reports.py:36-38](../backend/app/services/reports.py#L36-L38)) | They can't be reviewed, snoozed, assigned or learned from, because nothing persists. |
| Auth | Session key falls back to a hard-coded string ([rbac.py:101](../backend/app/services/rbac.py#L101)). `/api/auth/accounts` publicly lists every email and role ([auth.py:15-41](../backend/app/routes/auth.py#L15-L41)) | Fine for a demo, not for real users. |
| Tenancy and time | One org, one SQLite file, IST hard-coded ([config.py:12](../backend/app/config.py#L12)) | No second customer, no distributed team. |
| Scheduling | Manual "Call" button | A standup tool that needs a human to press a button each morning is not a standup tool. |
| Data retention | Full transcript kept forever in `calls.transcript` ([db.py:31](../backend/app/db.py#L31)) | Conflicts with rule 8 and DPDP purpose limitation. |
| Thresholds | Hard-coded 0.5 / 0.6 overlap ([blockers.py:13](../backend/app/services/blockers.py#L13), [commitments.py:18](../backend/app/services/commitments.py#L18)) | One size does not fit every team's vocabulary. |

---

## 2. Moat thesis: what can and cannot be copied

**Copyable in a weekend:** an AI phone call that asks three questions, a transcript summary, a dashboard,
a Slack/Cliq bot. Text tools (Geekbot, Standuply, DailyBot, etc.) already do the async version, and
voice platforms make the call itself trivial. **Do not compete here.**

**Hard to copy:** accumulated per-org data, loops that improve with use, a trust position competitors
will not hold, and distribution they do not have. Every MVP feature below should feed at least one of these.

### M1. Live Standup Broker (flagship)

Today Standly detects that Rahul and Priya are waiting on each other, then shows it to the Tech Lead
*after* both calls. The broker resolves it *during* the calls.

1. **Sequenced calls.** The morning plan sorts calls by the dependency graph, upstream people first.
   Teams with no edges go to Bolna's batch API; ordered chains are placed as individual calls from a queue.
2. **Mid-call context.** Bolna custom functions call Standly during the live call
   (`get_live_context`). Standly returns the asks addressed to this person earlier this morning,
   read from Catalyst Cache.
3. **Ask → promise.** *"Priya is blocked on the auth API docs. When can you share them?"* →
   *"By 3 pm."* → a **promise** with owner = Rahul, beneficiary = Priya, due = 15:00, evidence = this call.
4. **Close the loop.** Priya gets the ETA in her call (if later) or as a Cliq/SMS message (if earlier).
   A circular dependency becomes a *proposed* 15-minute sync that goes to the Tech Lead's approval queue.

*Why hard to copy:* it needs call sequencing, sub-second lookups during a live call, a consent model for
relaying, and a promise data model. Text bots process each answer on its own, after the fact.

*Rules that must hold:*
- **Rule 2:** relay only dependencies a person stated in a blocking context. For uncertain links the
  agent asks a neutral question ("Are you coordinating with anyone on the auth API?"); it never asserts.
- **Privacy:** relay a short paraphrase of the ask, never a verbatim quote, unless the speaker marked it shareable.
- **Rule 5:** meetings, escalations and anything else consequential wait for Tech Lead approval.

### M2. Promise Graph (data moat)

The commitment ledger becomes a graph: **who promised what, to whom, by when, and what happened.**

- New fields: `beneficiary_id`, `work_item_ref`, `verification` (none | artifact | lead), lifecycle events.
- **Per-commitment matching:** the LLM maps each sentence of the follow-up to a specific open commitment.
  Output is schema-validated, with token overlap as the fallback. This fixes the "applies to all" bug.
- After about 3 months the graph is the org's map of coordination: which **handoffs** slip
  (team → team, backend → QA), how long blockers live, which blocker *types* recur (credentials,
  environment access, reviews). A new tool starts empty. **Data gravity is the moat.**
- Customers can always export their data; trust requires it. Export does not hand anyone the matching,
  the labels or the loop.

*Rule 3 guard (non-negotiable):* analytics are about **handoffs, teams and blocker types, never ranked
people.** No per-person reliability score, no leaderboard. The "say-do gap" exists only at team and
handoff-type level, and a test will enforce it the same way `schemas.py` does today.

### M3. Verification Engine

Rule 4 ("reported ≠ verified") becomes a feature competitors don't have.

- **Zoho Sprints connector first** (via Catalyst Connections), GitHub/GitLab next.
- "Reported done" plus a matching item moved to Done or a merged PR → `artifact_verified`, with the link
  as evidence. Tech Lead confirmation → `lead_verified`. With no artifact yet, the label is neutral:
  "Reported done, not yet verified". It's advisory, never an accusation.
- The agent is also better *before* the call: *"PAY-142 moved to review yesterday. Is review the only thing left?"*

### M4. Review Flywheel (precision moat)

- Every insight gets **Accept / Dismiss (with reason) / Edit**. Every extracted field can be corrected.
  All of it is stored as labelled examples, per org.
- Labels feed: per-org few-shot examples in the extraction prompt; per-team thresholds in place of the
  hard-coded 0.5/0.6; the **org glossary** (aliases, nicknames, codenames, service names) for entity resolution.
- A visible precision metric ("91% of dependency alerts accepted, last 30 days") builds trust and
  becomes a sales asset.
- A competitor launches noisy, leads ignore the alerts, the product churns. Standly gets more accurate the longer it runs.

### M5. Trust, locality, distribution

- **Engineer-first trust.** Answer rate is the real bottleneck for voice standups, and trust drives it.
  - "My Standly" self-view: engineers see and correct their own record, and export or erase it.
  - **Transcript access log:** engineers can see who viewed their transcript.
  - Skip today, choose a call time, switch to text, or say "stop calling me" (consent withdrawal by voice).
  - No scoring, *marketed* as a feature: "Standly will never rate you."
- **Indian-language voice.** Hindi, Hinglish, Tamil, Telugu, Kannada through Bolna multilingual
  support and auto language switching. Works for phone-first and field engineers who live outside Slack.
- **Data residency.** Catalyst in Zoho's India data centre, with a DPDP Act 2023 posture: versioned
  consent records, purpose limitation, retention limits, erasure on request.
- **Distribution.** Zoho One / Zoho Sprints / Cliq customers are a large Indian SMB and mid-market base
  that Slack- and Jira-centred competitors do not target. Built on Catalyst, Standly can be listed
  on Zoho Marketplace and plug into Sprints/Cliq/Calendar through Connections.

### Deliberately not built (protects M5)

- Sentiment or "mood" tracking. Zia Text Analytics offers sentiment; **we do not call it.** Using it on
  employees is performance evaluation by the back door (rule 3).
- Per-person scores, leaderboards, auto-escalation to HR.
- Recordings available to managers by default.

---

## 3. MVP scope

### Users and jobs
| User | Job to be done |
|------|----------------|
| Engineer | "Give my update in 2 minutes, in my language, at a time that suits me. Get unblocked without chasing people." |
| Tech Lead | "Know by 11 am what's blocked, who's waiting on whom, what slipped, and fix the top 3." |
| Eng Manager / Director | "See which handoffs and teams are chronically stuck, with evidence, without status meetings." |

### Must (MVP)
| # | Capability | Moat |
|---|------------|------|
| 1 | Orgs, teams, invitations, Catalyst Authentication, existing data-driven RBAC kept | — |
| 2 | Scheduled daily calls per team: per-employee timezone, consent ledger, Bolna `calling_guardrails`, auto-retry | M5 |
| 3 | Language and time preference, skip-today, **inbound call-in** (Bolna inbound + caller-ID match), missed-call fallback (SMS / Cliq / web form) | M5 |
| 4 | Extraction v2: rules → Bolna `extracted_data` → QuickML LLM, schema-validated; per-commitment matching; entity resolution with org glossary | M2, M4 |
| 5 | **Promise graph + Live Broker:** sequenced calls, mid-call context tool, promises with beneficiaries | M1, M2 |
| 6 | Persisted insights with evidence; review loop; **approval queue** for actions | M4 |
| 7 | Verification: Zoho Sprints connector + lead verify | M3 |
| 8 | Delivery: daily brief by email + Cliq; live dashboard updates | — |
| 9 | Privacy: transcripts in Stratus with a 30-day lifecycle, PII redaction before LLM calls, self-view, transcript access log | M5 |
| 10 | Ops: CI/CD, dev and prod environments, webhook delivery monitoring, cost-per-call and latency metrics | — |

### Should (MVP + 1)
GitHub/GitLab verification · team-level sprint risk forecast · weekly report · "Ask Standly" (RAG over
team memory, cited) · Zoho Calendar meeting proposals from approved actions.

### Later
Jira / Slack connectors · SAML SSO · mobile app · cross-org benchmarks (anonymised, opt-in).

### Never
Performance scoring, disciplinary recommendations, sentiment on employees, fully autonomous escalation.

---

## 4. Target architecture: Bolna + Zoho Catalyst

```
            Engineers (phone)                         Tech Leads / Managers (browser, Cliq, email)
                  │  ▲                                              ▲
     Bolna voice  │  │ mid-call tools                               │
   (multilingual, │  │ get_live_context / record_promise            │ Data Streams (live)
    guardrails,   ▼  │                                              │ Mail · Cliq (Connections)
    retries)  ┌──────────────┐  webhook (secret header + IP)  ┌──────┴────────────────────┐
              │ Bolna        │──────────────────────────────▶ │  API Gateway               │
              └──────────────┘                                │   └─ AppSail: FastAPI      │
                     ▲  make-call / batch API                 │      (routes, tools, UI API)│
                     │                                        └──────┬────────────────────┘
   ┌─────────────────┴───────────┐   Signals: call.completed         │ repository layer
   │ Job Scheduling (cron/team)  │◀───────────┐                      ▼
   │  build call plan, order by  │      ┌─────┴──────────────┐  ┌──────────────────────────┐
   │  dependency graph, warm     │      │ Event function:     │  │ Data Store (ZCQL)         │
   │  Cache with live context    │      │  pull-verify exec → │  │  orgs, people, calls,     │
   └─────────────────────────────┘      │  redact → Stratus → │  │  updates, commitments,    │
                                        │  extract → match →  │  │  promises, insights,      │
   ┌─────────────────────────────┐      │  insights → publish │  │  reviews, glossary, audit │
   │ Circuits: approval flows    │      └─────┬──────────────┘  ├──────────────────────────┤
   │  insight → lead approves →  │            │                 │ Stratus: transcripts (30d)│
   │  Cliq msg / broker call     │            ▼                 │ Cache: today's context    │
   └─────────────────────────────┘   QuickML LLM Serving (Qwen) │ NoSQL: webhook inbox      │
                                     Zia Text Analytics (NER,   └──────────────────────────┘
                                      keywords; NOT sentiment)
```

### Service mapping

| Concern | Today | MVP service | Notes |
|---------|-------|-------------|-------|
| API runtime | uvicorn, local | **AppSail** (Python) | Keeps FastAPI almost as-is. Lowest-risk migration. |
| Relational data | SQLite | **Data Store** + ZCQL | ZCQL supports INNER/LEFT joins only, max 4 joins, an FK on each join, one condition per join. Shape queries accordingly. |
| Transcripts / recordings | `calls.transcript` column | **Stratus** | Data Store keeps only extracted fields and an object key. Lifecycle delete after 30 days. |
| Webhook inbox | — | **NoSQL** (or Data Store table with unique key) | Key = `execution_id:status`. Replay-safe. |
| Async processing | inline in request | **Signals** → **Event function** | Webhook returns 200 fast; processing retries independently. |
| Daily schedule | button | **Job Scheduling** (cron per team timezone) | Builds the ordered call plan and warms Cache. |
| Mid-call context | — | **Cache** + AppSail tool route | Target p95 < 300 ms server-side. Bolna plays a `pre_call_message` while it waits. |
| Approvals / actions | — | **Circuits** | Human-in-the-loop for rule 5. Every action is audit-logged. |
| Auth | scrypt + HMAC cookie | **Authentication** (invitations, hosted login) | Map Catalyst user → existing RBAC role tables. |
| Integrations | — | **Connections** | OAuth token management for Zoho Sprints, Cliq, Calendar. |
| LLM | none wired | **QuickML LLM Serving** (Qwen) | Keeps transcript data inside Zoho. Bolna `extracted_data` is the second source. Rules always run first. |
| Entity hints | — | **Zia Text Analytics** (NER, keyword extraction) | Glossary candidates only. **Sentiment never called.** |
| Team memory Q&A | keyword search ([routes/voice.py](../backend/app/routes/voice.py)) | **QuickML RAG / Knowledge Base** (MVP+1) | Answers must still cite update ids (rule 1). |
| Live dashboard | page refresh | **Data Streams** (WebSocket) | "Call in progress", "new insight". |
| Email brief | — | **Mail** | Daily 11 am brief with evidence links. |
| Frontend | Next.js dev server | **Slate** (Next.js supported) | Docs don't confirm App Router SSR / Server Components. Spike first; fall back to Next.js on AppSail (Node). |
| CI/CD | none | **Pipelines** + Environments (dev / prod) | `pytest -q`, `npm run build` and the secret scan become pipeline gates. |
| Logs | stdout | Catalyst Logs | APM and ConvoKraft are end-of-life on Catalyst. Do not adopt them. |

### Key flows

**A. Morning plan** (Job Scheduling, e.g. 09:30 team time)
1. Load employees with consent and a call slot today. Skip anyone with "skip today".
2. Build the dependency graph from open promises and blockers. Order calls upstream first.
3. Precompute each person's context (open commitments, asks addressed to them, sprint items) into Cache.
4. Place calls: ordered chains one by one from a job pool; the rest through the Bolna batch API.
   Always set `calling_guardrails` and enable Bolna auto-retry.

**B. Mid-call tool** (Bolna custom function → API Gateway → AppSail)
- `GET /api/tools/live-context?employee_ref=…`: asks from teammates, promises due, prior blockers. Cache only.
- `POST /api/tools/promise`: records "I'll send it by 3 pm" as a promise with a beneficiary.
- Auth: static secret header (Bolna `headers`) + Bolna's published source IPs. Responses are paraphrased and scoped to this caller.

**C. Post-call ingest** (fixes the webhook blocker)
1. `POST /api/webhooks/bolna`: check secret header and source IP; write raw event to inbox keyed
   `execution_id:status` (duplicate → 200 "duplicate"); emit Signal; return 200.
2. Event function: **pull-verify** via Bolna's Get Execution API. Trust Bolna's record, not the body we received.
3. Redact PII → transcript to Stratus → extraction v2 → commitment matching → promise updates → persist insights.
4. Publish to Data Streams; queue relays for anyone waiting on this person.

**D. Review and approval** (Circuits)
Insight → lead Accept / Dismiss / Edit (label stored) → if an action is proposed → approve → execute
(Cliq message, broker call, calendar proposal) → audit log.

**E. Verification**
Zoho Sprints items (via Connections) ↔ open commitments. Match → artifact evidence attached → `artifact_verified`.

### Data model changes

| Table | Change |
|-------|--------|
| `orgs` (new) | Tenant root. Every table gets `org_id`. |
| `employees` | `+ timezone, language, call_slot, consent_version, external_refs (sprints user, git handle)` |
| `consent_events` (new) | who, when, what text, channel, granted/withdrawn |
| `call_plans` (new) | date, team, ordered list, status |
| `calls` | `+ transcript_ref (Stratus key), language, duration, cost, retry_of` (drop the inline transcript) |
| `commitments` | `+ beneficiary_id, work_item_ref, verification, matched_by (rules / llm / lead)` |
| `promises` / `dependencies` (new, persisted) | from, to, subject, status lifecycle, evidence |
| `insights` (new, persisted) | stable id, kind, evidence, status (open / accepted / dismissed / resolved), assignee |
| `insight_reviews` (new) | the labels: decision, reason, edited fields, reviewer |
| `glossary_aliases` (new) | alias → canonical person / project / service, source (lead / NER / learned) |
| `actions` (new) | proposed action, approval state, executed_at, result |
| `audit_log` (new) | transcript views, verifications, approvals, consent changes |

**Engineering note.** Data Store's transaction support is not confirmed in the docs, and ZCQL has join
limits, so make every write path **idempotent** (unique keys, upserts, replay-safe handlers) instead of
relying on one transaction as [services/webhooks.py](../backend/app/services/webhooks.py) does now. Add a
**repository layer** (`Store` protocol) with two implementations: SQLite for local dev and pytest (keeps
tests fast and offline) and Catalyst Data Store for deployment. Services stop taking `sqlite3.Connection` directly.

---

## 5. Security and compliance changes

| Item | Change |
|------|--------|
| Webhooks (rule 7) | HMAC → **shared secret header + Bolna source-IP allowlist + pull-verify via Get Execution + dedupe on `execution_id:status`**. Update CLAUDE.md rule 7 wording to match. |
| Mid-call tools | Same header + IP checks. Responses are caller-scoped and paraphrased; no other person's raw transcript ever leaves the server. |
| Sessions | Catalyst Authentication. Remove the hard-coded fallback key and the public `/api/auth/accounts` listing. |
| Secrets (rule 8) | Catalyst environment variables per environment. No `.env` in deployed environments. |
| PII | Redact phone numbers, emails and ID numbers before any LLM call. Transcripts in Stratus with lifecycle delete. Logs never contain transcript text. |
| Consent (rule 6) | Versioned consent events. Withdrawal by voice, self-view or admin, effective immediately for the next call plan. |
| DPDP 2023 | India data centre, purpose statement shown at first call, retention schedule, erasure flow, grievance contact. |
| Telecom | Confirm caller-ID and number-type requirements (TRAI) with the telephony provider behind Bolna before the pilot. |

---

## 6. Roadmap (about 10 weeks, TDD as in WORKFLOW.md)

| Phase | Weeks | Scope | Done when |
|-------|-------|-------|-----------|
| **P0 Foundations** | 1 | Webhook auth fix + pull-verify; wire LLM extraction with validation; per-commitment matching; date/team-scoped report counts; persisted insights. Spike: Bolna mid-call tool latency, Slate SSR. | A real Bolna call lands via webhook (no polling). The two probes from §1 pass as regression tests. |
| **P1 Catalyst move** | 2–3 | Repository layer; Data Store schema; AppSail deploy; Stratus transcripts; Catalyst Auth; Pipelines dev → prod | Full test suite green on SQLite *and* a smoke suite green against Catalyst dev. |
| **P2 Reach** | 4–5 | Job Scheduling, timezones, guardrails, retries, language preference, inbound call-in, missed-call fallback, email and Cliq brief | 2 pilot teams called automatically for 5 working days; answer rate measured. |
| **P3 Broker** | 6–7 | Call sequencing, live-context and promise tools, Cache, relays, approval queue (Circuits) | The Rahul/Priya scenario resolves **during** the calls, with a promise and an approved sync, all evidence-linked. |
| **P4 Verify + learn** | 8–9 | Zoho Sprints connector, review labels, glossary and entity resolution, per-team thresholds, precision metric, "My Standly" self-view, transcript access log | ≥ 30% of reported-done items artifact-verified on pilot teams; insight acceptance tracked weekly. |
| **P5 Pilot hardening** | 10 | SLOs, cost per call, DPDP checklist, runbooks, Zoho Marketplace listing prep | Pilot teams keep using it in week 3 without prompting. |

---

## 7. Metrics

**North star: median blocker resolution time** (first reported → resolved). It measures the moat, not the call.

| Metric | MVP target |
|--------|------------|
| Daily answer rate | ≥ 80% of consented engineers |
| Call length | ≤ 3 min median |
| Insight acceptance (precision proxy) | ≥ 85% |
| Artifact-verified share of "reported done" | ≥ 30% by P4 |
| Mid-call tool latency (server, p95) | < 300 ms |
| Webhook → insight on dashboard | < 60 s |
| Cost per check-in call | tracked from P2; set budget after pilot |
| Rule 1 coverage | 100% of insights with evidence (already enforced) |

---

## 8. Risks

| Risk | Mitigation |
|------|------------|
| Engineers feel surveilled, answer rate collapses | Self-view, transcript access log, skip-day, no scoring, "never rates you" promise |
| Broker relays something private or wrong | Paraphrase only; shareable flag; uncertain → neutral question; meetings need approval |
| Bolna call ordering or tool latency too slow for in-call relays | P0 spike; fallback: relay in the next call + Cliq message (still a moat, just slower) |
| ZCQL limits / no transactions | Repository layer, idempotent handlers, denormalised read models where joins exceed 4 |
| Slate can't host App Router SSR | Spike in P0; fallback: Next.js on AppSail (Node runtime) |
| LLM cost and latency | Rules first, LLM only where rules are ambiguous; cache per transcript; Bolna `extracted_data` as a cheap second source |
| Scope creep into "manager analytics" | Rule 3 test extended to insights, reports and exports; product review per new insight type (`/standly-insight-review`) |

---

## 9. Decisions needed before coding

1. **Revise PRD §9:** auth, multi-tenant, Zoho integrations and scheduling move *into* scope. Performance scoring stays out permanently.
2. **Rule 7 wording:** accept "shared secret + source IP + pull-verify" as the webhook authentication standard.
3. **First connector:** Zoho Sprints (recommended, fits the Catalyst and distribution story), GitHub, or Jira.
4. **Pilot profile:** 2–3 teams of 5–10 engineers, ideally already on Zoho Sprints or Cliq.
5. **Data centre:** Catalyst India DC for production.

---

## Appendix: checked vs still to confirm

**Checked in vendor docs (Dec 2026):**
- Bolna: custom function calls mid-call (OpenAI-style schema, `headers`, `pre_call_message`); call
  transfer; dynamic prompt variables; batch create/schedule APIs; auto-retry; `calling_guardrails`
  (`call_start_hour` / `call_end_hour`, recipient-local time, `rescheduled` status); multilingual with
  auto switching; inbound with caller identification; post-call extractions; multiple webhooks per call
  (one per status); webhook custom headers; three published source IPs. HMAC signing is not documented.
- Catalyst: AppSail (Python, custom OCI images); Functions (Basic/Advanced I/O, Event); Circuits;
  Data Store + ZCQL (INNER/LEFT joins, max 4 joins, FK required); NoSQL; Stratus; Cache; Search;
  Authentication (invitations); API Gateway; Connections; Cron; Job Scheduling; Signals; Data Streams;
  Mail; Push; Slate (Next.js listed); QuickML LLM Serving (Qwen), RAG, Knowledge Base; Zia Text
  Analytics (sentiment, NER, keywords); Pipelines. ConvoKraft and APM are end-of-life.

**Confirm in the P0 spike:**
- Bolna execution payload field names (pin a real fixture in `backend/tests/fixtures/`), webhook retry
  behaviour, custom-function timeout, and whether ordered single calls can be paced from a queue at team scale.
- Catalyst: Data Store transactions and per-query row cap; AppSail Python version and FastAPI/uvicorn
  start command; Slate support for App Router SSR / Server Components; Cache TTL semantics;
  India DC availability for every service listed above.
