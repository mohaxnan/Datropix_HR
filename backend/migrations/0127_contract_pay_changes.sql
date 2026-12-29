-- 0127 — T-0278 S0: the pay of a contract changes from a date, and what was paid before stays readable.
--
-- (1) contract_pay_changes (new, insert-only): from `effective_from` on, the contract pays these three amounts instead of
--     the ones on the contract row. `contracts` keeps the pay of its FIRST day, its type, dates, probation and renewal:
--     one contract stays one contract, so nothing that reads its terms sees a second one.
--       THE PAY ON A DAY = the row with the latest `effective_from` on or before the day; among rows of the same date the
--       highest `change_no`; no such row = the amounts of `contracts`. Read by `people::pay_changes` only.
--       `change_no`         1, 2, 3 … per contract. A second change from the same date is a correction: it wins, the first
--                           one stays in the table.
--       `history_event_id`  its SALARY_CHANGE line in the employment history (the paper of the decision hangs there).
--     A row is written for every salary change, also when only a recurring allowance moved: it carries who and why.
-- (2) payroll_pay_components: `effective_to` becomes updatable, so that an allowance ends on a day instead of being
--     deleted and written again. The amount, the code and the first day stay as they were written.
--
-- Expand only: no row is written or changed and the pay of every existing contract reads as before. The release before it
-- does not read the table: during the roll it pays a contract that already has a change from its first-day amounts, so no
-- salary change is entered until every service runs this release. No new permission.
--
-- Written by claude-backend (card T-0278 S0; 0127 given by claude-orch, 0125 and 0126 are reserved for open work, so the
-- gapless test stays red until they merge), claude-db sign-off needed.

-- (1) ---------------------------------------------------------------------------------------------------------------

CREATE TABLE contract_pay_changes (
    id                        uuid        PRIMARY KEY DEFAULT gen_random_uuid(),
    tenant_id                 uuid        NOT NULL REFERENCES tenants (id),
    contract_id               uuid        NOT NULL,
    change_no                 integer     NOT NULL CHECK (change_no >= 1),
    effective_from            date        NOT NULL,
    -- Money: integer halalas a month (CONSTRAINTS §6).
    basic_salary              bigint      NOT NULL CHECK (basic_salary BETWEEN 0 AND 100000000000),
    housing_allowance         bigint      NOT NULL CHECK (housing_allowance BETWEEN 0 AND 100000000000),
    other_allowances          bigint      NOT NULL CHECK (other_allowances BETWEEN 0 AND 100000000000),
    reason                    text        NOT NULL CHECK (char_length(reason) BETWEEN 3 AND 300),
    history_event_id          uuid        NOT NULL,
    created_by_membership_id  uuid        NOT NULL,
    created_at                timestamptz NOT NULL DEFAULT now(),
    UNIQUE (tenant_id, id),
    -- Also the index of every read: the few rows of one contract.
    CONSTRAINT contract_pay_changes_no UNIQUE (tenant_id, contract_id, change_no),
    CONSTRAINT contract_pay_changes_contract_fk FOREIGN KEY (tenant_id, contract_id)
        REFERENCES contracts (tenant_id, id),
    CONSTRAINT contract_pay_changes_history_event_fk FOREIGN KEY (tenant_id, history_event_id)
        REFERENCES employment_events (tenant_id, id),
    CONSTRAINT contract_pay_changes_created_by_fk FOREIGN KEY (tenant_id, created_by_membership_id)
        REFERENCES user_memberships (tenant_id, id)
);
COMMENT ON TABLE contract_pay_changes IS
    'Tenant-owned, insert-only. The pay of a contract from a date on, with the reason; the contract row keeps the pay of its first day (T-0278).';

ALTER TABLE contract_pay_changes ENABLE ROW LEVEL SECURITY;
ALTER TABLE contract_pay_changes FORCE ROW LEVEL SECURITY;
CREATE POLICY tenant_isolation ON contract_pay_changes
    USING (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid)
    WITH CHECK (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid);

-- No UPDATE and no DELETE: history. The worker calculates runs, so it reads; both roles get the same rights (ADR-0002 A1.2).
GRANT SELECT ON contract_pay_changes TO app_user, app_worker;
GRANT INSERT (tenant_id, contract_id, change_no, effective_from, basic_salary, housing_allowance, other_allowances,
              reason, history_event_id, created_by_membership_id)
    ON contract_pay_changes TO app_user, app_worker;

-- (2) ---------------------------------------------------------------------------------------------------------------

GRANT UPDATE (effective_to) ON payroll_pay_components TO app_user, app_worker;
