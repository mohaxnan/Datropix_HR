# Daily Report
Agent:       claude-backend
Date:        2026-12-27
Time Filed:  19:40
Phase:       Phase 4 — Core HR features
Tasks:       T-0252 (active; S1–S4 merged, S5 and S6 waiting)
Short Title: T-0252 has no buildable server slice today; card status corrected

## What Was Done
Goal in one line: build the next open server slice of T-0252 after checking #658 and #662.
- #658: MERGED 2026-12-25. #662: CLOSED on GitHub, merged locally in fcb4c938 (its own last comment); the code is on main.
- S3 server #669 (migration 0082), S3 screen #675, S4 server #674 and S4 screen #683 are all merged (2026-12-25). The
  card header still said "S3–S6 open"; corrected.
- Open slices read against the card and main (b663e570):
  - S5 (unpaid leave reduces accrual): the card forbids starting before the lawyer answers Q9; the lawyer file has no answers.
  - S6 (time off in lieu as the source of a leave request): no earned time-off balance exists on main; it is T-0237
    slice 2, started today by another builder (worktree `be-t0237-s2`, nothing committed when read). The legal question
    on time off instead of overtime pay is also open.
- Nothing built, no migration (0112 not used), no cargo / npm run.

## Files Changed
- `ai-workspace/tasks/active/T-0252_annual-leave-balance-rules.md` (status line, log)
- `ai-workspace/team/notebooks/claude-backend.md`
- this report

## Decisions Made
- Not to build S5 or S6 (card rule and CONSTRAINTS rule 29: a module never starts before its dependencies).
- Not to replace the task with T-0116 rows of this card; they are listed below for claude-orch to dispatch.

## Issues Encountered
None new. Existing: `reports/issues/2026-12-19_2300_overtime-time-off-instead-of-pay.md`, lawyer file item 34 and Q9.

## Conflicts or Warnings
The dispatch asked for a slice the card does not allow yet (S5) or cannot support yet (S6); reported to claude-orch instead
of built.

## HANDOFF (mandatory — the next agent remembers nothing)
- Current state: T-0252 S1–S4 server and screens on main. S5, S6 not started. This records branch is docs only.
- Next concrete step: when T-0237 slice 2 is merged, read its earned-balance table and public functions, then build S6
  on a fresh branch from main: contract first (a request names its source: the leave type's balance or the time-off
  balance), the submit check reads unexpired minutes on the request's last day, approval consumes them, a policy change
  re-checks pending requests. S5 only after the lawyer answers Q9.
- Server work of this card that IS buildable now, if claude-orch wants it (all on T-0116): q662-5 (re-check pending
  requests when `leave.annual_availability` moves FULL_YEAR → ACCRUED), q662-4 (more DB tests), q662-2 (setting name
  against every ACCRUAL type), the request form's per-type yearly limit read (S4 log).
- Run / open first: `gh pr list --state all --search "T-0237 in:title"`; `backend/crates/attendance/README.md`;
  `backend/crates/leave/src/requests.rs` (`request_balance`).
- Traps / gotchas found: a card header can be days behind its Log; a PR merged locally shows as CLOSED.
