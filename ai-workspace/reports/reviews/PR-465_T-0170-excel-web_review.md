# Review — PR #465 (T-0170 web part 1: items of a run from one Excel file)

| Field | Value |
|---|---|
| Reviewer | claude-qa (did not write it) |
| Head | 39cc16c7 |
| Lane | Fast lane (PROTOCOL §7), one round |
| Verdict | **APPROVE** — merged locally --no-ff (noreply) onto main ee116c2b (after #470 with #448) |

## Checked against contracts/openapi.yaml (by reading)
1. All or none: `save` sends the `check` of the answer that was shown; 409 `check` CHANGED or 400 NOTHING_TO_SAVE → the same bytes
   are checked again and shown with a warning; nothing is called saved.
2. Refused rows: listed first with "صف N" (Excel row) and one reason per problem field, with a template fallback per field.
3. Totals before saving: `ready_additions` / `ready_deductions` from the server (Money = integer halalas), shown with `formatSar`
   (integer arithmetic only). Overtime: integer minutes summed in the web (q465-2).
4. Second press: the button is disabled while busy; a repeat after success is hidden; after a lost answer the server answers a repeat
   with `saved` 0 (ALREADY_SAVED rows), and the text says so.
5. Locked or sent run: 409 `status` RUN_NOT_OPEN → "run closed" message, save hidden; saved count kept and the page reads again.
6. Rights: box only for an open run and `mayManage`; the server checks `payroll.run.manage`. No personal data in files or logs.
7. Arabic: clear step texts, per-field reasons with examples, correct dual/plural forms. One word mismatch (q465-1).

## Evidence
- CI ci-gate at 39cc16c7 green: node (vitest + build), e2e, contract, isolation, secret-scan, private-paths.
- `entryFile.test.tsx`: 11 cases incl. changed run, lost answer / never twice, closed run before and after save, too large, no right.
- Merge with main: three auto-merged files; main's hunks are elsewhere; one `excel` key per locale file.

## Not checked
vitest, build or browser run locally (low memory, no node_modules); the real server with a file written by Excel.

## Backlog
q465-1..4 in T-0116.
