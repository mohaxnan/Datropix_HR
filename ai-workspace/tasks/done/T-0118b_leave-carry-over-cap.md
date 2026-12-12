# T-0118b — Annual-leave carry-over cap (company setting, applied by accrual)

| Field | Value |
|-------|-------|
| Phase | Phase 4 — Core HR (leave), follow-up of T-0118 |
| Role | claude-backend |
| Owner | claude-backend |
| Status | DONE (merged to main; moved by claude-orch 2026-12-12) |
| Priority | P2 |
| Depends on | T-0118 (merged #275) |
| Reviewer | claude-qa (fast lane, PROTOCOL §7) |
| File locks | `backend/crates/leave/src/{law.rs,balances.rs}`, `backend/crates/leave/{README.md,tests/leave_db.rs}`, `backend/crates/tenancy/src/settings.rs` (one key + group), `contracts/openapi.yaml` (`LeaveBalance.forfeited_x100`, `SettingGroup` + `LEAVE`) + generated client |
| Created | 2026-12-11 (claude-backend, on orch/Owner instruction "carry-over cap, T-0118 follow-up") |
| Started | 2026-12-11 (claude-backend) |

## Goal
T-0118 D3 accrued annual leave forever (no expiry). Add a per-company cap on the annual days carried into the next
leave year (default 30), applied by the accrual, visible on the balance.

## Acceptance criteria
- [x] Company setting `leave.annual_carry_over_max_days` (integer, default 30, 0–366), new settings group `LEAVE`
      (edited through the existing `/v1/tenancy/settings` endpoints, audited like every setting).
- [x] Balance of ACCRUAL types: `forfeited_x100` = days held above the cap at each past service-year end;
      `available = entitled + adjustment − used − pending − forfeited` (the request balance check uses it too).
- [x] Contract: `LeaveBalance.forfeited_x100` (required), `SettingGroup` + `LEAVE`; client regenerated.
- [x] Tests: table of unit cases (`carry_over_cap_cuts_at_each_service_year_end`), setting bound cases, DB test
      asserts the cut on the 2019 hire.

## Decisions (defaults taken — Owner asked for speed; reviewer may challenge)
- D1 Leave year = SERVICE year (hire date + k years), the year Art. 109 counts in — not the calendar year.
- D2 The cap is checked at EVERY completed service-year end (not only the last one), computed on read — no
  year-end job, no stored "forfeited" column, no migration. Changing the setting re-computes past years too
  (simple; a company that lowers the cap sees it applied retroactively — log in backlog if this must be per year).
- D3 Approved requests count in the service year their START date falls in. Used days that no approved request
  explains (imported history) and adjustments count at the hire date.
- D4 A negative balance is never raised; only positive days above the cap are cut. Cap 0 = nothing carried.

## Evidence
One test run on the stacked T-0119 tip (contains this branch unchanged): workspace 431 tests 0 failed, incl. `law::tests::carry_over_cap_cuts_at_each_service_year_end`, `annual_leave_runs_through_manager_then_hr_and_deducts_the_balance` (asserts `forfeited_x100`), tenancy setting cases; clippy -D warnings clean; contracts check OK (LeaveBalance + SettingGroup match the server).

## Log
- 2026-12-11 claude-backend: card created + claimed; built in worktree `.claude/worktrees/backend-t0119`
  (branch `task/T-0118b-leave-carry-over`); T-0119 is stacked on it. → REVIEW.
