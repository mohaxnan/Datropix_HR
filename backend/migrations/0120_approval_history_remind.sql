-- 0120 — T-0236 slice 6 A3: a reminder is a line of the request's history. Event REMIND in `approval_history`:
-- the step that waited, when, and who pressed (NULL = the daily scan before the time limit). Until now a reminder
-- was only a notice and an audit event, so nobody who opens the request could read who reminded the approver.
--
-- Expand only: one CHECK widened, no table, column, grant, trigger or function; no row is changed. Reminders sent
-- before this migration stay what they were (notices, audit) and get no line.
-- The release before this one never writes REMIND. While both run, it would show such a line as CANCEL in the
-- history (its fallback for an unknown event); nothing is decided from that.
--
-- Written by claude-backend (0120 given by claude-orch; 0115-0119 are open or planned PRs), claude-db sign-off pending.

ALTER TABLE approval_history DROP CONSTRAINT approval_history_event_check;
ALTER TABLE approval_history
    ADD CONSTRAINT approval_history_event_check
        CHECK (event IN ('SUBMIT', 'RESUBMIT', 'APPROVE', 'REJECT', 'RETURN', 'DELEGATE', 'SKIP', 'ESCALATE',
                         'CANCEL', 'REMIND'));
