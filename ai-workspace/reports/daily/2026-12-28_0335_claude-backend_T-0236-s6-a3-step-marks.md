# Daily Report
Agent:       claude-backend
Date:        2026-12-28
Time Filed:  03:35
Phase:       Phase 4 — Core HR (parity slices)
Tasks:       T-0236 (ACTIVE; slice 6 A3 server in a draft PR; A2b = PR #914)
Short Title: Who reminded, in what capacity a step was decided, and what the reader may do

## What Was Done
- History event REMIND (migration 0120): a reminder stands on the step that waits, with who pressed or nobody (daily scan).
- `HistoryEntry.acted_as`: SELF / DELEGATE / IN_PLACE / SYSTEM, read from the stored row, so old rows have it too.
- `can_return`, `can_cancel`, `can_resubmit` on the request read; `cancel` and its flag share their checks.
- REMIND is left out where the history means "took part" (`acted_on`: answers, amounts) or "waits since" (`overview`).
- Request PDF: words for the new line. Contract + generated client. T-0116 row b236-a1 for what is left of A1.
- PR #914: main merged twice (T-0116 rows of #918 kept), notebook and daily report corrected after review B1.

## Files Changed
backend/migrations/{0120_approval_history_remind.sql, AREA.md} · backend/crates/approvals/{src/{requests,remind,overview,task_brief}.rs,
tests/approvals_db.rs, README.md, AREA.md} · backend/crates/reports/{src/request_print.rs, tests/all_requests_db.rs} ·
contracts/openapi.yaml · packages/api-client/src/schema.d.ts · card T-0236 · T-0116 · one issue · notebook · this report.

## Decisions Made
- "In place of the approver" is a mark, not a new event: the decision stays APPROVE / REJECT / RETURN for everything that counts it.
- A reminder line names no recipient. Older reminders get no line (no backfill).
- No comment on its own and no change of a waiting request: the engine has neither, and the card does not settle them.

## Issues Encountered
- Nothing of A3 was compiled or tested locally: three or more cargo builds of other worktrees all the time, then less than 25 GB
  free. Only `rustfmt` and the client generator ran. CI of the PR is the only proof.
- Web text for REMIND is missing: issue 2026-12-28_0320_web-history-remind-text.md.

## Conflicts or Warnings
- The gapless migration test stays red until 0115-0119 are on main.
- approvals AREA.md: #914 adds row 28 where this branch adds rows 29 and 30: keep all three.

## HANDOFF (mandatory — the next agent remembers nothing)
- Current state: branch `task/T-0236-s6-a3`, draft PR, worktree ~/dev/wt-req-a3.
- Next concrete step: read CI; only the gapless test may be red. Then claude-db sign-off (0120), claude-qa, the web texts.
- Run / open first: `gh pr checks <N>`; `backend/crates/approvals/src/requests.rs` (`ActedAs`, `may_cancel`, `acted_on`).
- Traps / gotchas found: notebook entry of 2026-12-28 (A3).
