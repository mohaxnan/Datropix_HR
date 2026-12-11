-- T-0121 · Payroll v1 (module `payroll`): recurring pay components, GOSI rates as data, monthly payroll runs per
-- legal entity, run entries (one-off additions / deductions, overtime) and payslips.
--   payroll_pay_components  recurring components of one employee beyond the contract (transport, food, …), dated
--   payroll_gosi_rates      GOSI contribution rates per regime, effective-dated DATA (seeded per tenant on first use)
--   payroll_runs            one run per legal entity and month: DRAFT → CALCULATED → REVIEWED → APPROVED → LOCKED
--   payroll_run_entries     one-off additions / deductions and overtime minutes of an employee in a run
--   payroll_payslips        the calculated payslip of an employee in a run (self-describing lines)
-- Basic salary, housing and other allowances come from the people `contracts` (through the people crate).
-- Every table is tenant-owned and follows the 0015 pattern: tenant_id NOT NULL + FK, UNIQUE (tenant_id, id),
-- composite FKs, ENABLE + FORCE RLS, policy tenant_isolation, column grants. app_user and app_worker get the
-- same rights (the worker applies approval decisions). Money: integer halalas. Rates: basis points (10000 = 100 %).
-- A REVIEWED / APPROVED run cannot change its totals, a LOCKED run cannot change at all, and the entries and
-- payslips of a run change only while it is DRAFT or CALCULATED (triggers below).

-- payroll_pay_components ------------------------------------------------------------------------

CREATE TABLE payroll_pay_components (
    id              uuid        PRIMARY KEY DEFAULT gen_random_uuid(),
    tenant_id       uuid        NOT NULL REFERENCES tenants (id),
    employee_id     uuid        NOT NULL,
    -- BASIC / HOUSING / OTHER are the contract's own components and cannot be used here.
    code            text        NOT NULL CHECK (code ~ '^[A-Z][A-Z0-9_]{0,30}$')
                                CHECK (code NOT IN ('BASIC', 'HOUSING', 'OTHER')),
    name_ar         text        NOT NULL CHECK (char_length(name_ar) BETWEEN 1 AND 100),
    name_en         text        NOT NULL CHECK (char_length(name_en) BETWEEN 1 AND 100),
    -- Monthly amount in halalas.
    amount          bigint      NOT NULL CHECK (amount BETWEEN 1 AND 100000000000),
    effective_from  date        NOT NULL,
    -- Inclusive; NULL = open-ended.
    effective_to    date,
    created_at      timestamptz NOT NULL DEFAULT now(),
    UNIQUE (tenant_id, id),
    CHECK (effective_to IS NULL OR effective_to >= effective_from),
    CONSTRAINT payroll_pay_components_employee_fk FOREIGN KEY (tenant_id, employee_id)
        REFERENCES employees (tenant_id, id)
);
CREATE INDEX payroll_pay_components_employee ON payroll_pay_components (tenant_id, employee_id, effective_from);
COMMENT ON TABLE payroll_pay_components IS
    'Tenant-owned. Recurring pay components of an employee beyond the contract, effective-dated (T-0121).';

-- payroll_gosi_rates ----------------------------------------------------------------------------

CREATE TABLE payroll_gosi_rates (
    id                 uuid        PRIMARY KEY DEFAULT gen_random_uuid(),
    tenant_id          uuid        NOT NULL REFERENCES tenants (id),
    -- SAUDI_LEGACY: Saudis insured before the 2024 social insurance law; SAUDI_NEW: Saudis insured under it;
    -- NON_SAUDI: occupational hazards only.
    regime             text        NOT NULL CHECK (regime IN ('SAUDI_LEGACY', 'SAUDI_NEW', 'NON_SAUDI')),
    -- The version applies from this civil date until the next version of the same regime.
    effective_from     date        NOT NULL,
    employee_rate_bp   integer     NOT NULL CHECK (employee_rate_bp BETWEEN 0 AND 10000),
    employer_rate_bp   integer     NOT NULL CHECK (employer_rate_bp BETWEEN 0 AND 10000),
    -- Contribution wage bounds (halalas, per month).
    min_wage           bigint      NOT NULL DEFAULT 0 CHECK (min_wage >= 0),
    max_wage           bigint      NOT NULL CHECK (max_wage > 0),
    -- Seeded values are the commonly published ones: verify against GOSI before production use.
    needs_verification boolean     NOT NULL DEFAULT true,
    note               text        CHECK (char_length(note) <= 500),
    created_at         timestamptz NOT NULL DEFAULT now(),
    UNIQUE (tenant_id, id),
    UNIQUE (tenant_id, regime, effective_from),
    CHECK (min_wage <= max_wage)
);
COMMENT ON TABLE payroll_gosi_rates IS
    'Tenant-owned. GOSI contribution rates per regime, effective-dated data; seeded rates need verification (T-0121).';

