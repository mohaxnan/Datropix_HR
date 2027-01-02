-- 0167 — T-0280 S7 (d): somebody joined in a month whose payroll run was locked already, so that run has no payslip of him, and
-- neither have the locked runs after it until he was entered.
--
-- (1) payroll_late_joiners (new): one row = what HR decided about one person and that month. PAY: the next run that covers him pays
--     `amount`, worked out as the locked run would have paid him; `items` is what it is made of. PAID_OTHERWISE: he was paid in
--     another way, with a reason; no run pays it. IN_SETTLEMENT: his final settlement pays it with one of its additions
--     (`settlement_id`, `settlement_entry_id`), with a reason; no run pays it. Written once; taking it back fills the three
--     taken_back columns and keeps the row. At most one standing row per person and month, so a month is never paid twice and stands in one settlement only. No
--     standing row = nobody decided: every run that covers him and his final settlement ask again. `eos` takes an IN_SETTLEMENT back in
--     the transaction that deletes the addition or cancels the settlement.
-- (2) payroll_runs_late_joiners (new trigger): the locked run is not reopened while such a row stands, since it would then pay him
--     as well. The api answers first (`payroll::reopen`); this also stops the release before, which does not know the table.
--
-- No amount, entry, payslip or run is read or written. Expand only. The release before runs on it and pays none of (1): a run that it
-- calculates again lacks the line until this release calculates it. Rollback: drop the trigger, its function and the table; lost is
-- what was decided and not paid yet.
--
-- Written by claude-backend (card T-0280 S7; 0167 given by claude-orch); the claude-db sign-off and the hash are in AREA.md.

-- (1) ---------------------------------------------------------------------------------------------------------------

CREATE TABLE payroll_late_joiners (
    id                          uuid        PRIMARY KEY DEFAULT gen_random_uuid(),
    tenant_id                   uuid        NOT NULL REFERENCES tenants (id),
    -- The locked run that would have paid him.
    run_id                      uuid        NOT NULL,
    employee_id                 uuid        NOT NULL,
    month_start                 date        NOT NULL CHECK (EXTRACT(day FROM month_start) = 1),
    joined_on                   date        NOT NULL,
    decision                    text        NOT NULL CHECK (decision IN ('PAY', 'PAID_OTHERWISE', 'IN_SETTLEMENT')),
    -- Halalas.
    amount                      bigint      NOT NULL CHECK (amount >= 0),
    items                       jsonb       NOT NULL CHECK (jsonb_typeof(items) = 'array' AND octet_length(items::text) <= 262144),
    employed_days               integer     NOT NULL CHECK (employed_days BETWEEN 0 AND 31),
    attendance                  text        CHECK (attendance IN ('SHEET', 'NO_SHEET', 'NOT_USED')),
    insurable_wage              bigint      CHECK (insurable_wage >= 0),
    -- Free text: stays under RLS, never logged or audited.
    reason                      text        CHECK (char_length(reason) BETWEEN 10 AND 300),
    decided_by_membership_id    uuid        NOT NULL,
    -- The time of the row, not of its transaction: a run that was sent while the decision waited for its lock is before it.
    decided_at                  timestamptz NOT NULL DEFAULT clock_timestamp(),
    -- The month of the run in which it was decided: where the decision is shown. No key, for that run can be deleted.
    decided_in_month            date        NOT NULL CHECK (EXTRACT(day FROM decided_in_month) = 1),
    -- The settlement in which it was decided; NULL = in a run.
    settlement_id               uuid,
    -- Its addition that pays the month. No key, for it can be deleted.
    settlement_entry_id         uuid,
    taken_back_by_membership_id uuid,
    taken_back_at               timestamptz,
    taken_back_reason           text        CHECK (char_length(taken_back_reason) BETWEEN 10 AND 300),
    UNIQUE (tenant_id, id),
    -- He joined in the month or before it.
    CONSTRAINT payroll_late_joiners_joined CHECK (joined_on < (month_start + interval '1 month')),
    CONSTRAINT payroll_late_joiners_decided_in CHECK (decided_in_month > month_start),
    CONSTRAINT payroll_late_joiners_pay CHECK (decision <> 'PAY' OR (amount > 0 AND reason IS NULL)),
    CONSTRAINT payroll_late_joiners_otherwise CHECK (decision = 'PAY' OR reason IS NOT NULL),
    CONSTRAINT payroll_late_joiners_settlement CHECK (decision <> 'PAY' OR settlement_id IS NULL),
    CONSTRAINT payroll_late_joiners_in_settlement CHECK (
        (decision = 'IN_SETTLEMENT') = (settlement_entry_id IS NOT NULL) AND (settlement_entry_id IS NULL OR settlement_id IS NOT NULL)),
    CONSTRAINT payroll_late_joiners_taken_back CHECK (
        num_nonnulls(taken_back_by_membership_id, taken_back_at, taken_back_reason) IN (0, 3)),
    CONSTRAINT payroll_late_joiners_run_fk FOREIGN KEY (tenant_id, run_id)
        REFERENCES payroll_runs (tenant_id, id),
    CONSTRAINT payroll_late_joiners_employee_fk FOREIGN KEY (tenant_id, employee_id)
        REFERENCES employees (tenant_id, id),
    CONSTRAINT payroll_late_joiners_settlement_fk FOREIGN KEY (tenant_id, settlement_id)
        REFERENCES eos_settlements (tenant_id, id),
    CONSTRAINT payroll_late_joiners_decided_by_fk FOREIGN KEY (tenant_id, decided_by_membership_id)
        REFERENCES user_memberships (tenant_id, id),
    CONSTRAINT payroll_late_joiners_taken_back_by_fk FOREIGN KEY (tenant_id, taken_back_by_membership_id)
        REFERENCES user_memberships (tenant_id, id)
);
CREATE UNIQUE INDEX payroll_late_joiners_standing
    ON payroll_late_joiners (tenant_id, employee_id, month_start) WHERE taken_back_at IS NULL;
