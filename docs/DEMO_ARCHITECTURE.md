# Demo architecture

The demo uses the production code paths. The only differences are where the call comes from and what the clock says.

```mermaid
flowchart TB
    subgraph live["Live mode (STANDLY_MODE=local + BOLNA_API_KEY)"]
        L1[initiate_call guards] --> L2[POST bolna /call]
        L2 --> L3[Bolna dials engineer]
        L3 --> L4["webhooks: call-disconnected, completed<br/>(X-Standly-Webhook-Secret)"]
        L4 --> L5[pull-verify GET /executions/id]
    end
    subgraph demo["Demo mode (STANDLY_MODE=demo)"]
        D1[initiate_call guards] --> D2["dry-run call row<br/>source=simulated"]
        D2 --> D3["scripted transcript<br/>seeds/demo_scenarios.json"]
        D3 --> D4["HMAC-signed webhooks: call-disconnected,<br/>completed, completed again"]
    end
    L5 --> P
    D4 --> P
    P["webhooks.ingest_event<br/>authenticate → dedupe → apply_execution"] --> Q["redact → extract → match commitments<br/>→ promises → update"]
    Q --> R[(SQLite)] --> S[reports / insights / actions] --> UI[Dashboard]
```

| | Live | Demo |
|---|---|---|
| Clock | Real IST | Pinned by `STANDLY_DEMO_NOW` (default 2026-12-18 10:30 IST) |
| Calls | Bolna, to consented E.164 numbers | Never. `bolna_live` is false even if a key is set |
| Webhook auth | Shared-secret header (optionally plus IP allowlist) | HMAC signature with the configured or an ephemeral secret |
| Pull-verify | Yes, when a key is set | Skipped for `source=simulated` (nothing to verify against) |
| Data | Real team | `seeds/seed.json` (synthetic), resettable |
| Sign-in | Plain form | Account picker with published demo passcodes |
| Labels | "Live · Bolna", LIVE banner | "Simulated", DEMO banner on every screen |

The guards (consent, skip-today, calling window) run in both modes. A simulated call to Farah Khan is refused
exactly as a live one would be.
