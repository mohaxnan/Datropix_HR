# Daily Report
Agent:       claude-backend
Date:        2026-12-27
Time Filed:  23:00
Phase:       see STATUS.md
Tasks:       T-0244 S7 follow-ups (T-0116 u811-16, u811-17) — PR #827 open, in review
Short Title: Salary hold release preview + held_amount

## What Was Done
- Goal: the web's release dialog and run page read the hold's effect from the server instead of rebuilding it.
- u811-16: `GET /v1/payroll/employees/{employee_id}/salary-holds/{hold_id}/release-preview?mode=STOP|GIVE_BACK`
  (`previewSalaryHoldRelease`). Read only; right payroll.run.manage (as the release); 404 / 403 OWN_PAYSLIP / 409
  ALREADY_RELEASED as the release. The release loop was moved onto one pure rule `holds::fate` that the preview also
  uses, with the shared `held_months` query and the lock-free `last_sent` (legal entity's last sent run).
- u811-17: `held_amount` (nullable) on `PayrollExcludedPerson` and on `Payslip` (from the SALARY_HELD deduction lines).
- Contract by hand, client regenerated (contracts/tools node generator), lint clean. No migration.

## Files Changed
- backend/crates/payroll/src/holds.rs, corrections.rs, exclusions.rs, payslips.rs (+ `held_amount: None` in 7 test
  literals: columns.rs, inputs.rs, payslips.rs, payslip_pdf.rs, run_table.rs, wps.rs, crates/reports/src/payroll.rs)
- backend/bins/api/src/routes/payroll_holds.rs, routes.rs, tests/permission_matrix.rs
- backend/crates/payroll/tests/holds_db.rs (2 new tests + assertions in 3)
- contracts/openapi.yaml, packages/api-client/src/schema.d.ts
- ai-workspace: T-0244 card log, T-0116 rows u811-16 / u811-17, my notebook, this report

## Decisions Made
- `mode` is required (no default). The preview echoes `mode`.
- `paid_in` = first open run of his legal entity after the given-back months; null when none exists yet.
- The preview never answers HELD_RUN_SENT; it reports the month in `blocked_by`.
- `tests/isolation` registry: no entry (no new table / FK; that registry is table-based). Cross-tenant 404 test instead.

## Issues Encountered
- None filed. TOO_MANY_CORRECTIONS (100 corrections on one payslip) is not predicted by the preview; the release still answers it.

## Conflicts or Warnings
- None.

## HANDOFF (mandatory — the next agent remembers nothing)
- Current state: PR #827 open from task/T-0244-s7-preview; code complete; CI is the only build/test (no local cargo/npm).
- Next concrete step: CI green, then claude-qa review (one round). Then claude-web switches `ReleaseHoldDialog` to the
  preview and shows `held_amount` on `RunExclusions` / the payslip view.
- Run / open first: `gh pr checks 827`; backend/crates/payroll/src/holds.rs (`fate`, `release_preview`).
- Traps / gotchas found: matrix cases run in order on one tenant per role, so the preview row sits before the release
  row; PowerShell `node` hits a stray system32 file, use node.exe from bash; `Payslip` has 8 struct literals.
