-- 0078 — T-0242 slice 4: the privacy parts of the self-punch. Notice acknowledgements, legal holds, and the
-- retention rules of the kept punch positions.
--
-- (1) privacy_notice_acks         proof that an employee was shown a privacy notice (PDPL IR 4) and tapped «اطلعت»:
--                                  notice key, text version, channel, shown / acknowledged instants. NOT consent: no
--                                  withdraw, insert-only (SELECT + column INSERT). One row per employee, key and version.
-- (2) discipline_violations       + UNIQUE (tenant_id, id, employee_id) and the same on discipline_objections, so a legal
--     discipline_objections       hold placed from a case can only name a case of the same employee (composite FK).
-- (3) privacy_legal_holds         a per-employee hold (PDPL L 18(2)(b)): while active, the employee's kept punch
--                                  positions are not deleted. Source MANUAL, DISCIPLINE_VIOLATION or DISCIPLINE_OBJECTION
--                                  (the case it was placed from), reason, optional end date, lifted with a reason.
--                                  Lifting is the only change (trigger: a lifted hold is frozen); never deleted.
-- (4) time_punch_positions        DELETE taken from app_user: only the retention job (app_worker) deletes positions
--                                  (security s607-3, db d0072-2). Index (tenant_id, purge_after) replaces the
--                                  (purge_after) one: the job runs per tenant (d0072-3). CHECK: `purge_after` is at most
--                                  180 days after the Saudi day the row was written (decision O3; security s607-2).
-- (5) permission                  `privacy.hold.manage` (place and lift legal holds).
--
-- Expand only: works with the code of the release before it (no code before slice 4 deletes or writes a position;
-- slice 2 writes them). The new CHECK on time_punch_positions is added NOT VALID and validated after. No tenant row is
-- written.
--
-- Written by claude-backend (card T-0242 slice 4; 0078 given by claude-orch, merges after 0077);
-- claude-db sign-off pending.

-- (1) -------------------------------------------------------------------------------------------

CREATE TABLE privacy_notice_acks (
    id               uuid        PRIMARY KEY DEFAULT gen_random_uuid(),
    tenant_id        uuid        NOT NULL REFERENCES tenants (id),
    employee_id      uuid        NOT NULL,
    notice_key       text        NOT NULL CHECK (notice_key ~ '^[a-z][a-z0-9_]*(\.[a-z][a-z0-9_]*)+$'
                                                 AND char_length(notice_key) <= 100),
    text_version     text        NOT NULL CHECK (text_version ~ '^[0-9a-f]{16,64}$'),
    channel          text        NOT NULL CHECK (channel IN ('WEB', 'MOBILE')),
    shown_at         timestamptz NOT NULL,
    acknowledged_at  timestamptz NOT NULL DEFAULT now(),
    CHECK (shown_at <= acknowledged_at),
    UNIQUE (tenant_id, id),
    CONSTRAINT privacy_notice_acks_version_key UNIQUE (tenant_id, employee_id, notice_key, text_version),
    CONSTRAINT privacy_notice_acks_employee_fk FOREIGN KEY (tenant_id, employee_id)
        REFERENCES employees (tenant_id, id)
);
COMMENT ON TABLE privacy_notice_acks IS
    'Tenant-owned. PII: an employee acknowledged a privacy notice version (PDPL IR 4). Not consent, no withdraw (T-0242).';

ALTER TABLE privacy_notice_acks ENABLE ROW LEVEL SECURITY;
ALTER TABLE privacy_notice_acks FORCE ROW LEVEL SECURITY;
CREATE POLICY tenant_isolation ON privacy_notice_acks
    USING (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid)
    WITH CHECK (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid);

GRANT SELECT ON privacy_notice_acks TO app_user, app_worker;
GRANT INSERT (tenant_id, employee_id, notice_key, text_version, channel, shown_at)
    ON privacy_notice_acks TO app_user, app_worker;

-- (2) -------------------------------------------------------------------------------------------

ALTER TABLE discipline_violations
    ADD CONSTRAINT discipline_violations_employee_key UNIQUE (tenant_id, id, employee_id);
ALTER TABLE discipline_objections
    ADD CONSTRAINT discipline_objections_employee_key UNIQUE (tenant_id, id, employee_id);

-- (3) -------------------------------------------------------------------------------------------

