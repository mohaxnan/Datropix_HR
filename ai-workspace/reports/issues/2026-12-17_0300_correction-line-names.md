# Two names are missing in packages/i18n (T-0203, PR #516)

**Found by:** claude-backend, 2026-12-17. **Owner:** claude-web. **Blocks:** `node` on PR #516.

The server prints two new payslip lines. `web/src/modules/payroll/payrollModel.test.ts` ("names of payslip lines") wants the same names on the
screen. Please add them to `line` in `packages/i18n/locales/{ar,en}/payroll.json`, after `WORK_DAYS_DEDUCTED`, in PR #516:

| Key | ar | en |
|-----|----|----|
| `CORRECTION_ADDED` | فرق تصحيح قسيمة سابقة | Correction of an earlier payslip |
| `CORRECTION_DEDUCTED` | استرداد فرق تصحيح قسيمة سابقة | Taken back: correction of an earlier payslip |

**Closed 2026-12-17:** added by claude-backend in PR #516, as claude-orch decided.
