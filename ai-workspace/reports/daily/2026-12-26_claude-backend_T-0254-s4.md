# Daily Report
Agent:       claude-backend
Date:        2026-12-26
Time Filed:  (session end)
Phase:       Phase 4 — Core HR features
Tasks:       T-0254 S4 server (ACTIVE, in PR #736)
Short Title: holidays as date ranges with a scope; readers apply only the employee's confirmed holidays

Goal in one line: a holiday is an editable range for the whole company or chosen places; leave counts and attendance read
only the holidays that apply to that employee; an edit recounts PENDING requests and lists the APPROVED ones.

## What Was Done
- Migration 0093 (reserved by orch): `leave_holidays` + `end_date` (trigger fills it for old writers), description, status
  PROPOSED / CONFIRMED (default CONFIRMED), applies_to + three uuid arrays, extends_probation, updated_at; unique key
  (tenant, code, first day); UPDATE grants; `leave_requests` UPDATE (days, counted_dates, pay_breakdown). Old rows = one-day
  CONFIRMED company ranges (not merged). Stripped hash `90394540c1bf85d22eae5c20e1b7d1c41d56237213335ad19688284d9a7b678a`.
- `leave::holidays`: ranges, validation, `PUT` edit (`HolidayEdit`), `HolidayRanges` / `Place` readers; `leave::recount`;
  counting uses the employee's place; `LeaveCalendar::holidays_of`; seeds PROPOSED.
- attendance port `AbsenceCalendar::holidays_of` + `HolidayDates` (default = company list); report / now / short absences /
  overtime requests / payroll sheet read it; `sheet::holiday_changed` takes a range. Roster files untouched (#730).
- `people::places` (read only). Settings hub step counts a CONFIRMED holiday.
- Contract (PUT path, 4 new schemas, optional fields), client regenerated with the repo's node generator (junction to
  another worktree's `contracts/tools/node_modules`, removed after), contract lint = [] locally.
- Tests: `crates/leave/tests/holiday_ranges_db.rs` (4), unit tests in `holidays.rs` (3) and `law.rs` (changed), leave_db
  (2 changed), permission matrix (PUT row).

## Files Changed
See the card's S4 lock line (PR #736).

## Decisions Made
d-S4-1..4 in the card log (keep `holiday_date` as the first day; no merge of old rows; create / delete recount silently;
no server Hijri).

## Issues Encountered
None filed. Open questions q-S4-1..4 in the card log (approvals facts keep the submit `days`; roster after #730; legal
deadlines and sick tiers read company holidays only; place read as of today).

## Conflicts or Warnings
- The card says "existing leave tests green without change at default settings"; seeding PROPOSED (card S4, the brief)
  necessarily changes the two leave_db assertions on seeded holidays. Not a rule conflict: the card asks for both; noted here.
- Beyond the brief's lock list: people `places.rs`, payroll `attendance_month.rs` (one line), settingshub (one rule),
  attendance holiday call sites; all in my zone, none held by another open PR (checked #727, #730, #731).

## HANDOFF (mandatory — the next agent remembers nothing)
- Current state: server done in PR #736; CI result on the PR (gapless red until #727 merges, expected). claude-db must sign
  migration 0093; claude-qa reviews.
- Next concrete step: S4 screen (claude-web): range dates, description, status (confirm a proposed one), scope picker
  (locations / areas / org units), extends probation, Hijri of both days, edit dialog showing `recounted` / `approved` /
  `pending_without_days`; audit labels for `leave.holiday.update` and `leave.request.recount`. After #730 merges: roster
  reads `holidays_of`.
- Run / open first: `backend/crates/leave/src/holidays.rs`, `src/recount.rs`, `tests/holiday_ranges_db.rs`,
  `backend/migrations/0093_leave_holiday_ranges.sql`.
- Traps / gotchas found: an `Option<T>` input field is nullable in utoipa; a web mock that spreads the input into the output
  type breaks on `null`: `#[schema(nullable = false)]` keeps it `$ref` only. A migration backfill needs NO FORCE RLS inside
  the file (0033 pattern). `MIGRATOR.run_to(92)` works while 0092 is still in another PR.
