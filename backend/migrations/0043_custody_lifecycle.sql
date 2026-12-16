-- 0043 — T-0154 part B2: the whole life of a custody item (spec ux/13 §10–§17, §20.2 without the damage case = B3).
--
-- (1) custody_types (new): the company's list of item types. Each belongs to one of the 9 categories of 0022. The 9
--     built-in types are seeded per company on first use (`seed_code` = the category, as task_templates does): a
--     migration cannot write tenant rows under FORCE RLS. An asset without `type_id` is of the built-in type of its
--     category, so no existing row changes.
-- (2) custody_undertakings (new, insert-only): every wording of the custody undertaking. An acknowledgement points at
--     the wording the employee accepted, so a later edit never changes what he signed.
-- (3) custody_requests (new): the employee asks for an item (ISSUE, approvals type `custody_request`) or to give one
--     back (RETURN).
-- (4) custody_assets: statuses MAINTENANCE and LOST. A lost item no longer returns to the pool.
-- (5) custody_assignments: expected return, accessories, the accepted undertaking, the request it answers, the
--     employee's dispute, and CANCELLED (a disputed hand-over that did not take place).
-- (6) permission `custody.request.submit`.
-- Reasons and notes stay under RLS, are never logged and never enter a notification.
--
-- Written by claude-backend (card T-0154 B2; 0041 = T-0180 and 0042 belong to open PRs), claude-db sign-off pending.

-- custody_types ---------------------------------------------------------------------------------

CREATE TABLE custody_types (
    id                    uuid        PRIMARY KEY DEFAULT gen_random_uuid(),
    tenant_id             uuid        NOT NULL REFERENCES tenants (id),
    category              text        NOT NULL CHECK (category IN ('LAPTOP', 'PHONE', 'VEHICLE', 'ACCESS_CARD', 'SIM_CARD',
                                                                   'KEY', 'TOOL', 'UNIFORM', 'OTHER')),
    -- Set on the built-in types only (= category).
    seed_code             text        CHECK (seed_code = category),
    name_ar               text        NOT NULL CHECK (char_length(name_ar) BETWEEN 1 AND 100),
    name_en               text        NOT NULL CHECK (char_length(name_en) BETWEEN 1 AND 100),
    -- What custody_assets.serial_number holds for this type.
    number_kind           text        NOT NULL DEFAULT 'SERIAL'
                                      CHECK (number_kind IN ('SERIAL', 'PLATE', 'IMEI', 'CARD_NUMBER', 'NONE')),
    -- The employee can only acknowledge together with the undertaking.
    undertaking_required  boolean     NOT NULL DEFAULT false,
    return_months         integer     CHECK (return_months BETWEEN 1 AND 120),
    accessories           text[]      NOT NULL DEFAULT '{}' CHECK (cardinality(accessories) <= 20),
    active                boolean     NOT NULL DEFAULT true,
    created_at            timestamptz NOT NULL DEFAULT now(),
    updated_at            timestamptz NOT NULL DEFAULT now(),
    UNIQUE (tenant_id, id),
    UNIQUE (tenant_id, seed_code),
    UNIQUE (tenant_id, name_ar)
);
CREATE TRIGGER custody_types_updated_at BEFORE UPDATE ON custody_types
    FOR EACH ROW EXECUTE FUNCTION set_updated_at();
COMMENT ON TABLE custody_types IS
    'Tenant-owned. The company''s custody item types; the 9 built-in ones are seeded on first use (T-0154).';

-- custody_undertakings --------------------------------------------------------------------------

CREATE TABLE custody_undertakings (
    id                        uuid        PRIMARY KEY DEFAULT gen_random_uuid(),
    tenant_id                 uuid        NOT NULL REFERENCES tenants (id),
    version                   integer     NOT NULL CHECK (version BETWEEN 1 AND 100000),
    text_ar                   text        NOT NULL CHECK (char_length(text_ar) BETWEEN 10 AND 2000),
    text_en                   text        NOT NULL CHECK (char_length(text_en) BETWEEN 10 AND 2000),
    -- NULL = the neutral first text of the system.
    created_by_membership_id  uuid,
    created_at                timestamptz NOT NULL DEFAULT now(),
    UNIQUE (tenant_id, id),
    UNIQUE (tenant_id, version),
    CONSTRAINT custody_undertakings_created_by_fk FOREIGN KEY (tenant_id, created_by_membership_id)
        REFERENCES user_memberships (tenant_id, id)
);
COMMENT ON TABLE custody_undertakings IS
    'Tenant-owned. Every wording of the custody undertaking; insert-only, acknowledgements point at one (T-0154).';

