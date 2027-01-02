-- 0171 — T-0280 S7: what kind of pay change it is, and a raise whose past months are not paid.
--
-- (1) contract_pay_changes, three columns (all NULL for every row before this file and for a change that says nothing):
--       `kind`                RAISE or CORRECTION (of an amount that was entered wrong).
--       `agreed_from`         only of a RAISE whose past is not paid: the day it was agreed from. `effective_from` stays the day
--                             from which it is PAID, so every reader of pay goes on as before: the closed months keep the
--                             pay they had, and no correction or difference of them sees the raise.
--       `past_unpaid_reason`  why the months between the two days are not paid. Both or neither.
--     They stand on the row that was entered, never on one that was carried to a later date. Insert-only like the rest of the row.
--     The index serves the history line, which shows them.
-- (2) payroll_late_joiners (0167): a decision that was taken back stays taken back (q0167-1). The runtime role holds UPDATE on
--     the three columns, so until now SQL of it could have made an old decision stand again.
--
-- Expand only: no row is written or changed. The release before writes rows without the columns and reads none of them. No new
-- permission.
--
-- Written by claude-backend (card T-0280 S7; 0171 given by claude-orch), claude-db sign-off needed.

-- (1) ---------------------------------------------------------------------------------------------------------------

ALTER TABLE contract_pay_changes
    ADD COLUMN kind               text CONSTRAINT contract_pay_changes_kind CHECK (kind IN ('RAISE', 'CORRECTION')),
    ADD COLUMN agreed_from        date,
    ADD COLUMN past_unpaid_reason text
        CONSTRAINT contract_pay_changes_past_unpaid_reason CHECK (char_length(past_unpaid_reason) BETWEEN 10 AND 300),
    ADD CONSTRAINT contract_pay_changes_past_unpaid CHECK (
        (agreed_from IS NULL AND past_unpaid_reason IS NULL)
        OR (agreed_from IS NOT NULL AND past_unpaid_reason IS NOT NULL AND agreed_from < effective_from
            AND kind IS NOT NULL AND kind = 'RAISE'));
COMMENT ON COLUMN contract_pay_changes.agreed_from IS
    'The day a raise was agreed from when the months before effective_from are not paid by it; NULL otherwise (T-0280).';

CREATE INDEX contract_pay_changes_history_event ON contract_pay_changes (tenant_id, history_event_id);

GRANT INSERT (kind, agreed_from, past_unpaid_reason) ON contract_pay_changes TO app_user, app_worker;

-- (2) ---------------------------------------------------------------------------------------------------------------

CREATE FUNCTION payroll_late_joiners_taken_back_once() RETURNS trigger
LANGUAGE plpgsql
SET search_path = pg_catalog, public, pg_temp
AS $fn$
BEGIN
    RAISE EXCEPTION 'a decision about somebody who joined late that was taken back cannot change' USING ERRCODE = '23514';
END
$fn$;
REVOKE ALL ON FUNCTION payroll_late_joiners_taken_back_once() FROM PUBLIC;
CREATE TRIGGER payroll_late_joiners_taken_back_once BEFORE UPDATE ON payroll_late_joiners
    FOR EACH ROW WHEN (OLD.taken_back_at IS NOT NULL)
    EXECUTE FUNCTION payroll_late_joiners_taken_back_once();
