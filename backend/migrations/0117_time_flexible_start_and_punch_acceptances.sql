-- 0117 — T-0255 slice 1 (server): a work pattern with a flexible start and a check-out window, and the punches
-- outside every window that HR accepted.
--
-- (1) time_shifts             + flexible_start_minutes (0 = fixed start, the value of every row before this file;
--                             up to 360): the period start is the earliest start, start + minutes the latest; the
--                             end moves by the minutes the check-in came after the start, so the required hours stay
--                             the same. + check_out_opens_before (minutes before a period end from which a punch can
--                             be its check-out; NULL = no limit, the rule of every row before this file). Both belong
--                             to FIXED patterns only (CHECK `time_shifts_flexible_fixed_only`).
-- (2) time_punch_acceptances  new tenant table: one row = HR accepted one punch that is outside every punch window,
--                             for one work day. The punch itself is never changed (punches stay append-only); the
--                             flag "outside window" is never stored, it is read from the schedule of the day, so a
--                             wider window clears it by itself. Taking the acceptance back deletes the row; who and
--                             when is in the audit log. A punch deleted by the retention job takes its row with it.
--
-- Works with the code of the release before it: one column with a default and one nullable column, a new table that
-- code never reads. That code copies a pattern version without the two columns (the copy gets 0 / NULL), so a
-- pattern saved with the new options is edited only by the new code.
--
-- No permission code and no data: accepting uses `time.punch.manage`, reading `time.attendance.read`.
-- Written by claude-backend (card T-0255 slice 1; 0117 given by claude-orch: 0112-0115 are taken by open PRs and
-- 0116 is kept for T-0244 S6); claude-db sign-off pending.

-- (1) -------------------------------------------------------------------------------------------

ALTER TABLE time_shifts
    ADD COLUMN flexible_start_minutes integer NOT NULL DEFAULT 0
        CONSTRAINT time_shifts_flexible_start CHECK (flexible_start_minutes BETWEEN 0 AND 360),
    ADD COLUMN check_out_opens_before integer
        CONSTRAINT time_shifts_check_out_opens_before CHECK (check_out_opens_before BETWEEN 0 AND 720),
    ADD CONSTRAINT time_shifts_flexible_fixed_only
        CHECK (kind = 'FIXED' OR (flexible_start_minutes = 0 AND check_out_opens_before IS NULL));

COMMENT ON COLUMN time_shifts.flexible_start_minutes IS
    'Minutes the start may move later; the end moves with it (make-up time). 0 = fixed start (T-0255).';
COMMENT ON COLUMN time_shifts.check_out_opens_before IS
    'Minutes before a period end from which a punch can be its check-out; NULL = no limit (T-0255).';

GRANT INSERT (flexible_start_minutes, check_out_opens_before) ON time_shifts TO app_user, app_worker;
GRANT UPDATE (flexible_start_minutes, check_out_opens_before) ON time_shifts TO app_user, app_worker;

-- (2) -------------------------------------------------------------------------------------------

CREATE TABLE time_punch_acceptances (
    id                        uuid        PRIMARY KEY DEFAULT gen_random_uuid(),
    tenant_id                 uuid        NOT NULL REFERENCES tenants (id),
    punch_id                  uuid        NOT NULL,
    -- The work day the punch counts for: its local day, or the day before (a night shift, a late check-out).
    work_date                 date        NOT NULL,
    accepted_by_membership_id uuid        NOT NULL,
    created_at                timestamptz NOT NULL DEFAULT now(),
    UNIQUE (tenant_id, id),
    -- A punch is accepted once, for one day.
    CONSTRAINT time_punch_acceptances_punch_key UNIQUE (tenant_id, punch_id),
    CONSTRAINT time_punch_acceptances_punch_fk FOREIGN KEY (tenant_id, punch_id)
        REFERENCES time_punches (tenant_id, id) ON DELETE CASCADE,
    CONSTRAINT time_punch_acceptances_accepted_by_fk FOREIGN KEY (tenant_id, accepted_by_membership_id)
        REFERENCES user_memberships (tenant_id, id)
);
CREATE INDEX time_punch_acceptances_day ON time_punch_acceptances (tenant_id, work_date);
COMMENT ON TABLE time_punch_acceptances IS
    'Tenant-owned. A punch outside every punch window that HR accepted for one work day (T-0255). No text of a person.';

ALTER TABLE time_punch_acceptances ENABLE ROW LEVEL SECURITY;
ALTER TABLE time_punch_acceptances FORCE ROW LEVEL SECURITY;
CREATE POLICY tenant_isolation ON time_punch_acceptances
    USING (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid)
    WITH CHECK (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid);

-- Written once, read by every computation of a day (the api and the worker), deleted when it is taken back; never
-- changed. Both runtime roles, as the other attendance tables.
GRANT SELECT, DELETE ON time_punch_acceptances TO app_user, app_worker;
GRANT INSERT (tenant_id, punch_id, work_date, accepted_by_membership_id)
    ON time_punch_acceptances TO app_user, app_worker;
