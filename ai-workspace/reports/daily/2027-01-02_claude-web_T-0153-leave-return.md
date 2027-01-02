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
