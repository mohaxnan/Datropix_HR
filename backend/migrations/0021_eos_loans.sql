-- T-0122 · End of service (module `eos`) + loans and salary advances (module `loans`).
--   loans               a loan / salary advance of an employee: PENDING (approval) → ACTIVE → COMPLETED, or REJECTED /
--                       CANCELLED; the amount is repaid by monthly installments deducted in payroll
--   loan_installments   the repayment schedule: SCHEDULED → DEDUCTED (a locked payroll run) or SETTLED (early
--                       settlement / end of service) or CANCELLED (loan rejected / cancelled)
--   eos_rules           the end-of-service rules (Labour Law Art. 84 + 85) as effective-dated DATA per tenant
--   eos_settlements     a calculated end-of-service settlement: DRAFT → PENDING_APPROVAL → CONFIRMED (a human
--                       decision in the approvals engine), or back to DRAFT, or CANCELLED
-- Every table is tenant-owned and follows the 0015 pattern: tenant_id NOT NULL + FK, UNIQUE (tenant_id, id),
-- composite FKs, ENABLE + FORCE RLS, policy tenant_isolation, column grants. app_user and app_worker get the same
-- rights (the worker applies approval decisions). Money: integer halalas. Fractions: basis points (10000 = 100 %).

-- loans -----------------------------------------------------------------------------------------

CREATE TABLE loans (
    id                          uuid        PRIMARY KEY DEFAULT gen_random_uuid(),
    tenant_id                   uuid        NOT NULL REFERENCES tenants (id),
    employee_id                 uuid        NOT NULL,
    -- LOAN: a loan over several months; ADVANCE: a salary advance (usually one installment).
    kind                        text        NOT NULL CHECK (kind IN ('LOAN', 'ADVANCE')),
    principal                   bigint      NOT NULL CHECK (principal BETWEEN 100 AND 100000000000),
    installment_count           integer     NOT NULL CHECK (installment_count BETWEEN 1 AND 120),
    -- The first day of the month of the first installment.
    first_month                 date        NOT NULL CHECK (extract(day FROM first_month) = 1),
    status                      text        NOT NULL DEFAULT 'PENDING'
                                            CHECK (status IN ('PENDING', 'ACTIVE', 'COMPLETED', 'REJECTED', 'CANCELLED')),
    -- How a COMPLETED loan was closed: PAYROLL (last installment deducted), EARLY_SETTLEMENT, EOS.
    completed_via               text        CHECK (completed_via IN ('PAYROLL', 'EARLY_SETTLEMENT', 'EOS')),
    approval_request_id         uuid,
    requested_by_membership_id  uuid,
    -- Free text by the requester: stays under RLS, never logged or published.
    note                        text        CHECK (char_length(note) <= 500),
    decided_at                  timestamptz,
    completed_at                timestamptz,
    created_at                  timestamptz NOT NULL DEFAULT now(),
    updated_at                  timestamptz NOT NULL DEFAULT now(),
    UNIQUE (tenant_id, id),
    CHECK ((status = 'COMPLETED') = (completed_via IS NOT NULL)),
    CHECK ((status = 'COMPLETED') = (completed_at IS NOT NULL)),
    CONSTRAINT loans_employee_fk FOREIGN KEY (tenant_id, employee_id) REFERENCES employees (tenant_id, id),
    CONSTRAINT loans_approval_fk FOREIGN KEY (tenant_id, approval_request_id)
        REFERENCES approval_requests (tenant_id, id),
    CONSTRAINT loans_requested_by_fk FOREIGN KEY (tenant_id, requested_by_membership_id)
        REFERENCES user_memberships (tenant_id, id)
);
CREATE INDEX loans_employee ON loans (tenant_id, employee_id, created_at);
CREATE UNIQUE INDEX loans_approval ON loans (tenant_id, approval_request_id) WHERE approval_request_id IS NOT NULL;
CREATE TRIGGER loans_updated_at BEFORE UPDATE ON loans FOR EACH ROW EXECUTE FUNCTION set_updated_at();
COMMENT ON TABLE loans IS
    'Tenant-owned. Loan or salary advance of an employee; approval through approval_requests (T-0122).';

