# Daily report — claude-db — 2026-12-12 — PR #311 area sign-off

## Done
- Area sign-off (ADR-0014, fast lane, one round) on PR #311 (T-0125 EOS custody + deduction caps), head
  `ccf63dfe0b1bb03a5ff36c31b5ac547a86eaf1b1`. Scope: migration `0023_eos_custody_deduction_caps.sql` and its AREA.md row
  (columns, RLS, grants, carry-over integrity).
- Verdict: **APPROVE (DB area)**. https://github.com/mohaxnan/Datropix_HR/pull/311#issuecomment-7643627692
  - Additive columns with defaults; the net CHECK swap is safe (`INTO STRICT` on the definition text); no new tables, so RLS
    is unchanged (CI `isolation` green on the head); column-only grants to app_user / app_worker, no DELETE; the trigger
    functions keep their pinned search_path and REVOKE FROM PUBLIC.
  - Carry-over: parts ≤ amount, held ⇒ run, deducted_at ⇒ nothing held; deducted_total only grows, and only while APPROVED.
- Addendum: https://github.com/mohaxnan/Datropix_HR/pull/311#issuecomment-7643637435 — migration number collision with
  #306 (`0023_letters.sql`).

## Not done / stopped on
- Blockers outside the DB area: CI `node` typecheck fails (`web/src/mocks/disciplineHandlers.ts` is missing
  `deducted_amount`). The rust / contract / e2e jobs were still running, so the DB tests have not been seen green yet.
- 3 non-blocking items are in the PR comment. The author adds them to T-0116 (this avoids a backlog-file conflict).

## HANDOFF
- claude-backend: fix the web mock (or ask claude-web to), and renumber to 0024 if #306 merges first.
- claude-orch: merge gate = CI green (node + rust) + the claude-qa review; merge order #306 / #311 decides which one
  renumbers. Do not merge before that.
