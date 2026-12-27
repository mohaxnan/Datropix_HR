-- 0100 — T-0244 slices 8 + 9a: part-time contracts, where a salary is paid, the GOSI facts of a person and the
-- establishment fields of the Saudi WPS bank file (knowledge/payroll-exports-and-part-time.md §7, decisions D1–D13).
--
-- (1) contracts       + employment_kind  FULL_TIME / PART_TIME, DECLARED by HR as the written contract says (D3: the
--                                        hours only warn). A part-time contract is always for a fixed term (Implementing
--                                        Regulation Art. 27 first (1), D4): table CHECK.
--                     + work_days_per_week  1–7 or NULL; with `weekly_hours` gives the daily hours of the warning.
--                     + eos_applies       the contract grants the end-of-service award (D5). The api writes true for a
--                                        full-time and false for a part-time contract unless HR says otherwise.
-- (2) legal_entities  + usual_daily_hours  the establishment's usual working day, 1–8 hours (Labor Law Art. 98; the
--                                        "usual daily hours of the establishment" of Art. 2, part-time = less than half).
--                     + bank_establishment_id  the establishment's id at its payroll bank (WPS header `[ESTB-ID]`).
--                                        Company configuration, no personal data.
-- (3) employees       + salary_destination  BANK_ACCOUNT_KSA (the IBAN of the employee file) / PAYROLL_CARD /
--                                        FOREIGN_BANK_ACCOUNT / CASH (D8; the api refuses CASH unless the company recorded
--                                        the exemption from paying through a bank, as for payments, T-0229).
--                     + payroll_card_number_enc  the 20-digit prepaid record number of a payroll card, sealed (ADR-0013,
--                                        no blind index: nobody searches by it).
--                     + foreign_account_enc  the account at a bank outside the Kingdom (an IBAN of up to 34 characters, or
--                                        a plain account number where the country has no IBAN), sealed, no blind index.
--                     + foreign_bank_bic, foreign_bank_name  the foreign bank (SWIFT BIC, or its name when there is none).
--                     + gosi_prior_periods  true = the person had GOSI contribution periods before 2024-07-03 anywhere
--                                        (old law), false = none (new law), NULL = unknown: the regime is then derived from
--                                        the hire date as before (D13; Social Insurance Law decree M/273 clause Second (1)).
--                     + gosi_registered_wage, gosi_registered_wage_on  the contributory wage as registered at GOSI
--                                        (halalas) and the day HR last confirmed it: both or none. Read by the Mudad
--                                        pre-check (basic wage against the GOSI wage).
--                     A destination without its account is allowed (a file may be incomplete): the payroll reads it as
--                     MISSING_ACCOUNT and the bank file leaves the person out with that reason.
--
-- No new table, so no new policy: the three tables keep their RLS (ENABLE + FORCE, `tenant_isolation`) and their
-- isolation tests cover every column. Constant defaults only (no table rewrite), no row is written, no new permission
-- (contracts and payroll details are read and written with `people.employee.read` / `people.employee.write`, the
-- establishment with `platform.company.read` / `platform.company.update`). Works with the code of the release before
-- it: the old code never names the new columns and every existing row passes the new CHECKs (FULL_TIME default).
-- The sealed numbers are never logged or audited (the audit names only which field changed).
--
-- Written by claude-backend (card T-0244 S8 / S9a; number 0100 given by claude-orch: 0097–0099 are in flight and merge
-- first), claude-db sign-off needed.

-- (1) -------------------------------------------------------------------------------------------

ALTER TABLE contracts
    ADD COLUMN employment_kind    text     NOT NULL DEFAULT 'FULL_TIME',
    ADD COLUMN work_days_per_week smallint,
    ADD COLUMN eos_applies        boolean  NOT NULL DEFAULT true,
    ADD CONSTRAINT contracts_employment_kind_check
        CHECK (employment_kind IN ('FULL_TIME', 'PART_TIME')),
    ADD CONSTRAINT contracts_part_time_fixed_term
        CHECK (employment_kind <> 'PART_TIME' OR contract_type = 'FIXED'),
    ADD CONSTRAINT contracts_work_days_per_week_check
        CHECK (work_days_per_week >= 1 AND work_days_per_week <= 7);

