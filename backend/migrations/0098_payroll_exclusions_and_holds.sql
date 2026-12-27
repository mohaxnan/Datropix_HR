-- 0098 — T-0244 slice 7: who a calculated run does not pay and why, and a salary held on a court order.
--
-- (1) payroll_salary_holds    HR holds the salary of one employee from a month on, ONLY on a lawful ground: withholding
--                             a wage without a court instrument is a listed violation (claude-research D15,
--                             knowledge/saudi-labor-rules.md §14 row 7c; claude-orch decision 2026-12-27), so the one ground is COURT_ORDER with the
--                             reference of the court document. The CHECK keeps any other ground out. While the hold is
--                             open, every run of that month or later that is calculated leaves him out (his payslip is
--                             still calculated, so the amount is known and nothing is lost). Released once, never
--                             edited, never deleted. One open hold per employee.
-- (2) payroll_run_exclusions  written by the calculation, one row per payslip the run does not pay, with one typed
--                             reason: SALARY_HELD (with its hold), NO_CONTRACT, CONTRACT_ENDED, NET_ZERO, NET_NEGATIVE.
--                             The payslip is the parent: a new calculation deletes the payslips and so these rows
--                             (ON DELETE CASCADE), and writes them again.
--
-- Releasing a hold puts every held salary of a locked month with the next salary (the CARRIED place of 0063): the
-- money of a held month is never lost and never paid twice (the one open place per payslip of 0056 still holds).
--
-- Works with the code of the release before it: two new tables, no row written, nothing else changes. The reasons are
-- free texts under RLS: never logged, never audited.
--
-- Written by claude-backend (card T-0244 S7; number 0098 reserved by claude-orch: 0097 is T-0244 S2 and merges first,
-- the gapless test stays red until then), claude-db sign-off needed.

-- (1) -------------------------------------------------------------------------------------------

CREATE TABLE payroll_salary_holds (
    id                         uuid        PRIMARY KEY DEFAULT gen_random_uuid(),
    tenant_id                  uuid        NOT NULL REFERENCES tenants (id),
    employee_id                uuid        NOT NULL,
    -- The first day of the first month that is held.
    from_month                 date        NOT NULL CHECK (extract(day FROM from_month) = 1),
    -- The lawful ground; nothing else may hold a wage.
    reason_code                text        NOT NULL CHECK (reason_code IN ('COURT_ORDER')),
    -- The number of the court document. Free text under RLS: never logged, never audited.
    document_reference         text        NOT NULL CHECK (char_length(document_reference) BETWEEN 1 AND 120),
    reason                     text        NOT NULL CHECK (char_length(reason) BETWEEN 10 AND 300),
    created_by_membership_id   uuid        NOT NULL,
    created_at                 timestamptz NOT NULL DEFAULT now(),
    released_at                timestamptz,
    released_by_membership_id  uuid,
    release_reason             text        CHECK (char_length(release_reason) BETWEEN 10 AND 300),
    UNIQUE (tenant_id, id),
    CONSTRAINT payroll_salary_holds_released_by CHECK ((released_at IS NULL) = (released_by_membership_id IS NULL)),
    CONSTRAINT payroll_salary_holds_release_reason CHECK ((released_at IS NULL) = (release_reason IS NULL)),
    CONSTRAINT payroll_salary_holds_employee_fk FOREIGN KEY (tenant_id, employee_id)
        REFERENCES employees (tenant_id, id),
    CONSTRAINT payroll_salary_holds_created_by_fk FOREIGN KEY (tenant_id, created_by_membership_id)
        REFERENCES user_memberships (tenant_id, id),
    CONSTRAINT payroll_salary_holds_released_by_fk FOREIGN KEY (tenant_id, released_by_membership_id)
        REFERENCES user_memberships (tenant_id, id)
);
CREATE UNIQUE INDEX payroll_salary_holds_open ON payroll_salary_holds (tenant_id, employee_id)
    WHERE released_at IS NULL;
CREATE INDEX payroll_salary_holds_employee ON payroll_salary_holds (tenant_id, employee_id);
COMMENT ON TABLE payroll_salary_holds IS
    'Tenant-owned. A salary held by HR from a month on, with a reason; released once, never changed (T-0244).';

