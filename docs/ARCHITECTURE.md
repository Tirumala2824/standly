# Architecture

Standly is a FastAPI service with a Next.js dashboard, using Bolna for voice and SQLite for storage.
Everything below describes code that exists on this branch. Proposed parts are marked **planned**.

## System

```mermaid
flowchart LR
    subgraph Engineers
        E[Engineer phone]
        SS[My Standly<br/>self-service]
    end
    subgraph Bolna["Bolna AI (voice)"]
        BA[Configured agent<br/>STT, LLM, TTS]
    end
    subgraph API["FastAPI backend"]
        R[routes/<br/>thin HTTP layer]
        BC[bolna_client<br/>guards + context]
        WH[webhooks<br/>auth, dedupe, verify]
        EX[extraction<br/>Bolna fields, rules]
        CM[commitments<br/>per-clause matching]
        PE[people<br/>entity resolution]
        DEP[dependencies<br/>graph, circular]
        BL[blockers<br/>recurring]
        BR[broker<br/>asks, promises]
        IN[insights + reviews<br/>stable ids, lifecycle]
        AC[actions<br/>approval queue]
        RP[reports<br/>daily, scoped]
        PR[privacy<br/>redact, retain, audit]
    end
    DB[(SQLite)]
    subgraph Web["Next.js dashboard"]
        D[Today · Review · Blockers<br/>Commitments · Calls · Brief · Ask]
    end
    TL[Tech Lead]

    BC -- "POST /call<br/>user_data context" --> BA
    BA -- calls --> E
    BA -- "webhook per status<br/>X-Standly-Webhook-Secret" --> WH
    WH -- "GET /executions/{id}<br/>pull-verify" --> BA
    WH --> PR --> EX --> CM
    EX --> PE
    CM --> DB
    BR --> AC
    DEP --> PE
    RP --> IN --> DEP & BL & CM
    R --> BC & WH & RP & AC & BR
    API <--> DB
    D -- "/api via rewrite<br/>session cookie" --> R
    TL --> D
    SS --> R
    AC -. "approved questions/relays<br/>join the next call context" .-> BC
```

## Request flows

### A call becomes an update

```mermaid
sequenceDiagram
    autonumber
    participant L as Tech Lead (dashboard)
    participant S as Standly API
    participant B as Bolna
    participant E as Engineer
    L->>S: POST /api/calls/initiate
    S->>S: consent? skip today? inside window (engineer TZ)?
    S->>S: build_context: open commitments, last blockers,<br/>teammates waiting on you, approved questions/relays
    S->>B: POST /call {agent_id, recipient_phone_number, user_data}
    B-->>S: execution_id (call row: queued, source=live)
    B->>E: standup conversation
    B->>S: webhook {id, status: call-disconnected}
    S->>S: authenticate, dedupe key id:call-disconnected, not terminal → ignored
    B->>S: webhook {id, status: completed, transcript, extracted_data}
    S->>B: GET /executions/{id} (pull-verify, when a key is set)
    S->>S: redact PII → store transcript → extract → match commitments<br/>→ record promises → persist update
    Note over S: a redelivery of either event is a duplicate
    L->>S: GET /api/reports/daily → insights with evidence
```

Missed webhooks are recovered by `POST /api/calls/sync` (and lazily when a pending live call is opened),
which pulls the execution from Bolna and runs the same `apply_execution` path.

### Insight lifecycle

```mermaid
stateDiagram-v2
    [*] --> open: detected (first_seen_date)
    open --> accepted
    open --> deferred
    open --> dismissed: reason label
    open --> resolved
    open --> clarification_requested: question queued for next call
    dismissed --> open: new evidence
    resolved --> open: new evidence
    accepted --> accepted: new evidence is flagged, not reopened
    note right of open: "edited" stores the lead's interpretation<br/>without changing state
```

## Key design decisions

