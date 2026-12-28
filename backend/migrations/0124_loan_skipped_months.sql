-- 0124 — T-0279 S1: skip one loan month, undo the skip, change the amount of one month.
--
-- (1) loan_skipped_months (new): one row per skipped month of a loan. The schedule shows the month as 0 from it. The
--     installment itself is cancelled (RESCHEDULED) and written again after the last month, as every schedule change is
--     (q948-1); a new seq and a dropped `postponed_from_month` would otherwise lose which month was skipped (q948-10).
--       `month`           the month that takes nothing. It moves by one month only together with the schedule: a skipped
--                         PAYROLL month moves every later installment one month on, and taking that back moves them back.
--       `amount`          what the month had, and gets back when the skip is undone.
--       `counted`         true = a postponement that used the yearly limit; undone, it gives its count back (q948-3).
--       `source_skip_id`  the skipped installment was itself the month added for an earlier skip: undo gives it back to
--                         that skip.
--       `undone_at`       the skip was taken back. An undone row never changes again.
-- (2) loan_installments: `added_by_skip_id` = this row is the month added at the end for that skip. At most one OPEN row
--     per skip. No open row left (deducted, settled, rescheduled) = the skip cannot be undone (q948-9). A row that is
--     written again keeps `postponed_from_month` and `added_by_skip_id`: both become insertable.
-- (3) loan_events: kinds MONTH_SKIPPED, SKIP_UNDONE, AMOUNT_CHANGED, and `amount_before` for the last one.
--
-- The trigger `loan_installments_check_status` (0036) is NOT touched: a row still only moves later, its amount never
-- changes and a held row neither moves nor is rescheduled. Existing rows stay valid: every new column is NULL on them,
-- nothing is written, and a postponement from before 0124 has no row here (it shows as before and has no undo).
-- Expand only: the release before it neither reads nor writes the new columns. No new permission.
--
-- Written by claude-backend (card T-0279 S1).

-- (1) ---------------------------------------------------------------------------------------------------------------

CREATE TABLE loan_skipped_months (
    id                        uuid        PRIMARY KEY DEFAULT gen_random_uuid(),
    tenant_id                 uuid        NOT NULL REFERENCES tenants (id),
    loan_id                   uuid        NOT NULL,
    month                     date        NOT NULL CHECK (extract(day FROM month) = 1),
    amount                    bigint      NOT NULL CHECK (amount BETWEEN 1 AND 100000000000),
    counted                   boolean     NOT NULL,
    source_skip_id            uuid        CHECK (source_skip_id <> id),
    -- The employee's request it came from; NULL = the payroll officer's own act.
    change_request_id         uuid,
    skipped_by_membership_id  uuid,
    created_at                timestamptz NOT NULL DEFAULT now(),
    undone_at                 timestamptz,
    undone_by_membership_id   uuid,
    UNIQUE (tenant_id, id),
    UNIQUE (tenant_id, loan_id, id),
    CONSTRAINT loan_skipped_months_undone_by_whom CHECK ((undone_at IS NULL) = (undone_by_membership_id IS NULL)),
    CONSTRAINT loan_skipped_months_loan_fk FOREIGN KEY (tenant_id, loan_id) REFERENCES loans (tenant_id, id),
    -- An earlier skip of the SAME loan.
    CONSTRAINT loan_skipped_months_source_fk FOREIGN KEY (tenant_id, loan_id, source_skip_id)
        REFERENCES loan_skipped_months (tenant_id, loan_id, id),
    CONSTRAINT loan_skipped_months_change_request_fk FOREIGN KEY (tenant_id, change_request_id)
        REFERENCES loan_change_requests (tenant_id, id),
    CONSTRAINT loan_skipped_months_skipped_by_fk FOREIGN KEY (tenant_id, skipped_by_membership_id)
        REFERENCES user_memberships (tenant_id, id),
    CONSTRAINT loan_skipped_months_undone_by_fk FOREIGN KEY (tenant_id, undone_by_membership_id)
        REFERENCES user_memberships (tenant_id, id)
);
COMMENT ON TABLE loan_skipped_months IS
    'Tenant-owned. The skipped months of a loan and whether the skip was undone; never deleted (T-0279).';