-- PENDING → ACTIVE / REJECTED / CANCELLED; ACTIVE → COMPLETED. A decided loan keeps its amount and schedule terms.
CREATE FUNCTION loans_check_status() RETURNS trigger
LANGUAGE plpgsql
SET search_path = pg_catalog, public, pg_temp
AS $fn$
BEGIN
    IF NEW.status IS DISTINCT FROM OLD.status AND NOT (
           (OLD.status = 'PENDING' AND NEW.status IN ('ACTIVE', 'REJECTED', 'CANCELLED'))
        OR (OLD.status = 'ACTIVE' AND NEW.status = 'COMPLETED')) THEN
        RAISE EXCEPTION 'loan status cannot move from % to %', OLD.status, NEW.status USING ERRCODE = '23514';
    END IF;
    IF (NEW.employee_id, NEW.kind, NEW.principal, NEW.installment_count, NEW.first_month)
       IS DISTINCT FROM (OLD.employee_id, OLD.kind, OLD.principal, OLD.installment_count, OLD.first_month) THEN
        RAISE EXCEPTION 'the terms of a loan cannot change' USING ERRCODE = '23514';
    END IF;
    RETURN NEW;
END
$fn$;
REVOKE ALL ON FUNCTION loans_check_status() FROM PUBLIC;
CREATE TRIGGER loans_check_status BEFORE UPDATE ON loans FOR EACH ROW EXECUTE FUNCTION loans_check_status();

-- loan_installments -----------------------------------------------------------------------------

CREATE TABLE loan_installments (
    id              uuid        PRIMARY KEY DEFAULT gen_random_uuid(),
    tenant_id       uuid        NOT NULL REFERENCES tenants (id),
    loan_id         uuid        NOT NULL,
    seq             integer     NOT NULL CHECK (seq BETWEEN 1 AND 120),
    -- The first day of the payroll month the installment is due in.
    due_month       date        NOT NULL CHECK (extract(day FROM due_month) = 1),
    amount          bigint      NOT NULL CHECK (amount BETWEEN 1 AND 100000000000),
    status          text        NOT NULL DEFAULT 'SCHEDULED'
                                CHECK (status IN ('SCHEDULED', 'DEDUCTED', 'SETTLED', 'CANCELLED')),
    -- The payroll run that holds (SCHEDULED, calculated) or deducted (DEDUCTED) the installment.
    payroll_run_id  uuid,
    -- The end-of-service settlement that settled it (SETTLED by EOS).
    eos_settlement_id uuid,
    closed_at       timestamptz,
    created_at      timestamptz NOT NULL DEFAULT now(),
    UNIQUE (tenant_id, id),
    UNIQUE (tenant_id, loan_id, seq),
    CHECK (status <> 'DEDUCTED' OR payroll_run_id IS NOT NULL),
    CHECK ((status = 'SCHEDULED') = (closed_at IS NULL)),
    CONSTRAINT loan_installments_loan_fk FOREIGN KEY (tenant_id, loan_id) REFERENCES loans (tenant_id, id),
    CONSTRAINT loan_installments_run_fk FOREIGN KEY (tenant_id, payroll_run_id)
        REFERENCES payroll_runs (tenant_id, id)
);
CREATE INDEX loan_installments_due ON loan_installments (tenant_id, status, due_month);
CREATE INDEX loan_installments_run ON loan_installments (tenant_id, payroll_run_id) WHERE payroll_run_id IS NOT NULL;
COMMENT ON TABLE loan_installments IS
    'Tenant-owned. Monthly repayment schedule of a loan; deducted by payroll or settled early / at end of service (T-0122).';

