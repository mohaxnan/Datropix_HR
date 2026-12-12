-- 0025 — T-0128: legal fixes from the T-0127 verification (Labour Law Arts. 66 and 68).
--
-- (1) discipline_violations.notified_at: when the employee was notified of the approved penalty. Art. 68 counts a
--     repeat only while fewer than 180 days have passed since the notification of the previous penalty; the
--     discipline crate counts APPROVED penalties by COALESCE(notified_at, decided_at), so rows approved before this
--     migration fall back to their decision time (no backfill: deducted rows are frozen by their trigger).
-- (2) penalty_kind: Art. 66 also lists withholding / deferring the periodic raise and deferring promotion (≤ 1 year),
--     used by rows 12–13 of the model regulation's schedule. Both take no money.
--
-- Written by claude-backend (card T-0128). Additive: existing rows keep their values.

ALTER TABLE discipline_violations
    ADD COLUMN notified_at timestamptz,
    ADD CONSTRAINT discipline_violations_notified_check CHECK (notified_at IS NULL OR status = 'APPROVED');

-- 0022's unnamed penalty_kind CHECK: found by its definition, not by the generated name.
DO $do$
DECLARE
    found text;
BEGIN
    SELECT conname INTO STRICT found FROM pg_constraint
     WHERE conrelid = 'public.discipline_violations'::regclass AND contype = 'c'
       AND pg_get_constraintdef(oid) LIKE '%penalty_kind%DISMISSAL_WITHOUT_AWARD%'
       AND pg_get_constraintdef(oid) NOT LIKE '%deduction_amount%';
    EXECUTE format('ALTER TABLE public.discipline_violations DROP CONSTRAINT %I', found);
END
$do$;
ALTER TABLE discipline_violations
    ADD CONSTRAINT discipline_violations_penalty_kind_check
        CHECK (penalty_kind IN ('WRITTEN_WARNING', 'DEDUCTION', 'SUSPENSION', 'DISMISSAL_WITH_AWARD',
                                'DISMISSAL_WITHOUT_AWARD', 'WITHHOLD_RAISE', 'DEFER_PROMOTION'));

GRANT UPDATE (notified_at) ON discipline_violations TO app_user, app_worker;
