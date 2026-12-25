-- 0082 — T-0252 S3: the leave year of a balance and its year-end lines.
--
-- (1) leave_employee_balance_years  an employee's own leave year, in place of the company's (setting
--                                   `leave.balance_year`): JOINING_DATE (the service year), CALENDAR, or CUSTOM from a
--                                   month and day (February at most 28, so every year has it). One row per employee at
--                                   most; HR changes it in place or removes it (back to the company's). Audited by the
--                                   leave crate.
-- (2) leave_year_end_lines          one line per balance and leave year end, written by the daily job of the leave
--                                   crate once the year end has passed: what the balance held, what it kept and what
--                                   lapsed, under which rule (CARRY_ALL / CARRY_UP_TO with its cap / RESET). Written
--                                   once, never changed or deleted: the balance reads a written line as history, so a
--                                   later change of the rule, the year or an entitlement never rewrites a past year end.
--
-- Works with the code of the release before it: two new tables, no row written; the old code never reads them. Day
-- counts, dates and codes only, no personal data. No new permission: `leave.type.manage` changes (1), `leave.request.read`
-- reads both. The api and the worker get the same rights, as on every leave table; nobody may change or delete a line.
--
-- Written by claude-backend (card T-0252 S3; 0082 = the next free number on main, checked before writing); claude-db
-- sign-off pending.

-- (1) -------------------------------------------------------------------------------------------

CREATE TABLE leave_employee_balance_years (
    id            uuid        PRIMARY KEY DEFAULT gen_random_uuid(),
    tenant_id     uuid        NOT NULL REFERENCES tenants (id),
    employee_id   uuid        NOT NULL,
    balance_year  text        NOT NULL CHECK (balance_year IN ('JOINING_DATE', 'CALENDAR', 'CUSTOM')),
    start_month   smallint    CHECK (start_month BETWEEN 1 AND 12),
    start_day     smallint    CHECK (start_day BETWEEN 1 AND 31),
    created_at    timestamptz NOT NULL DEFAULT now(),
    updated_at    timestamptz NOT NULL DEFAULT now(),
    UNIQUE (tenant_id, id),
    CONSTRAINT leave_employee_balance_years_employee_key UNIQUE (tenant_id, employee_id),
    -- A month and day for CUSTOM only, and one every year has.
    CONSTRAINT leave_employee_balance_years_start CHECK (
        (balance_year = 'CUSTOM') = (start_month IS NOT NULL AND start_day IS NOT NULL)
        AND (start_month IS NULL) = (start_day IS NULL)
        AND (start_day IS NULL OR start_day <= CASE WHEN start_month = 2 THEN 28
                                                    WHEN start_month IN (4, 6, 9, 11) THEN 30
                                                    ELSE 31 END)),
    CONSTRAINT leave_employee_balance_years_employee_fk FOREIGN KEY (tenant_id, employee_id)
        REFERENCES employees (tenant_id, id)
);
CREATE TRIGGER leave_employee_balance_years_updated_at BEFORE UPDATE ON leave_employee_balance_years
    FOR EACH ROW EXECUTE FUNCTION set_updated_at();
COMMENT ON TABLE leave_employee_balance_years IS
    'Tenant-owned. An employee''s own leave year (JOINING_DATE / CALENDAR / CUSTOM month-day), in place of the company setting (T-0252).';

ALTER TABLE leave_employee_balance_years ENABLE ROW LEVEL SECURITY;
ALTER TABLE leave_employee_balance_years FORCE ROW LEVEL SECURITY;
CREATE POLICY tenant_isolation ON leave_employee_balance_years
    USING (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid)
    WITH CHECK (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid);

GRANT SELECT, DELETE ON leave_employee_balance_years TO app_user, app_worker;
GRANT INSERT (tenant_id, employee_id, balance_year, start_month, start_day)
    ON leave_employee_balance_years TO app_user, app_worker;
GRANT UPDATE (balance_year, start_month, start_day) ON leave_employee_balance_years TO app_user, app_worker;

-- (2) -------------------------------------------------------------------------------------------

CREATE TABLE leave_year_end_lines (
    id               uuid        PRIMARY KEY DEFAULT gen_random_uuid(),
    tenant_id        uuid        NOT NULL REFERENCES tenants (id),
    employee_id      uuid        NOT NULL,
    leave_type_code  text        NOT NULL CHECK (leave_type_code ~ '^[a-z][a-z0-9_]{0,30}$'),
    -- The first day of the next leave year.
    year_end         date        NOT NULL,
    held_x100        bigint      NOT NULL,
    kept_x100        bigint      NOT NULL,
    lapsed_x100      bigint      NOT NULL CHECK (lapsed_x100 >= 0),
    rule             text        NOT NULL CHECK (rule IN ('CARRY_ALL', 'CARRY_UP_TO', 'RESET')),
    cap_days         integer     CHECK (cap_days BETWEEN 0 AND 366),
    created_at       timestamptz NOT NULL DEFAULT now(),
    UNIQUE (tenant_id, id),
    CONSTRAINT leave_year_end_lines_key UNIQUE (tenant_id, employee_id, leave_type_code, year_end),
    CONSTRAINT leave_year_end_lines_sum CHECK (kept_x100 = held_x100 - lapsed_x100),
    CONSTRAINT leave_year_end_lines_cap CHECK ((rule = 'CARRY_UP_TO') = (cap_days IS NOT NULL)),
    CONSTRAINT leave_year_end_lines_employee_fk FOREIGN KEY (tenant_id, employee_id)
        REFERENCES employees (tenant_id, id)
);
COMMENT ON TABLE leave_year_end_lines IS
    'Tenant-owned, insert-only. One leave balance year end: held, kept, lapsed, the rule (T-0252).';

ALTER TABLE leave_year_end_lines ENABLE ROW LEVEL SECURITY;
ALTER TABLE leave_year_end_lines FORCE ROW LEVEL SECURITY;
CREATE POLICY tenant_isolation ON leave_year_end_lines
    USING (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid)
    WITH CHECK (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid);

GRANT SELECT ON leave_year_end_lines TO app_user, app_worker;
GRANT INSERT (tenant_id, employee_id, leave_type_code, year_end, held_x100, kept_x100, lapsed_x100, rule, cap_days)
    ON leave_year_end_lines TO app_user, app_worker;
