-- 0182 — T-0299: violations. The log and the exemption, a manager's report, the rules of the company.
--
-- (1) discipline_counters: the last number given per company and kind (VIOLATION, REPORT, RULE). Trigger function
--     `discipline_give_number()` (invoker) writes the number on INSERT, whatever the INSERT says, so every writer that
--     names no number keeps working, the release before this one included. The counter row serialises two inserts.
-- (2) discipline_violation_types + number, severity, attachments_required, applies_to. `penalties` may hold 1 to 10
--     steps instead of exactly 4 (the last one counts for every later occurrence).
-- (3) discipline_violations + number, severity, occurred_time, share_with_employee; `occurrence` up to 10.
--     Existing rows are numbered by age. No runtime role may change these columns afterwards.
-- (4) discipline_exemptions: one per violation: who, when, why, what had been taken, and whether that is kept or paid
--     back. The facts never change; what was paid back only grows. The refund goes through a payroll run as the refund
--     of an objection does (0030).
-- (5) discipline_reports: what a manager reported; it becomes a violation only when approved.
-- (6) permissions discipline.violation.exempt and discipline.violation.report. Exempt goes to every role that decides
--     objections, report to every role that reads the violations of OTHERS (reach above SELF), each with its reach.
--
-- Rows are written under NO FORCE for the statements named only (pattern of 0110 and 0173); the row triggers of the
-- two discipline tables that judge or stamp UPDATEs are off for the one UPDATE that numbers old rows (a closed row
-- never changes for a service). Exclusive locks on role_permissions and the two discipline tables: run at a quiet time.
--
-- The release before this one works on this schema as long as no rule has fewer than 4 steps: it answers 500 when it has
-- to propose a step that is not there.
--
-- Written by claude-backend (card T-0299; 0182 given by claude-orch, the numbers up to 0181 and 0183 belong to open
-- branches, so the gapless test stays red until they merge), claude-db sign-off pending.

-- (1) ---------------------------------------------------------------------------------------------------------------

CREATE TABLE discipline_counters (
    id          uuid    NOT NULL DEFAULT gen_random_uuid() UNIQUE,
    tenant_id   uuid    NOT NULL REFERENCES tenants (id),
    kind        text    NOT NULL CHECK (kind IN ('VIOLATION', 'REPORT', 'RULE')),
    last_number bigint  NOT NULL CHECK (last_number BETWEEN 1 AND 1000000000),
    PRIMARY KEY (tenant_id, kind)
);
COMMENT ON TABLE discipline_counters IS
    'Tenant-owned. The last number given to a violation, a report and a rule of the company (T-0299).';

CREATE FUNCTION discipline_give_number() RETURNS trigger
LANGUAGE plpgsql
SET search_path = pg_catalog, public, pg_temp
AS $fn$
BEGIN
    INSERT INTO discipline_counters AS c (tenant_id, kind, last_number)
    VALUES (NEW.tenant_id, TG_ARGV[0], 1)
    ON CONFLICT (tenant_id, kind) DO UPDATE SET last_number = c.last_number + 1
    RETURNING c.last_number INTO NEW.number;
    RETURN NEW;
END
$fn$;
REVOKE ALL ON FUNCTION discipline_give_number() FROM PUBLIC;

-- (2) ---------------------------------------------------------------------------------------------------------------

ALTER TABLE discipline_violation_types
    ADD COLUMN number               bigint,
    ADD COLUMN severity             text    CONSTRAINT discipline_violation_types_severity_check
                                            CHECK (severity IN ('LOW', 'MEDIUM', 'HIGH')),
    ADD COLUMN attachments_required boolean NOT NULL DEFAULT false,
    ADD COLUMN applies_to           jsonb   CONSTRAINT discipline_violation_types_applies_to_check
                                            CHECK (applies_to IS NULL OR (jsonb_typeof(applies_to) = 'object'
                                                                          AND octet_length(applies_to::text) <= 16384));
COMMENT ON COLUMN discipline_violation_types.applies_to IS
    'The approvals Audience (ids and codes) the rule applies to; NULL = everyone (T-0299).';

-- (3) ---------------------------------------------------------------------------------------------------------------

