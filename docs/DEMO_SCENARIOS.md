# Demo scenarios

The demo data is deterministic: `seeds/seed.json` always produces the same updates, commitments and
insights (`tests/test_demo_e2e.py::test_seed_is_deterministic`). All people and numbers are fictional.
Phone numbers are non-dialable placeholders (`+91-XXXXX-0001`, ...).

## What is real, simulated, or seeded

| Label in the UI | Meaning |
|---|---|
| **Seeded history** | Structured updates loaded from `seeds/seed.json` for 16–18 Dec. No transcript or recording exists |
| **Simulated** | A scripted transcript from `seeds/demo_scenarios.json`, sent through the real pipeline (guards, HMAC-signed webhooks, dedupe, extraction, matching). No phone is dialled |
| **Live · Bolna** | A real call placed through Bolna. Only possible outside demo mode, with a key configured |

The `bolna_ai_response.wav` reference recording (Google Drive) was **not transcribed or used**. It could not
be downloaded or transcribed in the build environment. The scripted transcripts are illustrative, not
transcriptions of it.

## The organisation

TechNova Solutions · NovaConnect: 34 engineers across Backend Development, Frontend Development, QA & Testing,
Data & AI and DevOps. Several share first names (two Rahuls, Priyas, Snehas, Karthiks and Arjuns), which
exercises entity resolution. Farah Khan (QA) has **not consented**, so Standly must refuse to call her.

## Scenario 1: hidden circular dependency (PRD §11)

| Day | Rahul Mehta (Backend) | Priya Nair (Frontend) |
|---|---|---|
| Wed 16 Dec | Plan: complete the authentication API (due 17 Dec) | Plan: finish the frontend authentication integration |
| Thu 17 Dec | Couldn't complete it. *"I need the frontend API requirements from Priya Nair..."* Plan: login rate-limit middleware | Couldn't continue. *"Waiting for the backend API documentation from Rahul Mehta."* |

**Expected on 18 Dec:** one *Potential dependency conflict: Rahul Mehta and Priya Nair* (high), citing updates
#64 and #65. A *coordination sync* is proposed for approval, and the auth API commitment shows *Delayed*.

## Scenario 2: recurring blocker (Arjun Rao)

16 Dec *"Waiting for test credentials for the payment sandbox."* → 17 Dec *"Test credentials for the payment
sandbox are still pending."* These are different words but the same blocker: medium severity, 2 days.

**Simulated call `arjun-recurring`** on 18 Dec: *"I'm still unable to start integration testing without the
test credentials."* → 3 days, high severity.

## Scenario 3: the broker call (`rahul-broker`)

Before the call, Rahul's context includes `teammates_waiting_on_you: Priya Nair — backend API documentation`.
That is a subject only, never Priya's words. Scripted answers:

| Rahul says | Standly does |
|---|---|
| "I finished the login rate-limit middleware yesterday." | That commitment → **Reported done** (not verified) |
| "The authentication API is still blocked. I need the frontend API requirements from Priya Nair..." | Auth API stays **Blocked**; dependency `Priya Nair - frontend API requirements` |
| "I can share the backend API documentation with Priya Nair by 3 PM today." | **Promise**: Rahul → Priya, backend API documentation, due 15:00 18 Dec, evidence = this update. A **relay** to Priya is proposed for approval |
| "No, nothing else is pending from my side." | Not a blocker (negation) |

The trace shows `call-disconnected → ignored`, `completed → processed`, `redelivery → duplicate`.

## Scenario 4: Priya closes the loop (`priya-followup`)

*"Not yet. I'm still waiting for the backend API documentation from Rahul Mehta."* and *"Today I'll write the
frontend API requirements and send them to Rahul Mehta by noon."* → a promise Priya → Rahul due 12:00. The
circular dependency stays open until one side delivers. Her two open commitments are not named, so neither
moves, and a review note is left.

## Scenario 5: unanswered call (`arjun-no-answer`)

Only the agent speaks, so the call is marked `no_response` and no update is created. The daily summary counts
it as missed.

## Scenario 6: ambiguity and consent

- Calling Farah Khan returns 409 *"employee has not given consent to be called"*.
- A blocker that says only "Sneha" (two Snehas) produces *Unclear who ... is waiting on*, with no edge. A lead
  can record an alias (`POST /api/aliases`) to resolve it. This is covered by tests; it is not in the seed.
