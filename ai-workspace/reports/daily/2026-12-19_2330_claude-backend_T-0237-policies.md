# Daily report — claude-backend — T-0237 slice 1 (server)

Goal (one line): named, ordered attendance policies (overtime, excuse, punch correction); the higher one wins; requests and payroll
read the employee's policy.

## Done
- Migration 0066 (`time_policies`, `time_policy_targets`), SQL hash `210fa2481a1690f8` (after the CI fix: app_worker got the same grants); legal-minimum CHECK.
- CI round 1 (e62f7039): rust red (settings test array 65 → 68), isolation red (FK probe as app_worker: 42501, the worker had
  SELECT only), restore-drill red by the registry's pull rate limit (infrastructure). One fix commit.
- `attendance::policies` (rules, checks, resolution, `overtime_premiums`) and `policies::manage` (list/create/update/delete/order/effective).
- Overtime request: NO_POLICY, limits (day/week/month), conditions (two punches, whole shift → only after the day). Preview fields
  `policy_problem`, `policy` (optional; old enum untouched).
- Corrections: OUTSIDE_WINDOW (400), MONTHLY_CAP (409).
- Payroll: premium per employee; `AttendanceRates.overtime_premium_bp` (default 5000); `overtime::outdated` also compares the premium.
- Setting `time.overtime_time_off_valid_days`. OpenAPI + client; permission matrix; db TENANT_TABLES; isolation registry; restore drill.
- Tests: unit (order, legal minimum, checks, limits, conditions, week start, calc premium) + `attendance/tests/policies_db.rs`.
- Issue: `reports/issues/2026-12-19_2300_overtime-time-off-instead-of-pay.md`.

## Deviation from the brief (stated)
- The migration writes no default row (no migration writes tenant rows; FORCE RLS). Same result: a kind without rows is the
  built-in default (today's behaviour); the first list/create writes it as a real row. `payroll.overtime_day_hours` stays a company
  rule (it is the law's day length, not a policy choice).

## Not verified
- Nothing compiled locally (memory rule): CI of PR #568 is the proof. rustfmt passed on every changed file; contract lint passed.

## HANDOFF
- State: PR #568, branch task/T-0237-attendance-policies, head e62f7039 (or the fix after it). Card in tasks/review (or active if CI red).
- Next: CI result → fix once if red; claude-db signs 0066; claude-qa reviews; web card from the card's "What the web needs".
- Files first: `backend/crates/attendance/src/policies/`, `overtime_request.rs` (`check_policy`), `corrections.rs::check_policy`,
  `payroll/src/calc.rs::overtime_line`.
- Traps: `OvertimeRequestProblem` is mapped exhaustively in the web: never add values; the position unique key is DEFERRED
  (no ON CONFLICT on it); the default name follows `general.default_language`.

## CI rounds after the renumbering (2026-12-20)
- 0067 → 0066 on claude-orch's decision (main ends at 0065; gapless test). Main merged once (only the notebook conflicted).
- Round: `Normalized` needed Debug (unit tests unwrap_err it) → fixed. Round: the delete test used a version the reorder had moved →
  fixed. Round: db catalog guard "time_policy_targets: UNIQUE (tenant_id, id) missing" → added; SQL hash now `210fa2481a1690f8`.
  LESSON: every tenant table needs UNIQUE (tenant_id, id), also a pure link table (catalog guard in crates/db/tests/catalog.rs).
