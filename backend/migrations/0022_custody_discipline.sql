-- T-0124 · Custody (module `custody`) + discipline (module `discipline`).
--   custody_assets               the company's custody items (laptop, phone, vehicle, access card …):
--                                AVAILABLE ⇄ ASSIGNED, or RETIRED (never changes again)
--   custody_assignments          an asset handed to an employee: OPEN (condition out, signed acknowledgement) →
--                                RETURNED (condition in); at most one OPEN assignment per asset. The OPEN ones are
--                                the employee's outstanding custody (end-of-service clearance reads them)
--   discipline_violation_types   the penalty table of the work regulation as DATA per tenant: a violation type
--                                and its penalty for the 1st / 2nd / 3rd / 4th occurrence (validated in Rust)
--   discipline_violations        a recorded violation with its investigation notes and the penalty the table
--                                proposed (frozen): PENDING_APPROVAL → APPROVED / REJECTED / CANCELLED (approvals
--                                engine); an APPROVED money penalty is held by a payroll run and DEDUCTED on lock
-- Every table is tenant-owned and follows the 0015 pattern: tenant_id NOT NULL + FK, UNIQUE (tenant_id, id),
-- composite FKs, ENABLE + FORCE RLS, policy tenant_isolation, column grants. app_user and app_worker get the same
-- rights (the worker applies approval decisions). Money: integer halalas. Fractions: basis points (10000 = 100 %).

-- custody_assets --------------------------------------------------------------------------------

CREATE TABLE custody_assets (
    id              uuid        PRIMARY KEY DEFAULT gen_random_uuid(),
    tenant_id       uuid        NOT NULL REFERENCES tenants (id),
    -- The company's own tag / inventory number, unique per company.
    asset_code      text        NOT NULL CHECK (char_length(asset_code) BETWEEN 1 AND 40),
    category        text        NOT NULL CHECK (category IN ('LAPTOP', 'PHONE', 'VEHICLE', 'ACCESS_CARD', 'SIM_CARD',
                                                             'KEY', 'TOOL', 'UNIFORM', 'OTHER')),
    name            text        NOT NULL CHECK (char_length(name) BETWEEN 1 AND 200),
    serial_number   text        CHECK (char_length(serial_number) BETWEEN 1 AND 100),
    -- Book value (halalas), shown on the clearance; optional.
    value           bigint      CHECK (value BETWEEN 0 AND 100000000000),
    status          text        NOT NULL DEFAULT 'AVAILABLE' CHECK (status IN ('AVAILABLE', 'ASSIGNED', 'RETIRED')),
    -- Free text by HR: stays under RLS, never logged or published.
    note            text        CHECK (char_length(note) <= 500),
    retired_at      timestamptz,
    created_at      timestamptz NOT NULL DEFAULT now(),
    updated_at      timestamptz NOT NULL DEFAULT now(),
    UNIQUE (tenant_id, id),
    UNIQUE (tenant_id, asset_code),
    CHECK ((status = 'RETIRED') = (retired_at IS NOT NULL))
);
CREATE INDEX custody_assets_status ON custody_assets (tenant_id, status, category);
CREATE TRIGGER custody_assets_updated_at BEFORE UPDATE ON custody_assets
    FOR EACH ROW EXECUTE FUNCTION set_updated_at();
COMMENT ON TABLE custody_assets IS
    'Tenant-owned. Custody items of the company (laptop, phone, vehicle, card …), assigned to employees (T-0124).';

-- A RETIRED asset never changes.
CREATE FUNCTION custody_assets_check_status() RETURNS trigger
LANGUAGE plpgsql
SET search_path = pg_catalog, public, pg_temp
AS $fn$
BEGIN
    IF OLD.status = 'RETIRED' THEN
        RAISE EXCEPTION 'a retired asset cannot change' USING ERRCODE = '23514';
    END IF;
    RETURN NEW;
END
$fn$;
REVOKE ALL ON FUNCTION custody_assets_check_status() FROM PUBLIC;
CREATE TRIGGER custody_assets_check_status BEFORE UPDATE ON custody_assets
    FOR EACH ROW EXECUTE FUNCTION custody_assets_check_status();

-- custody_assignments ---------------------------------------------------------------------------

