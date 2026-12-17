-- 0054 — T-0170 part 3: two of the company's names that mean the same are joined, and a deduction name says what allows it.
--
-- (1) payroll_entry_names + joined_into: the line code of the name that took this one over. A joined name stays as a row: runs that
--     were sent or locked carry its code, and typing it again finds the other name. It is always a stopped name too, so the
--     code of the release before offers it nowhere and takes no new entry with it. The trigger keeps the links one step deep
--     (never to a joined name, never from a name others were joined into) inside one company and one kind, and never undone.
--     A trigger and not a foreign key: the link is a line code, names are never deleted, and the isolation suite would ask
--     for INSERT on the link, which no role needs.
-- (2) payroll_entry_names + legal_basis, legal_basis_note: what allows a deduction with this name (Labor Law Art. 92), as HR
--     recorded it. A record only: no calculation, limit or approval reads it. NULL = not recorded.
-- (3) UPDATE on the three columns for the api (app_user) only. No INSERT, no DELETE, nothing for the worker.
--
-- Entries of open runs take the other code through the UPDATE right of 0043; the triggers of 0020 refuse it for every other run.
-- Additive: no table, no permission, no row is written. The code of the release before keeps working on this schema; using a
-- joined name again is then refused by the CHECK below.
-- Written by claude-backend (card T-0170; 0054 given by claude-orch, 0055 before the merge), claude-db sign-off 2026-12-17 (SQL hash c9caca245f5a9135).

ALTER TABLE payroll_entry_names
    ADD COLUMN joined_into text,
    ADD COLUMN legal_basis text CHECK (legal_basis IN (
        'WRITTEN_CONSENT', 'EMPLOYER_LOAN', 'STATUTORY', 'SAVINGS_FUND', 'HOUSING_SCHEME', 'VIOLATION_OR_DAMAGE',
        'COURT_ORDER')),
    ADD COLUMN legal_basis_note text CHECK (char_length(legal_basis_note) BETWEEN 1 AND 500),
    ADD CONSTRAINT payroll_entry_names_joined CHECK (joined_into IS NULL OR stopped_at IS NOT NULL),
    ADD CONSTRAINT payroll_entry_names_basis CHECK (legal_basis IS NULL OR kind = 'DEDUCTION'),
    ADD CONSTRAINT payroll_entry_names_basis_note CHECK (legal_basis_note IS NULL OR legal_basis IS NOT NULL);
COMMENT ON COLUMN payroll_entry_names.joined_into IS
    'The code of the name that took this one over (T-0170); set once, then only moved on with that name. NULL = not joined.';
COMMENT ON COLUMN payroll_entry_names.legal_basis IS
    'What allows a deduction with this name, as HR recorded it (T-0170). A record: nothing is calculated from it.';
COMMENT ON COLUMN payroll_entry_names.legal_basis_note IS 'Free text by HR: stays under RLS, never logged or printed.';
GRANT UPDATE (joined_into, legal_basis, legal_basis_note) ON payroll_entry_names TO app_user;

CREATE FUNCTION payroll_entry_names_check_join() RETURNS trigger
LANGUAGE plpgsql
SET search_path = pg_catalog, public, pg_temp
AS $fn$
BEGIN
    IF NEW.joined_into IS NOT DISTINCT FROM OLD.joined_into THEN
        RETURN NEW;
    END IF;
    IF NEW.joined_into IS NULL THEN
        RAISE EXCEPTION 'joined names cannot be separated' USING ERRCODE = '23514';
    END IF;
    IF NEW.joined_into = NEW.code
       OR NOT EXISTS (SELECT 1 FROM payroll_entry_names other
                       WHERE other.tenant_id = NEW.tenant_id AND other.kind = NEW.kind
                         AND other.code = NEW.joined_into AND other.joined_into IS NULL)
       OR EXISTS (SELECT 1 FROM payroll_entry_names joined
                   WHERE joined.tenant_id = NEW.tenant_id AND joined.joined_into = NEW.code) THEN
        RAISE EXCEPTION 'a name is joined into another name of its kind that is not joined itself' USING ERRCODE = '23514';
    END IF;
    RETURN NEW;
END
$fn$;
REVOKE ALL ON FUNCTION payroll_entry_names_check_join() FROM PUBLIC;
CREATE TRIGGER payroll_entry_names_check_join BEFORE UPDATE OF joined_into ON payroll_entry_names
    FOR EACH ROW EXECUTE FUNCTION payroll_entry_names_check_join();
