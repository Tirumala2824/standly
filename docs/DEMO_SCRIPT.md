# Demo script

Three cuts of one story. Everything shown runs in the real app in demo mode (`docs/DEMO_SETUP.md`).
Say out loud what is **seeded**, what is **simulated**, and what is **not built yet**.

Recorded so far: a **69-second captioned screen recording** of the automated walkthrough
(`docs/assets/video/standly-demo.mp4`, about 1.9 MB). It works as the teaser cut. The 3–5 minute and
7–10 minute cuts below are scripts; they have not been recorded with narration.

## 1. Teaser (45–60 s)

| t | Screen | Line |
|---|---|---|
| 0:00 | Title | "Standups by phone, with memory." |
| 0:05 | Today | "Friday, 10:30. Thirty of thirty-three engineers have given their update by voice. Standly already knows what needs attention." |
| 0:15 | Dependency map, red edge | "Rahul is waiting on Priya, and Priya is waiting on Rahul. Neither said so to the other. Both updates are quoted." |
| 0:25 | Calls → Simulate *rahul-broker* | "On Rahul's call, Standly asks for an ETA on what Priya needs. He says 3 PM. That becomes a promise." |
| 0:38 | Review → Approve relay | "Nothing goes anywhere until the lead approves it." |
| 0:48 | Commitments | "Reported done is not verified. That takes a human." |
| 0:55 | End card | "Standly doesn't just ask what happened yesterday. It helps teams figure out what needs to happen next." |

## 2. Main demo (3–5 min)

**Setup:** reset the demo, sign in as Vikramaditya Bose (Manager), browser at 1440 px.

1. **The problem (0:00–0:20).** "Daily standups collect status, but nobody remembers Tuesday's promise on
   Thursday, and two people can be blocked on each other without either knowing."
2. **Morning dashboard (0:20–0:55).** *Today.* Point at the DEMO banner: synthetic team, simulated calls.
   Then the KPIs: 30/33 updates, 3 not called yet, one circular dependency, recurring blockers. "These numbers
   are for 18 December only, for people I'm allowed to see."
3. **Voice call (0:55–1:35).** *Calls → Simulate a standup call → "Rahul: finishes one commitment..."*. "This is a
   scripted transcript, not a recording. It goes through the same path a real Bolna call does: consent and
   calling-window guards, then signed webhooks." Read the trace aloud: `call-disconnected → ignored`,
   `completed → processed`, `redelivery → duplicate`.
4. **Extraction (1:35–2:05).** *Open the conversation.* Show the transcript and the structured fields side by
   side: two blockers, the dependency `Priya Nair - frontend API requirements`, and the 3 PM promise.
   "'Nothing else is pending' is not a blocker. Extraction is negation-aware."
5. **Commitment memory (2:05–2:35).** *Commitments, search "rahul mehta", All.* "The middleware moved to
   reported done. The authentication API stayed blocked. One sentence never closes two commitments."
6. **Hidden dependency (2:35–3:05).** *Blockers.* Click the red edge. "Both statements, each with its update
   number. A name mentioned in passing is never a dependency, and a shared first name is flagged, not guessed."
7. **Recurring blocker (3:05–3:30).** Simulate *arjun-recurring*. "Three days, three different phrasings, one
   blocker, now high. The suggestion is advisory."
8. **Human decision (3:30–4:05).** *Review.* Accept the conflict. Approve the relay: "this adds one sentence to
   Priya's next call, and that's all." Approve the sync: "recorded only, since no calendar is connected."
9. **Verification (4:05–4:25).** *Commitments → Reported done, not verified → Verify done.* "Reported done,
   then lead verified. Artifact verification, from GitHub or Zoho Sprints, is not built yet."
10. **Close (4:25–4:45).** *Brief.* "Participation, changes since yesterday, conflicts and next actions, each
    citing its updates. Standly doesn't just ask what happened yesterday. It helps teams figure out what needs
    to happen next."

## 3. Engineering deep dive (7–10 min)

Main demo, plus:

- **Webhook security (1 min).** `services/webhooks.py`: shared-secret header (Bolna has no HMAC signing),
  optional source-IP allowlist, pull-verify via Get Execution, dedupe on `execution_id:raw_status`. Show
  `test_disconnected_then_completed_processes_once_and_redelivery_is_duplicate`.
- **Per-clause matching (1 min).** `services/commitments.py::plan_followup`. Show the compound-sentence and
  tie regressions in `tests/test_regressions.py`.
- **Entity resolution (1 min).** `services/people.py`: full name, then alias, then unique first name, else
  ambiguous. The seeded org has two of several first names.
- **Insight identity (1 min).** Stable ids from the subject; the lifecycle state diagram in `docs/ARCHITECTURE.md`;
  dismissed insights reopen on new evidence.
- **Privacy (1 min).** Redaction before storage, retention purge, the transcript access log on *My Standly*
  (sign in as Divya Rao), and that no performance fields exist.
- **Quality gates (1 min).** `pytest` (127), the Playwright walkthrough (12 scenes), the axe AA scan (7 screens),
  and CI.
- **What is not built.** LLM extraction is supported but not wired; there is no scheduler, no artifact
  verification, no live mid-call tool (asks travel in the call context instead), and no Catalyst deployment.
