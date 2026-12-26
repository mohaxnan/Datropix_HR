-- 0094 — T-0211 slice 1: contract end and probation end, decided by a person before the date.
--
-- (1) contracts           four new nullable / defaulted columns, written by the api only:
--                         `probation_periods`  the consecutive probation periods (days) the contract names at
--                                              signing (R-PR-02, R-PR-08): 1 to 3 periods, each at least one day,
--                                              together at most 180 days. NULL = the contract names one period only
--                                              (the one `probation_end_date` closes).
--                         `renewal_clause_months`  the contract renews itself for this many months (R-CT-06); NULL =
--                                              no renewal clause.
--                         `renewed_from_contract_id`, `renewal_no`, `first_term_start_date`  a renewal made by a
--                                              decision: the contract it continues, how many renewals in a row, and
--                                              the start of the first term (R-CT-06 counts three renewals or four
--                                              years; R-CT-08: the service is never reset).
-- (2) contract_reviews    one row per decision due: the probation end of a contract (stage 0, 1, 2 = the period
--                         reached) or the end of a fixed-term contract (stage 0). The manager's opinion as HR heard it
--                         (it can change until the decision), then the decision once: who, when, the reason, the new
--                         probation end (EXTEND), the next contract (RENEW), the exit case (END / NOT_RENEW) and the
--                         line in the employment history that carries the paper (`employment_event_paper` files).
--                         A decided row never changes (trigger). Nothing is ever decided or renewed by the system.
--
-- Works with the code of the release before it: one new table, new nullable / defaulted columns, no row is written.
-- The opinion note and the reason are free texts under RLS: never logged, never audited. Dates are civil dates (DATE).
--
-- Written by claude-backend (card T-0211 S1; number 0094 given by claude-orch, 0093 is in flight and merges first),
-- claude-db sign-off needed.

-- (1) -------------------------------------------------------------------------------------------

ALTER TABLE contracts
    ADD COLUMN probation_periods        integer[],
    ADD COLUMN renewal_clause_months    integer CHECK (renewal_clause_months BETWEEN 1 AND 120),
    ADD COLUMN renewed_from_contract_id uuid,
    ADD COLUMN renewal_no               integer NOT NULL DEFAULT 0 CHECK (renewal_no BETWEEN 0 AND 1000),
    ADD COLUMN first_term_start_date    date,
    ADD CONSTRAINT contracts_probation_periods_check CHECK (
        probation_periods IS NULL OR (
            cardinality(probation_periods) >= 1
            AND cardinality(probation_periods) <= 3
            AND array_position(probation_periods, NULL) IS NULL
            AND 1 <= ALL (probation_periods)
            AND coalesce(probation_periods[1], 0) + coalesce(probation_periods[2], 0)
                + coalesce(probation_periods[3], 0) <= 180
            AND probation_end_date IS NOT NULL)),
    ADD CONSTRAINT contracts_renewal_check CHECK (
        (renewed_from_contract_id IS NULL) = (renewal_no = 0)
        AND (renewed_from_contract_id IS NULL) = (first_term_start_date IS NULL)
        AND (first_term_start_date IS NULL OR first_term_start_date <= start_date)),
    ADD CONSTRAINT contracts_renewed_from_fk FOREIGN KEY (tenant_id, renewed_from_contract_id)
        REFERENCES contracts (tenant_id, id);
CREATE INDEX contracts_renewed_from ON contracts (tenant_id, renewed_from_contract_id)
    WHERE renewed_from_contract_id IS NOT NULL;

COMMENT ON COLUMN contracts.probation_periods IS
    'T-0211: consecutive probation periods in days named at signing (R-PR-02); NULL = one period.';
COMMENT ON COLUMN contracts.renewal_clause_months IS 'T-0211: the contract renews itself for this many months.';

-- (2) -------------------------------------------------------------------------------------------

