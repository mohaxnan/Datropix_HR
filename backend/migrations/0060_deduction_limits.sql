-- 0060 — T-0229: what the labor law asks for before a salary is cut (knowledge/saudi-labor-rules.md, section 14).
--
-- (1) payroll_court_decisions: a court allowed more than half of the wage due to be deducted from one employee (Art. 93).
--     Recorded by HR, ended once, never edited and never deleted. One decision in force per employee.
-- (2) payroll_difference_consents: the date of the employee's written consent to take back one attendance difference
--     (Art. 92). Insert-only; the newest row of the same difference counts, and a row without a date takes it back. The
--     consent belongs to exactly this person, month, amount and these changed days: another amount needs another consent.
-- (3) payroll_run_entries.consent_on: the same date for an amount typed by hand ("overpaid in an earlier month").
--
-- Neither table points to a payroll run: a run may be deleted (0058) or calculated again, and both stay.
-- The reference of a court decision is under RLS, never logged, never in an audit row or a notice.
--
-- Works with the code of the release before it: new tables and a nullable column; no existing row changes.
-- Written by claude-backend (card T-0229; 0061 given by claude-orch, 0060 before the merge), claude-db sign-off
-- 2026-12-17 (SQL hash 6816428f182b0f6c).

CREATE TABLE payroll_court_decisions (
    id                        uuid        PRIMARY KEY DEFAULT gen_random_uuid(),
    tenant_id                 uuid        NOT NULL REFERENCES tenants (id),
    employee_id               uuid        NOT NULL,
    reference                 text        NOT NULL CHECK (char_length(btrim(reference)) BETWEEN 1 AND 120),
    decided_on                date        NOT NULL,
    -- The most that may be deducted in one month, everything together: halalas, or a share of the wage due.
    month_amount              bigint      CHECK (month_amount BETWEEN 1 AND 100000000000),
    -- Basis points; half is allowed without a court.
    share_bp                  integer     CHECK (share_bp BETWEEN 5001 AND 10000),
    created_by_membership_id  uuid        NOT NULL,
    created_at                timestamptz NOT NULL DEFAULT now(),
    ended_at                  timestamptz,
    ended_by_membership_id    uuid,
    UNIQUE (tenant_id, id),
    CONSTRAINT payroll_court_decisions_one_limit CHECK ((month_amount IS NULL) <> (share_bp IS NULL)),
    CONSTRAINT payroll_court_decisions_ended CHECK ((ended_at IS NULL) = (ended_by_membership_id IS NULL)),
    CONSTRAINT payroll_court_decisions_employee_fk FOREIGN KEY (tenant_id, employee_id)
        REFERENCES employees (tenant_id, id),
    CONSTRAINT payroll_court_decisions_created_by_fk FOREIGN KEY (tenant_id, created_by_membership_id)
        REFERENCES user_memberships (tenant_id, id),
    CONSTRAINT payroll_court_decisions_ended_by_fk FOREIGN KEY (tenant_id, ended_by_membership_id)
        REFERENCES user_memberships (tenant_id, id)
);
CREATE UNIQUE INDEX payroll_court_decisions_in_force ON payroll_court_decisions (tenant_id, employee_id)
    WHERE ended_at IS NULL;
CREATE INDEX payroll_court_decisions_employee ON payroll_court_decisions (tenant_id, employee_id);
COMMENT ON TABLE payroll_court_decisions IS
    'Tenant-owned. A court allowed more than half of the wage due to be deducted (Art. 93); ended once, never changed (T-0229).';

-- Ended once. Every other column has no UPDATE grant.
CREATE FUNCTION payroll_court_decisions_check_end() RETURNS trigger
LANGUAGE plpgsql
SET search_path = pg_catalog, public, pg_temp
AS $fn$
BEGIN
    IF OLD.ended_at IS NOT NULL THEN
        RAISE EXCEPTION 'an ended court decision cannot change' USING ERRCODE = '23514';
    END IF;
    RETURN NEW;
