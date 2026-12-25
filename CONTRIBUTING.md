# Contributing

Thanks for helping. Read `CLAUDE.md` for the non-negotiable product rules first. In short: every insight
cites its source updates; a mention is not a dependency; no performance scoring ever; reported is not
verified; humans approve anything consequential; consent and calling windows are enforced; webhooks are
authenticated and deduplicated; secrets live in the environment only.

## Setup

```bash
cd backend && python -m venv .venv && . .venv/bin/activate && pip install -r requirements.txt
cd ../frontend && npm install
bash demo/run-demo.sh backend    # terminal 1
bash demo/run-demo.sh frontend   # terminal 2 → http://localhost:3010
```

## Workflow

1. Branch from `main` (`feat/...`, `fix/...`, `docs/...`).
2. Write the failing test first (`backend/tests/test_<area>.py`; add a case to `tests/test_regressions.py`
   if you are fixing a bug class).
3. Keep routes thin: logic goes in `backend/app/services/`, which take a `sqlite3.Connection`.
4. Run the gates:
   ```bash
   cd backend && pytest -q
   cd frontend && npm run typecheck && npm run build
   bash demo/run-demo.sh test        # with the demo stack running
   ```
5. Commit as `type(scope): summary` (`feat`, `fix`, `test`, `docs`, `chore`) and open a PR using the template.

## Adding an insight type

Run `/standly-insight-review` (or follow `.claude/commands/standly-insight-review.md`). The insight must have
evidence, a stable `subject_key`, neutral wording about people, and a recommended action that names who should act.
