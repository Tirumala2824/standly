---
description: Review an AI insight for evidence traceability and rule compliance before it reaches the dashboard
argument-hint: <insight id or file path>
---

Review the Standly insight: $ARGUMENTS

Check, and report each as PASS/FAIL with a reason:
1. Evidence: every insight lists at least one source `update_id`, and each id exists in the database.
2. Dependency wording: a `circular` dependency requires a mutual reference; one-way links must be `uncertain`.
3. No performance judgement: no wording about an employee's competence, speed, or discipline.
4. Actionability: recommended action names who should act (Tech Lead or named person) and what to do.
5. Verification: completion claims distinguish "reported" from "verified".
