-- 0106 — T-0244 follow-up u822-21: a full-time contract always grants the end-of-service award
-- (knowledge/payroll-exports-and-part-time.md §14).
--
-- Labor Law Art. 84 gives the award to every worker under the law when the work relationship ends, fixed-term and
-- open-ended alike, and Art. 8 voids any contract condition that drops it unless it is better for the worker. So a
-- FULL_TIME contract with `eos_applies = false` is a void clause that could only underpay at exit. PART_TIME keeps the
-- flag as 0100 made it (default false, HR may switch it on: Implementing Regulation Art. 27 first, lawyer Q-PT1).
-- The api refuses the value with 400 `eos_applies` EOS_REQUIRED_FULL_TIME on create, update and renewal; this file
-- keeps it true in the table too, as `contracts_part_time_fixed_term` does for the contract type.
--
-- (1) Data fix: every FULL_TIME contract with `eos_applies = false` is set to true. The repo has no pattern for audit
--     entries written by a migration, so the fix is counted instead: the count is raised as a NOTICE in the migration
--     output (a number only, no row id, no personal data). Expected count: 0 in every environment. The only writer of
--     such a row is the api since 0100 (T-0244 S8, merged 2026-12-27) with an explicit false, and no screen offers it
--     yet. The flag is not read by the EOS calculation yet (q788-5), so no award changes.
--     FORCE ROW LEVEL SECURITY applies to the owner too, so it is lifted for this file's transaction only and restored
--     right after, as in 0033 / 0093 (on any error everything rolls back with FORCE still on). Migrations never set
--     app.tenant_id (static scan I-SQL-6).
-- (2) CHECK `contracts_full_time_eos_applies`: FULL_TIME => eos_applies.
--
-- No new table, column, grant, policy or permission; RLS ENABLE + FORCE and `tenant_isolation` of 0015 stay as they
-- are. Works with the code of the release before it: that code writes true for a full-time contract unless the caller
-- sends false, and such a call now gets 23514 instead of a saved void clause.
--
-- Written by claude-backend (card T-0244 u822-21; 0106 given by claude-orch: 0102-0104 are open PRs and 0105 is
-- reserved for the S5 safeguards PR, so the gapless test stays red until they merge); claude-db sign-off needed.

-- (1) -------------------------------------------------------------------------------------------

ALTER TABLE contracts NO FORCE ROW LEVEL SECURITY;

DO $$
DECLARE
    fixed bigint;
BEGIN
    UPDATE contracts SET eos_applies = true WHERE employment_kind = 'FULL_TIME' AND NOT eos_applies;
    GET DIAGNOSTICS fixed = ROW_COUNT;
    RAISE NOTICE '0106: full-time contracts set to eos_applies = true: %', fixed;
END
$$;

ALTER TABLE contracts FORCE ROW LEVEL SECURITY;

-- (2) -------------------------------------------------------------------------------------------

ALTER TABLE contracts
    ADD CONSTRAINT contracts_full_time_eos_applies
        CHECK (employment_kind <> 'FULL_TIME' OR eos_applies);

COMMENT ON COLUMN contracts.eos_applies IS
    'T-0244 S8: the contract grants the end-of-service award. Always true for FULL_TIME (0106, Labor Law Arts. 84, 8).';