ALTER TABLE discipline_violations
    ADD COLUMN number              bigint,
    ADD COLUMN severity            text    CONSTRAINT discipline_violations_severity_check
                                           CHECK (severity IN ('LOW', 'MEDIUM', 'HIGH')),
    ADD COLUMN occurred_time       time(0),
    ADD COLUMN share_with_employee boolean NOT NULL DEFAULT false;
COMMENT ON COLUMN discipline_violations.share_with_employee IS
    'The employee sees the notes and the files of this violation too (T-0299).';

-- The two unnamed CHECKs of 0022, found by their definition.
DO $do$
DECLARE
    found text;
BEGIN
    SELECT conname INTO STRICT found FROM pg_constraint
     WHERE conrelid = 'public.discipline_violation_types'::regclass AND contype = 'c'
       AND pg_get_constraintdef(oid) LIKE '%jsonb_array_length(penalties) = 4%';
    EXECUTE format('ALTER TABLE public.discipline_violation_types DROP CONSTRAINT %I', found);
    SELECT conname INTO STRICT found FROM pg_constraint
     WHERE conrelid = 'public.discipline_violations'::regclass AND contype = 'c'
       AND pg_get_constraintdef(oid) LIKE '%occurrence <= 4%';
    EXECUTE format('ALTER TABLE public.discipline_violations DROP CONSTRAINT %I', found);
END
$do$;
-- CASE: the length of something that is no array is never asked for.
ALTER TABLE discipline_violation_types ADD CONSTRAINT discipline_violation_types_steps_check
    CHECK (CASE WHEN jsonb_typeof(penalties) = 'array' THEN jsonb_array_length(penalties) BETWEEN 1 AND 10 ELSE false END);
ALTER TABLE discipline_violations ADD CONSTRAINT discipline_violations_occurrence_check
    CHECK (occurrence BETWEEN 1 AND 10);

-- Old rows by age; the counters start behind them.
ALTER TABLE discipline_violation_types NO FORCE ROW LEVEL SECURITY;
ALTER TABLE discipline_violations NO FORCE ROW LEVEL SECURITY;
ALTER TABLE discipline_violation_types DISABLE TRIGGER discipline_violation_types_updated_at;
ALTER TABLE discipline_violations DISABLE TRIGGER discipline_violations_updated_at;
ALTER TABLE discipline_violations DISABLE TRIGGER discipline_violations_check_status;
ALTER TABLE discipline_violations DISABLE TRIGGER discipline_violations_check_waived;
UPDATE discipline_violation_types AS t SET number = n.number
FROM (SELECT tenant_id, id, row_number() OVER (PARTITION BY tenant_id ORDER BY created_at, category, code) AS number
      FROM discipline_violation_types) AS n
WHERE t.tenant_id = n.tenant_id AND t.id = n.id;
UPDATE discipline_violations AS v SET number = n.number
FROM (SELECT tenant_id, id, row_number() OVER (PARTITION BY tenant_id ORDER BY created_at, id) AS number
      FROM discipline_violations) AS n
WHERE v.tenant_id = n.tenant_id AND v.id = n.id;
INSERT INTO discipline_counters (tenant_id, kind, last_number)
SELECT tenant_id, 'RULE', max(number) FROM discipline_violation_types GROUP BY tenant_id
UNION ALL
SELECT tenant_id, 'VIOLATION', max(number) FROM discipline_violations GROUP BY tenant_id;
ALTER TABLE discipline_violations ENABLE TRIGGER discipline_violations_check_waived;
ALTER TABLE discipline_violations ENABLE TRIGGER discipline_violations_check_status;
ALTER TABLE discipline_violations ENABLE TRIGGER discipline_violations_updated_at;
ALTER TABLE discipline_violation_types ENABLE TRIGGER discipline_violation_types_updated_at;
ALTER TABLE discipline_violations FORCE ROW LEVEL SECURITY;
ALTER TABLE discipline_violation_types FORCE ROW LEVEL SECURITY;

ALTER TABLE discipline_violation_types
    ALTER COLUMN number SET NOT NULL,
    ADD CONSTRAINT discipline_violation_types_number UNIQUE (tenant_id, number);
ALTER TABLE discipline_violations
    ALTER COLUMN number SET NOT NULL,
    ADD CONSTRAINT discipline_violations_number UNIQUE (tenant_id, number);
