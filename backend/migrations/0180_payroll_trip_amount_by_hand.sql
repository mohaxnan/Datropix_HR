-- 0180 — T-0270 step 2: HR may change what a business trip pays, or say that it was paid outside payroll; an approval keeps the
-- amount the approver saw (q1151-2).
--
-- (1) payroll_trips: + `typed_amount` (halalas, in place of what the policy gives), `paid_outside_run` (no run pays it), and who said so,
--     when and why (`amount_set_*`, `amount_note`). A trip without a policy is approved too: it has no amount until somebody types it,
--     once (`amount` from NULL to `typed_amount`). Any other approved amount stays as it was.
-- (2) payroll_trips and payroll_ticket_requests: + `agreed` = what the last approval saw: the policy's words and the amount. Written in the
--     transaction of that approval, once; the worker copies it when it applies the approval. NULL: an approval by the system or by the
--     release before this one; the worker works the amount out as until now.
-- (3) The words of the permission `payroll.trip.manage`, which covers the change.
--
-- Expand only, no row is written. Nobody types an amount or marks a trip before api AND worker run this release: the worker before it
-- would pay the amount of the policy.
--
-- `amount_note` is free text under RLS: never logged, never in a notice or an audit row.
--
-- Written by claude-backend (card T-0270; 0180 given by claude-orch), claude-db sign-off pending.

-- (1) ---------------------------------------------------------------------------------------------------------------

ALTER TABLE payroll_trips
    ADD COLUMN typed_amount bigint CONSTRAINT payroll_trips_typed_amount CHECK (typed_amount BETWEEN 0 AND 1000000000),
    ADD COLUMN paid_outside_run boolean NOT NULL DEFAULT false,
    ADD COLUMN amount_note text CONSTRAINT payroll_trips_amount_note CHECK (char_length(amount_note) BETWEEN 3 AND 300),
    ADD COLUMN amount_set_at timestamptz,
    ADD COLUMN amount_set_by_membership_id uuid,
    ADD COLUMN agreed jsonb CONSTRAINT payroll_trips_agreed
        CHECK (jsonb_typeof(agreed) = 'object' AND octet_length(agreed::text) <= 5120),
    ADD CONSTRAINT payroll_trips_amount_set CHECK (
        num_nonnulls(amount_note, amount_set_at, amount_set_by_membership_id)
            = CASE WHEN typed_amount IS NOT NULL OR paid_outside_run THEN 3 ELSE 0 END),
    ADD CONSTRAINT payroll_trips_amount_set_by_fk FOREIGN KEY (tenant_id, amount_set_by_membership_id)
        REFERENCES user_memberships (tenant_id, id),
    -- An amount typed for a trip without a policy has no terms.
    DROP CONSTRAINT payroll_trips_frozen,
    ADD CONSTRAINT payroll_trips_frozen CHECK (
        (terms IS NULL OR amount IS NOT NULL)
        AND (terms IS NOT NULL OR amount IS NULL OR amount IS NOT DISTINCT FROM typed_amount)
        AND num_nonnulls(amount, amount_problem) = CASE WHEN status IN ('APPROVED', 'WITHDRAWN') THEN 1 ELSE 0 END),
    DROP CONSTRAINT payroll_trips_paid,
    ADD CONSTRAINT payroll_trips_paid CHECK (
        (pay_run_id IS NULL) = (pay_way IS NULL)
        AND (pay_run_id IS NULL OR (status = 'APPROVED' AND amount > 0 AND NOT paid_outside_run)));

-- As in 0173; new: what HR says about the amount, and the amount that is typed after an approval without one.
CREATE OR REPLACE FUNCTION payroll_trips_check() RETURNS trigger
LANGUAGE plpgsql
SET search_path = pg_catalog, public, pg_temp
AS $fn$
DECLARE
    types_it boolean := OLD.status = 'APPROVED' AND NEW.status = 'APPROVED' AND OLD.amount IS NULL AND NEW.amount IS NOT NULL
                        AND NEW.amount IS NOT DISTINCT FROM NEW.typed_amount;
