-- 0122_punch_reminder_mutes.sql — the employee's own mute of punch reminders (T-0265 S1b).
--
-- (1) time_punch_reminder_mutes   one row per employee who changed his choice: `before_start` true = he does not want
--                                 the "your shift starts soon" reminder, `before_end` true = not the "your shift ends
--                                 soon" one. No row = both wanted.
--
-- Only these two can be muted by the employee: "the late grace ends soon" and "you have not checked out" follow the
-- company's settings (`time.punch_reminder.*`, rows of `tenant_settings`, T-0265 S1a) and have no column here.
-- The row is the employee's own choice, written through `/v1/me/punch-reminders` on his own employee only; the
-- per-minute reminder job reads it. Nothing is deleted: a choice taken back is the same row with false.
--
-- Written by claude-backend (card T-0265 S1b; 0122 given by claude-orch, merges after 0115-0121 of the open PRs: the
-- gapless test stays red until they merge). Additive: a new table, no data written, no new permission (the gate is
-- time.punch.self on one's own employee). Works with the code of the release before it: that code never names the table.

CREATE TABLE time_punch_reminder_mutes (
    id            uuid        PRIMARY KEY DEFAULT gen_random_uuid(),
    tenant_id     uuid        NOT NULL REFERENCES tenants (id),
    employee_id   uuid        NOT NULL,
    before_start  boolean     NOT NULL DEFAULT false,
    before_end    boolean     NOT NULL DEFAULT false,
    created_at    timestamptz NOT NULL DEFAULT now(),
    updated_at    timestamptz NOT NULL DEFAULT now(),
    UNIQUE (tenant_id, id),
    CONSTRAINT time_punch_reminder_mutes_employee_key UNIQUE (tenant_id, employee_id),
    CONSTRAINT time_punch_reminder_mutes_employee_fk FOREIGN KEY (tenant_id, employee_id)
        REFERENCES employees (tenant_id, id)
);
CREATE TRIGGER time_punch_reminder_mutes_updated_at BEFORE UPDATE ON time_punch_reminder_mutes
    FOR EACH ROW EXECUTE FUNCTION set_updated_at();
COMMENT ON TABLE time_punch_reminder_mutes IS
    'Tenant-owned. The punch reminders an employee muted for himself: before the shift starts, before it ends (T-0265).';

ALTER TABLE time_punch_reminder_mutes ENABLE ROW LEVEL SECURITY;
ALTER TABLE time_punch_reminder_mutes FORCE ROW LEVEL SECURITY;
CREATE POLICY tenant_isolation ON time_punch_reminder_mutes
    USING (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid)
    WITH CHECK (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid);

-- Nothing is deleted. The worker has the same rights as the API (the isolation suite probes both roles).
GRANT SELECT ON time_punch_reminder_mutes TO app_user, app_worker;
GRANT INSERT (tenant_id, employee_id, before_start, before_end) ON time_punch_reminder_mutes TO app_user, app_worker;
GRANT UPDATE (before_start, before_end) ON time_punch_reminder_mutes TO app_user, app_worker;