CREATE TRIGGER discipline_violation_types_number BEFORE INSERT ON discipline_violation_types
    FOR EACH ROW EXECUTE FUNCTION discipline_give_number('RULE');
CREATE TRIGGER discipline_violations_number BEFORE INSERT ON discipline_violations
    FOR EACH ROW EXECUTE FUNCTION discipline_give_number('VIOLATION');

-- (4) ---------------------------------------------------------------------------------------------------------------

CREATE TABLE discipline_exemptions (
    id                        uuid        PRIMARY KEY DEFAULT gen_random_uuid(),
    tenant_id                 uuid        NOT NULL REFERENCES tenants (id),
    violation_id              uuid        NOT NULL,
    employee_id               uuid        NOT NULL,
    -- Free text by HR: under RLS, never logged or published.
    reason                    text        NOT NULL CHECK (char_length(reason) BETWEEN 10 AND 300),
    exempted_by_membership_id uuid        NOT NULL,
    exempted_at               timestamptz NOT NULL DEFAULT now(),
    -- Halalas: the rest no run had taken, and what locked runs had taken that no objection gave back.
    given_up_amount           bigint      NOT NULL CHECK (given_up_amount BETWEEN 0 AND 100000000000),
    taken_amount              bigint      NOT NULL CHECK (taken_amount BETWEEN 0 AND 100000000000),
    taken_money               text        CHECK (taken_money IN ('KEEP', 'REFUND')),
    refund_held               bigint      NOT NULL DEFAULT 0 CHECK (refund_held >= 0),
    refund_run_id             uuid,
    refunded_total            bigint      NOT NULL DEFAULT 0 CHECK (refunded_total >= 0),
    created_at                timestamptz NOT NULL DEFAULT now(),
    updated_at                timestamptz NOT NULL DEFAULT now(),
    UNIQUE (tenant_id, id),
    UNIQUE (tenant_id, violation_id),
    CONSTRAINT discipline_exemptions_taken CHECK ((taken_amount = 0) = (taken_money IS NULL)),
    CONSTRAINT discipline_exemptions_held CHECK (refund_held = 0 OR refund_run_id IS NOT NULL),
    -- Never more than was taken, and nothing unless it is to be paid back.
    CONSTRAINT discipline_exemptions_refund CHECK (
        refund_held + refunded_total <= CASE WHEN taken_money IS NOT NULL AND taken_money = 'REFUND' THEN taken_amount ELSE 0 END),
    CONSTRAINT discipline_exemptions_violation_fk FOREIGN KEY (tenant_id, violation_id)
        REFERENCES discipline_violations (tenant_id, id),
    CONSTRAINT discipline_exemptions_employee_fk FOREIGN KEY (tenant_id, employee_id)
        REFERENCES employees (tenant_id, id),
    CONSTRAINT discipline_exemptions_exempted_by_fk FOREIGN KEY (tenant_id, exempted_by_membership_id)
        REFERENCES user_memberships (tenant_id, id),
    CONSTRAINT discipline_exemptions_refund_run_fk FOREIGN KEY (tenant_id, refund_run_id)
        REFERENCES payroll_runs (tenant_id, id)
);
CREATE INDEX discipline_exemptions_employee ON discipline_exemptions (tenant_id, employee_id);
CREATE INDEX discipline_exemptions_refund_run ON discipline_exemptions (tenant_id, refund_run_id)
    WHERE refund_run_id IS NOT NULL;
CREATE TRIGGER discipline_exemptions_updated_at BEFORE UPDATE ON discipline_exemptions
    FOR EACH ROW EXECUTE FUNCTION set_updated_at();
COMMENT ON TABLE discipline_exemptions IS
    'Tenant-owned. The exemption from a penalty and what it did to the money; the facts never change (T-0299).';

CREATE FUNCTION discipline_exemptions_check() RETURNS trigger
LANGUAGE plpgsql
SET search_path = pg_catalog, public, pg_temp
AS $fn$
DECLARE
    paying CONSTANT text[] := ARRAY['refund_held', 'refund_run_id', 'refunded_total', 'updated_at'];
BEGIN
    IF (to_jsonb(NEW) - paying) IS DISTINCT FROM (to_jsonb(OLD) - paying) THEN
        RAISE EXCEPTION 'an exemption cannot change' USING ERRCODE = '23514';
    END IF;
    IF NEW.refunded_total < OLD.refunded_total THEN
        RAISE EXCEPTION 'a refunded amount cannot be undone' USING ERRCODE = '23514';
    END IF;
    RETURN NEW;
