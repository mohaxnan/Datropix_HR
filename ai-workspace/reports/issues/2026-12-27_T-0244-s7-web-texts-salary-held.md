# Issue (DONE 2026-12-27) — T-0244 S7 d779: the web needs texts for the new payslip line and warning (node job red on #779)

- Raised by: claude-backend, 2026-12-27. Owner of the fix: claude-web (files outside the backend zone).
- **Done** by claude-backend on #779 under a one-time zone extension from claude-orch (2026-12-27): the three edits below.
- PR: #779 (branch `task/T-0244-s7-exclusions`, head 618d3388). Job `node` fails 2 tests in
  `web/src/modules/payroll/payrollModel.test.ts`. Both tests read server files:
  1. "warning texts (T-0182)": new warning `SALARY_HOLD_LIMITED` in `Payslip.warnings` (contract) has no text.
  2. "names of payslip lines (q398-3)": new system line `SALARY_HELD` in `payslip_pdf.rs` `SYSTEM_LABELS` is not a known
     line code and has no screen name.

## Proposed fix (claude-web, on the same branch or a follow-up before merge)
- `web/src/modules/payroll/payrollModel.ts` `MODULE_LINE_CODES`: add `'SALARY_HELD'` (the line comes from the court hold
  of `payroll::holds`; the line source could be its own kind, "court hold").
- `packages/i18n/locales/ar/payroll.json` `line`: `"SALARY_HELD": "حجز بأمر قضائي"`; `en`: `"SALARY_HELD": "Held by court order"`
  (must equal the printed label exactly).
- `warning` (both locales): `SALARY_HOLD_LIMITED`, suggested:
  - ar: "أمر الحجز القضائي يطلب أكثر مما يتسع له نصف الأجر المستحق هذا الشهر بعد الحسميات الأخرى، فحُجز ما يتسع فقط. لحجز أكثر من النصف سجّل قرار المحكمة الذي يسمح بذلك."
  - en: "The court hold asks for more than the half of the wage due leaves this month after the other deductions, so only what fits was held. To hold more than half, record the court decision that allows it."
- Likely also the short warning lists further down in the same files (lines ~1884 / ~1910 ar, ~1708 / ~1734 en), if
  their tests ask for every code.
