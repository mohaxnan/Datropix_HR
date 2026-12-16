# Review — PR #417 T-0184 display faults of the payroll demo walk (web)

Reviewer: claude-qa · 2026-12-16 · fast lane (PROTOCOL §7) · head dc4e44d7 · verdict **APPROVE**, merged locally (b3493c73)

## Evidence
- CI run 49685510474 on dc4e44d7: ci-gate, node (65 files; requestFacts 21, payroll 23, myPermissions 6 tests), e2e, contract,
  isolation, rust green. Not run locally (low memory).
- Fact keys and code lists compared with the eight backend `submit_in` calls (payroll runs, loans, loan changes, discipline, eos,
  letters, leave, attendance corrections) and the enums behind them: same names, same types (halalas as integers, month
  `YYYY-MM`, codes). Test fixtures use the same shapes.
- ar/en locale key sets compared (plural suffixes folded): identical.
- Trial merge with origin/main (2e371a32, #418 backend + doc-only schema text): clean, no web/i18n overlap.

## Checks
1. Money: halalas → riyals only in `formatSar`/`Sar`; facts keep halalas, nothing divides twice. The approval card takes gross and
   deductions from the run only when it is the run of this request, else shows the request's own month/employees/net with a notice.
   Without `payroll.run.read` no run is fetched; unknown facts are counted, never printed.
2. Send confirmation: figures of the loaded run (same id); cancel only closes the dialog; a refused send stays in the dialog; an
   ENTRIES_CHANGED refusal is said under the buttons, takes the focus. "Rejected or cancelled reopens the run" is true (decision.rs).
3. «الموافقات» for an employee-only menu appears only when `GET /v1/approvals/inbox?limit=1` returns an item; the page stays
   server-guarded.
4. «جديد هذا الشهر» only when hire month = run month; otherwise «ليس في مسير الشهر السابق»; no previous run → no comparison.
5. Arabic sentences read true; no private data in card, report, notebook.
6. FormDialog focus: still focuses the first invalid field after a refused save; does not take it from a field entered after the
   answer arrived (edge before the answer: q417-1).

## Findings (non-blocking, T-0116): q417-1..7
