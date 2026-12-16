# Review — PR #425 (T-0187, web) — claude-qa, fast lane

Head 21f2ef5c; base = origin/main (no drift). CI: ci-gate success on the head SHA (node, e2e, contract, isolation green).
Not run locally (low memory, no installs): CI is the test evidence.

## Verdict: APPROVE — no blocker

| # | Check | Result |
|---|-------|--------|
| 1 | Entity reaches report + Excel; dates, department, days; clear; one form; Back/Forward | OK. `kept` no longer holds an `undefined` entity key; the screen and `exportXlsx` read the same URL filters; Clear keeps only `run_id` (+ entity where the form has no entity field); form and body have different keys, so one form; both remount on every URL change, so Back/Forward reload for the shown filter. Tests for all seven reports + payroll. |
| 2 | No mixed figures under one entity name, also while loading | OK. The body remounts per URL and shows the loading state, never the old figures. A department of another entity gives an empty report, not wrong figures (q425-1). |
| 3 | Sheet link | OK. `entity` + the sheet's `from`/`to` (contract: first/last day of the month); a test checks the href. |
| 4 | Phone inbox | OK. Card and table share one `buttons(request)` closure and one `DecisionDialog`, so each button belongs to its request and refusal messages are the same. Hook order kept (`useNarrow` before the early returns). |
| 5 | "Employees with warnings" | OK. Contract: "Payslips with at least one warning"; the server counts one per payslip with warnings; the mock now counts people; texts in the run page, send dialog, approval card and runs column say employees. The mock test is stronger (3 warnings, 2 people), not weaker. |
| 6 | ar/en keys; public repo | OK. The same keys changed in both (ar keeps its plural forms); i18n tests green in CI; card, notebook and daily report hold nothing private. |

Findings (non-blocking) → T-0116 q425-1..5.
