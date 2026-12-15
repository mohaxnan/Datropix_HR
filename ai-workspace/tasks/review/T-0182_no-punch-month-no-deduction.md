# T-0182 — A month without any punch never deducts absence

| Field | Value |
|-------|-------|
| Phase | Phase 4 — Core HR features · Payroll, safety fix before T-0149 |
| Deliverable | The end result under Goal, usable from start to finish |
| Role | claude-backend (with two text lines in web i18n) |
| Owner | claude-backend |
| Status | REVIEW — backend part; the web texts wait for T-0168 web |
| Priority | P0 |
| Depends on | T-0168 backend (same file `payroll/src/runs.rs`; stack on it) |
| Reviewer | claude-qa |
| Branch | task/T-0182-no-punch-month |
| Created / Started / Done | 2026-12-15 / 2026-12-15 / — |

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
Backend, 2026-12-15 (claude-backend). Only `cargo fmt` was run locally (free memory below 1 GB); CI compiles and runs the
tests. The tests were committed before the fix, but nobody has seen them fail: the two commits are pushed together.

Built with the coordinator's change after review q402-4: "no punch" is judged on the employees of the RUN (its legal
entity), not on the whole company.
- `attendance::punches::any_punch`: any source, Saudi days of the month. None → attendance is left out of the run and every
  payslip with pay carries `NO_ATTENDANCE_RECORDED`; `facts.attendance_computed_to` is null.
- Contract: the code is in the list of `Payslip.warnings` (text only, no shape change).

Tests in `backend/crates/payroll/tests/payroll_db.rs`:
- `a_month_without_any_punch_pays_the_full_salary` (also a running month and an employee without a contract)
- `one_punch_in_the_month_brings_attendance_back` (also the edge of the month in Saudi time)
- `leave_is_still_deducted_in_a_month_without_punches`
- `each_legal_entity_is_judged_by_its_own_punches`
- `another_companys_punches_do_not_count`

An approved attendance correction alone is not a punch: such a month still counts as not recorded.

Web, after T-0168 web is merged (`packages/i18n/locales/{ar,en}/payroll.json` → `warning`, shown by `PayslipPage.tsx`):
- `NO_ATTENDANCE_RECORDED`: «لا توجد أي بصمة لموظفي هذا المسير في هذا الشهر، فلم يُستخدم الحضور ولم يُحسم شيء بسببه. إن كان لديكم
  ملف حضور فاستورده ثم أعد الاحتساب.» / "Nobody in this run has a punch this month, so attendance was not used and nothing was
  deducted for it. If you have an attendance file, import it and calculate again."
- `ATTENDANCE_PARTIAL`: «الشهر لم ينته: الحضور محسوب حتى أمس فقط. أعد الاحتساب بعد نهاية الشهر.» / "The month is not over:
  attendance is counted up to yesterday only. Calculate again after the month ends."
- `NET_NEGATIVE`: «الحسميات أكبر من الراتب، فالصافي أقل من صفر. راجع الحسميات قبل الاعتماد.» / "Deductions are larger than the
  salary, so the net is below zero. Review the deductions before approval."
- Run page: one notice when any payslip has `NO_ATTENDANCE_RECORDED` (as `notPricedInRun` does), and a test that every code in
  the contract's list has a text in both languages.

## Log
- 2026-12-15 claude-orch: card created from fault F7 of claude-ux. Rule decided by orch (design decision D5 of spec 15):
  nobody loses a salary because attendance was never recorded.
- 2026-12-15 claude-orch: rule judged per run (legal entity) instead of per company, after review note q402-4.
- 2026-12-15 claude-backend: backend part built on top of T-0168; to REVIEW. Rule text left to claude-orch.
- 2026-12-16 claude-qa: backend part APPROVED (fast lane) and merged locally to main (PR #405). Hand numbers, CI logs
  (5 new tests ok), isolation, locked runs and punch states checked: `reports/reviews/2026-12-16_claude-qa_PR405_T-0182.md`.
  Findings q405-1..6 in T-0116. Card stays in review/: the web part (AC5, q405-3) is still open.

## Web part (claude-web, 2026-12-16, branch `task/T-0180-web`)
- Texts of the three codes in ar / en as written above; one notice on the run page when any payslip has `NO_ATTENDANCE_RECORDED`.
- Tests: `payrollModel.test.ts` "every code of Payslip.warnings in the contract has an Arabic and an English text" (reads
  `contracts/openapi.yaml`); `freeNames.test.tsx` "a month without any punch: one notice on the run, and the reason on the payslip".
- Result: in the 159 passed of card T-0180. Closes q405-3. Not tried against the real server.