-- payroll_runs ----------------------------------------------------------------------------------

CREATE TABLE payroll_runs (
    id                           uuid        PRIMARY KEY DEFAULT gen_random_uuid(),
    tenant_id                    uuid        NOT NULL REFERENCES tenants (id),
    legal_entity_id              uuid        NOT NULL,
    -- The calendar month: first and last day.
    period_start                 date        NOT NULL,
    period_end                   date        NOT NULL,
    status                       text        NOT NULL DEFAULT 'DRAFT'
                                             CHECK (status IN ('DRAFT', 'CALCULATED', 'REVIEWED', 'APPROVED', 'LOCKED')),
    -- The approvals request of the latest review (REVIEWED and later).
    approval_request_id          uuid,
    employee_count               integer     NOT NULL DEFAULT 0 CHECK (employee_count >= 0),
    gross_total                  bigint      NOT NULL DEFAULT 0,
    deduction_total              bigint      NOT NULL DEFAULT 0,
    net_total                    bigint      NOT NULL DEFAULT 0,
    employer_contribution_total  bigint      NOT NULL DEFAULT 0,
    warning_count                integer     NOT NULL DEFAULT 0 CHECK (warning_count >= 0),
    created_by_membership_id     uuid,
    locked_by_membership_id      uuid,
    calculated_at                timestamptz,
    reviewed_at                  timestamptz,
    approved_at                  timestamptz,
    locked_at                    timestamptz,
    created_at                   timestamptz NOT NULL DEFAULT now(),
    updated_at                   timestamptz NOT NULL DEFAULT now(),
    UNIQUE (tenant_id, id),
    -- One run per legal entity and month.
    UNIQUE (tenant_id, legal_entity_id, period_start),
    CHECK (period_end >= period_start),
    CHECK ((status = 'LOCKED') = (locked_at IS NOT NULL)),
    CONSTRAINT payroll_runs_legal_entity_fk FOREIGN KEY (tenant_id, legal_entity_id)
        REFERENCES legal_entities (tenant_id, id),
    CONSTRAINT payroll_runs_approval_fk FOREIGN KEY (tenant_id, approval_request_id)
        REFERENCES approval_requests (tenant_id, id),
    CONSTRAINT payroll_runs_created_by_fk FOREIGN KEY (tenant_id, created_by_membership_id)
        REFERENCES user_memberships (tenant_id, id),
    CONSTRAINT payroll_runs_locked_by_fk FOREIGN KEY (tenant_id, locked_by_membership_id)
        REFERENCES user_memberships (tenant_id, id)
);
CREATE UNIQUE INDEX payroll_runs_approval ON payroll_runs (tenant_id, approval_request_id)
    WHERE approval_request_id IS NOT NULL;
CREATE TRIGGER payroll_runs_updated_at BEFORE UPDATE ON payroll_runs
    FOR EACH ROW EXECUTE FUNCTION set_updated_at();
COMMENT ON TABLE payroll_runs IS
    'Tenant-owned. Monthly payroll run per legal entity; approval through approval_requests, then a manual lock (T-0121).';

