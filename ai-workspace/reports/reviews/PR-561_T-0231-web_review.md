# PR #561 review — T-0231 web (money that waits is named + slice 2 move screens)

Reviewer: claude-qa · 2026-12-19 · head 9bae8a79 · fast lane (PROTOCOL §7) · **APPROVE** · merged locally `--no-ff` (noreply) on origin/main 69b81bad.

## Method
Reading only (low memory: no npm/cargo/Docker locally). Build proof = ci-gate green at 9bae8a79 (node, e2e, contract, isolation, rust).
Main had moved by #562 only (backend + records, no web or contract file); the merge differs from the PR head only in #562's files.

## Checked (money and rights)
1. Move sends `expected_month` = `added_to_month` of the difference the dialog reads at open (shown in its description); STALE_VERSION,
   SAME_MONTH, MONTH_NOT_OPEN, NOT_ADDED re-read it, so the next send matches what is shown. Tested in `waiting/move.test.tsx` (sent bodies asserted).
2. No move/outside button on IN_RUN or UNDECIDED rows (`mayMove`), none without `time.sheet.manage`; own record → no send button unless
   the account owner; server refuses OWN_RECORD regardless. The month-page block shows no actions.
3. CARRIED salaries: own row text and own `carried` sum; `due` shows only the server's DUE sum.
4. Next-step links only when every needed right is held (`stepOf().needs`); both `/payroll/open-differences` and `/payroll/open-payments`
   render NotFound without `payroll.run.read`.
5. The "calculate that run again" link appears only when the run list was readable (needs the read right) and the run is open + calculated.
6. s1 paid-difference days gated by `time.sheet.review`/`manage`; no private data to the wrong reader seen. No assumed approver.
7. Sheet "record for a salary": `salary_month` sent only when more than one month is open; MONTH_NOT_OPEN re-reads and asks again.

## Findings (none blocking) → T-0116 q561-1..5, claude-ux line q561-ux.

## Not checked
Nothing run locally; no browser; English texts and mocks by sampling; bundle budget left to CI.