| Decision | Why |
|---|---|
| **Rules run as a fallback; Bolna's post-call extraction is preferred when configured** | Works offline and deterministically for the demo. Every model output is validated against `ExtractedUpdate` and held to rule 2 (a teammate dependency needs a blocker that names them) |
| **Per-clause commitment matching** | A follow-up can be about several commitments at once. A false "done" is the harmful error, so ties and unmatched completions change nothing and leave a review note |
| **Entity resolution before any edge** | Indian teams often share first names. A full name, glossary alias, or unique first name resolves; a shared first name is flagged for review |
| **Stable insight ids from the subject, not the evidence** | The same circular dependency on Tuesday and Wednesday is one insight, so reviews and history stay attached |
| **Evidence recomputed per day, lifecycle persisted** | A past day shows the quotes that were true then; decisions persist across days |
| **Approvals do one narrow thing** | An approved question or relay is added to one person's next call context. A "sync" approval is recorded only, because no calendar is connected. Nothing is sent automatically (rule 5) |
| **Webhook dedupe on the raw provider status** | Bolna sends one webhook per status, including the non-terminal `call-disconnected` before `completed` |
| **Demo mode is a separate run mode** | It pins the clock, refuses live calls even if a key is present, and labels every call `simulated`, so a demo cannot be mistaken for production or ring a real phone |

## Data model (SQLite)

| Table | Purpose |
|---|---|
| `employees` | Name, role (`Title · Team`), phone, consent (+ timestamp), calling window, timezone, language, `skip_date` |
| `calls` | Execution id, status and raw provider status, `source` (live/simulated/seed), `call_date`, redacted transcript (purged after retention), duration, error, processing status, last sync |
| `webhook_events` | Dedupe key, execution, provider status, processing result |
| `updates` | Structured update per call (FR-04), extraction method, `corrected` flag |
| `commitments` / `commitment_events` | Commitment memory; event log with business date and actor (replayed for past days) |
| `insights` / `insight_reviews` | Stable identity, first/last seen, evidence union / append-only decisions with evidence snapshot |
| `actions` | Proposed follow-ups and their approval state |
| `promises` | Owner → beneficiary, subject, due date/time, source update, state |
| `person_aliases` | Glossary from lead corrections |
| `corrections` | Labelled corrections of extracted fields and commitment status |
| `audit_log` | Transcript views, verifications, consent changes, exports, deletion requests, approvals |
| `roles`, `permissions`, `role_rules`, `auth_accounts` | Data-driven RBAC |

Migrations are idempotent: `db.init_db` creates new tables and adds missing columns on start, so an older
database upgrades in place.

## Boundaries

- `routes/` validate input, scope by RBAC, and call services. `services/` hold all logic and take a
  `sqlite3.Connection`. No HTTP code lives in services except `bolna_client`.
- Provider-specific code is isolated in `bolna_client.py` (outbound API) and `webhooks.normalize_bolna_event`
  (payload adapter). Swapping providers touches those two places.
- The browser never sees a provider credential. Server components call FastAPI with the session cookie;
  client components call `/api/*`, which Next.js rewrites to FastAPI.

## Zoho Catalyst evaluation (from `docs/MVP_PLAN.md`)

Catalyst was evaluated, not adopted. The current stack works and is tested, and the plan's own risks
(transaction support in Data Store, ZCQL join limits, App Router SSR on Slate) are unconfirmed. Adopting it
now would replace working infrastructure for presentation's sake. The path to make that move cheap later:

| Step | Status |
|---|---|
| Make every write idempotent (unique keys, upserts) | Done for webhooks, insights, actions and promises |
| Keep provider and storage code behind narrow modules | Done for Bolna; storage is still direct `sqlite3` |
| Add a `Store` repository protocol with SQLite and Catalyst Data Store implementations | **Planned** |
| Move webhook processing to Signals and an Event function; transcripts to Stratus with lifecycle delete | **Planned** |
| Spike: Slate with App Router SSR, or Next.js on AppSail | **Planned** |
