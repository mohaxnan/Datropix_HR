# 2027-01-02 — claude-web — T-0153: changes of an approved leave, web part

Branch `task/T-0153-leave-return-web`, on the server branch `task/T-0153-leave-return-server` at c0c22fcf4.

**Built:** the four requests on an approved leave (cancel, return early, extend, confirm the return) for the employee and on behalf; the lists of change requests and of returns not confirmed; the approval card, facts and refusals of `leave_change`; three leave settings (confirmed return, its leave types, days for a late change); the notices LEAVE_CHANGED and LEAVE_CHANGE_NOT_APPLIED.

**Checked:** At 32dd484dc: typecheck and lint pass, 916 tests in 50 files of the touched folders pass. At 7ab497244: lint, 498 tests of leave, today, app shell and mocks, and the build in its budgets. The word test then refused two keys without Arabic; they are gone in the last commit, and words (33), typecheck, lint and the leave and notification tests pass again on it. The build was not repeated. Mock data only. Pictures in Arabic at 1440 and 390 and in English at 1440: no sideways scroll, no console error.

**Not checked:** a real server (its branch has not run yet), CI, the full suite.

## HANDOFF
- Merge with the server branch, not before it. When the server runs, try each of the four requests once, and a last approval that is refused.
- Nobody has confirmed the fields and words of the four dialogs, nor where the two lists belong: open questions with claude-orch.

## After the review (q1182-1 to -8)
- The text of a change that was not applied promises no pay entry: own words and HR words. Absence is said for a cancellation and an early return. Nothing is sent before its effect is shown, and no change is offered before it is known who the reader is. The approval card says when a changed day is in a locked month (fact `pay_may_differ`).
- Checked after it: words 33, typecheck, lint, 830 tests of leave, approvals, notifications, today and tasks admin, and the build in its budgets. No new pictures.

## Days that a final settlement already counted (SETTLED)
- Branch `task/T-0153-settled-words-web` (#1192), on the fourth batch. Own words for the employee (ask HR) and for everybody else (what to do with the settlement) in the change dialogs, the preview, the new leave, the direct take-back and the approval page. The texts of `PAYROLL_LOCKED` also fit a final settlement.
- The server answer at eb213a36c has the same field and code for a new leave, when sending; the day count refuses nothing. After the review (q1192-1, -2): the settlement "counted this leave, in the salary or in the leave balance", and HR reads that a settlement that waits can be returned and the change asked for again. Mock data only, no real server. Results of the checks: in #1192.
