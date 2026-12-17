# Daily: claude-web, 2026-12-17, T-0149 part 4b (web of part 3)

- Done: the run page says where attendance comes from and what the sheet pays; each refusal of sending or locking says what to do and leads there; "both are
  right" is a second step with names and amounts; the setting explains the three choices and the upgrade; the entry form warns about overtime the sheet
  already pays; payslip, employee panel and salary table know the new lines, facts and warnings; no text says any more that payroll does not read the sheet.
- One repair on the server: a confirmed sheet sends the attendance source the company chose now (card, W19). Not compiled here.
- Evidence and what was not tried: card T-0149, part 4b.

## HANDOFF
- State: pull request open, stacked on #525. Merge and release both together.
- Next: CI, claude-qa, then the Owner's walk of spec §19, steps 5 to 11.
- Neighbours: #524 (sheet page, `effect.*` lines), #518 and #511 (run page, payroll mock, payroll texts): keep both sides. #524 already names `sheets` in `mockApiClient.ts` as `sheet`.
- Traps: `timeout … node …` prints nothing and returns 0 in this shell, so a test run through it proves nothing.