BEGIN
    IF NEW.status IS DISTINCT FROM OLD.status
       AND NOT (OLD.status = 'PENDING' AND NEW.status IN ('APPROVED', 'REJECTED', 'CANCELLED'))
       AND NOT (OLD.status = 'APPROVED' AND NEW.status = 'WITHDRAWN') THEN
        RAISE EXCEPTION 'business trip status cannot move from % to %', OLD.status, NEW.status USING ERRCODE = '23514';
    END IF;
    IF OLD.approval_request_id IS NOT NULL AND NEW.approval_request_id IS DISTINCT FROM OLD.approval_request_id THEN
        RAISE EXCEPTION 'the approval request of a business trip cannot change' USING ERRCODE = '23514';
    END IF;
    IF OLD.status <> 'PENDING' AND (NEW.decided_at, NEW.terms) IS DISTINCT FROM (OLD.decided_at, OLD.terms) THEN
        RAISE EXCEPTION 'what was approved about a business trip cannot change' USING ERRCODE = '23514';
    END IF;
    IF OLD.status <> 'PENDING' AND NOT types_it
       AND (NEW.amount, NEW.amount_problem, NEW.typed_amount) IS DISTINCT FROM (OLD.amount, OLD.amount_problem, OLD.typed_amount) THEN
        RAISE EXCEPTION 'what was approved about a business trip cannot change' USING ERRCODE = '23514';
    END IF;
    IF (NEW.paid_outside_run, NEW.amount_note, NEW.amount_set_at, NEW.amount_set_by_membership_id, NEW.typed_amount)
       IS DISTINCT FROM (OLD.paid_outside_run, OLD.amount_note, OLD.amount_set_at, OLD.amount_set_by_membership_id, OLD.typed_amount)
       AND NOT (OLD.status = NEW.status AND (OLD.status = 'APPROVED' OR (OLD.status = 'PENDING' AND OLD.agreed IS NULL))) THEN
        RAISE EXCEPTION 'the amount of this business trip is no longer changed by hand' USING ERRCODE = '23514';
    END IF;
    IF OLD.status = 'WITHDRAWN' AND (NEW.withdrawn_at, NEW.withdrawn_by_membership_id, NEW.withdraw_reason)
       IS DISTINCT FROM (OLD.withdrawn_at, OLD.withdrawn_by_membership_id, OLD.withdraw_reason) THEN
        RAISE EXCEPTION 'a business trip is cancelled only once' USING ERRCODE = '23514';
    END IF;
    IF (NEW.pay_run_id, NEW.pay_way) IS DISTINCT FROM (OLD.pay_run_id, OLD.pay_way) AND EXISTS (
           SELECT 1 FROM payroll_runs AS r WHERE r.tenant_id = NEW.tenant_id AND r.id IN (OLD.pay_run_id, NEW.pay_run_id)
             AND (r.status NOT IN ('DRAFT', 'CALCULATED') OR r.is_trial)) THEN
        RAISE EXCEPTION 'only an open payroll run takes a business trip or lets it go' USING ERRCODE = '23514';
    END IF;
    RETURN NEW;
END
$fn$;

-- The api writes `amount` only where the trigger lets it: a waiting trip has none (payroll_trips_frozen), and an approval needs
-- `decided_at`, which only the worker writes.
GRANT UPDATE (typed_amount, paid_outside_run, amount_note, amount_set_at, amount_set_by_membership_id, agreed, amount, amount_problem)
    ON payroll_trips TO app_user;

-- (2) ---------------------------------------------------------------------------------------------------------------

ALTER TABLE payroll_ticket_requests
    ADD COLUMN agreed jsonb CONSTRAINT payroll_ticket_requests_agreed
        CHECK (jsonb_typeof(agreed) = 'object' AND octet_length(agreed::text) <= 5120);
GRANT UPDATE (agreed) ON payroll_ticket_requests TO app_user;

CREATE FUNCTION payroll_request_agreed_once() RETURNS trigger
LANGUAGE plpgsql
SET search_path = pg_catalog, public, pg_temp
AS $fn$
BEGIN
    IF NEW.agreed IS DISTINCT FROM OLD.agreed AND (OLD.agreed IS NOT NULL OR OLD.status <> 'PENDING') THEN
        RAISE EXCEPTION 'what the last approval saw is written once' USING ERRCODE = '23514';
    END IF;
    RETURN NEW;
END
$fn$;
REVOKE ALL ON FUNCTION payroll_request_agreed_once() FROM PUBLIC;
CREATE TRIGGER payroll_trips_agreed_once BEFORE UPDATE ON payroll_trips
    FOR EACH ROW EXECUTE FUNCTION payroll_request_agreed_once();
CREATE TRIGGER payroll_ticket_requests_agreed_once BEFORE UPDATE ON payroll_ticket_requests
    FOR EACH ROW EXECUTE FUNCTION payroll_request_agreed_once();

-- (3) ---------------------------------------------------------------------------------------------------------------

UPDATE permissions SET description = 'Change the amount of business trips and cancel approved ones of employees in scope'
WHERE code = 'payroll.trip.manage';