-- custody_requests ------------------------------------------------------------------------------

CREATE TABLE custody_requests (
    id                          uuid        PRIMARY KEY DEFAULT gen_random_uuid(),
    tenant_id                   uuid        NOT NULL REFERENCES tenants (id),
    employee_id                 uuid        NOT NULL,
    kind                        text        NOT NULL CHECK (kind IN ('ISSUE', 'RETURN')),
    type_id                     uuid,
    assignment_id               uuid,
    -- ISSUE: needed from; RETURN: the proposed day.
    wanted_on                   date        NOT NULL,
    expected_return_on          date,
    -- Free text by the employee: under RLS, never logged.
    reason                      text        CHECK (char_length(reason) BETWEEN 1 AND 300),
    -- APPROVED = waits for the hand-over / the collection; COMPLETED = it happened.
    status                      text        NOT NULL DEFAULT 'PENDING'
                                            CHECK (status IN ('PENDING', 'APPROVED', 'REJECTED', 'CANCELLED', 'COMPLETED')),
    approval_request_id         uuid,
    requested_by_membership_id  uuid        NOT NULL,
    decided_at                  timestamptz,
    closed_at                   timestamptz,
    created_at                  timestamptz NOT NULL DEFAULT now(),
    updated_at                  timestamptz NOT NULL DEFAULT now(),
    UNIQUE (tenant_id, id),
    CHECK ((kind = 'ISSUE') = (type_id IS NOT NULL)),
    CHECK ((kind = 'RETURN') = (assignment_id IS NOT NULL)),
    CHECK (expected_return_on IS NULL OR (kind = 'ISSUE' AND expected_return_on >= wanted_on)),
    CHECK ((status IN ('REJECTED', 'CANCELLED', 'COMPLETED')) = (closed_at IS NOT NULL)),
    CONSTRAINT custody_requests_employee_fk FOREIGN KEY (tenant_id, employee_id) REFERENCES employees (tenant_id, id),
    CONSTRAINT custody_requests_type_fk FOREIGN KEY (tenant_id, type_id) REFERENCES custody_types (tenant_id, id),
    CONSTRAINT custody_requests_assignment_fk FOREIGN KEY (tenant_id, assignment_id)
        REFERENCES custody_assignments (tenant_id, id),
    CONSTRAINT custody_requests_approval_fk FOREIGN KEY (tenant_id, approval_request_id)
        REFERENCES approval_requests (tenant_id, id),
    CONSTRAINT custody_requests_requested_by_fk FOREIGN KEY (tenant_id, requested_by_membership_id)
        REFERENCES user_memberships (tenant_id, id)
);
CREATE INDEX custody_requests_employee ON custody_requests (tenant_id, employee_id, created_at);
CREATE INDEX custody_requests_open ON custody_requests (tenant_id, created_at) WHERE status IN ('PENDING', 'APPROVED');
CREATE UNIQUE INDEX custody_requests_approval ON custody_requests (tenant_id, approval_request_id)
    WHERE approval_request_id IS NOT NULL;
-- One open return request per item in custody.
CREATE UNIQUE INDEX custody_requests_one_return ON custody_requests (tenant_id, assignment_id)
    WHERE kind = 'RETURN' AND status IN ('PENDING', 'APPROVED');
CREATE TRIGGER custody_requests_updated_at BEFORE UPDATE ON custody_requests
    FOR EACH ROW EXECUTE FUNCTION set_updated_at();
COMMENT ON TABLE custody_requests IS
    'Tenant-owned. Employee requests to receive or give back a custody item; kept in every status (T-0154).';

-- PENDING → any; APPROVED → CANCELLED / COMPLETED; COMPLETED → APPROVED (the hand-over was cancelled after a dispute).
-- REJECTED and CANCELLED are final. What was asked never changes.
CREATE FUNCTION custody_requests_check_status() RETURNS trigger
LANGUAGE plpgsql
SET search_path = pg_catalog, public, pg_temp
AS $fn$
BEGIN
    IF NEW.status IS DISTINCT FROM OLD.status AND NOT (
           OLD.status = 'PENDING'
        OR (OLD.status = 'APPROVED' AND NEW.status IN ('CANCELLED', 'COMPLETED'))
        OR (OLD.status = 'COMPLETED' AND NEW.status = 'APPROVED' AND OLD.kind = 'ISSUE')) THEN
        RAISE EXCEPTION 'custody request status cannot move from % to %', OLD.status, NEW.status USING ERRCODE = '23514';
    END IF;
    IF (NEW.employee_id, NEW.kind, NEW.type_id, NEW.assignment_id, NEW.wanted_on, NEW.expected_return_on, NEW.reason,
        NEW.requested_by_membership_id)
       IS DISTINCT FROM (OLD.employee_id, OLD.kind, OLD.type_id, OLD.assignment_id, OLD.wanted_on, OLD.expected_return_on,
        OLD.reason, OLD.requested_by_membership_id) THEN
        RAISE EXCEPTION 'a custody request cannot change' USING ERRCODE = '23514';
    END IF;
    RETURN NEW;