CREATE TABLE custody_assignments (
    id                uuid        PRIMARY KEY DEFAULT gen_random_uuid(),
    tenant_id         uuid        NOT NULL REFERENCES tenants (id),
    asset_id          uuid        NOT NULL,
    employee_id       uuid        NOT NULL,
    assigned_on       date        NOT NULL,
    condition_out     text        NOT NULL CHECK (condition_out IN ('NEW', 'GOOD', 'FAIR', 'POOR', 'DAMAGED')),
    -- The signed acknowledgement: by the employee in the app (EMPLOYEE) or a signed paper form HR recorded
    -- (SIGNED_FORM).
    acknowledged_at   timestamptz,
    acknowledged_via  text        CHECK (acknowledged_via IN ('EMPLOYEE', 'SIGNED_FORM')),
    status            text        NOT NULL DEFAULT 'OPEN' CHECK (status IN ('OPEN', 'RETURNED')),
    returned_on       date,
    condition_in      text        CHECK (condition_in IN ('NEW', 'GOOD', 'FAIR', 'POOR', 'DAMAGED', 'LOST')),
    -- Free text by HR: stays under RLS, never logged or published.
    note              text        CHECK (char_length(note) <= 500),
    return_note       text        CHECK (char_length(return_note) <= 500),
    created_at        timestamptz NOT NULL DEFAULT now(),
    updated_at        timestamptz NOT NULL DEFAULT now(),
    UNIQUE (tenant_id, id),
    CHECK ((acknowledged_at IS NULL) = (acknowledged_via IS NULL)),
    CHECK ((status = 'RETURNED') = (returned_on IS NOT NULL)),
    CHECK ((status = 'RETURNED') = (condition_in IS NOT NULL)),
    CHECK (returned_on IS NULL OR returned_on >= assigned_on),
    CONSTRAINT custody_assignments_asset_fk FOREIGN KEY (tenant_id, asset_id)
        REFERENCES custody_assets (tenant_id, id),
    CONSTRAINT custody_assignments_employee_fk FOREIGN KEY (tenant_id, employee_id)
        REFERENCES employees (tenant_id, id)
);
-- At most one OPEN assignment per asset.
CREATE UNIQUE INDEX custody_assignments_open ON custody_assignments (tenant_id, asset_id) WHERE status = 'OPEN';
CREATE INDEX custody_assignments_employee ON custody_assignments (tenant_id, employee_id, status);
CREATE TRIGGER custody_assignments_updated_at BEFORE UPDATE ON custody_assignments
    FOR EACH ROW EXECUTE FUNCTION set_updated_at();
COMMENT ON TABLE custody_assignments IS
    'Tenant-owned. An asset handed to an employee and its return; OPEN rows = outstanding custody (T-0124).';

-- OPEN → RETURNED only; a RETURNED assignment never changes; who / what / when / condition out never change.
CREATE FUNCTION custody_assignments_check_status() RETURNS trigger
LANGUAGE plpgsql
SET search_path = pg_catalog, public, pg_temp
AS $fn$
BEGIN
    IF OLD.status = 'RETURNED' THEN
        RAISE EXCEPTION 'a returned custody assignment cannot change' USING ERRCODE = '23514';
    END IF;
    IF (NEW.asset_id, NEW.employee_id, NEW.assigned_on, NEW.condition_out)
       IS DISTINCT FROM (OLD.asset_id, OLD.employee_id, OLD.assigned_on, OLD.condition_out) THEN
        RAISE EXCEPTION 'the terms of a custody assignment cannot change' USING ERRCODE = '23514';
    END IF;
    IF OLD.acknowledged_at IS NOT NULL
       AND (NEW.acknowledged_at, NEW.acknowledged_via) IS DISTINCT FROM (OLD.acknowledged_at, OLD.acknowledged_via) THEN
        RAISE EXCEPTION 'an acknowledgement cannot change' USING ERRCODE = '23514';
    END IF;
    RETURN NEW;
END
$fn$;
REVOKE ALL ON FUNCTION custody_assignments_check_status() FROM PUBLIC;
CREATE TRIGGER custody_assignments_check_status BEFORE UPDATE ON custody_assignments
    FOR EACH ROW EXECUTE FUNCTION custody_assignments_check_status();

