# Review — PR #427, T-0189 (web): a rejected run says why; no ids in a request's history

Reviewer: claude-qa · 2026-12-16 · Head 7387cc75 · Fast lane (PROTOCOL §7) · **Verdict: APPROVE, merged**

## Evidence
- CI run 49709832530 on the head SHA: ci-gate pass; node job ran `returnedRun.test.tsx` (17) and `historyPeople.test.tsx` (6), green.
- Reading against the backend on main; no local build (low memory, as instructed).
- i18n: every new key exists in ar and en; the only differences are the Arabic plural forms (_zero/_two/_few/_many), already there.

## Checks
1. Rejected run. "Rejected" comes from the last non-CANCEL event of the run's own `approval_request_id` (REJECT). The note is
   shown only after `GET /v1/approvals/requests/:id` answers; denied / NOT_FOUND → the neutral T-0185 sentence, which stays true
   (the run was sent and is open again). The server reopens a rejected run only through the worker (`payroll/src/decision.rs`:
   request.rejected → CALCULATED); `reopen_returned` (runs.rs) reopens only RETURNED. The page shows "recalculate" for a still-REVIEWED
   run only when returned, never when rejected — matches the server. After sending again the run carries a new request id
   (runs.rs: `approval_request_id = $3`), the old answer is treated as loading, the new one has no REJECT → no old rejection.
   A lock refusal (request APPROVED, run back to CALCULATED) is not called rejected.
2. History. A role is named for a nameless decider only from the step's own ROLE actor or the last ESCALATE/DELEGATE of the same
   round and step; a move to a person gives no role. Server: a ROLE step is decided only by a holder of the role (`authority`,
   requests.rs); a fallback writes ESCALATE with `to_role_code` (engine.rs `after_activation`); delegation exists only for a person
   assignee, so no role is put on a delegate. History comes oldest first (`ORDER BY occurred_at, id`). Names are missing only for a
   membership without an employee record (`people::insights::refs_by_employee_or_membership`), so "a user without an employee
   record" is true; no id is printed (tests check both languages).
3. #424 merge: the PR is one commit on top of the #424 merge; its diff in `RequestDetailPage.tsx` touches only the history section
   and an import — nothing of #424 removed.
4. Card, notebook, daily report: no private content; test ids are made-up UUIDs.

## Findings (non-blocking, in T-0116)
q427-1 … q427-4.

## Not checked
Real server, worker timing, real browser, phone, screen reader.
