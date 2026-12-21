-- 0074 — T-0152 slice 1: the exit case (one leaver followed from notice to the end) and its history.
--
-- (1) exit_cases          one case per leaver: who ended it, the legal reason (13 reasons from the Labour Law), the
--                         notice (required days and days given, computed by the api and stored), the resignation dates
--                         (Art. 79 bis), the Art. 80 objection date, the worker's consent date, the Art. 87 case, the
--                         takeover person and when access ends (both used by slice 4), status and version. One open
--                         case (DRAFT / IN_PROGRESS) per employee. Status moves DRAFT -> IN_PROGRESS / CANCELLED and
--                         IN_PROGRESS -> COMPLETED / CANCELLED; a closed case never changes; every change raises
--                         `version` by one (trigger). An Art. 80 dismissal leaves DRAFT only with the objection date.
-- (2) exit_case_events    insert-only history of a case (created, changed, confirmed, cancelled): who, when and which
--                         dates / reason / status changed. Never the free texts.
-- (3) eos_settlements     `termination_type` also takes RESIGNATION_ART_87, ART_77_UNLAWFUL, PROBATION,
--                         MUTUAL_AGREEMENT, CLOSURE (the 0021 CHECK is found by its definition and replaced);
--                         new nullable `exit_case_id` (composite FK: same company): the settlement made by a case.
-- (4) permissions         `eos.exit.read`, `eos.exit.manage`.
--
-- Works with the code of the release before it: two new tables, one widened CHECK, one new nullable column; no row is
-- written. Free texts (internal reason, deferral reason, cancel note) stay under RLS and are never logged. Dates are
-- civil dates (DATE).
--
-- Written by claude-backend (card T-0152 S1; number 0074 given by claude-orch, 0070 to 0073 are in flight and merge
-- first), claude-db sign-off needed.

-- (1) -------------------------------------------------------------------------------------------

CREATE TABLE exit_cases (
    id                        uuid        PRIMARY KEY DEFAULT gen_random_uuid(),
    tenant_id                 uuid        NOT NULL REFERENCES tenants (id),
    employee_id               uuid        NOT NULL,
    initiated_by              text        NOT NULL CHECK (initiated_by IN ('EMPLOYEE', 'EMPLOYER', 'BOTH', 'NONE')),
    legal_reason              text        NOT NULL CHECK (legal_reason IN ('RESIGNATION', 'RESIGNATION_FULL_AWARD',
                                              'EMPLOYEE_LEAVES_ART_81', 'EMPLOYER_WITH_NOTICE',
                                              'EMPLOYER_NO_VALID_REASON', 'DISMISSAL_ART_80', 'PROBATION',
                                              'MUTUAL_AGREEMENT', 'FIXED_TERM_END', 'RETIREMENT', 'FORCE_MAJEURE',
                                              'CLOSURE', 'DEATH_OR_INCAPACITY')),
    -- HR only: never shown to the leaver, never in lists, never logged.
    internal_reason           text        CHECK (char_length(internal_reason) <= 200),
    rehire_eligible           boolean,
    notice_date               date        NOT NULL,
    last_working_day          date        NOT NULL,
    -- A longer notice agreed in the contract (days); NULL = the law's notice.
    notice_days               integer     CHECK (notice_days BETWEEN 0 AND 365),
    notice_required_days      integer     NOT NULL CHECK (notice_required_days BETWEEN 0 AND 365),
    notice_given_days         integer     NOT NULL CHECK (notice_given_days >= 1),
    resignation_submitted_on  date,
    deferred_until            date,
    deferral_reason           text        CHECK (char_length(deferral_reason) BETWEEN 10 AND 500),
    objection_heard_on        date,
    consent_on                date,
    art87_case                text        CHECK (art87_case IN ('MARRIAGE', 'BIRTH', 'FORCE_MAJEURE')),
    art87_date                date,
    takeover_employee_id      uuid,
    access_ends               text        NOT NULL DEFAULT 'END_OF_LAST_DAY'
                                          CHECK (access_ends IN ('END_OF_LAST_DAY', 'ON_CONFIRM')),
    status                    text        NOT NULL DEFAULT 'DRAFT'
                                          CHECK (status IN ('DRAFT', 'IN_PROGRESS', 'COMPLETED', 'CANCELLED')),
    version                   integer     NOT NULL DEFAULT 1 CHECK (version >= 1),
    cancel_reason             text        CHECK (cancel_reason IN ('WITHDRAWN', 'DECIDED_OTHERWISE', 'ENTERED_IN_ERROR')),
    cancel_note               text        CHECK (char_length(cancel_note) <= 500),
    created_by_membership_id  uuid,
    confirmed_at              timestamptz,
    cancelled_at              timestamptz,
    created_at                timestamptz NOT NULL DEFAULT now(),
    updated_at                timestamptz NOT NULL DEFAULT now(),
    UNIQUE (tenant_id, id),
    CHECK (last_working_day >= notice_date),
    CHECK ((deferred_until IS NULL) = (deferral_reason IS NULL)),
    CHECK (deferred_until IS NULL OR resignation_submitted_on IS NOT NULL),
    CHECK ((art87_case IS NULL) = (art87_date IS NULL)),
    CHECK ((status = 'CANCELLED') = (cancel_reason IS NOT NULL)),
    CHECK ((status = 'CANCELLED') = (cancelled_at IS NOT NULL)),
    CHECK ((status IN ('IN_PROGRESS', 'COMPLETED')) <= (confirmed_at IS NOT NULL)),
    -- R8 (Art. 80): the worker must have been heard before the dismissal goes ahead.
    CONSTRAINT exit_cases_art80_objection
        CHECK (legal_reason <> 'DISMISSAL_ART_80' OR status IN ('DRAFT', 'CANCELLED') OR objection_heard_on IS NOT NULL),
    CONSTRAINT exit_cases_employee_fk FOREIGN KEY (tenant_id, employee_id) REFERENCES employees (tenant_id, id),
    CONSTRAINT exit_cases_takeover_fk FOREIGN KEY (tenant_id, takeover_employee_id) REFERENCES employees (tenant_id, id),
    CONSTRAINT exit_cases_created_by_fk FOREIGN KEY (tenant_id, created_by_membership_id)
        REFERENCES user_memberships (tenant_id, id)
);
-- At most one open case per employee.
CREATE UNIQUE INDEX exit_cases_open ON exit_cases (tenant_id, employee_id) WHERE status IN ('DRAFT', 'IN_PROGRESS');
CREATE INDEX exit_cases_list ON exit_cases (tenant_id, created_at DESC, id DESC);
CREATE INDEX exit_cases_takeover ON exit_cases (tenant_id, takeover_employee_id) WHERE takeover_employee_id IS NOT NULL;
CREATE TRIGGER exit_cases_updated_at BEFORE UPDATE ON exit_cases FOR EACH ROW EXECUTE FUNCTION set_updated_at();
COMMENT ON TABLE exit_cases IS
    'Tenant-owned. One leaver followed from notice to the end; the settlement is a separate DRAFT (T-0152).';