-- Released once. Every other column has no UPDATE grant.
CREATE FUNCTION payroll_salary_holds_check_release() RETURNS trigger
LANGUAGE plpgsql
SET search_path = pg_catalog, public, pg_temp
AS $fn$
BEGIN
    IF OLD.released_at IS NOT NULL THEN
        RAISE EXCEPTION 'a released salary hold cannot change' USING ERRCODE = '23514';
    END IF;
    RETURN NEW;
END
$fn$;
REVOKE ALL ON FUNCTION payroll_salary_holds_check_release() FROM PUBLIC;
CREATE TRIGGER payroll_salary_holds_check_release BEFORE UPDATE ON payroll_salary_holds
    FOR EACH ROW EXECUTE FUNCTION payroll_salary_holds_check_release();

-- (2) -------------------------------------------------------------------------------------------

CREATE TABLE payroll_run_exclusions (
    id           uuid        PRIMARY KEY DEFAULT gen_random_uuid(),
    tenant_id    uuid        NOT NULL REFERENCES tenants (id),
    run_id       uuid        NOT NULL,
    employee_id  uuid        NOT NULL,
    reason_code  text        NOT NULL
        CHECK (reason_code IN ('SALARY_HELD', 'NO_CONTRACT', 'CONTRACT_ENDED', 'NET_ZERO', 'NET_NEGATIVE')),
    hold_id      uuid,
    created_at   timestamptz NOT NULL DEFAULT now(),
    UNIQUE (tenant_id, id),
    -- One reason per person and run: the first that applies.
    UNIQUE (tenant_id, run_id, employee_id),
    CONSTRAINT payroll_run_exclusions_hold CHECK ((reason_code = 'SALARY_HELD') = (hold_id IS NOT NULL)),
    CONSTRAINT payroll_run_exclusions_payslip_fk FOREIGN KEY (tenant_id, run_id, employee_id)
        REFERENCES payroll_payslips (tenant_id, run_id, employee_id) ON DELETE CASCADE,
    CONSTRAINT payroll_run_exclusions_hold_fk FOREIGN KEY (tenant_id, hold_id)
        REFERENCES payroll_salary_holds (tenant_id, id)
);
CREATE INDEX payroll_run_exclusions_hold_idx ON payroll_run_exclusions (tenant_id, hold_id)
    WHERE hold_id IS NOT NULL;
COMMENT ON TABLE payroll_run_exclusions IS
    'Tenant-owned. A payslip the run does not pay, with one typed reason; written by the calculation (T-0244).';

-- RLS -------------------------------------------------------------------------------------------

ALTER TABLE payroll_salary_holds ENABLE ROW LEVEL SECURITY;
ALTER TABLE payroll_salary_holds FORCE ROW LEVEL SECURITY;
CREATE POLICY tenant_isolation ON payroll_salary_holds
    USING (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid)
    WITH CHECK (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid);

ALTER TABLE payroll_run_exclusions ENABLE ROW LEVEL SECURITY;
ALTER TABLE payroll_run_exclusions FORCE ROW LEVEL SECURITY;
CREATE POLICY tenant_isolation ON payroll_run_exclusions
    USING (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid)
    WITH CHECK (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid);

-- Grants ----------------------------------------------------------------------------------------
-- Nothing is deleted by hand: an exclusion goes with its payslip (cascade), a hold is released.

GRANT SELECT ON payroll_salary_holds TO app_user, app_worker;
GRANT INSERT (tenant_id, employee_id, from_month, reason_code, document_reference, reason, created_by_membership_id)
    ON payroll_salary_holds TO app_user, app_worker;
GRANT UPDATE (released_at, released_by_membership_id, release_reason) ON payroll_salary_holds TO app_user, app_worker;

GRANT SELECT ON payroll_run_exclusions TO app_user, app_worker;
GRANT INSERT (tenant_id, run_id, employee_id, reason_code, hold_id) ON payroll_run_exclusions TO app_user, app_worker;
