-- 0055 — T-0203 slice 1: the correction of one locked payslip: what was paid, what is right, the difference, why.
--
-- Works with the code of the release before it: one new table, nothing else changes and no row is written. A locked run
-- and its payslips stay frozen (triggers of 0020). What a run pays or takes of a correction is a line of that run's
-- payslip with the correction's id in it; what is still owed is read from those lines, so no counter is kept here.
-- The reason is free text: under RLS, never logged, never in an audit row.
--
-- The service corrects payslips of LOCKED runs only. Second layer: the foreign key below keeps the payslip from being
-- deleted, so an open run with a correction could not be calculated again without an error.
--
-- Written by claude-backend (card T-0203; 0055 given by claude-orch, 0049 to 0054 belong to other cards), claude-db sign-off pending.

CREATE TABLE payroll_payslip_corrections (
    id                        uuid        PRIMARY KEY DEFAULT gen_random_uuid(),
    tenant_id                 uuid        NOT NULL REFERENCES tenants (id),
    -- The corrected payslip.
    run_id                    uuid        NOT NULL,
    employee_id               uuid        NOT NULL,
    -- 1 starts from the payslip, each later one from the right values of the one before it that still stands.
    seq                       integer     NOT NULL CHECK (seq BETWEEN 1 AND 100),
    -- Payslip lines as in payroll_payslips.lines.
    wrong_lines               jsonb       NOT NULL CHECK (jsonb_typeof(wrong_lines) = 'array')
                                                   CHECK (octet_length(wrong_lines::text) <= 65536),
    right_lines               jsonb       NOT NULL CHECK (jsonb_typeof(right_lines) = 'array')
                                                   CHECK (octet_length(right_lines::text) <= 65536),
    -- Line codes HR typed or kept, here or in an earlier correction: a later calculation leaves them alone.
    by_hand                   text[]      NOT NULL DEFAULT '{}' CHECK (cardinality(by_hand) <= 100),
    -- The full monthly wage behind right_lines (halalas); NULL = not known (a payslip from before T-0198d).
    monthly_wage              bigint      CHECK (monthly_wage >= 0),
    -- Right less wrong, in halalas: > 0 is owed to the employee, < 0 by him.
    net_difference            bigint      NOT NULL CHECK (net_difference BETWEEN -100000000000 AND 100000000000),
    -- The employer's social insurance share, right less wrong. Reported by HR; in no run's totals.
    employer_difference       bigint      NOT NULL CHECK (employer_difference BETWEEN -100000000000 AND 100000000000),
    reason                    text        NOT NULL CHECK (char_length(reason) BETWEEN 10 AND 500),
    -- The date of the employee's written consent to the deduction (R-DD-01).
    consent_on                date,
    created_by_membership_id  uuid        NOT NULL,
    -- The moment of the insert, not of the transaction: it is compared with the moment a later run was sent.
    created_at                timestamptz NOT NULL DEFAULT clock_timestamp(),
    cancelled_at              timestamptz,
    -- MISTAKE: it never counted. FINAL_SETTLEMENT: right, and HR settled the rest by hand when the employee left.
    cancel_reason             text        CHECK (cancel_reason IN ('MISTAKE', 'FINAL_SETTLEMENT')),
    UNIQUE (tenant_id, id),
    UNIQUE (tenant_id, run_id, employee_id, seq),
    CHECK ((net_difference < 0) = (consent_on IS NOT NULL)),
    CHECK ((cancelled_at IS NULL) = (cancel_reason IS NULL)),
    CONSTRAINT payroll_payslip_corrections_payslip_fk FOREIGN KEY (tenant_id, run_id, employee_id)
        REFERENCES payroll_payslips (tenant_id, run_id, employee_id),
    CONSTRAINT payroll_payslip_corrections_created_by_fk FOREIGN KEY (tenant_id, created_by_membership_id)
        REFERENCES user_memberships (tenant_id, id)
);
CREATE INDEX payroll_payslip_corrections_employee ON payroll_payslip_corrections (tenant_id, employee_id);
COMMENT ON TABLE payroll_payslip_corrections IS
    'Tenant-owned. Corrections of locked payslips: paid, right, difference, reason; insert-only but for closing it once (T-0203).';

-- Cancelled once, and never brought back. Every other column has no UPDATE grant.
CREATE FUNCTION payroll_payslip_corrections_check_cancel() RETURNS trigger
LANGUAGE plpgsql
SET search_path = pg_catalog, public, pg_temp
AS $fn$
BEGIN
    IF OLD.cancelled_at IS NOT NULL THEN
        RAISE EXCEPTION 'a cancelled payslip correction cannot change' USING ERRCODE = '23514';
    END IF;
    RETURN NEW;
END
$fn$;
REVOKE ALL ON FUNCTION payroll_payslip_corrections_check_cancel() FROM PUBLIC;
CREATE TRIGGER payroll_payslip_corrections_check_cancel BEFORE UPDATE ON payroll_payslip_corrections
    FOR EACH ROW EXECUTE FUNCTION payroll_payslip_corrections_check_cancel();

ALTER TABLE payroll_payslip_corrections ENABLE ROW LEVEL SECURITY;
ALTER TABLE payroll_payslip_corrections FORCE ROW LEVEL SECURITY;
CREATE POLICY tenant_isolation ON payroll_payslip_corrections
    USING (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid)
    WITH CHECK (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid);

GRANT SELECT ON payroll_payslip_corrections TO app_user, app_worker;
-- Both runtime roles, as the other payroll tables (the isolation suite probes the keys as each of them).
GRANT INSERT (tenant_id, run_id, employee_id, seq, wrong_lines, right_lines, by_hand, monthly_wage, net_difference,
              employer_difference, reason, consent_on, created_by_membership_id)
    ON payroll_payslip_corrections TO app_user, app_worker;
GRANT UPDATE (cancelled_at, cancel_reason) ON payroll_payslip_corrections TO app_user, app_worker;