-- DRAFT -> IN_PROGRESS / CANCELLED; IN_PROGRESS -> COMPLETED / CANCELLED; COMPLETED and CANCELLED never change. The
-- employee never changes; every change raises the version by exactly one (the api's stale-version check).
CREATE FUNCTION exit_cases_check() RETURNS trigger
LANGUAGE plpgsql
SET search_path = pg_catalog, public, pg_temp
AS $fn$
BEGIN
    IF OLD.status IN ('COMPLETED', 'CANCELLED') THEN
        RAISE EXCEPTION 'a % exit case cannot change', OLD.status USING ERRCODE = '23514';
    END IF;
    IF NEW.status IS DISTINCT FROM OLD.status AND NOT (
           (OLD.status = 'DRAFT' AND NEW.status IN ('IN_PROGRESS', 'CANCELLED'))
        OR (OLD.status = 'IN_PROGRESS' AND NEW.status IN ('COMPLETED', 'CANCELLED'))) THEN
        RAISE EXCEPTION 'exit case status cannot move from % to %', OLD.status, NEW.status USING ERRCODE = '23514';
    END IF;
    IF NEW.employee_id IS DISTINCT FROM OLD.employee_id THEN
        RAISE EXCEPTION 'the employee of an exit case cannot change' USING ERRCODE = '23514';
    END IF;
    IF NEW.version IS DISTINCT FROM OLD.version + 1 THEN
        RAISE EXCEPTION 'an exit case change must raise its version by one' USING ERRCODE = '23514';
    END IF;
    RETURN NEW;
END
$fn$;
REVOKE ALL ON FUNCTION exit_cases_check() FROM PUBLIC;
CREATE TRIGGER exit_cases_check BEFORE UPDATE ON exit_cases FOR EACH ROW EXECUTE FUNCTION exit_cases_check();

-- (2) -------------------------------------------------------------------------------------------

CREATE TABLE exit_case_events (
    id                   uuid        PRIMARY KEY DEFAULT gen_random_uuid(),
    tenant_id            uuid        NOT NULL REFERENCES tenants (id),
    case_id              uuid        NOT NULL,
    kind                 text        NOT NULL CHECK (kind IN ('CREATED', 'CHANGED', 'CONFIRMED', 'CANCELLED')),
    -- {field: {"from": value, "to": value}} for dates, reason, status and codes; free texts appear only as changed.
    changes              jsonb       NOT NULL DEFAULT '{}' CHECK (jsonb_typeof(changes) = 'object')
                                                           CHECK (octet_length(changes::text) <= 8192),
    -- NULL = the system.
    actor_membership_id  uuid,
    created_at           timestamptz NOT NULL DEFAULT now(),
    UNIQUE (tenant_id, id),
    CONSTRAINT exit_case_events_case_fk FOREIGN KEY (tenant_id, case_id) REFERENCES exit_cases (tenant_id, id),
    CONSTRAINT exit_case_events_actor_fk FOREIGN KEY (tenant_id, actor_membership_id)
        REFERENCES user_memberships (tenant_id, id)
);
CREATE INDEX exit_case_events_case ON exit_case_events (tenant_id, case_id, created_at, id);
COMMENT ON TABLE exit_case_events IS 'Tenant-owned. Insert-only history of an exit case (T-0152).';

-- (3) -------------------------------------------------------------------------------------------

-- 0021's inline `termination_type` CHECK: found by its definition, not by the generated name.
DO $do$
DECLARE
    found text;
BEGIN
    SELECT conname INTO STRICT found FROM pg_constraint
     WHERE conrelid = 'public.eos_settlements'::regclass AND contype = 'c'
       AND pg_get_constraintdef(oid) LIKE '%termination_type%'
       AND pg_get_constraintdef(oid) LIKE '%ART_81_EMPLOYEE_EXIT%';
    EXECUTE format('ALTER TABLE public.eos_settlements DROP CONSTRAINT %I', found);
END
$do$;
ALTER TABLE eos_settlements
    ADD CONSTRAINT eos_settlements_termination_type_check
        CHECK (termination_type IN ('CONTRACT_END', 'EMPLOYER_TERMINATION', 'ART_80_DISMISSAL', 'ART_81_EMPLOYEE_EXIT',
                                    'RESIGNATION', 'RETIREMENT', 'DEATH', 'FORCE_MAJEURE', 'RESIGNATION_ART_87',
                                    'ART_77_UNLAWFUL', 'PROBATION', 'MUTUAL_AGREEMENT', 'CLOSURE'));

ALTER TABLE eos_settlements
    ADD COLUMN exit_case_id uuid,
    ADD CONSTRAINT eos_settlements_exit_case_fk FOREIGN KEY (tenant_id, exit_case_id) REFERENCES exit_cases (tenant_id, id);
CREATE INDEX eos_settlements_exit_case ON eos_settlements (tenant_id, exit_case_id) WHERE exit_case_id IS NOT NULL;

-- RLS -------------------------------------------------------------------------------------------

ALTER TABLE exit_cases ENABLE ROW LEVEL SECURITY;
ALTER TABLE exit_cases FORCE ROW LEVEL SECURITY;
CREATE POLICY tenant_isolation ON exit_cases
    USING (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid)
    WITH CHECK (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid);

ALTER TABLE exit_case_events ENABLE ROW LEVEL SECURITY;
ALTER TABLE exit_case_events FORCE ROW LEVEL SECURITY;
CREATE POLICY tenant_isolation ON exit_case_events
    USING (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid)
    WITH CHECK (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid);

-- Grants ----------------------------------------------------------------------------------------
-- Nothing is deleted: a case closes by status, its history is insert-only.

GRANT SELECT ON exit_cases, exit_case_events TO app_user, app_worker;

GRANT INSERT (tenant_id, employee_id, initiated_by, legal_reason, internal_reason, rehire_eligible, notice_date,
              last_working_day, notice_days, notice_required_days, notice_given_days, resignation_submitted_on,
              deferred_until, deferral_reason, objection_heard_on, consent_on, art87_case, art87_date,
              takeover_employee_id, access_ends, created_by_membership_id)
    ON exit_cases TO app_user, app_worker;
GRANT UPDATE (initiated_by, legal_reason, internal_reason, rehire_eligible, notice_date, last_working_day, notice_days,
              notice_required_days, notice_given_days, resignation_submitted_on, deferred_until, deferral_reason,
              objection_heard_on, consent_on, art87_case, art87_date, takeover_employee_id, access_ends, status,
              version, cancel_reason, cancel_note, confirmed_at, cancelled_at)
    ON exit_cases TO app_user, app_worker;

GRANT INSERT (tenant_id, case_id, kind, changes, actor_membership_id) ON exit_case_events TO app_user, app_worker;

GRANT INSERT (exit_case_id), UPDATE (exit_case_id) ON eos_settlements TO app_user, app_worker;

-- (4) Permission catalog (global, no runtime grant): the codes the eos crate checks.
INSERT INTO permissions (code, module, description)
VALUES ('eos.exit.read', 'eos', 'View exit cases'),
       ('eos.exit.manage', 'eos', 'Start, change, confirm and cancel exit cases')
ON CONFLICT (code) DO NOTHING;