END
$fn$;
REVOKE ALL ON FUNCTION custody_requests_check_status() FROM PUBLIC;
CREATE TRIGGER custody_requests_check_status BEFORE UPDATE ON custody_requests
    FOR EACH ROW EXECUTE FUNCTION custody_requests_check_status();

-- custody_assets --------------------------------------------------------------------------------

ALTER TABLE custody_assets DROP CONSTRAINT custody_assets_status_check;
ALTER TABLE custody_assets
    ADD CONSTRAINT custody_assets_status_check
        CHECK (status IN ('AVAILABLE', 'ASSIGNED', 'MAINTENANCE', 'LOST', 'RETIRED')),
    ADD COLUMN type_id uuid,
    ADD CONSTRAINT custody_assets_type_fk FOREIGN KEY (tenant_id, type_id) REFERENCES custody_types (tenant_id, id);
COMMENT ON COLUMN custody_assets.type_id IS 'NULL = the built-in type of the category (T-0154).';

-- custody_assignments ---------------------------------------------------------------------------

ALTER TABLE custody_assignments DROP CONSTRAINT custody_assignments_status_check;
ALTER TABLE custody_assignments
    ADD CONSTRAINT custody_assignments_status_check CHECK (status IN ('OPEN', 'RETURNED', 'CANCELLED')),
    ADD COLUMN expected_return_on   date,
    ADD COLUMN accessories          text[]      NOT NULL DEFAULT '{}' CHECK (cardinality(accessories) <= 20),
    ADD COLUMN accessories_missing  text[]      NOT NULL DEFAULT '{}',
    ADD COLUMN undertaking_id       uuid,
    ADD COLUMN request_id           uuid,
    ADD COLUMN disputed_at          timestamptz,
    ADD COLUMN dispute_reason       text        CHECK (dispute_reason IN ('NOT_RECEIVED', 'CONDITION_DIFFERS',
                                                                          'MISSING_ACCESSORIES', 'OTHER')),
    -- Free text by the employee: under RLS, never logged.
    ADD COLUMN dispute_note         text        CHECK (char_length(dispute_note) BETWEEN 1 AND 300),
    ADD COLUMN dispute_resolved_at  timestamptz,
    ADD CONSTRAINT custody_assignments_expected_return CHECK (expected_return_on >= assigned_on),
    ADD CONSTRAINT custody_assignments_missing_handed CHECK (accessories_missing <@ accessories),
    ADD CONSTRAINT custody_assignments_undertaking_accepted CHECK (undertaking_id IS NULL OR acknowledged_at IS NOT NULL),
    ADD CONSTRAINT custody_assignments_dispute_complete CHECK (
        (disputed_at IS NULL) = (dispute_reason IS NULL)
        AND (disputed_at IS NOT NULL OR (dispute_note IS NULL AND dispute_resolved_at IS NULL))),
    -- A receipt is either confirmed or disputed, never both at once.
    ADD CONSTRAINT custody_assignments_dispute_open CHECK (
        acknowledged_at IS NULL OR disputed_at IS NULL OR dispute_resolved_at IS NOT NULL),
    ADD CONSTRAINT custody_assignments_undertaking_fk FOREIGN KEY (tenant_id, undertaking_id)
        REFERENCES custody_undertakings (tenant_id, id),
    ADD CONSTRAINT custody_assignments_request_fk FOREIGN KEY (tenant_id, request_id)
        REFERENCES custody_requests (tenant_id, id);
CREATE INDEX custody_assignments_expected ON custody_assignments (tenant_id, expected_return_on)
    WHERE status = 'OPEN' AND expected_return_on IS NOT NULL;

-- OPEN → RETURNED, or → CANCELLED while the employee disputes it; both are final. Who / what / when never change. The
-- condition and the accessories handed over change only while HR corrects an open dispute (T-0154).
CREATE OR REPLACE FUNCTION custody_assignments_check_status() RETURNS trigger
LANGUAGE plpgsql
SET search_path = pg_catalog, public, pg_temp
AS $fn$
DECLARE
    disputed boolean := OLD.disputed_at IS NOT NULL AND OLD.dispute_resolved_at IS NULL;
