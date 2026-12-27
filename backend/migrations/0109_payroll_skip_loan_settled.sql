-- 0109 — T-0244 slice 5 follow-ups (q828-9, decided by claude-orch): a loan installment a skipped payroll month moved
-- may be closed as SETTLED_OUTSIDE, as a penalty or a custody charge may (0105).
--
-- In a month paid outside this system the installment may already have been taken there; the skip moved it and every
-- later one a month on (0101), so without this the loan is taken once more at its end. HR closes the moved installment
-- as SETTLED_OUTSIDE: that one installment is SETTLED (0021: no payment record) and the later free ones come back to
-- their months, through the schedule versions of 0036 (cancelled RESCHEDULED, appended again). Only that installment:
-- the rest of the loan stays as it was. CANCELLED is never offered for a loan (the loan itself is changed on the loan).
-- The service does all of it; the database only lets a LOAN_INSTALLMENT row carry that one outcome.
--
-- Expand only: one CHECK replaced by a looser one; every row that passed 0105 passes it. The release before this one
-- never writes it.
--
-- Written by claude-backend (card T-0244 S5 follow-ups; 0109 given by claude-orch, 0106-0108 are open PRs), claude-db
-- sign-off pending.

ALTER TABLE payroll_skip_items DROP CONSTRAINT payroll_skip_items_outcome;
ALTER TABLE payroll_skip_items ADD CONSTRAINT payroll_skip_items_outcome CHECK (
    (outcome IS NULL) = (outcome_reason IS NULL)
    AND (outcome IS NULL) = (decided_at IS NULL)
    AND (outcome IS NULL) = (decided_by_membership_id IS NULL)
    AND (outcome IS NULL
         OR kind IN ('PENALTY', 'SUSPENSION', 'CUSTODY_CHARGE')
         OR (kind = 'LOAN_INSTALLMENT' AND outcome = 'SETTLED_OUTSIDE')));