-- The run's state machine: DRAFT → CALCULATED (re-calculation keeps CALCULATED) → REVIEWED (sent for approval)
-- → APPROVED (the approvals decision) → LOCKED (manual). A rejected / cancelled approval goes back to CALCULATED.
-- Totals change only while DRAFT / CALCULATED; a LOCKED run never changes.
CREATE FUNCTION payroll_runs_check_status() RETURNS trigger
LANGUAGE plpgsql
SET search_path = pg_catalog, public, pg_temp
AS $fn$
BEGIN
    IF OLD.status = 'LOCKED' THEN
        RAISE EXCEPTION 'a locked payroll run cannot change' USING ERRCODE = '23514';
    END IF;
    IF NEW.status IS DISTINCT FROM OLD.status AND NOT (
           (OLD.status = 'DRAFT' AND NEW.status = 'CALCULATED')
        OR (OLD.status = 'CALCULATED' AND NEW.status = 'REVIEWED')
        OR (OLD.status = 'REVIEWED' AND NEW.status IN ('APPROVED', 'CALCULATED'))
        OR (OLD.status = 'APPROVED' AND NEW.status = 'LOCKED')) THEN
        RAISE EXCEPTION 'payroll run status cannot move from % to %', OLD.status, NEW.status
            USING ERRCODE = '23514';
    END IF;
    IF OLD.status IN ('REVIEWED', 'APPROVED')
       AND (NEW.employee_count, NEW.gross_total, NEW.deduction_total, NEW.net_total,
            NEW.employer_contribution_total, NEW.warning_count, NEW.legal_entity_id, NEW.period_start)
           IS DISTINCT FROM
           (OLD.employee_count, OLD.gross_total, OLD.deduction_total, OLD.net_total,
            OLD.employer_contribution_total, OLD.warning_count, OLD.legal_entity_id, OLD.period_start) THEN
        RAISE EXCEPTION 'a reviewed payroll run cannot change its totals' USING ERRCODE = '23514';
    END IF;
    RETURN NEW;
END
$fn$;
REVOKE ALL ON FUNCTION payroll_runs_check_status() FROM PUBLIC;
CREATE TRIGGER payroll_runs_check_status BEFORE UPDATE ON payroll_runs
    FOR EACH ROW EXECUTE FUNCTION payroll_runs_check_status();

-- payroll_run_entries ---------------------------------------------------------------------------

CREATE TABLE payroll_run_entries (
    id                        uuid        PRIMARY KEY DEFAULT gen_random_uuid(),
    tenant_id                 uuid        NOT NULL REFERENCES tenants (id),
    run_id                    uuid        NOT NULL,
    employee_id               uuid        NOT NULL,
    kind                      text        NOT NULL CHECK (kind IN ('ADDITION', 'DEDUCTION', 'OVERTIME')),
    code                      text        NOT NULL CHECK (code ~ '^[A-Z][A-Z0-9_]{0,30}$'),
    -- ADDITION / DEDUCTION: the amount in halalas. OVERTIME: the minutes (the amount is calculated).
    amount                    bigint      CHECK (amount BETWEEN 1 AND 100000000000),
    overtime_minutes          integer     CHECK (overtime_minutes BETWEEN 1 AND 20000),
    -- Free text by HR: stays under RLS, never logged or published.
    note                      text        CHECK (char_length(note) <= 500),
    created_by_membership_id  uuid,
    created_at                timestamptz NOT NULL DEFAULT now(),
    UNIQUE (tenant_id, id),
    CHECK ((kind = 'OVERTIME') = (overtime_minutes IS NOT NULL)),
    CHECK ((kind = 'OVERTIME') = (amount IS NULL)),
    CONSTRAINT payroll_run_entries_run_fk FOREIGN KEY (tenant_id, run_id) REFERENCES payroll_runs (tenant_id, id),
    CONSTRAINT payroll_run_entries_employee_fk FOREIGN KEY (tenant_id, employee_id)
        REFERENCES employees (tenant_id, id),
    CONSTRAINT payroll_run_entries_created_by_fk FOREIGN KEY (tenant_id, created_by_membership_id)
        REFERENCES user_memberships (tenant_id, id)
);
CREATE INDEX payroll_run_entries_run ON payroll_run_entries (tenant_id, run_id, employee_id);
COMMENT ON TABLE payroll_run_entries IS
    'Tenant-owned. One-off additions / deductions and overtime of an employee in a payroll run (T-0121).';

