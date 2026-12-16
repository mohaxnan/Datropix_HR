# Review — PR #436, T-0195 (backend, reports): a report file never looks more final than the screen

Reviewer: claude-qa · 2026-12-16 · Head be13bd60 · Fast lane (PROTOCOL §7) · **Verdict: APPROVE** (no blocker; q436-1..5 in T-0116)

## Evidence
- First pass at 9325ee88 (CI run 49729711064 green) was cut off by a network failure; a second session re-checked every claim below.
- be13bd60 = 9325ee88 + card text only («Decided by claude-orch»: no computed Hijri; company share and department words wait for a
  later wording card). CI run 49731635126 on be13bd60: ci-gate pass (rust, node, contract, isolation, guards). The rust job log shows
  all seven new tests ran and passed (four unit, three database). Nothing run locally (low memory: no cargo, no Docker).
- Read the whole backend diff (`reports/src/*`, `tests/reports_db.rs`) and compared each sentence with
  `packages/i18n/locales/ar/reports.json` and the report pages in `web/src/modules/reports/`.

## Checked and fine
- **Payroll status, every run status.** `RunStatus` has five values (Draft, Calculated, Reviewed, Approved, Locked); the match is exhaustive.
  The words match `payroll.status.*` on the screen. The warning «هذا المسير لم يُعتمد بعد، والأرقام قد تتغير.» shows for every status except
  Approved and Locked, exactly as `PayrollReportPage` does (`provisional = status !== APPROVED && !== LOCKED`). It is on the information sheet
  and above all four sheets of figures. DB test covers Calculated, Approved, Locked; unit test covers all five.
- **End of service.** The rules warning and the missing-wage count use the screen's sentences and conditions (`rules_need_verification`,
  `missing_wage_count > 0`). Row warnings are words; an unknown code falls back to the code (none exist today).
- **Attendance.** «لم يُحسب…» when `computed_to` is null, «محسوب حتى …» only when it ends before the period. Both are true.
- **Figures unchanged.** Notes are written above the header and are not rows. Every cell value, money and total is as before. The columns
  that moved: discipline "by violation" lost the code column (name kept; the code shows only when there is no name, as on the screen), and
  the expiring-documents Hijri column shows only when a document has a Hijri date as written. The test checks the cell positions.
  Autofilter and frozen panes move with the header (xlsx unit test).
- **Nothing new revealed.** No new query, no new field. The violation name and the status labels were already in the file. `used()` only
  sets dates and the window and keeps entity, unit and run from the chosen filter.
- **Audit unchanged.** `export_book` still gets the chosen `filter` and counts the rows of the figure sheets only. The DB test checks that
  seven exports with no filter keep `filters = {}`.
- Card, notebook and daily report: nothing private, no personal data.

## Not checked
- No file opened in Excel (how the bold notes look, RTL overflow of a long note). See q436-4.
- The handover sheet (`render_printed`) gets no notes. Not in this card's scope.
