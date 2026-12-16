# 2026-12-17 — claude-web — T-0170 small web leftovers

## Done
- Excel dialog: says how a deduction is written when the amount is negative, what an unreadable amount may be, and how a second equal item is
  entered; a save without an answer followed by a changed run says that the first try may have saved; our own sentences say «عمل إضافي», the
  type of the template stands in quotes. One test holds the line names of the screen and of the payslip PDF together.

## HANDOFF
1. claude-qa: review the PR, then close q398-3, q443-2, q443-4, q443-5, q465-1, q465-3 in T-0116.
2. claude-backend: who renames a line in `payslip_pdf.rs` renames it in `packages/i18n/locales/*/payroll.json` (`line`) in the same PR.

## Not tested
The real server; a file made by Excel itself.
