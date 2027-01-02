-- 0155 — T-0291 S-A: the social insurance facts of a person, which the payroll calculation follows.
--
-- employees + gosi_registered     true = registered at GOSI, false = not registered (no share is taken from him or paid for
--                                 him), NULL = not recorded: calculated as before this file.
--           + gosi_number_enc     his number at GOSI, digits, sealed (ADR-0013; no blind index: nobody searches by it).
--           + gosi_registered_on  the day he was registered. For the record only; no amount follows from it.
--           + gosi_case           Saudis only: ACTIVE, or PENSIONER (he draws a pension); NULL = not recorded, as ACTIVE.
--           + gosi_change_reason  why these facts, or `gosi_prior_periods` (0100), were last changed, as HR wrote it. The earlier
--                                 reasons are in the audit log.
--
-- No new table, so no new policy: `employees` keeps ENABLE + FORCE and `tenant_isolation`; the isolation test of the new
-- columns is in `crates/people/tests/payroll_details_db.rs`. Nullable columns without a default (no table rewrite), no row
-- written, every existing row passes the new CHECKs. UPDATE to both roles, as for the other payroll details: a file of many
-- employees is applied by the worker through the same statement. SELECT is on the whole table already. No permission.
--
-- Expand only: the release before never names the new columns. It would go on taking the shares of somebody recorded as not
-- registered, so nobody records that before this release runs. Rollback: drop the columns; lost are the facts themselves.
--
-- Written by claude-backend (card T-0291 S-A; 0155 given by claude-orch: 0148 to 0154 belong to open branches, so the gapless
-- test stays red until they merge); the claude-db sign-off and the hash are in AREA.md.

ALTER TABLE employees
    ADD COLUMN gosi_registered    boolean,
    ADD COLUMN gosi_number_enc    bytea,
    ADD COLUMN gosi_registered_on date,
    ADD COLUMN gosi_case          text,
    ADD COLUMN gosi_change_reason text,
    ADD CONSTRAINT employees_gosi_number_enc_check
        CHECK (octet_length(gosi_number_enc) >= 29 AND octet_length(gosi_number_enc) <= 512),
    ADD CONSTRAINT employees_gosi_case_check
        CHECK (gosi_case IN ('ACTIVE', 'PENSIONER')),
    ADD CONSTRAINT employees_gosi_change_reason_check
        CHECK (char_length(gosi_change_reason) >= 1 AND char_length(gosi_change_reason) <= 500);

COMMENT ON COLUMN employees.gosi_registered IS
    'T-0291: registered at GOSI; false = no share is calculated; NULL = not recorded (calculated as registered).';
COMMENT ON COLUMN employees.gosi_case IS
    'T-0291: ACTIVE / PENSIONER, Saudis only; NULL = not recorded (calculated as ACTIVE).';

GRANT UPDATE (gosi_registered, gosi_number_enc, gosi_registered_on, gosi_case, gosi_change_reason)
    ON employees TO app_user, app_worker;
