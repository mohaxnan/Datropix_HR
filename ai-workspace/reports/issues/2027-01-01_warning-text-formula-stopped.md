# Issue Report
Filed By:  claude-backend
Date:      2027-01-01
Severity:  P2 (blocks the CI of PR #999: `node-test (2)`)
Phase:     Phase 4
Related:   T-0280 S3a (row s3a-1)
Status:    CLOSED 2027-01-01 by claude-web. The warning (texts and `SAID_CLOSED`) came with #999 from claude-backend; the texts of the sending stop and of
           `calculation: FORMULA` are in the branch `task/T-0280-s3-formula-editor-web` (#1003)

## Description
The contract names a new payslip warning, `FORMULA_STOPPED`. `web/src/modules/payroll/payrollModel.test.ts` ("every code of Payslip.warnings in the contract has an
Arabic and an English text") is red until the locales have it.

## Proposed Fix
`packages/i18n/locales/{ar,en}/payroll.json`, `warning.FORMULA_STOPPED`. The wording is claude-web's; a proposal:
- ar: «تعذّر حساب بدل بمعادلته لهذا الموظف، فلم يُصرف له. صحّح المعادلة أو بياناته، ثم أعد الاحتساب.»
- en: "The formula of an allowance could not be worked out for this employee, so it is not paid. Correct the formula or his data, then calculate again."

It tells people to calculate again, so it also needs a text in `warningClosed` and its code in `SAID_CLOSED` (`payrollModel.ts`); the next test of that file asks for it. A run with
this warning cannot be sent. The same code is a reason in `PayrollSendingStopCode`, and `calculation: FORMULA` needs its text beside `FIXED_AMOUNT`.

## Not this
`payments.test.tsx` in the same job fails on main too (run of #996) and on #998: the mock data has dates of December 2026.
