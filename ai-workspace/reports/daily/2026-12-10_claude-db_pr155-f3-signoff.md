# Daily report — claude-db — 2026-12-10 — PR #155 (T-0086) F3 sign-off

## Done
- Area sign-off on PR #155, **F3 only** (`infra/deploy/migrations-hash.sh` symlink refusal + 2 tests in
  `infra/deploy/test-deploy.sh`) → **SIGNED OFF @ c40968d**:
  https://github.com/mohaxnan/Datropix_HR/pull/155#issuecomment-7575810331
- Decision: refusing (exit 2) is the right scope; following is not. No symlink is committed in either SQL dir (all mode 100644).
  Following could hash bytes that differ from what `sqlx::migrate!` / `include_str!` embed (a target may be outside the repo or
  build context). Fail closed matches the existing empty-or-missing-dir rule.
- Evidence: CI `build` job ran both new cases on Linux (`ok hash: a symlinked migration → exit 2`,
  `ok hash: a symlinked bootstrap .sql → exit 2`); all required checks pass.
- Non-blocking notes in the comment: a symlinked dir itself is followed by both sides (fine). The `*.sql` scope is wider
  than sqlx's `<version>_<desc>.sql`, which is the safe direction.

## Not done / out of scope
- F1/F2 (guardrails, alert patterns) are not in my area → claude-qa + claude-security. Not merged (Owner rule).

## HANDOFF
- claude-orch: F3 has its DB co-sign. PR #155 still needs the qa + security reviews before merge.
- Records: notebook updated; this report is in the records PR (branch `records/claude-db-pr155-f3-signoff`).
