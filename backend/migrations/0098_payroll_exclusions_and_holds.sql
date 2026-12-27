-- 0098 — T-0244 slice 7: who a calculated run does not pay and why, and a salary held on a court order.
--
-- (1) payroll_salary_holds    HR holds a part of the salary of one employee from a month on, ONLY on a lawful ground:
--                             withholding a wage without a court instrument is a listed violation (claude-research D15,
--                             knowledge/saudi-labor-rules.md §14 row 7c; claude-orch decision 2026-12-27), so the one
--                             ground is COURT_ORDER with the reference of the court document. The CHECK keeps any other
--                             ground out. The hold stores what the document orders, a share of the wage due OR an
--                             amount a month (exactly one, as payroll_court_decisions of 0060). While it is open, every
--                             run of that month or later that is calculated keeps back only that part, as a SALARY_HELD
--                             deduction line inside the half of Art. 93 (more only with a court decision of 0060) and
--                             inside the cap of its debt kind, and pays the rest. Released once, never edited, never
--                             deleted. One open hold per employee.
-- (2) payroll_run_exclusions  written by the calculation, one row per payslip the run does not pay, with one typed
--                             reason: SALARY_HELD (the hold kept the whole net, with its hold), NO_CONTRACT,
--                             CONTRACT_ENDED, NET_ZERO, NET_NEGATIVE. The payslip is the parent: a new calculation
--                             deletes the payslips and so these rows (ON DELETE CASCADE), and writes them again.
--
-- Releasing a hold stops it for the months to come (to_month); what it kept is money for the court or the creditor and
-- stays kept, and a month that was sent keeps its hold when it is calculated again.
-- Only when the court order was cancelled or annulled (cancel_reference) is what it kept of every locked month given
-- back to him as a payslip correction (0055) that the next run pays once (claude-orch decision 2026-12-27).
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
    -- The debt behind the order (Enforcement Law 1447 H, Art. 26(3), read strictly until verified): NAFAQA
    -- (maintenance) takes at most half of the wage, OTHER at most a third. The service applies the cap.
    debt_kind                  text        NOT NULL CHECK (debt_kind IN ('NAFAQA', 'OTHER')),
    -- What the document orders to keep back a month: basis points of the wage due, or halalas.
    share_bp                   integer     CHECK (share_bp BETWEEN 1 AND 10000),
    month_amount               bigint      CHECK (month_amount BETWEEN 1 AND 100000000000),
    reason                     text        NOT NULL CHECK (char_length(reason) BETWEEN 10 AND 300),
    created_by_membership_id   uuid        NOT NULL,
    created_at                 timestamptz NOT NULL DEFAULT now(),
    released_at                timestamptz,
    released_by_membership_id  uuid,
    release_reason             text        CHECK (char_length(release_reason) BETWEEN 10 AND 300),
    -- A plain release: the last month the hold still applies to (the last month whose run of his legal entity was
    -- sent, approved or locked; the month before from_month when there is none). That month keeps the hold it was sent
    -- with, also when it is calculated again or reopened. NULL while open, and after a release for a cancelled order.
    to_month                   date        CHECK (extract(day FROM to_month) = 1),
    -- Set only when the court order was cancelled or annulled: then what the hold kept is given back to him. The
    -- reference of that court document; free text under RLS, never logged, never audited.
    cancel_reference           text        CHECK (char_length(cancel_reference) BETWEEN 1 AND 120),
    UNIQUE (tenant_id, id),
    -- The key of the exclusions: a SALARY_HELD row names a hold of the same person.
    UNIQUE (tenant_id, id, employee_id),
    CONSTRAINT payroll_salary_holds_one_order CHECK ((share_bp IS NULL) <> (month_amount IS NULL)),
    CONSTRAINT payroll_salary_holds_released_by CHECK ((released_at IS NULL) = (released_by_membership_id IS NULL)),
    CONSTRAINT payroll_salary_holds_release_reason CHECK ((released_at IS NULL) = (release_reason IS NULL)),
    CONSTRAINT payroll_salary_holds_cancel_reference CHECK (cancel_reference IS NULL OR released_at IS NOT NULL),
    CONSTRAINT payroll_salary_holds_to_month CHECK (to_month IS NULL
        OR (released_at IS NOT NULL AND cancel_reference IS NULL
            AND to_month >= (from_month - interval '1 month')::date)),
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
    'Tenant-owned. A part of a salary held on a court order from a month on; released once, never changed (T-0244).';

-- Released once, at the time of the database. Every other column has no UPDATE grant.
CREATE FUNCTION payroll_salary_holds_check_release() RETURNS trigger
LANGUAGE plpgsql
SET search_path = pg_catalog, public, pg_temp
AS $fn$
BEGIN
    IF OLD.released_at IS NOT NULL THEN
        RAISE EXCEPTION 'a released salary hold cannot change' USING ERRCODE = '23514';
    END IF;
    IF NEW.released_at IS NOT NULL THEN
        NEW.released_at := now();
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
    CONSTRAINT payroll_run_exclusions_hold_fk FOREIGN KEY (tenant_id, hold_id, employee_id)
        REFERENCES payroll_salary_holds (tenant_id, id, employee_id)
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
GRANT INSERT (tenant_id, employee_id, from_month, reason_code, document_reference, debt_kind, share_bp, month_amount,
               reason, created_by_membership_id)
    ON payroll_salary_holds TO app_user, app_worker;
GRANT UPDATE (released_at, released_by_membership_id, release_reason, cancel_reference, to_month)
    ON payroll_salary_holds
    TO app_user, app_worker;

GRANT SELECT ON payroll_run_exclusions TO app_user, app_worker;
GRANT INSERT (tenant_id, run_id, employee_id, reason_code, hold_id) ON payroll_run_exclusions TO app_user, app_worker;
