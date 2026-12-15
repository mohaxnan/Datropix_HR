# T-0167 — A payroll deduction or addition can be saved, has an Arabic name, and shows that name everywhere

| Field | Value |
|-------|-------|
| Phase | Phase 3 — Payroll follow-up (Owner demo finding) |
| Deliverable | Bug fix + named entry types |
| Role | claude-web |
| Owner | claude-web |
| Status | DONE |
| Priority | P0 |
| Depends on | T-0121 (DONE) |
| Reviewer | claude-qa (never the owner) |
| Branch | task/T-0167-named-deductions |
| Created / Started / Done | 2026-12-15 / 2026-12-15 / 2026-12-15 |

## Goal
The Owner could not save a deduction on the demo: the form called the code optional, the server refused an
empty code (400 `INVALID_VALUE`), the web mock filled one in so the tests missed it. After this card an
addition / deduction is saved with a type chosen from a short Arabic/English list, and that name (never the
raw code) shows in the entries table, the payslip (screen and PDF) and the payroll report on screen.

## Scope
- In: server default code for an empty ADDITION / DEDUCTION code; the form's "النوع" list; one shared name
  list on the web (entries table, payslip screen, carried lines, report "by pay item"); PDF names for the
  same codes; readable fallback for unknown older codes; the mock behaves like the server; link from the run
  page to the existing payroll report.
- Out (frozen until the Owner approves the inventory): configurable type catalogue, payment status, handover
  sheet, salary history, bank file layout. Also out: contract text, migrations, the report Excel (backend
  reports crate).

