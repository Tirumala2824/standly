---
description: Run Standly's full verification gate (backend tests, frontend build, secret scan)
---

Run the verification gate and report evidence, not impressions.

1. `cd backend && . .venv/bin/activate && pytest -q` — report pass/fail counts.
2. `cd frontend && npm run build` — report success or the first error.
3. Secret scan: `git grep -nE "(BOLNA_API_KEY|api[_-]?key|secret)\s*[=:]\s*['\"][^'\"]{8,}" -- . ':!*.example' ':!*.md'` — must be empty.
4. Check every PRD §12 success criterion touched by the current diff and mark it met / unmet with the test that proves it.

Do not claim success without the command output above.
