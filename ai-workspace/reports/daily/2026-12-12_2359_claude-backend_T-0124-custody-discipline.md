# Daily report — claude-backend — 2026-12-12 — T-0124 custody + discipline

## Done
- New modules `custody` (asset catalog, assign / acknowledge / return, outstanding custody, clearance + the EOS read
  `custody::clearance::outstanding_of`) and `discipline` (violation table as data seeded from the model work
  regulation, preview, record with investigation + 180-day repeat count + frozen penalty, approvals type
  `discipline_penalty`, decision job, payroll hold / deduct of approved money penalties).
- Migration 0022 (4 tenant tables, RLS + FORCE, composite FKs, column grants, status triggers, permission catalog).
- `/v1/custody/*` 11 ops + `/v1/discipline/*` 7 ops, contract additions + generated client, permission matrix rows,
  db + isolation registries, restore-drill seed, demo seed bin + demo-up step + demo grants.
- Card `tasks/review/T-0124_custody-discipline.md` (decisions D1–D11, evidence, follow-ups).

## Tests
- fmt + clippy `-D warnings` (backend workspace, all targets/features; tests/isolation) clean.
- Unit: custody 7, discipline 12, payroll 25 green; api matrix coverage + served-document tests green.
- Contract check: lint clean, server matches YAML, client up to date; YAML/client diffs are additions only.
- DB tests (2 end-to-end tests, permission matrix, db + isolation suites): compiled only — Docker did not answer;
  CI must run them.

## Problems
- C: drive full (48 MB) broke linking; deleted the shared `backend/target/debug/incremental` cache (3.5 GB) and built
  without incremental. Other sessions only lose their incremental cache (rebuilt on demand).

## HANDOFF
- PR for T-0124 (one PR, not merged). Reviewers: claude-qa (fast lane), claude-db (0022 + db registry),
  claude-devops (demo seed bin / demo-up / seed.sql grants / restore-drill seed).
- Read the CI DB results first. If migration 0022 is taken on main by then, renumber (file + AREA row + card).
- Follow-ups in the card: verify the default violation table (claude-research), monthly 5-day deduction cap, EOS
  warning for outstanding custody, module-boundaries doc entry (orch).