BEGIN
    IF OLD.status <> 'OPEN' THEN
        RAISE EXCEPTION 'a closed custody assignment cannot change' USING ERRCODE = '23514';
    END IF;
    IF NEW.status = 'CANCELLED' AND NOT disputed THEN
        RAISE EXCEPTION 'only a disputed hand-over can be cancelled' USING ERRCODE = '23514';
    END IF;
    IF (NEW.asset_id, NEW.employee_id, NEW.assigned_on, NEW.expected_return_on, NEW.request_id)
       IS DISTINCT FROM (OLD.asset_id, OLD.employee_id, OLD.assigned_on, OLD.expected_return_on, OLD.request_id) THEN
        RAISE EXCEPTION 'the terms of a custody assignment cannot change' USING ERRCODE = '23514';
    END IF;
    IF (NEW.condition_out, NEW.accessories) IS DISTINCT FROM (OLD.condition_out, OLD.accessories) AND NOT disputed THEN
        RAISE EXCEPTION 'the terms of a custody assignment cannot change' USING ERRCODE = '23514';
    END IF;
    IF OLD.acknowledged_at IS NOT NULL
       AND (NEW.acknowledged_at, NEW.acknowledged_via, NEW.undertaking_id, NEW.disputed_at)
       IS DISTINCT FROM (OLD.acknowledged_at, OLD.acknowledged_via, OLD.undertaking_id, OLD.disputed_at) THEN
        RAISE EXCEPTION 'an acknowledgement cannot change' USING ERRCODE = '23514';
    END IF;
    RETURN NEW;
END
$fn$;
REVOKE ALL ON FUNCTION custody_assignments_check_status() FROM PUBLIC;

-- RLS -------------------------------------------------------------------------------------------

ALTER TABLE custody_types ENABLE ROW LEVEL SECURITY;
ALTER TABLE custody_types FORCE ROW LEVEL SECURITY;
CREATE POLICY tenant_isolation ON custody_types
    USING (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid)
    WITH CHECK (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid);

ALTER TABLE custody_undertakings ENABLE ROW LEVEL SECURITY;
ALTER TABLE custody_undertakings FORCE ROW LEVEL SECURITY;
CREATE POLICY tenant_isolation ON custody_undertakings
    USING (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid)
    WITH CHECK (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid);

ALTER TABLE custody_requests ENABLE ROW LEVEL SECURITY;
ALTER TABLE custody_requests FORCE ROW LEVEL SECURITY;
CREATE POLICY tenant_isolation ON custody_requests
    USING (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid)
    WITH CHECK (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid);

-- Grants ----------------------------------------------------------------------------------------
-- Nothing is deleted: types are archived, undertakings are insert-only, requests are closed by status.

GRANT SELECT ON custody_types, custody_undertakings, custody_requests TO app_user, app_worker;

GRANT INSERT (tenant_id, category, seed_code, name_ar, name_en, number_kind, undertaking_required, return_months, accessories)
    ON custody_types TO app_user, app_worker;
GRANT UPDATE (name_ar, name_en, number_kind, undertaking_required, return_months, accessories, active)
    ON custody_types TO app_user, app_worker;

GRANT INSERT (tenant_id, version, text_ar, text_en, created_by_membership_id)
    ON custody_undertakings TO app_user, app_worker;

GRANT INSERT (tenant_id, employee_id, kind, type_id, assignment_id, wanted_on, expected_return_on, reason, status,
              requested_by_membership_id, decided_at)
    ON custody_requests TO app_user, app_worker;
GRANT UPDATE (status, approval_request_id, decided_at, closed_at) ON custody_requests TO app_user, app_worker;

GRANT INSERT (type_id) ON custody_assets TO app_user, app_worker;
GRANT UPDATE (type_id) ON custody_assets TO app_user, app_worker;

GRANT INSERT (expected_return_on, accessories, request_id) ON custody_assignments TO app_user, app_worker;
GRANT UPDATE (condition_out, accessories, accessories_missing, undertaking_id, disputed_at, dispute_reason, dispute_note,
              dispute_resolved_at)
    ON custody_assignments TO app_user, app_worker;

-- Permission catalog (global, no runtime grant) -------------------------------------------------

INSERT INTO permissions (code, module, description)
VALUES ('custody.request.submit', 'custody', 'Request a custody item or its return for oneself')
ON CONFLICT (code) DO NOTHING;
