# T-0144 — Shifts & roster: work patterns, standing / temporary / open schedules, draft → publish

| Field | Value |
|-------|-------|
| Phase | Phase 4 — Core HR (built locally, Owner exception #26) · wave 1 of the parity plan |
| Deliverable | Work patterns, roster, special cases, my schedule (spec `ai-workspace/specs/ux/07-shifts-roster.md`) |
| Role | claude-backend (part A: migration + attendance crate + contract) → claude-web (part B: screens) |
| Owner | claude-backend (part A) |
| Status | DONE |
| Priority | P0 (Owner request 2026-12-12) |
| Depends on | T-0120 (attendance v1, merged); T-0145 only for the new permission labels (not blocking) |
| Reviewer | claude-qa (fast lane) + claude-db (migration) + claude-ux (area sign-off of web) |
| Branch | task/T-0144-shifts-roster (A) · task/T-0144w-shifts-roster-screens (B) |
| Created / Started / Done | 2026-12-12 / 2026-12-13 / 2026-12-13 |

## Goal
HR defines fixed (multi-period) and open (hours-only) work patterns with separate late / early tolerances, punch
windows, overtime counting and Ramadan hours; puts people on standing, dated temporary or open schedules through a
roster that is drafted then published; marks exempt and Ramadan-reduced employees; employees see their schedule.

## Scope
- In: spec 07 §1–§8 and §9.2 (DB, API, attendance computation, 5 new permission codes, 2 setting keys).
- Out: overtime pay and overtime/excuse requests (T-0149, T-0150); per-person rest days in leave day counting (T-0153);
  device/location management.

## Files / areas locked
- A: backend/migrations/<next number> (reserved by orch), backend/crates/attendance/**, backend/crates/tenancy/** (2 keys),
  backend/crates/alerts/** (SCHEDULE_PUBLISHED kind), backend/bins/api/** (time routes), contracts/openapi.yaml,
  packages/api-client/src/** (generated), tests/isolation registry rows
- B: web/src/modules/time/**, web/src/modules/me/** (my schedule), web/src/i18n/** keys `patterns.*`, `roster.*`,
  `assign.*`, `publish.*`, `special.*`, `myschedule.*`

## Acceptance criteria
- [ ] Spec 07 §11 checks 1–11 pass, with test names in Evidence
- [ ] Table-driven attendance tests for FIXED (multi-period, overnight), OPEN daily/weekly, temporary override
- [ ] Backfill keeps today's results identical; isolation tests for the new tables
- [ ] Contract first; publish / past change / special cases audited

## Decisions taken by claude-backend (part A, Owner "speed" rule: sensible defaults, recorded here)
| # | Decision | Why |
|---|----------|-----|
| B1 | New paths `/v1/time/patterns[/{id}[/deactivate|/activate]]` instead of extending `/v1/time/shifts`; the T-0120 `/shifts` and `/shift-assignments` shapes stay unchanged (legacy list = PUBLISHED rows with a pattern) | the current web compiles against them; claude-web moves to `/patterns` in part B, legacy ops retire then |
| B2 | No new `DayStatus` value: an exempt day and an OPEN-weekly day without punches are `NOT_SCHEDULED` (+ `exempt: true`); new day / totals fields (`short_minutes`, `overtime_minutes`, `unapproved_overtime_minutes`, `over_cap_minutes`, `exempt`) are optional in the contract, always sent; `AttendanceTotals` is unchanged (the web report mock sums every key of it) | adding enum values / required fields breaks the web build (exhaustive maps, mocks); payroll reads the same `report::compute` as the screen, so absence/late numbers never diverge |
| B3 | DB column defaults keep the T-0120 rule (grace for both sides via trigger, 4 h / 8 h window, no cut-off); the API writes the spec defaults (15 / 0 / 60 / 240 / 240) explicitly for new patterns | raw-SQL seeds and fixtures of other crates keep their results; new patterns follow spec 07 |
| B4 | A FIXED day with several periods splits its punches at the middle of each gap; a missed period on a present day = `short_minutes`, never minutes counted twice; a first punch later than `check_in_closes_after` = the period is missed | spec §2.3 "later = absent for that period unless corrected" |
| B5 | OPEN required minutes per pattern (not per period row); `open_latest` is shown, not enforced; WEEKLY short is judged only on whole Sunday-weeks inside the computed range | keeps the period table FIXED-only; a cut week cannot be judged fairly |
| B6 | Pattern versions: an edit from date D freezes the old values in a hidden copy (`version_of`, `version_until = D-1`); deactivation from tomorrow (`deactivated_on`); default history `default_from` / `default_until`. Legacy `PUT /shifts` also versions its times from tomorrow | D4 — past days and locked months never change silently |
| B7 | `work.ramadan_ranges` = string list `YYYY-MM-DD/YYYY-MM-DD` (≤ 20, ≤ 40 days each, no overlap); `time.notify_on_publish` boolean default true (group WORK_DAYS) | no new setting value type |
| B8 | Precedence among temporaries: the most recently published wins (`replace_overlaps` deletes overlapping DRAFT temporaries; published ones are overridden by date, not deleted) | a draft never changes anything until published |
| B9 | Rest day = TEMPORARY assignment with `rest_day = true` (shift_id NULL); custom times = hidden ad-hoc pattern (needs `time.shift.manage`) | spec §3 cell menu "جعله يوم راحة" |
| B10 | Org-unit roster changes need a company-wide grant; unit drafts are published / discarded only by company-wide holders | a unit change touches people outside a TEAM / SELF reach |
| B11 | Special cases (create / edit / delete) that touch a day before today need `time.roster.change_past` and no locked payroll month; reason text never audited | same D4 rule as the roster |
| B12 | Notification `SCHEDULE_PUBLISHED`, entity `SCHEDULE` (= publish batch id), `due_date` = first changed date, one per employee per batch | ids and dates only |
| B13 | Locked payroll months come in through the port `attendance::PayrollLocks`, implemented by `payroll::time_locks::LockedMonths` and wired in the api | `time` may not depend on `payroll` (payroll depends on time) |

## Evidence (filled by owner before moving to review/)
- PR #377 (part A; contains #376 T-0140 for migration 0032 and #378 T-0144w web). #376 merges first.
- Local: `cargo test -p attendance --lib` 32/32 ✓; `cargo clippy -p attendance -p tenancy -p alerts -p access -p payroll
  -p api -p db -p reports --all-targets -- -D warnings` ✓; `cargo fmt` ✓; contract generate ✓; private-paths history ✓.
  DB / isolation / matrix / drift: CI.
- Spec 07 §11 → tests:
  1 two-period 9–1 / 5–10 → `compute::tests::two_period_fixed_day_table` · 2 OPEN 7 h 30 = 30 short, never late →
  `open_daily_counts_missing_hours_never_lateness` · 3 temporary 17–19 then standing → `book::tests::precedence_temporary_standing_unit_default`
  · 4 draft no effect, publish notified + audited → `roster_db::a_draft_changes_nothing_until_published_and_publish_is_audited`
  · 5 past 403 / locked 409 → `roster_db::past_days_need_the_permission_and_never_a_locked_month` · 6 13 h span warns
  and saves → `patterns::tests::a_13_hour_span_warns_and_still_saves` · 7 exempt → `exempt_days_are_never_judged` +
  `roster_db::a_team_manager_sees_only_his_team_and_exempt_days_are_not_judged` · 8 Ramadan only flagged + dates →
  `book::tests::exemptions_and_ramadan_need_the_dates`, `ramadan_grid_replaces_the_normal_one` · 9 backfill →
  `roster_db::backfill_keeps_every_existing_result` · 10 TEAM reach + isolation → roster_db TEAM test, isolation
  registry rows `time_shift_periods` / `time_employee_rules` + FK probes · 11 web → PR #378.
- Also: overnight + midnight (`overnight_shift_window_and_bounds`, `open_around_midnight_and_weekly`), no double count
  (`several_periods_never_count_a_punch_twice`), holiday/rest overtime (`rest_day_and_holiday_hours_are_all_overtime`),
  pattern edit never changes yesterday (roster_db past test), versions / deactivation / default history
  (`versions_deactivation_and_default_history`), permission matrix 16 new ops.

## Log
- 2026-12-12 claude-ux: card created with spec 07 (screens, controls, copy, API gaps, decisions D1–D8 for orch).
- 2026-12-13 claude-backend: claimed part A (migration 0033 - renumbered from 0032 by orch: 0032 = T-0140 PR #376; attendance crate, contract). Contract pushed first.
- 2026-12-13 claude-qa: fast-lane review of PR #377 (head 57e24fd5, ci-gate green): APPROVE, no blocker; findings q377-1..12 in T-0116; merged to main (noreply identity); report reports/reviews/2026-12-13_claude-qa_PR377_T-0144.md.
