-- 0187 — T-0261 S1 (q1171-1): a transfer remembers the value date and the kind of money of its bank file.
--
-- The bank knows a file by its reference, which is made from the run, the people, the value date and the kind of money. The same
-- people on another day, or as another kind, are a new file for the bank: it would pay them a second time. So the api makes the
-- file of a transfer again as it was, and asks before it makes another one.
--
-- (1) payroll_transfers + file_value_date, file_wage_type: of the file made last; both or none, and only with `file_exported_at`. NULL
--     with `file_exported_at` = made before this migration: nobody knows its day, so the api asks every time.
-- (2) payroll_transfers_check() as in 0177; the two columns may change while the transfer is PREPARED, and never after.
--
-- No row is changed. Expand only: the release before does not know the columns and leaves them as they are. A file it makes again
-- while both releases run may carry a day that is not stored here. Lock: ACCESS EXCLUSIVE on payroll_transfers while the CHECK reads
-- it once (small). Rollback: put back the function of 0177, then drop the two columns.
--
-- Written by claude-backend (card T-0261; 0187 given by claude-orch: the numbers before it belong to open branches, so the
-- gapless test stays red until they merge), sign-off pending.

-- (1) ---------------------------------------------------------------------------------------------------------------

ALTER TABLE payroll_transfers
    ADD COLUMN file_value_date date,
    ADD COLUMN file_wage_type  text CHECK (file_wage_type IN ('WAGES', 'SETTLEMENTS')),
    ADD CONSTRAINT payroll_transfers_file CHECK (
        (file_value_date IS NULL) = (file_wage_type IS NULL)
        AND (file_value_date IS NULL OR file_exported_at IS NOT NULL));
COMMENT ON COLUMN payroll_transfers.file_value_date IS
    'The day the bank pays the file made last; NULL = no file, or made before 0187 (T-0261).';
COMMENT ON COLUMN payroll_transfers.file_wage_type IS
    'The kind of money of the file made last (T-0261).';
GRANT UPDATE (file_value_date, file_wage_type) ON payroll_transfers TO app_user;

-- (2) ---------------------------------------------------------------------------------------------------------------

CREATE OR REPLACE FUNCTION payroll_transfers_check() RETURNS trigger
LANGUAGE plpgsql
SET search_path = pg_catalog, public, pg_temp
AS $fn$
DECLARE
    tracked boolean;
    moved   CONSTANT text[] := ARRAY['state', 'planned_on', 'paid_on', 'reference', 'reason', 'paid_by_membership_id', 'paid_at',
                                     'cancelled_by_membership_id', 'cancelled_at', 'cancel_reason', 'file_exported_at',
                                     'file_value_date', 'file_wage_type', 'version'];
    paid    CONSTANT text[] := ARRAY['state', 'cancelled_by_membership_id', 'cancelled_at', 'cancel_reason', 'version'];
BEGIN
    IF TG_OP = 'INSERT' THEN
        SELECT r.payments_tracked INTO tracked FROM payroll_runs r WHERE r.tenant_id = NEW.tenant_id AND r.id = NEW.run_id;
        -- No such run in this company: the foreign key (or RLS) refuses the row.
        IF FOUND AND NOT tracked THEN
            RAISE EXCEPTION 'a transfer is made only for a locked payroll run that is tracked' USING ERRCODE = '23514';
        END IF;
        IF NEW.state = 'CANCELLED' THEN
            RAISE EXCEPTION 'a transfer starts as prepared or paid' USING ERRCODE = '23514';
        END IF;
        RETURN NEW;
    END IF;
    IF NEW IS NOT DISTINCT FROM OLD THEN
        RETURN NEW;
    END IF;
    IF (to_jsonb(NEW) - moved) IS DISTINCT FROM (to_jsonb(OLD) - moved) OR OLD.state = 'CANCELLED' THEN
        RAISE EXCEPTION 'this of a transfer never changes' USING ERRCODE = '23514';
    END IF;
    -- A paid one is only cancelled: day, number and reason stay as they were written.
    IF OLD.state = 'PAID' AND (NEW.state <> 'CANCELLED' OR (to_jsonb(NEW) - paid) IS DISTINCT FROM (to_jsonb(OLD) - paid)) THEN
        RAISE EXCEPTION 'a paid transfer can only be cancelled' USING ERRCODE = '23514';
    END IF;
    IF NEW.state <> OLD.state AND NEW.version <> OLD.version + 1 OR NEW.version NOT IN (OLD.version, OLD.version + 1) THEN
        RAISE EXCEPTION 'the version of a transfer counts up with its state' USING ERRCODE = '23514';
    END IF;
    IF NEW.state = 'CANCELLED' AND (
           EXISTS (SELECT 1 FROM payroll_transfer_people p
                   WHERE p.tenant_id = NEW.tenant_id AND p.transfer_id = NEW.id AND p.closed_at IS NULL)
        OR EXISTS (SELECT 1 FROM payroll_salary_places s
                   WHERE s.tenant_id = NEW.tenant_id AND s.transfer_id = NEW.id AND s.closed_at IS NULL)) THEN
        RAISE EXCEPTION 'a transfer is cancelled after all of its salaries are free' USING ERRCODE = '23514';
    END IF;
    RETURN NEW;
END
$fn$;
