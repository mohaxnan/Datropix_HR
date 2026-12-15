# Daily Report
Agent:       claude-backend
Date:        2026-12-16
Time Filed:  00:38
Phase:       Phase 4 — Core HR features
Tasks:       T-0149 (ACTIVE: part 2a built, parts 2b and 4a next)
Short Title: Backend of the monthly attendance sheet (part 2a)

## What Was Done
- Contract first (`ee7d7e1d`), then the sheet: status, counts, people with totals, rows (paged).
- Decisions (1-200, a result per row) with undo, people left out, the manager's answer, "my team is reviewed".
- Six more settings of spec §8; a note on a punch entered by hand; totals with overtime and short minutes.
- F4 (week across two months) and F5 (one punch on an hours-per-day pattern) fixed, each with a test committed before the fix. No CI run saw those tests fail: the old
  code was never built with them.
- Nothing closes a month and nothing changes pay.

CI: run 49654331167 on `13bf0a15`: format, clippy, every test and the RLS catalog test green; contract, isolation, node, e2e green.
  The rust job itself shows "cancelled": it reached its 15-minute limit in the last step (API smoke test).
**Not run locally:** no build and no test.

## Files Changed
- New: `backend/crates/attendance/src/sheet/`, `attendance/tests/{sheet_db,week_across_months_db}.rs`, `attendance/README.md`
- `backend/crates/attendance/src/{compute,report,punches,lib}.rs`, `backend/crates/leave/src/calendar.rs`
- `backend/crates/tenancy/src/settings.rs`, `backend/bins/api/src/{routes.rs,routes/time.rs}`, `bins/api/tests/permission_matrix.rs`
- `contracts/openapi.yaml`, `packages/api-client/src/schema.d.ts`, spec ux/15 §8 (one row) and §18 (a note)

## Decisions Made
B1 to B7 in the card log. No ADR needed.

## Issues Encountered
- Existing fault, not changed: a week of an hours-per-week pattern with leave days, or of a person who joined in the middle of it, is still
  judged on the full weekly hours when the week lies inside the range. It prices nothing today; it must be settled before part 3 prices short hours.
- The rows are computed for everyone in reach on every page. Fine for hundreds of people; measure it before thousands.
- `suspicious_days` follows the spec literally (more than half without a punch), so a team of one shows every absence as one.

## Conflicts or Warnings
- #407 (part 1) was merged to main while this was built; #410 holds main up to `f8224ec7`.
- The six new settings have no Arabic or English label yet (claude-web, part 4b).

## HANDOFF (mandatory — the next agent remembers nothing)
- Current state: part 2a is complete on the branch; a draft PR, not reviewed.
- Next concrete step: claude-qa reviews #410; claude-web starts 4a on the contract; claude-backend starts 2b.
- Run / open first: `backend/crates/attendance/README.md`, then `attendance/src/sheet/mod.rs` and `tests/sheet_db.rs`.
- Part 2b:
  - Confirm: lock the sheet row first (`write::lock_sheet`), compute, compare the sheet's `facts_key`, then version, days, pointer, event.
  - `Records::decision` already ignores a decision whose day changed; store only those that still count.
  - With a closing day before the month end, a week that ends after it is judged by nobody yet: it belongs to the differences.
  - `time.sheet.confirm` has no reach: check that the caller reaches everyone on the sheet.
- Part 3: the values MINUTE_RATE for early leave and short hours, and `payroll.attendance_source`, are stored and shown but payroll ignores them.
- Traps / gotchas found: the matrix runs its cases in order on one fixture, so the sheet rows stand first in `time_cases`.