-- discipline_violation_types --------------------------------------------------------------------

CREATE TABLE discipline_violation_types (
    id                  uuid        PRIMARY KEY DEFAULT gen_random_uuid(),
    tenant_id           uuid        NOT NULL REFERENCES tenants (id),
    code                text        NOT NULL CHECK (code ~ '^[a-z][a-z0-9_]{1,59}$'),
    -- The section of the work regulation (WORK_HOURS, WORK_ORGANISATION, BEHAVIOUR …), free code.
    category            text        NOT NULL CHECK (category ~ '^[A-Z][A-Z0-9_]{1,39}$'),
    name_ar             text        NOT NULL CHECK (char_length(name_ar) BETWEEN 1 AND 300),
    name_en             text        NOT NULL CHECK (char_length(name_en) BETWEEN 1 AND 300),
    -- [{kind, deduction_bp?, suspension_days?}] × 4: the penalty of the 1st … 4th occurrence (the 4th applies to
    -- every later one); validated by the discipline crate before every write.
    penalties           jsonb       NOT NULL CHECK (jsonb_typeof(penalties) = 'array' AND jsonb_array_length(penalties) = 4)
                                             CHECK (octet_length(penalties::text) <= 2048),
    active              boolean     NOT NULL DEFAULT true,
    -- Seeded values follow the published model regulation: verify with counsel before production use.
    needs_verification  boolean     NOT NULL DEFAULT true,
    created_at          timestamptz NOT NULL DEFAULT now(),
    updated_at          timestamptz NOT NULL DEFAULT now(),
    UNIQUE (tenant_id, id),
    UNIQUE (tenant_id, code)
);
CREATE TRIGGER discipline_violation_types_updated_at BEFORE UPDATE ON discipline_violation_types
    FOR EACH ROW EXECUTE FUNCTION set_updated_at();
COMMENT ON TABLE discipline_violation_types IS
    'Tenant-owned. Violation types and the penalty per occurrence (work regulation) as data (T-0124).';

-- discipline_violations -------------------------------------------------------------------------

CREATE TABLE discipline_violations (
    id                   uuid        PRIMARY KEY DEFAULT gen_random_uuid(),
    tenant_id            uuid        NOT NULL REFERENCES tenants (id),
    employee_id          uuid        NOT NULL,
    violation_code       text        NOT NULL CHECK (char_length(violation_code) BETWEEN 1 AND 60),
    occurred_on          date        NOT NULL,
    discovered_on        date        NOT NULL,
    -- Earlier violations of the same type in the 180 days up to occurred_on (PENDING / APPROVED); the
    -- occurrence is prior_count + 1, capped at 4.
    prior_count          integer     NOT NULL CHECK (prior_count >= 0),
    occurrence           integer     NOT NULL CHECK (occurrence BETWEEN 1 AND 4),
    -- The penalty the table proposed, frozen at recording.
    penalty_kind         text        NOT NULL CHECK (penalty_kind IN ('WRITTEN_WARNING', 'DEDUCTION', 'SUSPENSION',
                                                                      'DISMISSAL_WITH_AWARD', 'DISMISSAL_WITHOUT_AWARD')),
    deduction_bp         integer     CHECK (deduction_bp BETWEEN 1 AND 50000),
    suspension_days      integer     CHECK (suspension_days BETWEEN 1 AND 5),
    -- Daily wage (basic / 30) on occurred_on, and the money the penalty takes (DEDUCTION / SUSPENSION).
    daily_wage           bigint      NOT NULL CHECK (daily_wage >= 0),
    deduction_amount     bigint      NOT NULL CHECK (deduction_amount BETWEEN 0 AND 100000000000),
    -- The investigation (Labour Law Art. 71): free text by HR, stays under RLS, never logged or published.
    investigation_notes  text        NOT NULL CHECK (char_length(investigation_notes) BETWEEN 1 AND 4000),
    warnings             text[]      NOT NULL DEFAULT '{}' CHECK (cardinality(warnings) <= 10),
    status               text        NOT NULL DEFAULT 'PENDING_APPROVAL'
                                     CHECK (status IN ('PENDING_APPROVAL', 'APPROVED', 'REJECTED', 'CANCELLED')),
    approval_request_id  uuid,
    decided_at           timestamptz,
    -- APPROVED money penalty: the first payroll month it may be deducted in, the run that holds it while
    -- calculated, and when the locked run deducted it.
    deduct_month         date        CHECK (extract(day FROM deduct_month) = 1),
    payroll_run_id       uuid,
    deducted_at          timestamptz,
    created_at           timestamptz NOT NULL DEFAULT now(),
    updated_at           timestamptz NOT NULL DEFAULT now(),
    UNIQUE (tenant_id, id),
    CHECK (discovered_on >= occurred_on),
    CHECK ((penalty_kind = 'DEDUCTION') = (deduction_bp IS NOT NULL)),
    CHECK ((penalty_kind = 'SUSPENSION') = (suspension_days IS NOT NULL)),
    CHECK (penalty_kind IN ('DEDUCTION', 'SUSPENSION') OR deduction_amount = 0),
    CHECK (deducted_at IS NULL OR (status = 'APPROVED' AND payroll_run_id IS NOT NULL)),
    CHECK (deduct_month IS NULL OR status = 'APPROVED'),
    CONSTRAINT discipline_violations_employee_fk FOREIGN KEY (tenant_id, employee_id)
        REFERENCES employees (tenant_id, id),
    CONSTRAINT discipline_violations_approval_fk FOREIGN KEY (tenant_id, approval_request_id)
        REFERENCES approval_requests (tenant_id, id),
    CONSTRAINT discipline_violations_run_fk FOREIGN KEY (tenant_id, payroll_run_id)
        REFERENCES payroll_runs (tenant_id, id)
);
CREATE INDEX discipline_violations_employee ON discipline_violations (tenant_id, employee_id, violation_code, occurred_on);
CREATE INDEX discipline_violations_payable ON discipline_violations (tenant_id, status, deduct_month)
    WHERE deducted_at IS NULL AND deduction_amount > 0;
