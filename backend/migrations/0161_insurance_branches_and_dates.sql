-- 0161 — T-0291 S-A2: what a GOSI rate is made of, and from when the insurance facts of a person apply.
--
-- payroll_gosi_rates + branches             jsonb: one object per insurance branch, {branch, employee_rate_bp, employer_rate_bp},
--                                           branch ANNUITIES, SANED or HAZARDS. The api writes it only when both sides add up to
--                                           the two rates of the row. NULL = entered without a split, or a ready version, whose
--                                           split the code knows (`payroll::gosi`).
-- employees          + gosi_applies_from    first day of the month from which `gosi_registered` and `gosi_case` (0153) apply.
--                                           NULL = every month that is not locked, as before this file.
--                    + gosi_earlier         jsonb: the facts of the months before it, oldest first, {from, registered, case}; from
--                                           null = from the beginning. So a correction or a reopening of an earlier month counts
--                                           with the facts of that month. NULL = nothing was recorded for them.
-- payroll_payslip_corrections
--                    + insurance_fact_changed  the insurance shares it changes differ because a fact about his insurance changed,
--                                           not only the wage. false for every existing row.
--                    + gosi_regime, gosi_reduction  the insurance facts its right side was calculated with, for the next correction of
--                                           the same payslip. NULL regime = a correction from before: the payslip has them.
--
-- No table, row, index or permission; no row is written. The three tables keep ENABLE + FORCE and `tenant_isolation`; SELECT is
-- on the whole tables already. INSERT of `branches` and of the three columns of a correction as the other columns of their rows, which are
-- never edited; UPDATE of the two columns of employees to both roles, as for the facts of 0153. Nullable, or with a constant
-- default: no table rewrite. No amount, name or number is in the two jsonb columns.
--
-- Expand only: the release before names none of them. It would count an earlier month with the facts of today, so a date is
-- recorded only after every api and worker runs this release. Rollback: drop the columns; lost are the splits entered, the dates
-- and the earlier facts, and the facts of today apply to every open month again.
--
-- Written by claude-backend (card T-0291 S-A2, 0161 given by claude-orch); the claude-db sign-off and the hash are in AREA.md.

ALTER TABLE payroll_gosi_rates
    ADD COLUMN branches jsonb,
    ADD CONSTRAINT payroll_gosi_rates_branches_check
        CHECK (CASE jsonb_typeof(branches)
                   WHEN 'array' THEN jsonb_array_length(branches) BETWEEN 1 AND 3
                   ELSE branches IS NULL
               END);

COMMENT ON COLUMN payroll_gosi_rates.branches IS
    'T-0291: the rate by insurance branch; NULL = entered without a split, or a ready version (its split is in the code).';

ALTER TABLE employees
    ADD COLUMN gosi_applies_from date,
    ADD COLUMN gosi_earlier      jsonb,
    ADD CONSTRAINT employees_gosi_applies_from_check
        CHECK (EXTRACT(DAY FROM gosi_applies_from) = 1),
    ADD CONSTRAINT employees_gosi_earlier_check
        CHECK (CASE jsonb_typeof(gosi_earlier)
                   WHEN 'array' THEN jsonb_array_length(gosi_earlier) >= 1
                                     AND jsonb_array_length(gosi_earlier) <= 100
                                     AND gosi_applies_from IS NOT NULL
                   ELSE gosi_earlier IS NULL
               END);

COMMENT ON COLUMN employees.gosi_applies_from IS
    'T-0291: first day of the month from which gosi_registered and gosi_case apply; NULL = every open month.';
COMMENT ON COLUMN employees.gosi_earlier IS
    'T-0291: the insurance facts of the months before gosi_applies_from, oldest first; NULL = not recorded.';

ALTER TABLE payroll_payslip_corrections
    ADD COLUMN insurance_fact_changed boolean NOT NULL DEFAULT false,
    ADD COLUMN gosi_regime            text,
    ADD COLUMN gosi_reduction         text,
    ADD CONSTRAINT payroll_payslip_corrections_gosi_regime_check
        CHECK (gosi_regime IN ('SAUDI_LEGACY', 'SAUDI_NEW', 'NON_SAUDI')),
    ADD CONSTRAINT payroll_payslip_corrections_gosi_reduction_check
        CHECK (gosi_reduction IS NULL
               OR (gosi_regime IS NOT NULL AND gosi_reduction IN ('NOT_REGISTERED', 'HAZARDS_ONLY')));

GRANT INSERT (branches) ON payroll_gosi_rates TO app_user, app_worker;
GRANT UPDATE (gosi_applies_from, gosi_earlier) ON employees TO app_user, app_worker;
GRANT INSERT (insurance_fact_changed, gosi_regime, gosi_reduction) ON payroll_payslip_corrections TO app_user, app_worker;