CREATE FUNCTION loan_skipped_months_check() RETURNS trigger
LANGUAGE plpgsql
SET search_path = pg_catalog, public, pg_temp
AS $fn$
BEGIN
    IF OLD.undone_at IS NOT NULL THEN
        RAISE EXCEPTION 'an undone skip of a loan month cannot change' USING ERRCODE = '23514';
    END IF;
    IF (NEW.id, NEW.tenant_id, NEW.loan_id, NEW.amount, NEW.counted, NEW.source_skip_id, NEW.change_request_id,
        NEW.skipped_by_membership_id, NEW.created_at)
       IS DISTINCT FROM (OLD.id, OLD.tenant_id, OLD.loan_id, OLD.amount, OLD.counted, OLD.source_skip_id,
        OLD.change_request_id, OLD.skipped_by_membership_id, OLD.created_at) THEN
        RAISE EXCEPTION 'the terms of a skipped loan month cannot change' USING ERRCODE = '23514';
    END IF;
    IF NEW.month IS DISTINCT FROM OLD.month AND (NEW.undone_at IS NOT NULL OR NEW.month NOT IN (
           (OLD.month + interval '1 month')::date, (OLD.month - interval '1 month')::date)) THEN
        RAISE EXCEPTION 'a skipped loan month only moves by one month, with its schedule' USING ERRCODE = '23514';
    END IF;
    RETURN NEW;
END
$fn$;
REVOKE ALL ON FUNCTION loan_skipped_months_check() FROM PUBLIC;
CREATE TRIGGER loan_skipped_months_check BEFORE UPDATE ON loan_skipped_months
    FOR EACH ROW EXECUTE FUNCTION loan_skipped_months_check();

ALTER TABLE loan_skipped_months ENABLE ROW LEVEL SECURITY;
ALTER TABLE loan_skipped_months FORCE ROW LEVEL SECURITY;
CREATE POLICY tenant_isolation ON loan_skipped_months
    USING (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid)
    WITH CHECK (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid);

-- The worker applies approved postponement requests, so it writes the row as the API does. No DELETE.
GRANT SELECT ON loan_skipped_months TO app_user, app_worker;
GRANT INSERT (tenant_id, loan_id, month, amount, counted, source_skip_id, change_request_id, skipped_by_membership_id)
    ON loan_skipped_months TO app_user, app_worker;
GRANT UPDATE (month, undone_at, undone_by_membership_id) ON loan_skipped_months TO app_user, app_worker;

-- (2) ---------------------------------------------------------------------------------------------------------------

ALTER TABLE loan_installments
    ADD COLUMN added_by_skip_id uuid,
    ADD CONSTRAINT loan_installments_added_by_skip_fk FOREIGN KEY (tenant_id, loan_id, added_by_skip_id)
        REFERENCES loan_skipped_months (tenant_id, loan_id, id);
CREATE UNIQUE INDEX loan_installments_one_open_per_skip ON loan_installments (tenant_id, added_by_skip_id)
    WHERE added_by_skip_id IS NOT NULL AND status = 'SCHEDULED';

GRANT INSERT (postponed_from_month, added_by_skip_id) ON loan_installments TO app_user, app_worker;
-- A postponement moves its row in place (0036) and links it to its skip.
GRANT UPDATE (added_by_skip_id) ON loan_installments TO app_user, app_worker;

-- (3) ---------------------------------------------------------------------------------------------------------------

ALTER TABLE loan_events
    ADD COLUMN amount_before bigint CHECK (amount_before BETWEEN 1 AND 100000000000),
    DROP CONSTRAINT loan_events_kind_check,
    ADD CONSTRAINT loan_events_kind_check CHECK (kind IN (
        'DISBURSED', 'DISBURSEMENT_CORRECTED', 'SHIFTED', 'POSTPONED', 'RESCHEDULED', 'SETTLED_EARLY', 'CANCELLED',
        'CHANGE_REQUESTED', 'CHANGE_DECIDED', 'CHANGE_CLOSED', 'MONTH_SKIPPED', 'SKIP_UNDONE', 'AMOUNT_CHANGED')),
    ADD CONSTRAINT loan_events_amount_before CHECK ((amount_before IS NOT NULL) = (kind = 'AMOUNT_CHANGED'));
GRANT INSERT (amount_before) ON loan_events TO app_user, app_worker;
