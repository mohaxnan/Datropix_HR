# T-0196 — Correct a recorded loan payout; close an approved early-payment request without payment

| Field | Value |
|-------|-------|
| Phase | Phase 4 — Core HR in shadow mode |
| Deliverable | Gaps G4 and G6 of the loan screens (T-0154), decided in T-0193 |
| Role | claude-backend (migration and API), claude-web (screens) |
| Owner | _(unclaimed)_ |
| Status | BACKLOG |
| Priority | P2 |
| Depends on | T-0193 (PR #434); a migration number from claude-orch |
| Reviewer | claude-qa, claude-db for the migration |
| Branch | task/T-0196-loan-corrections |
| Created / Started / Done | 2026-12-16 / — / — |

## Goal
HR can put right a payout recorded with a wrong date, method or reference, and can close an approved early-payment request nobody paid.
Nothing already recorded disappears from the loan's history.

## Decided (claude-orch, 2026-12-16, under the Owner's delegation for routine choices)
- **G4**: HR may correct the date, method or reference of a recorded payout, with a reason. The first entry stays in the history. The
  amount cannot be changed.
- **G6**: HR may close an approved early-payment request without payment, with a reason, and the employee is told. The employee may withdraw
  his own while it is unpaid.

**Do not build before claude-orch gives the number**: 0041 and 0042 wait for the Owner, the custody work may take 0043.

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

## Migration (draft, not run anywhere; number `NNNN`)
```sql
-- NNNN — T-0196: corrections of a recorded loan payout; an approved early-payment request closed without payment.
-- Works with the code of the release before it: one new table, new nullable columns, wider checks.

-- (1) Corrections of the payout record. loans.disbursed_* keep the first entry and their trigger.
CREATE TABLE loan_disbursement_corrections (
    id                          uuid        PRIMARY KEY DEFAULT gen_random_uuid(),
    tenant_id                   uuid        NOT NULL REFERENCES tenants (id),
    loan_id                     uuid        NOT NULL,
    seq                         integer     NOT NULL CHECK (seq BETWEEN 1 AND 100),
    -- The complete corrected record, not only what changed.
    paid_on                     date        NOT NULL,
    method                      text        NOT NULL CHECK (method IN ('BANK_TRANSFER', 'CASH', 'CHEQUE')),
    reference                   text        CHECK (char_length(reference) BETWEEN 1 AND 60),
    -- Free text: under RLS, never logged, never in a notice or the audit row.
    reason                      text        NOT NULL CHECK (char_length(reason) BETWEEN 10 AND 300),
    corrected_by_membership_id  uuid        NOT NULL,
    created_at                  timestamptz NOT NULL DEFAULT now(),
    UNIQUE (tenant_id, id),
    UNIQUE (tenant_id, loan_id, seq),
    CHECK (method <> 'BANK_TRANSFER' OR reference IS NOT NULL),
    CONSTRAINT loan_disbursement_corrections_loan_fk FOREIGN KEY (tenant_id, loan_id) REFERENCES loans (tenant_id, id),
    CONSTRAINT loan_disbursement_corrections_by_fk FOREIGN KEY (tenant_id, corrected_by_membership_id)
        REFERENCES user_memberships (tenant_id, id)
);
COMMENT ON TABLE loan_disbursement_corrections IS
    'Tenant-owned. Corrections of a recorded loan payout; insert-only, the last seq is shown (T-0196).';

ALTER TABLE loan_disbursement_corrections ENABLE ROW LEVEL SECURITY;
ALTER TABLE loan_disbursement_corrections FORCE ROW LEVEL SECURITY;
CREATE POLICY tenant_isolation ON loan_disbursement_corrections
    USING (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid)
    WITH CHECK (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid);
GRANT SELECT ON loan_disbursement_corrections TO app_user, app_worker;
GRANT INSERT (tenant_id, loan_id, seq, paid_on, method, reference, reason, corrected_by_membership_id)
    ON loan_disbursement_corrections TO app_user;

-- (2) Who closed an approved request without payment, when and why.
ALTER TABLE loan_change_requests
    ADD COLUMN closed_at                timestamptz,
    ADD COLUMN closed_by_membership_id  uuid,
    ADD COLUMN close_reason             text CHECK (char_length(close_reason) BETWEEN 1 AND 300),
    ADD CONSTRAINT loan_change_requests_closed_by_fk FOREIGN KEY (tenant_id, closed_by_membership_id)
        REFERENCES user_memberships (tenant_id, id),
    ADD CONSTRAINT loan_change_requests_closed CHECK (
        (closed_at IS NULL) = (closed_by_membership_id IS NULL)
        AND (closed_at IS NOT NULL OR close_reason IS NULL)
        AND (closed_at IS NULL OR (status = 'NOT_APPLIED' AND outcome_code IN ('NOT_PAID', 'WITHDRAWN')))
        AND (closed_at IS NULL OR outcome_code <> 'NOT_PAID' OR close_reason IS NOT NULL));
GRANT UPDATE (closed_at, closed_by_membership_id, close_reason) ON loan_change_requests TO app_user;

-- PENDING → any end; APPROVED (settle) → APPLIED, or NOT_APPLIED when it is closed without payment. What was asked
-- never changes, and a closed request stays as it was closed.
CREATE OR REPLACE FUNCTION loan_change_requests_check_status() RETURNS trigger
LANGUAGE plpgsql
SET search_path = pg_catalog, public, pg_temp
AS $fn$
BEGIN
    IF NEW.status IS DISTINCT FROM OLD.status AND NOT (
           OLD.status = 'PENDING'
        OR (OLD.status = 'APPROVED' AND NEW.status = 'APPLIED')
        OR (OLD.status = 'APPROVED' AND NEW.status = 'NOT_APPLIED' AND OLD.kind = 'SETTLE' AND NEW.closed_at IS NOT NULL)) THEN
        RAISE EXCEPTION 'loan change request status cannot move from % to %', OLD.status, NEW.status USING ERRCODE = '23514';
    END IF;
    IF (NEW.loan_id, NEW.employee_id, NEW.kind, NEW.payload, NEW.reason, NEW.requested_by_membership_id)
       IS DISTINCT FROM (OLD.loan_id, OLD.employee_id, OLD.kind, OLD.payload, OLD.reason, OLD.requested_by_membership_id) THEN
        RAISE EXCEPTION 'a loan change request cannot change' USING ERRCODE = '23514';
    END IF;
    IF (NEW.closed_at, NEW.closed_by_membership_id, NEW.close_reason)
       IS DISTINCT FROM (OLD.closed_at, OLD.closed_by_membership_id, OLD.close_reason)
       AND NOT (OLD.status = 'APPROVED' AND NEW.status = 'NOT_APPLIED') THEN
        RAISE EXCEPTION 'a loan change request is closed once, from APPROVED' USING ERRCODE = '23514';
    END IF;
    RETURN NEW;
END
$fn$;
REVOKE ALL ON FUNCTION loan_change_requests_check_status() FROM PUBLIC;

-- (3) Two more kinds in the loan's history. Check the constraint's name first (0036 did not name it).
ALTER TABLE loan_events DROP CONSTRAINT loan_events_kind_check;
ALTER TABLE loan_events ADD CONSTRAINT loan_events_kind_check CHECK (kind IN (
    'DISBURSED', 'DISBURSEMENT_CORRECTED', 'SHIFTED', 'POSTPONED', 'RESCHEDULED', 'SETTLED_EARLY', 'CANCELLED',
    'CHANGE_REQUESTED', 'CHANGE_DECIDED', 'CHANGE_CLOSED'));
```
No new permission: both actions are covered by existing ones. During a release the old server answers an error for the history of a loan that
already has one of the new kinds (`LoanEventKind::from_db`); this lasts until the old tasks are gone.

## API (contract: additive)
| Call | Right | Body | Refusals |
|------|-------|------|----------|
| `POST /v1/loans/{loan_id}/disbursement/corrections` | `loans.loan.disburse` on the employee, never one's own loan | `paid_on`, `method`, `reference`, `reason` (10–300), `corrections_seen` | 409 NOT_DISBURSED · 409 STALE · 400 as for the payout (date from the approval to today, reference for a transfer) · 400 NOTHING_CHANGED |
| `POST /v1/loans/{loan_id}/change-requests/{request_id}/close` | `loans.loan.manage` on the employee, never one's own loan | `reason` (10–300) | 409 NOT_OPEN unless it is an approved early-payment request |
| `POST /v1/loans/{loan_id}/change-requests/{request_id}/withdraw` | `loans.loan.request`, his own loan only | `reason` (optional, up to 300) | 409 NOT_OPEN · 403 somebody else's |

- The first answers the `Loan`, the other two the `LoanChangeRequest`. 404 for an unknown or foreign id, or a request of another loan.
- `Loan.disbursement` shows the valid record and gets an optional `corrections`: each with `paid_on`, `method`, `reference`, `reason`,
  `corrected_at`, and the first entry as the oldest. Left out when there are none. The employee sees them too, with the reason, as he sees the
  reason of every other HR change: the form must say so.
- `LoanChangeRequest` gets optional `closed_at` and `close_reason`.
- New history kinds: `DISBURSEMENT_CORRECTED`, `CHANGE_CLOSED`.
- Audit: what kind of field changed, the dates and methods, `has_reference`; never the reference or the reason.

## Server rules
- Lock the loan first in all three, then the request. `settle` and the approval decision take the same lock, so a payment and a closing at the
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

## Other owners
- claude-ux: spec ux/13 §4.2 says «لا يمكن تعديل الصرف بعد تسجيله»; after this card only the amount is final. §6.3 needs the closing.
- claude-web: «تصحيح بيانات الصرف» on the payout, «إغلاق دون سداد» for HR and «سحب الطلب» for the employee on an approved request; texts for
  `NOT_PAID`, `WITHDRAWN` and the two history kinds, before or together with the server.

## Log
- 2026-12-16 claude-backend: card written after the decision in T-0193; nothing built, the SQL was not run.
