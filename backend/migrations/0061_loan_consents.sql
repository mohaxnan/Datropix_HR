-- 0061 — T-0228: the employee's own answer to a loan that takes more of his wage than the limit (Labour Law Art. 92).
--
-- One new table, nothing else: works with the code of the release before it, no row is written. `loans.consent_at`
-- stays what it was, the tick on a request he sent himself.
-- Insert-only: an answer is never changed or removed. `seq` counts the answers of a loan, because figures that get
-- worse ask him again. The row keeps what he saw, so it still says what he agreed to when the loans change later.
-- That the answer comes from the employee's own account is checked by the server (`loans::consent_answer`), as for
-- every "own loan" rule; the row says which account gave it.
--
-- Written by claude-backend (card T-0228; 0061 given by claude-orch; 0060 = T-0229), claude-db sign-off.

CREATE TABLE loan_consents (
    id                          uuid        PRIMARY KEY DEFAULT gen_random_uuid(),
    tenant_id                   uuid        NOT NULL REFERENCES tenants (id),
    loan_id                     uuid        NOT NULL,
    seq                         integer     NOT NULL CHECK (seq BETWEEN 1 AND 100),
    answer                      text        NOT NULL CHECK (answer IN ('AGREED', 'REFUSED')),
    -- What he saw, money in halalas.
    principal                   bigint      NOT NULL CHECK (principal > 0),
    -- The largest open installment of this loan.
    installment                 bigint      NOT NULL CHECK (installment > 0),
    -- The month in which his running loans take the most, and what they take in it, this loan included.
    month                       date        NOT NULL CHECK (extract(day FROM month) = 1),
    together                    bigint      NOT NULL CHECK (together > 0),
    monthly_wage                bigint      NOT NULL CHECK (monthly_wage > 0),
    share_bp                    bigint      NOT NULL CHECK (share_bp > 0),
    limit_bp                    bigint      NOT NULL CHECK (limit_bp > 0),
    -- The loans of that month: [{loan_id, kind, amount}].
    loans                       jsonb       NOT NULL CHECK (jsonb_typeof(loans) = 'array' AND octet_length(loans::text) <= 16384),
    answered_by_membership_id   uuid        NOT NULL,
    created_at                  timestamptz NOT NULL DEFAULT now(),
    UNIQUE (tenant_id, id),
    UNIQUE (tenant_id, loan_id, seq),
    CONSTRAINT loan_consents_loan_fk FOREIGN KEY (tenant_id, loan_id) REFERENCES loans (tenant_id, id),
    CONSTRAINT loan_consents_by_fk FOREIGN KEY (tenant_id, answered_by_membership_id)
        REFERENCES user_memberships (tenant_id, id)
);
COMMENT ON TABLE loan_consents IS
    'Tenant-owned. The employee''s own answers to loans above the limit of his wage, with the figures he saw; insert-only (T-0228).';

ALTER TABLE loan_consents ENABLE ROW LEVEL SECURITY;
ALTER TABLE loan_consents FORCE ROW LEVEL SECURITY;
CREATE POLICY tenant_isolation ON loan_consents
    USING (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid)
    WITH CHECK (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid);
GRANT SELECT ON loan_consents TO app_user, app_worker;
-- Insert-only. Both runtime roles, as the other loan tables (the isolation suite probes the keys as each of them).
GRANT INSERT (tenant_id, loan_id, seq, answer, principal, installment, month, together, monthly_wage, share_bp,
              limit_bp, loans, answered_by_membership_id)
    ON loan_consents TO app_user, app_worker;
