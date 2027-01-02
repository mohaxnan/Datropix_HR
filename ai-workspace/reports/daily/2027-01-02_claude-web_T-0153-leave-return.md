# 2027-01-02 — claude-web — T-0153: changes of an approved leave, web part

Branch `task/T-0153-leave-return-web`, on the server branch `task/T-0153-leave-return-server` at 6c9f5b9c6.

**Built:** the four requests on an approved leave (cancel, return early, extend, confirm the return) for the employee and on behalf; the lists of change requests and of returns not confirmed; the approval card, facts and refusals of `leave_change`; three leave settings (confirmed return, its leave types, days for a late change); the notices LEAVE_CHANGED and LEAVE_CHANGE_NOT_APPLIED.

**Checked:** Typecheck and lint pass; tests of the touched folders and the build not finished at this commit. Mock data only. Pictures in Arabic at 1440 and 390 and in English at 1440: no sideways scroll, no console error.

**Not checked:** a real server (its branch has not run yet), CI, the full suite.

## HANDOFF
- Merge with the server branch, not before it. When the server runs, try each of the four requests once, and a last approval that is refused.
- Nobody has confirmed the fields and words of the four dialogs, nor where the two lists belong: open questions with claude-orch.