END
$fn$;
REVOKE ALL ON FUNCTION payroll_court_decisions_check_end() FROM PUBLIC;
CREATE TRIGGER payroll_court_decisions_check_end BEFORE UPDATE ON payroll_court_decisions
    FOR EACH ROW EXECUTE FUNCTION payroll_court_decisions_check_end();

ALTER TABLE payroll_court_decisions ENABLE ROW LEVEL SECURITY;
ALTER TABLE payroll_court_decisions FORCE ROW LEVEL SECURITY;
CREATE POLICY tenant_isolation ON payroll_court_decisions
    USING (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid)
    WITH CHECK (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid);

-- Both runtime roles, as the other payroll tables (the isolation suite probes the keys as each of them).
GRANT SELECT ON payroll_court_decisions TO app_user, app_worker;
GRANT INSERT (tenant_id, employee_id, reference, decided_on, month_amount, share_bp, created_by_membership_id)
    ON payroll_court_decisions TO app_user, app_worker;
GRANT UPDATE (ended_at, ended_by_membership_id) ON payroll_court_decisions TO app_user, app_worker;

CREATE TABLE payroll_difference_consents (
    id                        uuid        PRIMARY KEY DEFAULT gen_random_uuid(),
    tenant_id                 uuid        NOT NULL REFERENCES tenants (id),
    employee_id               uuid        NOT NULL,
    -- The month of the changed days.
    month                     date        NOT NULL CHECK (extract(day FROM month) = 1),
    -- Halalas, below zero: what is taken.
    amount                    bigint      NOT NULL CHECK (amount BETWEEN -100000000000 AND -1),
    -- time_sheet_differences.id, ascending.
    difference_ids            uuid[]      NOT NULL CHECK (cardinality(difference_ids) BETWEEN 1 AND 100),
    -- NULL = a consent recorded before by mistake no longer counts.
    consent_on                date,
    created_by_membership_id  uuid        NOT NULL,
    -- The moment of the insert, not of the transaction: the newest row counts.
    created_at                timestamptz NOT NULL DEFAULT clock_timestamp(),
    UNIQUE (tenant_id, id),
    CONSTRAINT payroll_difference_consents_employee_fk FOREIGN KEY (tenant_id, employee_id)
        REFERENCES employees (tenant_id, id),
    CONSTRAINT payroll_difference_consents_created_by_fk FOREIGN KEY (tenant_id, created_by_membership_id)
        REFERENCES user_memberships (tenant_id, id)
);
CREATE INDEX payroll_difference_consents_employee ON payroll_difference_consents (tenant_id, employee_id);
COMMENT ON TABLE payroll_difference_consents IS
    'Tenant-owned, insert-only. The written consent to take back one attendance difference; the newest row counts (T-0229).';

ALTER TABLE payroll_difference_consents ENABLE ROW LEVEL SECURITY;
ALTER TABLE payroll_difference_consents FORCE ROW LEVEL SECURITY;
CREATE POLICY tenant_isolation ON payroll_difference_consents
    USING (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid)
    WITH CHECK (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid);

GRANT SELECT ON payroll_difference_consents TO app_user, app_worker;
GRANT INSERT (tenant_id, employee_id, month, amount, difference_ids, consent_on, created_by_membership_id)
    ON payroll_difference_consents TO app_user, app_worker;

ALTER TABLE payroll_run_entries
    ADD COLUMN consent_on date,
    ADD CONSTRAINT payroll_run_entries_consent CHECK (consent_on IS NULL OR kind = 'DEDUCTION');
COMMENT ON COLUMN payroll_run_entries.consent_on IS
    'DEDUCTION: the date of the employee''s written consent to this amount (T-0229).';
GRANT INSERT (consent_on), UPDATE (consent_on) ON payroll_run_entries TO app_user;