CREATE TABLE contract_reviews (
    id                        uuid        PRIMARY KEY DEFAULT gen_random_uuid(),
    tenant_id                 uuid        NOT NULL REFERENCES tenants (id),
    employee_id               uuid        NOT NULL,
    contract_id               uuid        NOT NULL,
    subject                   text        NOT NULL CHECK (subject IN ('PROBATION_END', 'CONTRACT_END')),
    -- PROBATION_END: the period reached (0 = the first); CONTRACT_END: always 0.
    stage                     integer     NOT NULL CHECK (stage BETWEEN 0 AND 2),
    -- The date the row was about when it was last written (the computed end).
    due_date                  date        NOT NULL,
    opinion                   text        CHECK (opinion IN ('CONFIRM', 'EXTEND', 'END', 'RENEW', 'NOT_RENEW')),
    opinion_note              text        CHECK (char_length(opinion_note) BETWEEN 1 AND 500),
    opinion_by_membership_id  uuid,
    opinion_at                timestamptz,
    decision                  text        CHECK (decision IN ('CONFIRM', 'EXTEND', 'END', 'RENEW', 'NOT_RENEW')),
    reason                    text        CHECK (char_length(reason) BETWEEN 1 AND 500),
    decided_on                date,
    decided_by_membership_id  uuid,
    decided_at                timestamptz,
    new_probation_end_date    date,
    last_working_day          date,
    next_contract_id          uuid,
    exit_case_id              uuid,
    history_event_id          uuid,
    created_at                timestamptz NOT NULL DEFAULT now(),
    updated_at                timestamptz NOT NULL DEFAULT now(),
    UNIQUE (tenant_id, id),
    UNIQUE (tenant_id, contract_id, subject, stage),
    CHECK (subject = 'PROBATION_END' OR stage = 0),
    CHECK (opinion IS NULL OR (subject = 'PROBATION_END') = (opinion IN ('CONFIRM', 'EXTEND', 'END'))),
    CHECK (decision IS NULL OR (subject = 'PROBATION_END') = (decision IN ('CONFIRM', 'EXTEND', 'END'))),
    CHECK ((opinion IS NULL) = (opinion_at IS NULL)),
    CHECK (opinion IS NOT NULL OR (opinion_note IS NULL AND opinion_by_membership_id IS NULL)),
    CHECK ((decision IS NULL) = (reason IS NULL)),
    CHECK ((decision IS NULL) = (decided_on IS NULL)),
    CHECK ((decision IS NULL) = (decided_at IS NULL)),
    CHECK (decision IS NOT NULL OR decided_by_membership_id IS NULL),
    CHECK ((decision IS NOT DISTINCT FROM 'EXTEND') = (new_probation_end_date IS NOT NULL)),
    CHECK ((decision IS NOT DISTINCT FROM 'RENEW') = (next_contract_id IS NOT NULL)),
    CHECK (decision IN ('END', 'NOT_RENEW') OR (last_working_day IS NULL AND exit_case_id IS NULL)),
    CHECK (decision IS NOT NULL OR history_event_id IS NULL),
    CONSTRAINT contract_reviews_employee_fk FOREIGN KEY (tenant_id, employee_id) REFERENCES employees (tenant_id, id),
    CONSTRAINT contract_reviews_contract_fk FOREIGN KEY (tenant_id, contract_id) REFERENCES contracts (tenant_id, id),
    CONSTRAINT contract_reviews_next_contract_fk FOREIGN KEY (tenant_id, next_contract_id)
        REFERENCES contracts (tenant_id, id),
    CONSTRAINT contract_reviews_exit_case_fk FOREIGN KEY (tenant_id, exit_case_id) REFERENCES exit_cases (tenant_id, id),
    CONSTRAINT contract_reviews_history_event_fk FOREIGN KEY (tenant_id, history_event_id)
        REFERENCES employment_events (tenant_id, id),
    CONSTRAINT contract_reviews_opinion_by_fk FOREIGN KEY (tenant_id, opinion_by_membership_id)
        REFERENCES user_memberships (tenant_id, id),
    CONSTRAINT contract_reviews_decided_by_fk FOREIGN KEY (tenant_id, decided_by_membership_id)
        REFERENCES user_memberships (tenant_id, id)
);
CREATE INDEX contract_reviews_employee ON contract_reviews (tenant_id, employee_id);
CREATE TRIGGER contract_reviews_updated_at BEFORE UPDATE ON contract_reviews
    FOR EACH ROW EXECUTE FUNCTION set_updated_at();
COMMENT ON TABLE contract_reviews IS
    'Tenant-owned. A probation end or a contract end to decide: the opinion heard, then one decision (T-0211).';

-- A decided row never changes; the employee, contract, subject and stage of a row never change.
CREATE FUNCTION contract_reviews_check() RETURNS trigger
LANGUAGE plpgsql
SET search_path = pg_catalog, public, pg_temp
AS $fn$
BEGIN
    IF OLD.decision IS NOT NULL THEN
        RAISE EXCEPTION 'a decided contract review cannot change' USING ERRCODE = '23514';
    END IF;
    IF NEW.employee_id IS DISTINCT FROM OLD.employee_id OR NEW.contract_id IS DISTINCT FROM OLD.contract_id
       OR NEW.subject IS DISTINCT FROM OLD.subject OR NEW.stage IS DISTINCT FROM OLD.stage THEN
        RAISE EXCEPTION 'the subject of a contract review cannot change' USING ERRCODE = '23514';
    END IF;
    RETURN NEW;
END
$fn$;
CREATE TRIGGER contract_reviews_check BEFORE UPDATE ON contract_reviews
    FOR EACH ROW EXECUTE FUNCTION contract_reviews_check();

-- RLS -------------------------------------------------------------------------------------------

ALTER TABLE contract_reviews ENABLE ROW LEVEL SECURITY;
ALTER TABLE contract_reviews FORCE ROW LEVEL SECURITY;
CREATE POLICY tenant_isolation ON contract_reviews
    USING (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid)
    WITH CHECK (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid);

-- Grants ----------------------------------------------------------------------------------------
-- Nothing is deleted. The api writes the opinion until the decision, then the decision once.

GRANT INSERT (probation_periods, renewal_clause_months, renewed_from_contract_id, renewal_no, first_term_start_date)
    ON contracts TO app_user, app_worker;
GRANT UPDATE (probation_periods, renewal_clause_months) ON contracts TO app_user, app_worker;

GRANT SELECT ON contract_reviews TO app_user, app_worker;
GRANT INSERT (tenant_id, employee_id, contract_id, subject, stage, due_date, opinion, opinion_note,
              opinion_by_membership_id, opinion_at, decision, reason, decided_on, decided_by_membership_id, decided_at,
              new_probation_end_date, last_working_day, next_contract_id, exit_case_id, history_event_id)
    ON contract_reviews TO app_user, app_worker;
GRANT UPDATE (due_date, opinion, opinion_note, opinion_by_membership_id, opinion_at, decision, reason, decided_on,
              decided_by_membership_id, decided_at, new_probation_end_date, last_working_day, next_contract_id,
              exit_case_id, history_event_id)
    ON contract_reviews TO app_user, app_worker;