-- A closed installment (DEDUCTED / SETTLED / CANCELLED) never changes.
CREATE FUNCTION loan_installments_check_status() RETURNS trigger
LANGUAGE plpgsql
SET search_path = pg_catalog, public, pg_temp
AS $fn$
BEGIN
    IF OLD.status <> 'SCHEDULED' THEN
        RAISE EXCEPTION 'a closed loan installment cannot change' USING ERRCODE = '23514';
    END IF;
    IF (NEW.loan_id, NEW.seq, NEW.due_month, NEW.amount) IS DISTINCT FROM (OLD.loan_id, OLD.seq, OLD.due_month, OLD.amount) THEN
        RAISE EXCEPTION 'the terms of a loan installment cannot change' USING ERRCODE = '23514';
    END IF;
    RETURN NEW;
END
$fn$;
REVOKE ALL ON FUNCTION loan_installments_check_status() FROM PUBLIC;
CREATE TRIGGER loan_installments_check_status BEFORE UPDATE ON loan_installments
    FOR EACH ROW EXECUTE FUNCTION loan_installments_check_status();

-- eos_rules -------------------------------------------------------------------------------------

CREATE TABLE eos_rules (
    id              uuid        PRIMARY KEY DEFAULT gen_random_uuid(),
    tenant_id       uuid        NOT NULL REFERENCES tenants (id),
    -- The version applies to settlements whose last working day is on or after this date (until the next version).
    effective_from  date        NOT NULL,
    -- {first_years, first_rate_bp, after_rate_bp, wage_components[], leave_wage_components[], days_per_year,
    --  resignation_tiers[{min_years, fraction_bp}], termination_awards{TYPE: FULL|NONE|RESIGNATION_TIERS}};
    -- validated by the eos crate before every write.
    rules           jsonb       NOT NULL CHECK (jsonb_typeof(rules) = 'object')
                                         CHECK (octet_length(rules::text) <= 8192),
    -- Seeded values follow the published law text: verify with counsel before production use.
    needs_verification boolean  NOT NULL DEFAULT true,
    created_at      timestamptz NOT NULL DEFAULT now(),
    UNIQUE (tenant_id, id),
    UNIQUE (tenant_id, effective_from)
);
COMMENT ON TABLE eos_rules IS
    'Tenant-owned. End-of-service rules (Labour Law Art. 84-85) as effective-dated data, append-only (T-0122).';

-- eos_settlements -------------------------------------------------------------------------------

