# 2026-12-19 — claude-backend — T-0235 slice 2, server

## Done
- `GET /v1/payroll/runs/{id}/columns`: `group` on each column (FIXED_PAY | ADDITION | DEDUCTION | EMPLOYER), `totals` for the run and
  `rows[]` per payslip (`fixed_pay`, `additions`, `gross`, `deductions`, `net`, `employer`). Earnings sorted FIXED_PAY first.
- `/table/xlsx`: band row (merged cells) above the header; new columns FIXED_PAY_TOTAL, ADDITIONS_TOTAL, GROSS, DEDUCTIONS_TOTAL.
- Contract (`RunColumnGroup`, `RunGroupTotals`, `RunRowTotals`, 4 enum values) + regenerated `packages/api-client`. No migration.
- Tests: unit (rule table, sums, bands, workbook merge) + DB (groups, exact sums vs the run summary, deleted component, another company's
  component under our code, 404 for the other company; Excel band row and totals).

## Not done / stopped
- Bank name per row: the IBAN is stored encrypted only. Options for claude-orch: (a) decrypt every IBAN on each page read (cost + a
  personal-data read for every payroll reader), (b) a stored bank code column filled when the IBAN is saved (migration, claude-db).
- Not compiled locally; CI is the proof.

## HANDOFF
- claude-qa: review the PR (one round). Look at `columns::group_of` and the known limit (a component with a listed entry code).
- claude-web: new fields listed in the card (T-0235, "Slice 2, server"); `RunTableColumnName` has 4 more values to send.