-- payroll_payslips ------------------------------------------------------------------------------

CREATE TABLE payroll_payslips (
    id                      uuid        PRIMARY KEY DEFAULT gen_random_uuid(),
    tenant_id               uuid        NOT NULL REFERENCES tenants (id),
    run_id                  uuid        NOT NULL,
    employee_id             uuid        NOT NULL,
    -- Snapshot at calculation time (the payslip must not change when the employee does).
    employee_code           text        NOT NULL CHECK (employee_code ~ '^[A-Za-z0-9_-]{1,30}$'),
    gosi_regime             text        CHECK (gosi_regime IN ('SAUDI_LEGACY', 'SAUDI_NEW', 'NON_SAUDI')),
    days_in_period          integer     NOT NULL CHECK (days_in_period BETWEEN 28 AND 31),
    employed_days           integer     NOT NULL CHECK (employed_days BETWEEN 0 AND 31),
    gross_amount            bigint      NOT NULL,
    deduction_amount        bigint      NOT NULL,
    net_amount              bigint      NOT NULL,
    employer_contribution   bigint      NOT NULL,
    -- [{code, kind, amount, quantity, unit, rate_bp}] — self-describing lines (ADR-0005).
    lines                   jsonb       NOT NULL CHECK (jsonb_typeof(lines) = 'array')
                                                 CHECK (octet_length(lines::text) <= 65536),
    -- The calculation inputs: {absent_days, late_minutes, unpaid_leave_days, overtime_minutes, …}.
    facts                   jsonb       NOT NULL CHECK (jsonb_typeof(facts) = 'object')
                                                 CHECK (octet_length(facts::text) <= 8192),
    warnings                text[]      NOT NULL DEFAULT '{}' CHECK (cardinality(warnings) <= 20),
    created_at              timestamptz NOT NULL DEFAULT now(),
    UNIQUE (tenant_id, id),
    UNIQUE (tenant_id, run_id, employee_id),
    CHECK (net_amount = gross_amount - deduction_amount),
    CONSTRAINT payroll_payslips_run_fk FOREIGN KEY (tenant_id, run_id) REFERENCES payroll_runs (tenant_id, id),
    CONSTRAINT payroll_payslips_employee_fk FOREIGN KEY (tenant_id, employee_id) REFERENCES employees (tenant_id, id)
);
CREATE INDEX payroll_payslips_employee ON payroll_payslips (tenant_id, employee_id);
COMMENT ON TABLE payroll_payslips IS
    'Tenant-owned. Calculated payslip of an employee in a payroll run; frozen once the run is reviewed (T-0121).';

-- Entries and payslips change only while their run is DRAFT or CALCULATED.
CREATE FUNCTION payroll_run_children_check_open() RETURNS trigger
LANGUAGE plpgsql
SET search_path = pg_catalog, public, pg_temp
AS $fn$
DECLARE
    run_status text;
BEGIN
    SELECT status INTO run_status FROM payroll_runs
    WHERE tenant_id = COALESCE(NEW.tenant_id, OLD.tenant_id) AND id = COALESCE(NEW.run_id, OLD.run_id);
    IF run_status IS NOT NULL AND run_status NOT IN ('DRAFT', 'CALCULATED') THEN
        RAISE EXCEPTION 'the payroll run is % and cannot change', run_status USING ERRCODE = '23514';
    END IF;
    IF TG_OP = 'DELETE' THEN
        RETURN OLD;
    END IF;
    RETURN NEW;
END
$fn$;
REVOKE ALL ON FUNCTION payroll_run_children_check_open() FROM PUBLIC;
CREATE TRIGGER payroll_run_entries_check_open BEFORE INSERT OR UPDATE OR DELETE ON payroll_run_entries
    FOR EACH ROW EXECUTE FUNCTION payroll_run_children_check_open();
CREATE TRIGGER payroll_payslips_check_open BEFORE INSERT OR UPDATE OR DELETE ON payroll_payslips
    FOR EACH ROW EXECUTE FUNCTION payroll_run_children_check_open();

-- RLS -------------------------------------------------------------------------------------------

