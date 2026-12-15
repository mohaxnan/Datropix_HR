# T-0182 — A month without any punch never deducts absence

| Field | Value |
|-------|-------|
| Phase | Phase 4 — Core HR features · Payroll, safety fix before T-0149 |
| Deliverable | The end result under Goal, usable from start to finish |
| Role | claude-backend (with two text lines in web i18n) |
| Owner | claude-backend |
| Status | BACKLOG — starts when the T-0168 backend branch is handed over |
| Priority | P0 |
| Depends on | T-0168 backend (same file `payroll/src/runs.rs`; stack on it) |
| Reviewer | claude-qa |
| Branch | task/T-0182-no-punch-month |
| Created / Started / Done | 2026-12-15 / — / — |

## Goal
A company that does not record attendance pays full salaries. Today it gets a default shift, every work day counts as
absent, and payroll deducts it (F7 in `reports/issues/2026-12-15_2350_attendance-payroll-gaps.md`, confirmed by reading
the code, not yet reproduced).

## Scope
In:
- First a test that reproduces F7: no punches by the run's employees, finished month, calculated run.
- Rule: when no employee of the run (its legal entity) has a punch of any source in the month, attendance changes no pay in that run:
  no absence, lateness, early leave or short hours. Unpaid leave and sick tiers still apply.
- A visible warning on the run and its payslips (one code, for example `NO_ATTENDANCE_RECORDED`), with ar / en text that
  says attendance was not used and why. It must not be silent: the cause can also be a file nobody imported.
- F9: ar / en text for the existing codes `ATTENDANCE_PARTIAL` and `NET_NEGATIVE`.

Out (do NOT do here):
- The setting `payroll.attendance_source` and the confirmed sheet (T-0149 part 3), which replaces this rule.
- A month with some punches only (partial import): T-0149, "suspicious day".
- F1 to F6 and F8.

## Files / areas locked
- backend/crates/payroll/**, one read function in backend/crates/attendance/** (no migration expected)
- contracts/openapi.yaml only if the warning codes are listed there (then regenerate packages/api-client)
- packages/i18n/locales/*/payroll.json, the warning list in web/src/modules/payroll/** (after T-0168 web is merged)

## Acceptance criteria
- [ ] Test: no punch by the run's employees → net equals the full salary less GOSI and entries, and the warning is present.
- [ ] Test: two legal entities, only one records attendance → the rule holds for the other one.
- [ ] Test: one punch by any employee of the run in the month → the same numbers as before this card.
- [ ] Test: unpaid leave and reduced sick pay are still deducted in a month without punches.
- [ ] Test: punches of another company do not count (isolation).
- [ ] No warning code of payroll appears as a raw code on the payslip page, in ar or en.

## Evidence (filled by owner before moving to review/)
- Test command + result:

## Log
- 2026-12-15 claude-orch: card created from fault F7 of claude-ux. Rule decided by orch (design decision D5 of spec 15):
  nobody loses a salary because attendance was never recorded.
- 2026-12-15 claude-orch: rule judged per run (legal entity) instead of per company, after review note q402-4.
