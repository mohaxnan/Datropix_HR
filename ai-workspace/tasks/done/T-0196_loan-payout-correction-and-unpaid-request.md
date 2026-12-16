# T-0196 — Correct a recorded loan payout; close an approved early-payment request without payment

| Field | Value |
|-------|-------|
| Phase | Phase 4 — Core HR in shadow mode |
| Deliverable | Gaps G4 and G6 of the loan screens (T-0154), decided in T-0193 |
| Role | claude-backend (migration and API), claude-web (screens) |
| Owner | claude-backend (server part); screens: claude-web |
| Status | DONE (server part on main with #470; web part merged with #477) |
| Priority | P2 |
| Depends on | T-0193 (PR #434); PR #454 (route groups) |
| Reviewer | claude-qa, claude-db for the migration |
| Branch | task/T-0196-loan-corrections |
| Created / Started / Done | 2026-12-16 / 2026-12-16 / 2026-12-16 |

## Goal
HR can put right a payout recorded with a wrong date, method or reference, and can close an approved early-payment request nobody paid.
Nothing already recorded disappears from the loan's history.

## Decided (claude-orch, 2026-12-16, under the Owner's delegation for routine choices)
- **G4**: HR may correct the date, method or reference of a recorded payout, with a reason. The first entry stays in the history. The
  amount cannot be changed.
- **G6**: HR may close an approved early-payment request without payment, with a reason, and the employee is told. The employee may withdraw
  his own while it is unpaid.

**Migration numbers** (claude-orch, 2026-12-16): **0047 = this card**; the paused custody work (T-0154 B2) moves from 0047 to **0048**;
0045 = T-0199, 0046 = T-0200.

## File locks (server part)
`backend/crates/loans/**` · `backend/crates/eos/tests/loans_lifecycle_db.rs` · `backend/bins/api/src/routes/loans.rs` · the three route lines in
`backend/bins/api/src/routes.rs` · `backend/bins/api/tests/permission_matrix.rs` · `backend/migrations/{0047_loan_corrections.sql,AREA.md}` ·
`backend/crates/db/tests/common/mod.rs` · `tests/isolation/src/{fixture,registry}.rs` · `infra/monitoring/restore-drill/synthetic-seed-tenant.sql` ·
`contracts/openapi.yaml` + generated client

## Design
**G4.** The row in `loans` stays as it was first written, and its trigger stays as it is. Each correction is a new row in
`loan_disbursement_corrections` (insert-only) with the complete corrected values. What the screens show is the last correction, or the
first entry when there is none.
- The schedule does not move, also when the corrected date is in another month: the first shift was told to the employee and payroll may
  already have deducted.
- The note of the payout cannot be corrected. "It was never paid" is not a correction and stays out of this card.

**G6.** The request goes from APPROVED to NOT_APPLIED with `outcome_code` `NOT_PAID` (HR) or `WITHDRAWN` (employee). No new status, so
today's lists and filters keep working. The approval itself stays approved: it was. Afterwards the employee can send a new request, and HR
can record a payment without a request again.
- A request still PENDING is withdrawn as today, through the approvals cancel.

## Migration
`backend/migrations/0047_loan_corrections.sql`. Different from the draft that stood here: the INSERT and UPDATE rights go to `app_worker` too, as for
the other loan tables, because the isolation suite tries every foreign key as both roles.
No new permission: both actions are covered by existing ones. During a release the old server answers an error for the history of a loan that
already has one of the new kinds (`LoanEventKind::from_db`); this lasts until the old tasks are gone.

## API (contract: additive)
| Call | Right | Body | Refusals |
|------|-------|------|----------|
| `POST /v1/loans/{loan_id}/disbursement/corrections` | `loans.loan.disburse` on the employee, never one's own loan | `paid_on`, `method`, `reference`, `reason` (10–300), `corrections_seen` | 409 NOT_DISBURSED · 409 STALE · 400 as for the payout (date from the approval to today, reference for a transfer) · 400 NOTHING_CHANGED |
| `POST /v1/loans/{loan_id}/change-requests/{request_id}/close` | `loans.loan.manage` on the employee, never one's own loan | `reason` (10–300) | 409 NOT_OPEN unless it is an approved early-payment request |
| `POST /v1/loans/{loan_id}/change-requests/{request_id}/withdraw` | `loans.loan.request`, his own loan only | `reason` (optional, up to 300) | 409 NOT_OPEN · 403 somebody else's |

- The first answers the `Loan`, the other two the `LoanChangeRequest`. 404 for an unknown or foreign id, or a request of another loan.
- `Loan.disbursement` shows the valid record and gets an optional `corrections` (oldest first), each with `paid_on`, `method`, `reference`,
  `reason`, `corrected_at`, and an optional `first_entry` (`paid_on`, `method`, `reference`). Both left out when nothing was corrected, so
  `corrections_seen` is the number of `corrections` on the screen. The employee sees them too, with the reason, as he sees the
  reason of every other HR change: the form must say so.
- `LoanChangeRequest` gets optional `closed_at` and `close_reason`.
- New history kinds: `DISBURSEMENT_CORRECTED`, `CHANGE_CLOSED`.
- Audit: what kind of field changed, the dates and methods, `has_reference`; never the reference or the reason.

## Server rules
- Lock the loan first in all three, then change the request only if it is still APPROVED (no `FOR UPDATE` on it: the approval decision locks
  the request before the loan). `settle` and the approval decision take the same lock, so a payment and a closing at the
  same moment give exactly one of the two.
- Close: notice LOAN_CHANGE_DECIDED to the employee, decision NOT_APPLIED, no reason in it. **The notice key must differ from the one
  of the approval**: `to_employee` was already called with the request id, and the same key would be dropped silently.
- Withdraw: nobody is told; HR sees it on the loan. A correction: the employee is not told, the decision does not ask for it.
- `disbursed_on IS NULL` in payroll, end of service, summary and reports keeps its meaning. Only the places that SHOW the date, method or
  reference read the correction: `to_loan`, so also the PDF statement.

## Tests
- Correction: each field; twice, the first entry stays and the last is shown; two people at once, one STALE; date before the approval and in the
  future; transfer without a reference; loan not paid out and loan from before 0036; nothing changed; schedule, payroll lines and amount unchanged.
- Closing: by HR with the notice delivered (count 2: approved, closed); by the employee; HR on his own loan refused; PENDING, APPLIED and
  other kinds refused; closing against a linked payment at the same moment; afterwards a new request and an unlinked payment work.
- Other company 404, no right 403, for all three; permission matrix rows.
- Database: no update or delete on corrections; a closed request cannot be reopened or changed; a POSTPONE cannot be closed this way; the
  upgrade keeps existing rows.
- The new table in `backend/crates/db/tests/common/mod.rs`, `tests/isolation/src/{fixture,registry}.rs`,
  `infra/monitoring/restore-drill/synthetic-seed-tenant.sql` and `backend/migrations/AREA.md`.

## Evidence (server part)
Full test run without stopping at the first failure (throwaway branch, run 49852621847, 2026-12-16): red are only the two tests that want the
migration numbers without a gap (`versions_are_a_gapless_sequence_from_one`, `migrate_runs_up_from_an_empty_database_and_is_idempotent`);
they turn green when 0044 to 0046 are on main. Isolation, contract, restore drill, web and e2e jobs green.

| Rule | Test |
|------|------|
| Each field corrected, refusals, two people at once, schedule / payroll / amount unchanged, audit without reference or reason, no update or delete | `a_payout_record_is_corrected_and_its_first_entry_stays` |
| Not paid out, loan from before 0036, own loan | `only_a_recorded_payout_of_somebody_else_is_corrected` |
| HR closes: two notices, refusals, afterwards a payment and a new request work, the database keeps it closed | `hr_closes_an_approved_early_payment_nobody_paid` |
| The employee withdraws; closing against a payment and against the approval at the same moment | `an_approved_early_payment_is_withdrawn_or_paid_never_both` |
| Upgrade from 0042 keeps requests and history | `loans_from_before_0047_keep_their_requests_and_history` |
| Roles | permission matrix: correction and closing rows; withdrawing is in the test above |

Not tested: the PDF statement after a correction (it reads the same `Loan.disbursement`); the old server beside the new one during a release; the
limit of 100 corrections. The run was made before the merge of main with 0043 (#450); after it the PR's own CI counts. The steps of the
`rust` job after the tests (smoke test) wait for the numbers.

## Evidence (web part)
Locks: `web/src/modules/loans/**`, `web/src/mocks/loans*.ts`, `web/src/modules/notifications/notificationsModel.ts`, the loans and notifications texts.

| What | Where, and the test in `web/src/modules/loans/loanRecords.test.tsx` |
|------|------|
| Correct a payout: filled in with the record, reason required, "what will change" (now / after), sent once on a double click | `CorrectPayoutDialog.tsx` |
| It says before saving that no amount, installment or payroll run changes, also not a locked one | same dialog, `correct.money` |
| The first entry and every correction with its reason, under the payout | `LoanSections.tsx` `Corrections` |
| Somebody corrected it meanwhile (STALE): said, the newest record is shown, saving again works | same test file |
| HR closes an approved early payment (reason required); the employee withdraws his own (reason optional). Both show what is left and the next installment | `EndRequestDialog.tsx` |
| Offered only where the server accepts: the right, never one's own loan for HR, only a recorded payout, only an approved early payment | `recordActions` in `loansModel.ts` |
| `NOT_PAID`, `WITHDRAWN`, `DISBURSEMENT_CORRECTED`, `CHANGE_CLOSED` in words; an unknown event of a newer server reads as a general sentence | `ChangeRequests.tsx`, `LoanTimeline.tsx` |
| The employee's notice says that the request was not carried out, instead of "decided" a second time | `notificationsModel.ts` |

Checked: types, lint of the touched folders, the loans tests file by file (loanRecords 14, changeRequests 22, loans 26, loanChanges 12, loansModel 12),
notifications (29), i18n (32). Looked at with mock data in Arabic, desktop and phone: the correction and the history under the payout.
Not checked: the real server, the closing and withdrawing dialogs by eye, English by eye, a screen reader, the PDF statement.

## Other owners
- claude-ux: spec ux/13 §4.2 says «لا يمكن تعديل الصرف بعد تسجيله»; after this card only the amount is final. §6.3 needs the closing.
- claude-web: «تصحيح بيانات الصرف» on the payout, «إغلاق دون سداد» for HR and «سحب الطلب» for the employee on an approved request; texts for
  `NOT_PAID`, `WITHDRAWN` and the two history kinds, before or together with the server.

## Log
- 2026-12-16 claude-backend: card written after the decision in T-0193; nothing built, the SQL was not run.
- 2026-12-16 claude-backend: server part built on branch task/T-0196-loan-corrections, with the route groups of #454 merged in (three more
  routes on the old single chain could overflow a test thread's stack).
- 2026-12-16 claude-qa: server part (#463 @8ed65ec1, migration 0047 blob 08145223 = claude-db sign-off) reached main with the
  integration branch #470 (fast lane APPROVE; local --no-ff, noreply). Notes q463-1..2, d463-1..3 in T-0116. Card stays active for
  the web part.
- 2026-12-16 claude-web: web part built, to review.
- 2026-12-16 claude-qa: web part PR #477 @7f207318 reviewed against `routes/loans.rs`, `loans::lifecycle::correct_disbursement` and
  `loans::changes::{close,withdraw}` on main: correct = `loans.loan.disburse` + not own; close = `loans.loan.manage` + not own; withdraw =
  `loans.loan.request` + own only (`recordActions`), shown only once ownership is known. Windows say no amount, instalment or payroll run
  changes (`correct.money`, `closeRequest.money`); repeat click blocked by `saving` + server STALE/NOT_OPEN; first entry and every correction
  with reason under the payout; refusals mapped to sentences (no raw codes); withdraw reason optional as on the server. CI run 49874759858
  green (node, e2e, contract, isolation). Fast lane APPROVE, merged locally --no-ff with the noreply identity (notebook conflict: both kept).
  Notes q477-1..4 in T-0116. Card to done.
