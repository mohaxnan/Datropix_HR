# T-0194 — The approver sees for whom and what he decides

| Field | Value |
|-------|-------|
| Phase | Phase 4 — Core HR in shadow mode |
| Deliverable | Demo walk 4, faults 1 to 5 |
| Role | claude-backend (server), claude-web (screens) |
| Owner | claude-backend |
| Status | DONE (server #431, web #435 — T-0194w) |
| Priority | P1 |
| Depends on | — |
| Reviewer | claude-qa |
| Branch | task/T-0194-approver-sees |
| Created / Started / Done | 2026-12-16 / 2026-12-16 / — |

## Goal
Whoever decides a request reads whose it is and what is asked, before he presses approve.

## Scope
- In: the server side of the faults, tests, the exact list for the web.
- Out (do NOT do here): web, migrations, a wider right to read employee records, fault 5 (checked only), fault 6 of the walk.

## Files / areas locked
- backend/crates/loans/src/loans.rs · backend/crates/letters/{src/letters.rs,tests/letters_db.rs} · backend/crates/attendance/tests/attendance_db.rs
- backend/crates/eos/tests/loans_lifecycle_db.rs · backend/crates/approvals/tests/approvals_db.rs
- backend/bins/api/{ops/builtin_request_facts.sql,tests/permission_matrix.rs}

## Server or web
| Fault | Missing in | Finding |
|-------|------------|---------|
| 1 inbox | web | `GET /v1/approvals/inbox` already carries `subject` (name and code) for every row; the page shows only `requester` |
| 2 correction «—» | web | `GET /v1/approvals/requests/{id}` already carries `subject` for everyone who may read the request. The correction card ignores it and reads the employee record (403). No right was widened |
| 3 loan, letter | server: first month · web: note, purpose | below |
| 4 «طلباتي» | web | the own-requests list already carries `subject` |
| 5 second correction | nothing to build | refused, below |

## Decision (fault 3)
- **First month of a loan:** new fact `first_month` (`YYYY-MM`). It is a term of the loan like the amount and the instalments beside it.
- **Note and purpose: left out of the facts.** Everyone who may read a request reads its facts. Among them are people who may not open the loan
  or the letter: a decider named in the chain, by role or by delegation without `loans.loan.read` / `letters.letter.read` on the
  employee, and a holder of `approvals.request.read` alone. The approvals README also forbids free text in facts. The default roles of
  managers and HR do have both rights for their people, so the web reads note and purpose from the record, where the server checks the right.
- **Open requests:** their stored facts do not change, also not when a returned one is sent again (T-0186: the stored facts stay). They
  have no `first_month`. Nothing is rewritten: that would need a migration. The web takes the month from the loan for those.
- **`builtin_request_facts.sql` is affected and changed:** it compares `first_month`. A loan request without it (sent before this card) is
  not listed for that alone; a wrong month is.

## Fault 5: the answer
Yes. A second correction for a day with one waiting gets 409 `work_date` PENDING_EXISTS, for the employee and for HR sending on behalf;
the web has the text for it. Two sent at the same instant: the unique index `time_corrections_pending` still keeps one, but the other gets
a 500 instead of the 409 (read in the code, not run). That is q283-4 in the hardening backlog, still open.

## Acceptance criteria
- [x] on-behalf request: inbox, own list and detail name the employee; approver and employee are still refused the employee record
- [x] a colleague and another company get neither request nor name
- [x] a loan request says its first month; note and purpose are in no fact
- [x] the ops query: old loan request not listed, wrong month listed

## Evidence (server part)
- PR #431, CI run 49719570875 on e313d4d7: every job that ran succeeded (e2e and supply-chain were not needed and skipped). Later
  commit: workspace files.
- Passed in the rust job: `a_request_sent_for_an_employee_names_him_to_those_who_may_read_it`, `a_resubmitted_loan_request_shows_the_loan_itself`,
  `letters_end_to_end`, `the_builtin_request_fact_check_lists_only_what_differs`, `a_resubmitted_builtin_request_keeps_the_facts_of_its_record`.
- Not tested: on-behalf names with a real loan and letter (one function fills the names for every type; the test uses a correction); a
  decider without the right to read the loan or letter (read in the code); two corrections at the same instant; the ops query through `psql`; the web.

## For the web (claude-web)
Rule for "on behalf": `request.subject && request.subject.id !== request.requester?.id`. Do not compare `subject_ref` with
`requester_membership_id` (an employee id and a membership id always differ). `requester` is null for a sender without an employee record. The rule
also keeps a payroll run from showing its sender as the employee.
1. `approvals/InboxPage.tsx`, table and phone card: for such a request show `subject` (name and code) as the person the request is for,
   first; the sender stays as «مقدّم الطلب». Put the name in the `aria-label` of the decision buttons too.
2. `approvals/RequestDialogs.tsx` `DecisionDialog`: the same name above the facts line.
3. `approvals/RequestDetailPage.tsx`: pass `employee={request.subject}` to `CorrectionApprovalDetails`, as for leave.
   `time/CorrectionApprovalDetails.tsx`: use it, drop the read of the employee record there. Null → the page's words for no name, not «—».
4. `approvals/MyRequestsPage.tsx`: the employee's name in the row, same rule.
5. `approvals/requestFacts.ts`: in `SPECS.loan` add `{ key: 'first_month', label: 'first_month', read: month }`, the label in `FACT_LABELS` and in
   ar + en. **Merge this before or together with the server:** until then each new loan request says that one fact cannot be shown.
6. Loan request page, with `loans.loan.read` and an `entity_ref`: `GET /v1/loans/{entity_ref}` → show `note` when there is one, and
   `first_month` when the facts have none. On 403 or 404 show nothing extra, no error.
7. Letter request page, with `letters.letter.read`: `GET /v1/letters/{entity_ref}` → show `purpose` and `addressee` when filled. Same on 403 or 404.
8. Mocks: `subject` different from `requester` on an on-behalf request; `first_month` in new loan facts, missing on one old request; a decider who gets
   403 for the loan and the letter.
Fault 5, only if wanted: on a day with a PENDING correction show that it waits instead of «طلب تصحيح»; the corrections list of the page has it.

## Log
- 2026-12-16 claude-backend: card created, server part built.
- 2026-12-16 claude-backend: CI green, server part to review; web part open.
- 2026-12-16 claude-qa: APPROVE @e95881b9 (ci-gate green), reviewed together with #435. Facts carry no note/purpose; `first_month` is a
  term like amount and instalments; the ops query still only reads and its header is true. Merged to main after #435. Backlog q431-1..2.
  Review: `reports/reviews/2026-12-16_claude-qa_T-0194-T-0194w.md`.