CREATE INDEX discipline_violations_run ON discipline_violations (tenant_id, payroll_run_id) WHERE payroll_run_id IS NOT NULL;
CREATE UNIQUE INDEX discipline_violations_approval ON discipline_violations (tenant_id, approval_request_id)
    WHERE approval_request_id IS NOT NULL;
CREATE TRIGGER discipline_violations_updated_at BEFORE UPDATE ON discipline_violations
    FOR EACH ROW EXECUTE FUNCTION set_updated_at();
COMMENT ON TABLE discipline_violations IS
    'Tenant-owned. Violation, investigation and proposed penalty; approved money penalties deducted by payroll (T-0124).';

-- PENDING_APPROVAL → APPROVED / REJECTED / CANCELLED. The facts and the penalty never change; a deducted
-- penalty never changes again; REJECTED / CANCELLED never change.
CREATE FUNCTION discipline_violations_check_status() RETURNS trigger
LANGUAGE plpgsql
SET search_path = pg_catalog, public, pg_temp
AS $fn$
BEGIN
    IF OLD.status IN ('REJECTED', 'CANCELLED') OR OLD.deducted_at IS NOT NULL THEN
        RAISE EXCEPTION 'a closed violation cannot change' USING ERRCODE = '23514';
    END IF;
    IF NEW.status IS DISTINCT FROM OLD.status
       AND NOT (OLD.status = 'PENDING_APPROVAL' AND NEW.status IN ('APPROVED', 'REJECTED', 'CANCELLED')) THEN
        RAISE EXCEPTION 'violation status cannot move from % to %', OLD.status, NEW.status USING ERRCODE = '23514';
    END IF;
    IF (NEW.employee_id, NEW.violation_code, NEW.occurred_on, NEW.discovered_on, NEW.prior_count, NEW.occurrence,
        NEW.penalty_kind, NEW.deduction_bp, NEW.suspension_days, NEW.daily_wage, NEW.deduction_amount,
        NEW.investigation_notes)
       IS DISTINCT FROM
       (OLD.employee_id, OLD.violation_code, OLD.occurred_on, OLD.discovered_on, OLD.prior_count, OLD.occurrence,
        OLD.penalty_kind, OLD.deduction_bp, OLD.suspension_days, OLD.daily_wage, OLD.deduction_amount,
        OLD.investigation_notes) THEN
        RAISE EXCEPTION 'the facts and penalty of a violation cannot change' USING ERRCODE = '23514';
    END IF;
    RETURN NEW;
