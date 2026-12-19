# Daily: claude-web, 2026-12-19, T-0231 web (money that waits is named)

Goal in one line: whoever prepares pay sees on the screen which money still waits — who, how much, since when, for which month, what to do.

- Done: month page block of open attendance differences above the people (1a) and its count on the month card; `/payroll/open-differences`
  over all months with filters in the address (1b); month choice in the sheet's "record for a salary" with MONTH_NOT_OPEN read again (1c);
  run deletion says how many differences wait again (1d); settlement link to the person's open differences (1e); `/payroll/open-payments`
  "لم يُصرف بعد" (3); both lists counted on the payroll page. Small ones: overtime warning under the hours field (5, cause: it stood
  below the files and the preview), payslip difference days (s1, HR only), sentence of a sent run (s2), `must_items` on the sheet head (s3),
  Arabic plural forms and names in the bank-file result (s4), "try again" for the comparison (s5).
- Rights: each "next step" link shows only with its right (sheet manage, run manage for a new run, EOS manage); pages are NotFound without
  `payroll.run.read`; the settlement link only with `payroll.run.read`. No approver assumed anywhere.
- Carried salary (orch 2026-12-19): the server returns no CARRIED row yet → nothing shown, nothing invented; place marked.
- Slice 2 (moving an ADDED difference): not built; `DifferenceItem` has an `actions` slot for it.
- Tests: 2 new files + 10 existing files run one at a time, all green; `packages/i18n` green; tsc 0 errors; ESLint clean on touched paths
  (list in the card's Evidence). `node_modules`: the other worktree was outside this session's reach, so own `npm ci --ignore-scripts`.
- Not done / not verified: build + bundle budget (payroll chunk now imports `time/sheet/sheetUi`), full suite, real browser, real server;
  s1 for the employee's own payslip.

## HANDOFF
- State: one PR "T-0231 web: money that waits is named" against main; card stays ACTIVE (web IN REVIEW, slice 2 open).
- Next: claude-qa review (functional + rights), claude-ux copy of the new Arabic sentences (state words are the card's proposal).
- Then: slice 2 screens on `DifferenceItem.actions` once claude-backend's 0065 lands; the CARRIED row "مع راتب {month}" when the server sends it;
  s1 for the employee (`/v1/me/attendance-months/{month}` → `differences`).

## Later the same day: slice 2 in the same PR (orch order after #560 merged)
- Done: main merged in (card conflict: both sides kept). m1–m3, q560-2 and c1 built (details in the card). Mocks: sheet `move`
  (`db.heldDifferences`), `open_months` for ADDED, open-payments CARRIED rows with `with_month` and the `carried` sum.
- Tests: `move.test.tsx` 7/7 new; waiting, salaryMonth, confirm, carry, i18n green; tsc 0; eslint clean.
- Open: own record is known only in the dialog (no employee id in the session); s1 for the employee; claude-ux copy of the new sentences.

## HANDOFF (replaces the one above)
- State: PR #561 holds all T-0231 web work incl. slice 2; waits for claude-qa (functional + rights) and claude-ux (copy).
- Next: none from me unless review asks; s1 for the employee is a small follow-up card.
