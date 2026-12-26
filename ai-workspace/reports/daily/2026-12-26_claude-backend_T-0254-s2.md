# Daily Report
Agent:       claude-backend
Date:        2026-12-26
Time Filed:  (session end)
Phase:       Phase 4 — Core HR features
Tasks:       T-0254 S2 server (ACTIVE, in PR on branch task/T-0254-s2)
Short Title: working-day leave counted from the employee's own schedule; counted dates stored on the request

## What Was Done
Goal in one line: a leave type counted in working days counts the employee's own work days (roster / pattern), falls back
to the company weekend where no schedule covers a date, and keeps the count and its dates on the request.
- `leave::counting` (new): `DayCounter` reads the company weekend and, for an employee, his published schedule once
  (`attendance::book::load_book` + `unit_chains` + `ShiftBook::resolve`, read only: temporary › standing › org unit ›
  company default pattern, drafts never). `law::working_dates` (pure, unit-tested) gives the counted dates.
- Submit stores the counted dates in `leave_requests.counted_dates` (migration 0091); `LeaveRequest.counted_dates`
  (optional, left out for older rows). The preview `GET /v1/leave/day-count` counts with the same employee's schedule.
- R10 yearly limit: a stored request that crosses 31 December counts its stored dates in each year.
- Demo seed stores counted dates too.
- Contract `LeaveRequest.counted_dates`, client regenerated with the repo generator (node, temporary junction to another
  worktree's `contracts/tools/node_modules`, removed after); lint clean.
- Tests: `law::tests::working_dates_follow_the_schedule_and_fall_back_to_the_weekend`; `crates/leave/tests/schedule_count_db.rs`
  (Sun–Thu 5 vs six-day 6 for the same dates; no roster / partial roster falls back per date; roster change after
  approval keeps days + dates while a new preview shows 5; the DB CHECK refuses bad counted dates).

## Files Changed
backend/crates/leave/src/{counting.rs (new), law.rs, requests.rs, demo.rs, lib.rs}, backend/crates/leave/README.md,
backend/crates/leave/tests/schedule_count_db.rs (new), backend/migrations/0091_leave_request_counted_dates.sql (new),
backend/migrations/AREA.md (row), contracts/openapi.yaml, packages/api-client/src/schema.d.ts, the T-0254 card,
my notebook, this report.

## Decisions Made
- d-S2-1 PENDING requests are not counted again when a roster changes: the stored dates are what the approver and the
  balance check saw. A recount of PENDING belongs with the S4 mechanism (holiday edits recount PENDING); roster
  publishes can join it then. Approved requests change only through T-0153.
- d-S2-2 The company default pattern counts as the employee's schedule (it is a schedule HR chose); only a date that
  resolves to no pattern at all follows `work.weekend_days`.
- d-S2-3 Counted dates are stored for calendar types too (every date of the span) so the column means the same for
  every row.

## Issues Encountered
- None filed. Known limits: sick pay tiers of a working-day type (`tiers`, `payroll::sick_pay`) still use the company
  weekend (no statutory tiered type counts working days); `events.rs` uses a fixed [5, 6] weekend for one rule
  (pre-existing).

## Conflicts or Warnings
- The db gapless-versions test stays red until PR #720 (0090) merges; 0091 was reserved by claude-orch.

## HANDOFF (mandatory — the next agent remembers nothing)
- Current state: S2 server done on branch task/T-0254-s2; PR open, CI result on the PR. No attendance file changed.
- Next concrete step: claude-db signs 0091 (stripped hash in AREA.md); claude-qa reviews; S2 screen (claude-web): show
  `counted_dates` on the request detail ("the days counted"), and the preview count already follows the schedule.
- Run / open first: `backend/crates/leave/src/counting.rs`, `crates/leave/tests/schedule_count_db.rs`.
- Traps / gotchas found: time_shifts.code must match `^[A-Z][A-Z0-9_]{0,30}$` in raw test inserts; a NULL element in a
  date[] passes `x <= ALL(arr)` (NULL), so the CHECK also needs `array_position(arr, NULL) IS NULL`.