END
$fn$;
REVOKE ALL ON FUNCTION discipline_exemptions_check() FROM PUBLIC;
CREATE TRIGGER discipline_exemptions_check BEFORE UPDATE ON discipline_exemptions
    FOR EACH ROW EXECUTE FUNCTION discipline_exemptions_check();

-- (5) ---------------------------------------------------------------------------------------------------------------

CREATE TABLE discipline_reports (
    id                        uuid        PRIMARY KEY DEFAULT gen_random_uuid(),
    tenant_id                 uuid        NOT NULL REFERENCES tenants (id),
    number                    bigint      NOT NULL,
    -- Whom it is about.
    employee_id               uuid        NOT NULL,
    violation_code            text        NOT NULL CHECK (char_length(violation_code) BETWEEN 1 AND 60),
    severity                  text        CHECK (severity IN ('LOW', 'MEDIUM', 'HIGH')),
    occurred_on               date        NOT NULL,
    occurred_time             time(0),
    -- The day the company learned of it (Labour Law Art. 69 counts 30 days from it).
    reported_on               date        NOT NULL,
    -- Free text by the manager: under RLS, never logged or published.
    description               text        NOT NULL CHECK (char_length(description) BETWEEN 1 AND 4000),
    reported_by_membership_id uuid        NOT NULL,
    status                    text        NOT NULL DEFAULT 'PENDING'
                                          CHECK (status IN ('PENDING', 'APPROVED', 'REJECTED', 'CANCELLED')),
    approval_request_id       uuid,
    decided_at                timestamptz,
    violation_id              uuid,
    created_at                timestamptz NOT NULL DEFAULT now(),
    updated_at                timestamptz NOT NULL DEFAULT now(),
    UNIQUE (tenant_id, id),
    UNIQUE (tenant_id, number),
    UNIQUE (tenant_id, violation_id),
    CHECK (reported_on >= occurred_on),
    CONSTRAINT discipline_reports_decided CHECK ((status = 'PENDING') = (decided_at IS NULL)),
    CONSTRAINT discipline_reports_became CHECK ((status = 'APPROVED') = (violation_id IS NOT NULL)),
    CONSTRAINT discipline_reports_employee_fk FOREIGN KEY (tenant_id, employee_id)
        REFERENCES employees (tenant_id, id),
    CONSTRAINT discipline_reports_reported_by_fk FOREIGN KEY (tenant_id, reported_by_membership_id)
        REFERENCES user_memberships (tenant_id, id),
    CONSTRAINT discipline_reports_approval_fk FOREIGN KEY (tenant_id, approval_request_id)
        REFERENCES approval_requests (tenant_id, id),
    CONSTRAINT discipline_reports_violation_fk FOREIGN KEY (tenant_id, violation_id)
        REFERENCES discipline_violations (tenant_id, id)
);
CREATE INDEX discipline_reports_employee ON discipline_reports (tenant_id, employee_id, created_at DESC);
CREATE INDEX discipline_reports_reporter ON discipline_reports (tenant_id, reported_by_membership_id, created_at DESC);
CREATE UNIQUE INDEX discipline_reports_approval ON discipline_reports (tenant_id, approval_request_id)
    WHERE approval_request_id IS NOT NULL;
CREATE TRIGGER discipline_reports_updated_at BEFORE UPDATE ON discipline_reports
    FOR EACH ROW EXECUTE FUNCTION set_updated_at();
CREATE TRIGGER discipline_reports_number BEFORE INSERT ON discipline_reports
    FOR EACH ROW EXECUTE FUNCTION discipline_give_number('REPORT');
COMMENT ON TABLE discipline_reports IS
    'Tenant-owned. What a manager reported about somebody; a violation only once it is approved (T-0299).';

CREATE FUNCTION discipline_reports_check() RETURNS trigger
LANGUAGE plpgsql
SET search_path = pg_catalog, public, pg_temp
AS $fn$
DECLARE
    -- What he may say anew when it was returned to him, its request and its decision.
    open CONSTANT text[] := ARRAY['description', 'occurred_on', 'occurred_time', 'approval_request_id', 'status',
                                  'decided_at', 'violation_id', 'updated_at'];