ALTER TABLE payroll_pay_components ENABLE ROW LEVEL SECURITY;
ALTER TABLE payroll_pay_components FORCE ROW LEVEL SECURITY;
CREATE POLICY tenant_isolation ON payroll_pay_components
    USING (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid)
    WITH CHECK (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid);

ALTER TABLE payroll_gosi_rates ENABLE ROW LEVEL SECURITY;
ALTER TABLE payroll_gosi_rates FORCE ROW LEVEL SECURITY;
CREATE POLICY tenant_isolation ON payroll_gosi_rates
    USING (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid)
    WITH CHECK (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid);

ALTER TABLE payroll_runs ENABLE ROW LEVEL SECURITY;
ALTER TABLE payroll_runs FORCE ROW LEVEL SECURITY;
CREATE POLICY tenant_isolation ON payroll_runs
    USING (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid)
    WITH CHECK (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid);

ALTER TABLE payroll_run_entries ENABLE ROW LEVEL SECURITY;
ALTER TABLE payroll_run_entries FORCE ROW LEVEL SECURITY;
CREATE POLICY tenant_isolation ON payroll_run_entries
    USING (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid)
    WITH CHECK (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid);

ALTER TABLE payroll_payslips ENABLE ROW LEVEL SECURITY;
ALTER TABLE payroll_payslips FORCE ROW LEVEL SECURITY;
CREATE POLICY tenant_isolation ON payroll_payslips
    USING (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid)
    WITH CHECK (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid);

-- Grants ----------------------------------------------------------------------------------------
-- Runs are never deleted. GOSI rates are append-only (a change = a new effective-dated row). Components and
-- entries may be deleted (entries only while the run is open). Payslips are replaced on re-calculation.

GRANT SELECT ON payroll_pay_components, payroll_gosi_rates, payroll_runs, payroll_run_entries, payroll_payslips
    TO app_user, app_worker;

GRANT INSERT (tenant_id, employee_id, code, name_ar, name_en, amount, effective_from, effective_to)
    ON payroll_pay_components TO app_user, app_worker;
GRANT DELETE ON payroll_pay_components TO app_user, app_worker;

GRANT INSERT (tenant_id, regime, effective_from, employee_rate_bp, employer_rate_bp, min_wage, max_wage,
              needs_verification, note)
    ON payroll_gosi_rates TO app_user, app_worker;

GRANT INSERT (tenant_id, legal_entity_id, period_start, period_end, created_by_membership_id)
    ON payroll_runs TO app_user, app_worker;
GRANT UPDATE (status, approval_request_id, employee_count, gross_total, deduction_total, net_total,
              employer_contribution_total, warning_count, locked_by_membership_id, calculated_at, reviewed_at,
              approved_at, locked_at)
    ON payroll_runs TO app_user, app_worker;

GRANT INSERT (tenant_id, run_id, employee_id, kind, code, amount, overtime_minutes, note, created_by_membership_id)
    ON payroll_run_entries TO app_user, app_worker;
GRANT DELETE ON payroll_run_entries TO app_user, app_worker;

GRANT INSERT (tenant_id, run_id, employee_id, employee_code, gosi_regime, days_in_period, employed_days,
              gross_amount, deduction_amount, net_amount, employer_contribution, lines, facts, warnings)
    ON payroll_payslips TO app_user, app_worker;
GRANT DELETE ON payroll_payslips TO app_user, app_worker;

-- Permission catalog (global, no runtime grant): the codes the payroll crate checks.
INSERT INTO permissions (code, module, description)
VALUES ('payroll.run.read', 'payroll', 'View payroll runs, payslips, comparisons, pay components and GOSI rates'),
       ('payroll.run.manage', 'payroll',
        'Create payroll runs, enter additions, deductions and overtime, calculate and send for approval'),
       ('payroll.run.lock', 'payroll', 'Lock an approved payroll run'),
       ('payroll.run.export', 'payroll', 'Export the bank transfer (WPS) file of an approved payroll run'),
       ('payroll.component.manage', 'payroll', 'Manage recurring pay components and GOSI rates')
ON CONFLICT (code) DO NOTHING;