CREATE TABLE privacy_legal_holds (
    id                       uuid        PRIMARY KEY DEFAULT gen_random_uuid(),
    tenant_id                uuid        NOT NULL REFERENCES tenants (id),
    employee_id              uuid        NOT NULL,
    source                   text        NOT NULL
                                         CHECK (source IN ('MANUAL', 'DISCIPLINE_VIOLATION', 'DISCIPLINE_OBJECTION')),
    violation_id             uuid,
    objection_id             uuid,
    -- Free text, under RLS, never logged or audited.
    reason                   text        NOT NULL CHECK (char_length(btrim(reason)) BETWEEN 1 AND 500),
    placed_by_membership_id  uuid        NOT NULL,
    placed_at                timestamptz NOT NULL DEFAULT now(),
    -- The hold ends by itself after this Saudi day (NULL = until lifted).
    until                    date,
    lifted_by_membership_id  uuid,
    lifted_at                timestamptz,
    lift_reason              text        CHECK (char_length(btrim(lift_reason)) BETWEEN 1 AND 500),
    UNIQUE (tenant_id, id),
    CHECK ((source = 'DISCIPLINE_VIOLATION') = (violation_id IS NOT NULL)),
    CHECK ((source = 'DISCIPLINE_OBJECTION') = (objection_id IS NOT NULL)),
    CHECK (num_nonnulls(lifted_by_membership_id, lifted_at, lift_reason) IN (0, 3)),
    CHECK (lifted_at IS NULL OR lifted_at >= placed_at),
    CONSTRAINT privacy_legal_holds_employee_fk FOREIGN KEY (tenant_id, employee_id)
        REFERENCES employees (tenant_id, id),
    CONSTRAINT privacy_legal_holds_violation_fk FOREIGN KEY (tenant_id, violation_id, employee_id)
        REFERENCES discipline_violations (tenant_id, id, employee_id),
    CONSTRAINT privacy_legal_holds_objection_fk FOREIGN KEY (tenant_id, objection_id, employee_id)
        REFERENCES discipline_objections (tenant_id, id, employee_id),
    CONSTRAINT privacy_legal_holds_placed_by_fk FOREIGN KEY (tenant_id, placed_by_membership_id)
        REFERENCES user_memberships (tenant_id, id),
    CONSTRAINT privacy_legal_holds_lifted_by_fk FOREIGN KEY (tenant_id, lifted_by_membership_id)
        REFERENCES user_memberships (tenant_id, id)
);
-- The retention job reads the active holds of one company; the privacy center lists one employee's.
CREATE INDEX privacy_legal_holds_active ON privacy_legal_holds (tenant_id, employee_id) WHERE lifted_at IS NULL;
CREATE INDEX privacy_legal_holds_violation ON privacy_legal_holds (tenant_id, violation_id) WHERE violation_id IS NOT NULL;
CREATE INDEX privacy_legal_holds_objection ON privacy_legal_holds (tenant_id, objection_id) WHERE objection_id IS NOT NULL;
COMMENT ON TABLE privacy_legal_holds IS
    'Tenant-owned. A legal hold on an employee''s kept punch positions (PDPL L 18(2)(b)); lifted, never deleted (T-0242).';

-- Lifting is the only change, once: a lifted hold never changes again; who, when, why and the case stay.
CREATE FUNCTION privacy_legal_holds_check() RETURNS trigger
LANGUAGE plpgsql
SET search_path = pg_catalog, public, pg_temp
AS $fn$
BEGIN
    IF OLD.lifted_at IS NOT NULL THEN
        RAISE EXCEPTION 'a lifted legal hold cannot change' USING ERRCODE = '23514';
    END IF;
    IF NEW.employee_id IS DISTINCT FROM OLD.employee_id OR NEW.source IS DISTINCT FROM OLD.source
       OR NEW.violation_id IS DISTINCT FROM OLD.violation_id OR NEW.objection_id IS DISTINCT FROM OLD.objection_id
       OR NEW.reason IS DISTINCT FROM OLD.reason OR NEW.placed_by_membership_id IS DISTINCT FROM OLD.placed_by_membership_id
       OR NEW.placed_at IS DISTINCT FROM OLD.placed_at OR NEW.until IS DISTINCT FROM OLD.until THEN
        RAISE EXCEPTION 'only the lift of a legal hold can change' USING ERRCODE = '23514';
    END IF;
    RETURN NEW;
END
$fn$;
REVOKE ALL ON FUNCTION privacy_legal_holds_check() FROM PUBLIC;
CREATE TRIGGER privacy_legal_holds_check BEFORE UPDATE ON privacy_legal_holds
    FOR EACH ROW EXECUTE FUNCTION privacy_legal_holds_check();

ALTER TABLE privacy_legal_holds ENABLE ROW LEVEL SECURITY;
ALTER TABLE privacy_legal_holds FORCE ROW LEVEL SECURITY;
CREATE POLICY tenant_isolation ON privacy_legal_holds
    USING (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid)
    WITH CHECK (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid);

GRANT SELECT ON privacy_legal_holds TO app_user, app_worker;
GRANT INSERT (tenant_id, employee_id, source, violation_id, objection_id, reason, placed_by_membership_id, until)
    ON privacy_legal_holds TO app_user, app_worker;
GRANT UPDATE (lifted_by_membership_id, lifted_at, lift_reason) ON privacy_legal_holds TO app_user, app_worker;

-- (4) -------------------------------------------------------------------------------------------

REVOKE DELETE ON time_punch_positions FROM app_user;

DROP INDEX IF EXISTS time_punch_positions_purge;
CREATE INDEX time_punch_positions_tenant_purge ON time_punch_positions (tenant_id, purge_after);

ALTER TABLE time_punch_positions ADD CONSTRAINT time_punch_positions_purge_max CHECK (
    purge_after <= (created_at AT TIME ZONE 'Asia/Riyadh')::date + 180) NOT VALID;
ALTER TABLE time_punch_positions VALIDATE CONSTRAINT time_punch_positions_purge_max;

-- (5) -------------------------------------------------------------------------------------------

-- Permission catalog (global, no runtime grant): the code the privacy crate checks.
INSERT INTO permissions (code, module, description)
VALUES ('privacy.hold.manage', 'privacy', 'Place and lift legal holds on personal data')
ON CONFLICT (code) DO NOTHING;