CREATE INDEX payroll_late_joiners_run ON payroll_late_joiners (tenant_id, run_id);
CREATE INDEX payroll_late_joiners_settlement ON payroll_late_joiners (tenant_id, settlement_id) WHERE settlement_id IS NOT NULL;
COMMENT ON TABLE payroll_late_joiners IS
    'Tenant-owned. What was decided about somebody who joined in a month whose run was locked without him: the next run or his final settlement pays it, or he was paid otherwise (T-0280).';

ALTER TABLE payroll_late_joiners ENABLE ROW LEVEL SECURITY;
ALTER TABLE payroll_late_joiners FORCE ROW LEVEL SECURITY;
CREATE POLICY tenant_isolation ON payroll_late_joiners
    USING (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid)
    WITH CHECK (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid);
GRANT SELECT ON payroll_late_joiners TO app_user, app_worker;
GRANT INSERT (tenant_id, run_id, employee_id, month_start, joined_on, decision, amount, items, employed_days, attendance,
              insurable_wage, reason, decided_by_membership_id, decided_in_month, settlement_id, settlement_entry_id)
    ON payroll_late_joiners TO app_user;
GRANT UPDATE (taken_back_by_membership_id, taken_back_at, taken_back_reason) ON payroll_late_joiners TO app_user;
-- The worker calculates runs too and holds the rows while it does (FOR UPDATE needs the right on one column); it never writes them.
GRANT UPDATE (taken_back_at) ON payroll_late_joiners TO app_worker;

-- (2) ---------------------------------------------------------------------------------------------------------------

CREATE FUNCTION payroll_runs_late_joiners() RETURNS trigger
LANGUAGE plpgsql
SET search_path = pg_catalog, public, pg_temp
AS $fn$
BEGIN
    IF EXISTS (SELECT 1 FROM payroll_late_joiners AS j
               WHERE j.tenant_id = OLD.tenant_id AND j.run_id = OLD.id AND j.taken_back_at IS NULL) THEN
        RAISE EXCEPTION 'a payroll run with a decision about somebody who joined in its month cannot be reopened' USING ERRCODE = '23514';
    END IF;
    RETURN NEW;
END
$fn$;
REVOKE ALL ON FUNCTION payroll_runs_late_joiners() FROM PUBLIC;
CREATE TRIGGER payroll_runs_late_joiners BEFORE UPDATE OF status ON payroll_runs
    FOR EACH ROW WHEN (OLD.status = 'LOCKED' AND NEW.status <> 'LOCKED')
    EXECUTE FUNCTION payroll_runs_late_joiners();