BEGIN
    IF OLD.status <> 'PENDING' THEN
        RAISE EXCEPTION 'a decided report cannot change' USING ERRCODE = '23514';
    END IF;
    IF (to_jsonb(NEW) - open) IS DISTINCT FROM (to_jsonb(OLD) - open)
       OR (OLD.approval_request_id IS NOT NULL AND NEW.approval_request_id IS DISTINCT FROM OLD.approval_request_id) THEN
        RAISE EXCEPTION 'whom and what a report is about cannot change' USING ERRCODE = '23514';
    END IF;
    RETURN NEW;
END
$fn$;
REVOKE ALL ON FUNCTION discipline_reports_check() FROM PUBLIC;
CREATE TRIGGER discipline_reports_check BEFORE UPDATE ON discipline_reports
    FOR EACH ROW EXECUTE FUNCTION discipline_reports_check();

-- RLS and grants ---------------------------------------------------------------------------------------------------

ALTER TABLE discipline_counters ENABLE ROW LEVEL SECURITY;
ALTER TABLE discipline_counters FORCE ROW LEVEL SECURITY;
CREATE POLICY tenant_isolation ON discipline_counters
    USING (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid)
    WITH CHECK (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid);

ALTER TABLE discipline_exemptions ENABLE ROW LEVEL SECURITY;
ALTER TABLE discipline_exemptions FORCE ROW LEVEL SECURITY;
CREATE POLICY tenant_isolation ON discipline_exemptions
    USING (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid)
    WITH CHECK (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid);

ALTER TABLE discipline_reports ENABLE ROW LEVEL SECURITY;
ALTER TABLE discipline_reports FORCE ROW LEVEL SECURITY;
CREATE POLICY tenant_isolation ON discipline_reports
    USING (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid)
    WITH CHECK (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid);

-- Both runtime roles: the worker records the violation of an approved report and runs the demo seed; payroll runs
-- may be calculated by it. Nothing is deleted.
GRANT SELECT ON discipline_counters, discipline_exemptions, discipline_reports TO app_user, app_worker;
GRANT INSERT (tenant_id, kind, last_number), UPDATE (last_number) ON discipline_counters TO app_user, app_worker;

GRANT INSERT (severity, attachments_required, applies_to), UPDATE (severity, attachments_required, applies_to)
    ON discipline_violation_types TO app_user, app_worker;
GRANT INSERT (severity, occurred_time, share_with_employee) ON discipline_violations TO app_user, app_worker;

GRANT INSERT (tenant_id, violation_id, employee_id, reason, exempted_by_membership_id, given_up_amount, taken_amount,
              taken_money),
      UPDATE (refund_held, refund_run_id, refunded_total)
    ON discipline_exemptions TO app_user, app_worker;

GRANT INSERT (tenant_id, employee_id, violation_code, severity, occurred_on, occurred_time, reported_on, description,
              reported_by_membership_id),
      UPDATE (description, occurred_on, occurred_time, approval_request_id, status, decided_at, violation_id)
    ON discipline_reports TO app_user, app_worker;

-- (6) ---------------------------------------------------------------------------------------------------------------

INSERT INTO permissions (code, module, description) VALUES
    ('discipline.violation.exempt', 'discipline', 'Exempt people in scope from approved penalties (never oneself)'),
    ('discipline.violation.report', 'discipline', 'Report violations of people in scope for approval')
ON CONFLICT (code) DO NOTHING;

ALTER TABLE role_permissions NO FORCE ROW LEVEL SECURITY;
INSERT INTO role_permissions (tenant_id, role_id, permission_code, reach)
SELECT held.tenant_id, held.role_id, pair.given, held.reach
FROM role_permissions AS held
JOIN (VALUES
    ('discipline.objection.decide', 'discipline.violation.exempt'),
    ('discipline.violation.read', 'discipline.violation.report')
) AS pair (had, given) ON pair.had = held.permission_code
WHERE pair.given <> 'discipline.violation.report' OR held.reach <> 'SELF'
ON CONFLICT (tenant_id, role_id, permission_code) DO NOTHING;
ALTER TABLE role_permissions FORCE ROW LEVEL SECURITY;