COMMENT ON COLUMN contracts.employment_kind IS
    'T-0244 S8: FULL_TIME / PART_TIME as the written contract says (declared; hours only warn). PART_TIME => FIXED.';
COMMENT ON COLUMN contracts.eos_applies IS 'T-0244 S8: the contract grants the end-of-service award.';

GRANT INSERT (employment_kind, work_days_per_week, eos_applies),
      UPDATE (employment_kind, work_days_per_week, eos_applies)
    ON contracts TO app_user, app_worker;

-- (2) -------------------------------------------------------------------------------------------

ALTER TABLE legal_entities
    ADD COLUMN usual_daily_hours     smallint NOT NULL DEFAULT 8,
    ADD COLUMN bank_establishment_id text,
    ADD CONSTRAINT legal_entities_usual_daily_hours_check
        CHECK (usual_daily_hours >= 1 AND usual_daily_hours <= 8),
    ADD CONSTRAINT legal_entities_bank_establishment_id_check
        CHECK (bank_establishment_id ~ '^[0-9A-Za-z]{1,24}$');

COMMENT ON COLUMN legal_entities.usual_daily_hours IS
    'T-0244 S8: the establishment''s usual daily working hours (Labor Law Art. 2 part-time threshold, Art. 98).';
COMMENT ON COLUMN legal_entities.bank_establishment_id IS 'T-0244 S9: WPS header [ESTB-ID], the id at the payroll bank.';

GRANT INSERT (usual_daily_hours, bank_establishment_id),
      UPDATE (usual_daily_hours, bank_establishment_id)
    ON legal_entities TO app_user, app_worker;

-- (3) -------------------------------------------------------------------------------------------

ALTER TABLE employees
    ADD COLUMN salary_destination       text    NOT NULL DEFAULT 'BANK_ACCOUNT_KSA',
    ADD COLUMN payroll_card_number_enc  bytea,
    ADD COLUMN foreign_account_enc      bytea,
    ADD COLUMN foreign_bank_bic         text,
    ADD COLUMN foreign_bank_name        text,
    ADD COLUMN gosi_prior_periods       boolean,
    ADD COLUMN gosi_registered_wage     bigint,
    ADD COLUMN gosi_registered_wage_on  date,
    ADD CONSTRAINT employees_salary_destination_check
        CHECK (salary_destination IN ('BANK_ACCOUNT_KSA', 'PAYROLL_CARD', 'FOREIGN_BANK_ACCOUNT', 'CASH')),
    ADD CONSTRAINT employees_payroll_card_number_enc_check
        CHECK (octet_length(payroll_card_number_enc) >= 29 AND octet_length(payroll_card_number_enc) <= 512),
    ADD CONSTRAINT employees_foreign_account_enc_check
        CHECK (octet_length(foreign_account_enc) >= 29 AND octet_length(foreign_account_enc) <= 512),
    ADD CONSTRAINT employees_foreign_bank_bic_check
        CHECK (foreign_bank_bic ~ '^[A-Z]{6}[A-Z0-9]{2}([A-Z0-9]{3})?$'),
    ADD CONSTRAINT employees_foreign_bank_name_check
        CHECK (char_length(foreign_bank_name) >= 1 AND char_length(foreign_bank_name) <= 140),
    ADD CONSTRAINT employees_gosi_registered_wage_check
        CHECK (gosi_registered_wage >= 0),
    ADD CONSTRAINT employees_gosi_registered_wage_pair
        CHECK (num_nulls(gosi_registered_wage, gosi_registered_wage_on) IN (0, 2));

COMMENT ON COLUMN employees.salary_destination IS
    'T-0244 S8: where the salary is paid: BANK_ACCOUNT_KSA / PAYROLL_CARD / FOREIGN_BANK_ACCOUNT / CASH.';
COMMENT ON COLUMN employees.gosi_prior_periods IS
    'T-0244 S8: GOSI contribution periods before 2024-07-03 (old law); NULL = unknown (derived from the hire date).';

GRANT UPDATE (salary_destination, payroll_card_number_enc, foreign_account_enc, foreign_bank_bic, foreign_bank_name,
              gosi_prior_periods, gosi_registered_wage, gosi_registered_wage_on)
    ON employees TO app_user, app_worker;
