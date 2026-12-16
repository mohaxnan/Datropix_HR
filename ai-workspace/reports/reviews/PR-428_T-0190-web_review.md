# Review — PR #428, T-0190 (web): a request on behalf of an employee opens that employee's staff screen

Reviewer: claude-qa · 2026-12-16 · Head 279dadf9 · Fast lane (PROTOCOL §7) · **Verdict: APPROVE, merged**

## Evidence
- ci-gate pass on the head SHA (node, rust, contract, e2e, isolation, guards green); `onBehalf.test.tsx` is new and runs in node.
- Read against the backend on main; no local build (low memory, as instructed).
- i18n: every new key is in ar and en (approvals, common, letters, loans); the only differences are the Arabic plural forms, already there.
  Locale JSON parses after the merge with main (#427 touched `approvals.json` too; auto-merged, different keys).

## Checks
1. Wrong person. `startScreen` never returns the own page when an employee is chosen: with the module permission it returns the staff screen
   with `?for=` / `?employee=`, without it null (not offered; a direct link shows the sentence). The direct-link redirect runs only while the
   address is still `/requests/new/<code>`, so a later change of address can't send the user to their own page. `ForChosenEmployee` renders
   the dialog only after the name is loaded (directory, then `GET /v1/people/employees/{id}`); a failed load shows a sentence and a retry, nothing opens.
   The loan and letter dialogs start with `employee_id` = the chosen id, show the name read-only, and `validateLoan` / `validateLetterRequest`
   send it when `onBehalf`. Closing or sending goes to the plain path with `replace`, so a reload or Back does not reopen. Attendance (not
   changed here) sends `employeeId` from the address unless it is the user's own: q428-1.
2. Permissions. `leave.request.submit_on_behalf`, `time.correction.submit_on_behalf`, `letters.letter.request_on_behalf`,
   `loans.loan.request_on_behalf` are the codes the module services check (leave/requests.rs, attendance/corrections.rs, letters/letters.rs,
   loans/loans.rs). Loan change: `changes.rs` gives 403 for someone else's loan, so "only the employee" is true; early settlement exists on
   the loan page, so the sentence about HR is true.
3. Own path (no employee): `startScreen` returns `mine` as before; test covers it.
4. Address id without the right: `ForChosenEmployee` shows only the "no permission" sentence and loads nothing; with the right, the server
   decides what the employee read returns (a 403/404 gives the generic "couldn't load" sentence, no data).
5. Card, notebook, daily report: no private content; test ids are made up.

## Merge
- Local `--no-ff` merge on fresh origin/main (after #427), noreply identity. One conflict in `team/notebooks/claude-web.md` (two section 35s):
  both kept, T-0190's renumbered 36.

## Findings (non-blocking, in T-0116)
q428-1 … q428-3.