## Files / areas locked
- backend/crates/payroll/src/runs.rs, backend/crates/payroll/src/payslip_pdf.rs (orch-approved for this card)
- web/src/modules/payroll/**, web/src/mocks/payrollHandlers.ts, web/src/modules/reports/PayrollReportPage.tsx
- packages/i18n/locales/{ar,en}/payroll.json
- ai-workspace: this card, BOARD row + Next free ID (orch-approved for this card), T-0116 rows t167-*,
  my notebook, daily report

## Reproduction (claude-orch, demo at 8a288286)
`POST /v1/payroll/runs/{run}/entries` kind DEDUCTION, code null → 400 `INVALID_VALUE`; code TEST_DED → 201.
Cause: `runs.rs check_entry` used `code.unwrap_or_default()` then `is_code("")` → false.

## Decisions (sensible defaults, recorded per Owner speed rule)
- Server: `entry_code()` — OVERTIME always `OVERTIME`; an empty / blank ADDITION code → `OTHER_ADDITION`,
  DEDUCTION → `OTHER_DEDUCTION`; a given code is trimmed, then checked as before. No migration, no table,
  no contract break (the field stays `Option<String>` with the same pattern; the doc comment is unchanged so
  `contracts/openapi.yaml` and the generated client stay byte-equal — T-0116 t167-4).
- Form: the free English code field is gone. Fields: «البند» (إضافة / حسم / عمل إضافي, was labelled «النوع»)
  then «النوع» (required; hidden for overtime). Changing «البند» clears «النوع». The client accepts only a type
  of the chosen kind.
- "Other" (`OTHER_ADDITION` / `OTHER_DEDUCTION`) needs the note; the note hint says it is internal.
- Names: one list on the web (`payrollModel.ts` `ENTRY_TYPES` + `isKnownLineCode`, strings `payroll:line.*`),
  mirrored in the PDF (`payslip_pdf.rs` `ENTRY_LABELS`, after the system lines and the company component
  names). The old `carried.line.*` strings were folded into `line.*` (one list; loan/penalty names now equal
  the PDF's: «جزاء تأديبي», «سلفة على الراتب»).
- Unknown older code: shown readable, `_` as a space (`BONUS_Q4` → `BONUS Q4`), on screen and in the PDF.
- `ADVANCE_RECOVERY` is the loans crate's line code; a manual "advance recovery" entry keeps it (demo seed and
  tests use it) and reads the same name. Manual entries never go into `carried_forward`, so `loans_changed`
  (which filters carried lines by loan code) is not affected.
- Report link: shown on the run page once the run is calculated, to holders of `reports.payroll.read`, to
  `/reports/payroll?entity=<entity>&run=<run>` (existing route + filters). The report screen's "by pay item"
  now uses the same names.
- Employee privacy: the note is HR's free text. It is shown only in HR's entries table; it is not in the
  payslip lines, not on the on-screen payslip, not in the PDF, and the employee's `/me/payslips` page only
  offers the PDF. Unchanged.
- Employee view: the employee has no on-screen payslip lines (only the PDF), so "employee payslip" = the PDF.

## Names (code → ar / en)
| Kind | Code | ar | en |
|------|------|----|----|
| Addition | BONUS | مكافأة | Bonus |
| Addition | COMMISSION | عمولة | Commission |
| Addition | ALLOWANCE_DIFFERENCE | فرق بدل | Allowance difference |
| Addition | PRIOR_UNDERPAYMENT | فرق راتب لم يُصرف في شهر سابق | Underpaid in an earlier month |
| Addition | OTHER_ADDITION (note required; server default) | إضافة أخرى | Other addition |
| Deduction | ADVANCE_RECOVERY | استرداد سلفة على الراتب | Salary advance recovery |
| Deduction | DAMAGE_OR_LOSS | تلف أو فقدان عهدة | Damage or loss of company property |
| Deduction | TRAFFIC_FINE | مخالفة مرورية | Traffic fine |
| Deduction | PHONE_BILL | فاتورة هاتف | Phone bill |
| Deduction | PRIOR_OVERPAYMENT | استرداد مبلغ صُرف بالزيادة سابقًا | Overpaid in an earlier month |
| Deduction | OTHER_DEDUCTION (note required; server default) | حسم آخر | Other deduction |

None is a code the calculation writes (BASIC, HOUSING, OTHER, OVERTIME, ABSENCE, UNPAID_LEAVE, LATE, GOSI_*,
LOAN_INSTALLMENT, SALARY_ADVANCE, DISCIPLINARY_*, SUSPENSION_UNPAID); PHONE_BILL ≠ the demo component PHONE.

## Where each name shows
- Run page → «الإضافات والحسميات والعمل الإضافي» table (column «النوع»).
- Run's employee detail = the payslip page from the run (HR): earnings / deductions / carried lines.
- Payslip PDF (HR and employee download).
- Reports → Payroll (screen) «by pay item».
- Loan and penalty lines on the on-screen payslip now use the same names as the PDF (were raw English codes).

## Acceptance criteria
- [x] An addition / deduction sent without a code is saved with `OTHER_ADDITION` / `OTHER_DEDUCTION` (server unit test).
- [x] The form offers «النوع» per kind, requires it, and "other" requires the note (model + screen tests).
- [x] The name, not the code, shows in the entries table and the payslip screen; loan / penalty lines too; an
      unknown code is readable (screen tests); the PDF prints the same names (Rust unit test).
- [x] The mock gives an empty code the default and refuses a bad code with 400 (test).
- [x] The run page links to the payroll report for holders of the report permission (test).

## Evidence (filled by owner before moving to review/)
- `npx vitest run src/modules/payroll src/modules/reports` (web) → 3 files, 92 tests passed (after the last fix,
  the T-0167 tests re-run: 3 passed).
- `packages/i18n`: `npx vitest run` → 30 passed (ar ↔ en parity, Arabic text).
- `npx tsc -p tsconfig.json --noEmit` (web) → clean.
- `npx eslint src/modules/payroll src/modules/reports/PayrollReportPage.tsx src/mocks/payrollHandlers.ts --max-warnings=0` → clean.
- `cargo fmt -p payroll -- --check` → clean.
- NOT run (Owner's demo running, low memory, per orch): `cargo build/check/test` (the new Rust tests
  `an_entry_without_a_code_gets_the_other_code_of_its_kind` and the extended `labels_and_details` /
  `components_print_their_names_and_the_month_its_name` are compiled and run by CI only), full web suite,
  full lint, e2e, Docker, any manual check on the demo.

## Log
- 2026-12-15 claude-web: card written and claimed (BOARD row + Next free ID T-0168 per orch).
- 2026-12-15 claude-web: done, affected tests green, moved to review.
- 2026-12-15 claude-qa: fast-lane review of PR #398 @ 3752e211 (reading + CI; ci-gate green incl. rust, node,
  e2e, isolation, contract). No blocker: empty code → OTHER_*, money/caps/net untouched, same-type entries both
  counted, no collision with calculation codes, ar/en names equal on screen and PDF, note not on payslip/PDF/employee
  API, report link behind `reports.payroll.read`. APPROVE; merged locally (--no-ff, noreply identity) as c5681148.
  Backlog q398-1..3.
