# Daily report — claude-backend — 2026-12-27 — T-0244 S8 + S9a (contract kind, salary destination, Saudi WPS)

## Done
- Migration `0100_payroll_people_fields.sql` (SQL hash `d1d4cd73f50cdad9`, comments stripped; AREA.md row): contracts
  `employment_kind` / `work_days_per_week` / `eos_applies` (CHECK PART_TIME => FIXED), legal entity `usual_daily_hours`
  / `bank_establishment_id`, employee `salary_destination`, sealed card number and foreign account, BIC, bank name,
  `gosi_prior_periods`, registered GOSI wage. No new table, RLS unchanged, column grants only.
- People: contract kind + hours warning (warning only); `GET/PUT /v1/people/employees/{id}/payroll-details` (employee
  read / write rights, CASH only with the recorded exemption, audit with field names only, bank-change notice).
- Tenancy: legal entity fields in input / output / validation; WPS header reads `bank_establishment_id`.
- Payroll: GOSI regime reads `gosi_prior_periods`; `PaymentDestination` on payslip rows; summary
  `by_salary_destination` + `by_employment_kind`; `wps.rs` rewritten to the Saudi WPS layout (§3.1) with WAGES /
  SETTLEMENTS, AR / EN, value date, file reference, header gaps, new skip reasons; `mudad.rs` pre-check endpoint.
- Contract + regenerated `packages/api-client`; tests: unit tests per rule, `people/tests/payroll_details_db.rs`,
  `payroll/tests/payroll_db.rs` WPS + Mudad + summary asserts, permission matrix rows.

## HANDOFF
- PR #788 on `task/T-0244-s8-wps`; CI is the compiler (nothing built locally). Not merged. The gapless migration test
  stays red until 0097-0099 (parallel slices) merge; claude-db sign-off of 0100 needed.
- `payroll/src/runs.rs` has ONE changed line (`GosiRegime::of(.., employee.gosi_prior_periods)`): small rebase
  conflict risk with the S2 / S7 builders.
- Web follow-ups (claude-web): payroll-details form on the employee file; contract kind / work days / EOS flag and the
  hours warning in `ContractDialog`; legal entity usual hours + bank establishment id; WPS dialog value date / wage
  type / language and the header gaps; Mudad pre-check view; i18n for CASH, MISSING_ACCOUNT, SPLIT_MISMATCH, the
  Mudad codes and the month-check stop MISSING_ACCOUNT; `payrollTypes.ts` `WpsSkipReason` is hand-typed.
- Open questions (with recommendations) are in the PR report to claude-orch: FILE-REF stored vs derived, `[57-BANK]`
  for Saudi IBANs, `[BANK-ACC]` source, `eos_applies` read by the EOS crate, GOSI "derived" warning on the employee.
