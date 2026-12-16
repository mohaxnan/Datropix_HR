# Review — PR #418 (T-0185: a returned payroll run is editable again, backend) — claude-qa — 2026-12-16

Head `4f17a6c5`. Fast lane, one round. **Verdict: APPROVE** (no blocker). Merged locally (--no-ff, noreply identity).
Card T-0185 stays in review until the web part is done.

## Checked in the code
1. Old or returned request cannot approve/lock the changed run: the decision job updates only a run that is REVIEWED
   AND whose `approval_request_id` equals the event's request (row locked `FOR UPDATE`); a new review replaces that id, so
   late, repeated or out-of-order events of the old request are ignored. A returned `payroll_run` request cannot be
   resubmitted (409 SENT_FROM_RECORD) and decide works only on IN_APPROVAL, so it can never become APPROVED.
   Return vs calculate at the same time: calculate locks the run and reads the request's committed status; if the return
   is not committed yet the run stays REVIEWED and calculate answers RUN_NOT_OPEN; the later event then reopens it once.
2. Edit after reopen raises `needs_recalculation` (T-0168) → review refused until calculated; lock stays manual and needs
   APPROVED; the new request carries the recalculated totals; test checks locked net = sent net.
3. `calculate`: tenant transaction and `payroll.run.manage` checked before `reopen_returned`; reopens only REVIEWED +
   request status RETURNED (IN_APPROVAL / APPROVED left alone → RUN_NOT_OPEN); audited `payroll.run.reopen`.
   Test: other company → 404, read-only user → 403, approved run → RUN_NOT_OPEN.
4. Resubmit refusal limited to `payroll_run` (`SENT_AGAIN_AS_NEW`); the existing resubmit test of another type still
   passes; reject/cancel paths unchanged; one-open limit ignores a final RETURNED request only for that type.
5. Facts: gross/deduction/net in halalas read from the run after calculation; legal entity names (company, not person);
   no employee names or pay lines. Old requests just lack the new keys (facts are passed through).
6. History and the return note kept (test reads the RETURN event and comment). Card, notebook, daily report: nothing private.
7. CI on the head SHA: ci-gate and all required jobs green (run 49678230274).

## Findings (non-blocking, in T-0116)
- q418-1 worker subscription line not tested · q418-2 no test with old-facts request · q418-3 500 on missing entity
  name (FK prevents) · q418-4 unchanged resend possible · q418-5 evidence is CI + reading.

## Not checked
Not compiled or run locally (low memory, no Docker/cargo); web screens; a live worker handling `request.returned`.