CREATE TABLE eos_settlements (
    id                        uuid        PRIMARY KEY DEFAULT gen_random_uuid(),
    tenant_id                 uuid        NOT NULL REFERENCES tenants (id),
    employee_id               uuid        NOT NULL,
    termination_type          text        NOT NULL CHECK (termination_type IN ('CONTRACT_END', 'EMPLOYER_TERMINATION',
                                              'ART_80_DISMISSAL', 'ART_81_EMPLOYEE_EXIT', 'RESIGNATION', 'RETIREMENT',
                                              'DEATH', 'FORCE_MAJEURE')),
    last_working_day          date        NOT NULL,
    status                    text        NOT NULL DEFAULT 'DRAFT'
                                          CHECK (status IN ('DRAFT', 'PENDING_APPROVAL', 'CONFIRMED', 'CANCELLED')),
    service_days              integer     NOT NULL CHECK (service_days >= 0),
    wage_base                 bigint      NOT NULL CHECK (wage_base >= 0),
    award_amount              bigint      NOT NULL CHECK (award_amount >= 0),
    leave_encashment          bigint      NOT NULL CHECK (leave_encashment >= 0),
    loan_deduction            bigint      NOT NULL CHECK (loan_deduction >= 0),
    net_amount                bigint      NOT NULL,
    -- The calculation: {lines[], service{years, months, days}, rules_effective_from, fraction_bp, leave_days_x100, …}.
    calculation               jsonb       NOT NULL CHECK (jsonb_typeof(calculation) = 'object')
                                                   CHECK (octet_length(calculation::text) <= 32768),
    warnings                  text[]      NOT NULL DEFAULT '{}' CHECK (cardinality(warnings) <= 20),
    approval_request_id       uuid,
    created_by_membership_id  uuid,
    -- Free text by HR: stays under RLS, never logged or published.
    note                      text        CHECK (char_length(note) <= 500),
    calculated_at             timestamptz NOT NULL DEFAULT now(),
    submitted_at              timestamptz,
    confirmed_at              timestamptz,
    created_at                timestamptz NOT NULL DEFAULT now(),
    updated_at                timestamptz NOT NULL DEFAULT now(),
    UNIQUE (tenant_id, id),
    CHECK (net_amount = award_amount + leave_encashment - loan_deduction),
    CHECK ((status = 'CONFIRMED') = (confirmed_at IS NOT NULL)),
    CONSTRAINT eos_settlements_employee_fk FOREIGN KEY (tenant_id, employee_id) REFERENCES employees (tenant_id, id),
    CONSTRAINT eos_settlements_approval_fk FOREIGN KEY (tenant_id, approval_request_id)
        REFERENCES approval_requests (tenant_id, id),
    CONSTRAINT eos_settlements_created_by_fk FOREIGN KEY (tenant_id, created_by_membership_id)
        REFERENCES user_memberships (tenant_id, id)
);
-- At most one open (not cancelled) settlement per employee.
CREATE UNIQUE INDEX eos_settlements_open ON eos_settlements (tenant_id, employee_id) WHERE status <> 'CANCELLED';
CREATE UNIQUE INDEX eos_settlements_approval ON eos_settlements (tenant_id, approval_request_id)
    WHERE approval_request_id IS NOT NULL;
CREATE TRIGGER eos_settlements_updated_at BEFORE UPDATE ON eos_settlements
    FOR EACH ROW EXECUTE FUNCTION set_updated_at();
COMMENT ON TABLE eos_settlements IS
    'Tenant-owned. End-of-service settlement draft; confirmed only by a human approval decision (T-0122).';

-- DRAFT → PENDING_APPROVAL / CANCELLED; PENDING_APPROVAL → CONFIRMED / DRAFT. The amounts change only while DRAFT;
-- CONFIRMED and CANCELLED never change.
CREATE FUNCTION eos_settlements_check_status() RETURNS trigger
LANGUAGE plpgsql
SET search_path = pg_catalog, public, pg_temp
AS $fn$
BEGIN
    IF OLD.status IN ('CONFIRMED', 'CANCELLED') THEN
        RAISE EXCEPTION 'a % settlement cannot change', OLD.status USING ERRCODE = '23514';
    END IF;
    IF NEW.status IS DISTINCT FROM OLD.status AND NOT (
           (OLD.status = 'DRAFT' AND NEW.status IN ('PENDING_APPROVAL', 'CANCELLED'))
        OR (OLD.status = 'PENDING_APPROVAL' AND NEW.status IN ('CONFIRMED', 'DRAFT'))) THEN
        RAISE EXCEPTION 'settlement status cannot move from % to %', OLD.status, NEW.status USING ERRCODE = '23514';
    END IF;
    IF OLD.status <> 'DRAFT'
       AND (NEW.employee_id, NEW.termination_type, NEW.last_working_day, NEW.service_days, NEW.wage_base,
            NEW.award_amount, NEW.leave_encashment, NEW.loan_deduction, NEW.net_amount, NEW.calculation)
           IS DISTINCT FROM
           (OLD.employee_id, OLD.termination_type, OLD.last_working_day, OLD.service_days, OLD.wage_base,
            OLD.award_amount, OLD.leave_encashment, OLD.loan_deduction, OLD.net_amount, OLD.calculation) THEN
        RAISE EXCEPTION 'a submitted settlement cannot change its amounts' USING ERRCODE = '23514';
    END IF;
    RETURN NEW;
