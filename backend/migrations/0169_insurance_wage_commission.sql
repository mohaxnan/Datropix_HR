-- 0169 — T-0291 S-E: a version of the GOSI rates says whether the fixed monthly commission counts in the contribution wage.
--
-- payroll_gosi_rates + counts_commission    true = the contribution wage is basic + housing + the monthly amount of the ready allowance
--                                           COMMISSION_ALLOWANCE; false = basic + housing, as before this file. Every existing row
--                                           is false: no payslip changes until a company enters a version that says true. Each
--                                           regime has its own versions. A ready version (`needs_verification`) says nothing about
--                                           it, its false is not read: the last version a person entered before it goes on, so
--                                           the ready rates of the next July do not end it (`payroll::gosi`).
--
-- No table, index or permission; no row is rewritten (constant default). ENABLE + FORCE and `tenant_isolation` stay; SELECT is on the
-- whole table already. INSERT of the column as of the other columns of the row, which is never edited; no UPDATE.
--
-- Expand only: the release before does not name the column, so what it inserts is false. It would also calculate a month of a version
-- that says true without the commission, so such a version is entered only after every api and worker runs this release.
-- Rollback: drop the column; the versions stay and count basic + housing again. Locked months keep their payslips.
--
-- Written by claude-backend (card T-0291 S-E, 0169 given by claude-orch); the claude-db sign-off and the hash are in AREA.md.

ALTER TABLE payroll_gosi_rates
    ADD COLUMN counts_commission boolean NOT NULL DEFAULT false;

COMMENT ON COLUMN payroll_gosi_rates.counts_commission IS
    'T-0291: the fixed monthly commission (COMMISSION_ALLOWANCE) counts in the contribution wage beside basic and housing.';

GRANT INSERT (counts_commission) ON payroll_gosi_rates TO app_user, app_worker;