END
$fn$;
REVOKE ALL ON FUNCTION discipline_violations_check_status() FROM PUBLIC;
CREATE TRIGGER discipline_violations_check_status BEFORE UPDATE ON discipline_violations
    FOR EACH ROW EXECUTE FUNCTION discipline_violations_check_status();

-- RLS -------------------------------------------------------------------------------------------

ALTER TABLE custody_assets ENABLE ROW LEVEL SECURITY;
ALTER TABLE custody_assets FORCE ROW LEVEL SECURITY;
CREATE POLICY tenant_isolation ON custody_assets
    USING (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid)
    WITH CHECK (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid);

ALTER TABLE custody_assignments ENABLE ROW LEVEL SECURITY;
ALTER TABLE custody_assignments FORCE ROW LEVEL SECURITY;
CREATE POLICY tenant_isolation ON custody_assignments
    USING (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid)
    WITH CHECK (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid);

ALTER TABLE discipline_violation_types ENABLE ROW LEVEL SECURITY;
ALTER TABLE discipline_violation_types FORCE ROW LEVEL SECURITY;
CREATE POLICY tenant_isolation ON discipline_violation_types
    USING (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid)
    WITH CHECK (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid);

ALTER TABLE discipline_violations ENABLE ROW LEVEL SECURITY;
ALTER TABLE discipline_violations FORCE ROW LEVEL SECURITY;
CREATE POLICY tenant_isolation ON discipline_violations
    USING (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid)
    WITH CHECK (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid);

-- Grants ----------------------------------------------------------------------------------------
-- Nothing is deleted: assets are retired, assignments returned, violation types deactivated, violations closed
-- by status.

GRANT SELECT ON custody_assets, custody_assignments, discipline_violation_types, discipline_violations
    TO app_user, app_worker;

GRANT INSERT (tenant_id, asset_code, category, name, serial_number, value, note) ON custody_assets TO app_user, app_worker;
GRANT UPDATE (category, name, serial_number, value, note, status, retired_at) ON custody_assets TO app_user, app_worker;

GRANT INSERT (tenant_id, asset_id, employee_id, assigned_on, condition_out, acknowledged_at, acknowledged_via, note)
    ON custody_assignments TO app_user, app_worker;
GRANT UPDATE (acknowledged_at, acknowledged_via, status, returned_on, condition_in, return_note)
    ON custody_assignments TO app_user, app_worker;

GRANT INSERT (tenant_id, code, category, name_ar, name_en, penalties, active, needs_verification)
    ON discipline_violation_types TO app_user, app_worker;
GRANT UPDATE (category, name_ar, name_en, penalties, active, needs_verification)
    ON discipline_violation_types TO app_user, app_worker;

GRANT INSERT (tenant_id, employee_id, violation_code, occurred_on, discovered_on, prior_count, occurrence, penalty_kind,
              deduction_bp, suspension_days, daily_wage, deduction_amount, investigation_notes, warnings)
    ON discipline_violations TO app_user, app_worker;
GRANT UPDATE (status, approval_request_id, decided_at, deduct_month, payroll_run_id, deducted_at)
    ON discipline_violations TO app_user, app_worker;

-- Permission catalog (global, no runtime grant): the codes the custody and discipline crates check.
INSERT INTO permissions (code, module, description)
VALUES ('custody.asset.read', 'custody', 'View the custody asset catalog'),
       ('custody.asset.manage', 'custody', 'Add, edit and retire custody assets'),
       ('custody.assignment.read', 'custody', 'View custody assignments and clearance of people in scope'),
       ('custody.assignment.manage', 'custody', 'Assign custody to people in scope and record returns'),
       ('discipline.violation.read', 'discipline', 'View the violation table and the violations of people in scope'),
       ('discipline.violation.record', 'discipline', 'Record violations of people in scope and send the penalty for approval'),
       ('discipline.rule.manage', 'discipline', 'Manage the violation and penalty table')
ON CONFLICT (code) DO NOTHING;
