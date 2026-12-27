-- 0103 — T-0244 S8 follow-ups (T-0116 s788-1, q788-1; knowledge/payroll-exports-and-part-time.md §11.3).
--
-- (1) employees + gosi_registered_basic, gosi_registered_housing, gosi_registered_commission: the wage registered at
--                 GOSI per part, as GOSI shows it (halalas, each >= 0). Basic and housing come together; a commission
--                 only with them. When the parts are known, `gosi_registered_wage` (0100) is their total, so the pair
--                 rule of 0100 (`gosi_registered_wage` with `gosi_registered_wage_on`) also makes the date required.
--                 A row from before this file holds only the total (parts NULL): the Mudad pre-check then leaves the
--                 "+20 % above the GOSI basic" band unchecked instead of comparing with basic + housing.
-- (2) permission catalog + `people.payroll_details.reveal`: show one whole account number of an employee (IBAN,
--                 payroll card, foreign account); every other read shows them masked (last 4). No default role and
--                 no backfill: the owner holds every right; others get it by hand.
--
-- The legal entity's payroll IBAN (`legal_entities.payroll_iban_*`, 0008) is now written by the api (T-0116 q788-2):
-- its four columns and their runtime grants already exist, so this file adds nothing for it.
--
-- No new table, so no new policy: `employees` keeps ENABLE + FORCE and `tenant_isolation`; the isolation test of the
-- new columns is in `crates/people/tests/payroll_details_db.rs`. Constant-free nullable columns (no table rewrite),
-- no row written, every existing row passes the new CHECKs (all parts NULL). Works with the code of the release
-- before it: the old code never names the new columns. The parts are money of a person (no account number), audited
-- by field name only.
--
-- Written by claude-backend (cards T-0244 S8 follow-ups / T-0116; number 0103 given by claude-orch: 0101 and 0102 are
-- open PRs and merge first); claude-db sign-off needed.

-- (1) -------------------------------------------------------------------------------------------

ALTER TABLE employees
    ADD COLUMN gosi_registered_basic      bigint,
    ADD COLUMN gosi_registered_housing    bigint,
    ADD COLUMN gosi_registered_commission bigint,
    ADD CONSTRAINT employees_gosi_registered_basic_check
        CHECK (gosi_registered_basic >= 0),
    ADD CONSTRAINT employees_gosi_registered_housing_check
        CHECK (gosi_registered_housing >= 0),
    ADD CONSTRAINT employees_gosi_registered_commission_check
        CHECK (gosi_registered_commission >= 0),
    ADD CONSTRAINT employees_gosi_registered_parts_pair
        CHECK (num_nulls(gosi_registered_basic, gosi_registered_housing) IN (0, 2)),
    ADD CONSTRAINT employees_gosi_registered_commission_with_parts
        CHECK (gosi_registered_commission IS NULL OR gosi_registered_basic IS NOT NULL),
    ADD CONSTRAINT employees_gosi_registered_parts_total
        CHECK (gosi_registered_basic IS NULL
               OR gosi_registered_wage = gosi_registered_basic + gosi_registered_housing
                                         + COALESCE(gosi_registered_commission, 0));

COMMENT ON COLUMN employees.gosi_registered_basic IS
    'T-0116 q788-1: basic wage registered at GOSI (halalas); with housing; their sum (+ commission) = gosi_registered_wage.';

GRANT UPDATE (gosi_registered_basic, gosi_registered_housing, gosi_registered_commission)
    ON employees TO app_user, app_worker;

-- (2) -------------------------------------------------------------------------------------------

-- Permission catalog (global, no runtime grant).
INSERT INTO permissions (code, module, description)
VALUES ('people.payroll_details.reveal', 'people',
        'Show the whole bank account, payroll card or foreign account number of an employee')
ON CONFLICT (code) DO NOTHING;