END
$fn$;
REVOKE ALL ON FUNCTION eos_settlements_check_status() FROM PUBLIC;
CREATE TRIGGER eos_settlements_check_status BEFORE UPDATE ON eos_settlements
    FOR EACH ROW EXECUTE FUNCTION eos_settlements_check_status();

-- RLS -------------------------------------------------------------------------------------------

ALTER TABLE loans ENABLE ROW LEVEL SECURITY;
ALTER TABLE loans FORCE ROW LEVEL SECURITY;
CREATE POLICY tenant_isolation ON loans
    USING (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid)
    WITH CHECK (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid);

ALTER TABLE loan_installments ENABLE ROW LEVEL SECURITY;
ALTER TABLE loan_installments FORCE ROW LEVEL SECURITY;
CREATE POLICY tenant_isolation ON loan_installments
    USING (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid)
    WITH CHECK (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid);

ALTER TABLE eos_rules ENABLE ROW LEVEL SECURITY;
ALTER TABLE eos_rules FORCE ROW LEVEL SECURITY;
CREATE POLICY tenant_isolation ON eos_rules
    USING (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid)
    WITH CHECK (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid);

ALTER TABLE eos_settlements ENABLE ROW LEVEL SECURITY;
ALTER TABLE eos_settlements FORCE ROW LEVEL SECURITY;
CREATE POLICY tenant_isolation ON eos_settlements
    USING (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid)
    WITH CHECK (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid);

-- Grants ----------------------------------------------------------------------------------------
-- Nothing is deleted: loans and settlements are closed by status, rules are append-only.

GRANT SELECT ON loans, loan_installments, eos_rules, eos_settlements TO app_user, app_worker;

GRANT INSERT (tenant_id, employee_id, kind, principal, installment_count, first_month, requested_by_membership_id, note)
    ON loans TO app_user, app_worker;
GRANT UPDATE (status, completed_via, approval_request_id, decided_at, completed_at) ON loans TO app_user, app_worker;

GRANT INSERT (tenant_id, loan_id, seq, due_month, amount) ON loan_installments TO app_user, app_worker;
GRANT UPDATE (status, payroll_run_id, eos_settlement_id, closed_at) ON loan_installments TO app_user, app_worker;

GRANT INSERT (tenant_id, effective_from, rules, needs_verification) ON eos_rules TO app_user, app_worker;

GRANT INSERT (tenant_id, employee_id, termination_type, last_working_day, service_days, wage_base, award_amount,
              leave_encashment, loan_deduction, net_amount, calculation, warnings, created_by_membership_id, note)
    ON eos_settlements TO app_user, app_worker;
GRANT UPDATE (status, termination_type, last_working_day, service_days, wage_base, award_amount, leave_encashment, loan_deduction, net_amount, calculation,
              warnings, approval_request_id, calculated_at, submitted_at, confirmed_at)
    ON eos_settlements TO app_user, app_worker;

-- Permission catalog (global, no runtime grant): the codes the loans and eos crates check.
INSERT INTO permissions (code, module, description)
VALUES ('loans.loan.read', 'loans', 'View loans and salary advances of people in scope'),
       ('loans.loan.request', 'loans', 'Request a loan or salary advance for oneself'),
       ('loans.loan.request_on_behalf', 'loans', 'Request a loan or salary advance for another employee in scope'),
       ('loans.loan.manage', 'loans', 'Settle loans early'),
       ('eos.settlement.read', 'eos', 'View end-of-service settlements and rules'),
       ('eos.settlement.manage', 'eos', 'Calculate end-of-service settlements and send them for confirmation'),
       ('eos.rule.manage', 'eos', 'Manage the end-of-service rules')
ON CONFLICT (code) DO NOTHING;
