-- T-0119 · Today board v1: the alert rows of the `today` crate.
--   today_alerts          one alert per (kind, subject, threshold): written by the daily job `today.alerts.generate`
--   today_alert_receipts  per user: read / dismissed state of an alert
-- Both tables are tenant-owned and follow the 0015 pattern: tenant_id NOT NULL + FK, UNIQUE (tenant_id, id),
-- composite FKs, ENABLE + FORCE RLS, policy tenant_isolation, column grants. app_user and app_worker get the
-- same rights (the job runs as app_worker; the api marks read / dismissed as app_user).
-- An alert holds ids, codes and dates only — no names, no document numbers (the board reads names live).

-- today_alerts ----------------------------------------------------------------------------------

CREATE TABLE today_alerts (
    id              uuid        PRIMARY KEY DEFAULT gen_random_uuid(),
    tenant_id       uuid        NOT NULL REFERENCES tenants (id),
    kind            text        NOT NULL CHECK (kind IN
                                    ('DOCUMENT_EXPIRING', 'CONTRACT_ENDING', 'PROBATION_ENDING', 'APPROVAL_OVERDUE')),
    -- The bucket reached: 90 / 60 / 30 / 7 days before the date, 0 = the date has passed.
    threshold_days  integer     NOT NULL CHECK (threshold_days BETWEEN 0 AND 366),
    -- The employee the alert is about; NULL only for an overdue approval whose subject is not an employee.
    employee_id     uuid,
    -- The record the alert is about (identity document, contract, approval request). No FK: the job
    -- deletes the alert when its record is gone or changed.
    subject_id      uuid        NOT NULL,
    -- DOCUMENT_EXPIRING: the document type code; NULL otherwise.
    detail_code     text        CHECK (detail_code ~ '^[A-Z][A-Z0-9_]{0,40}$'),
    -- Expiry / contract end / probation end / approval step due date (Saudi civil date).
    due_date        date        NOT NULL,
    created_at      timestamptz NOT NULL DEFAULT now(),
    UNIQUE (tenant_id, id),
    UNIQUE (tenant_id, kind, subject_id, threshold_days),
    CONSTRAINT today_alerts_employee_fk FOREIGN KEY (tenant_id, employee_id) REFERENCES employees (tenant_id, id)
);
CREATE INDEX today_alerts_due ON today_alerts (tenant_id, due_date, id);
CREATE INDEX today_alerts_employee ON today_alerts (tenant_id, employee_id);
COMMENT ON TABLE today_alerts IS
    'Tenant-owned. Today-board alerts (expiring documents, contract / probation end, overdue approvals), T-0119.';

-- today_alert_receipts --------------------------------------------------------------------------

CREATE TABLE today_alert_receipts (
    id             uuid        PRIMARY KEY DEFAULT gen_random_uuid(),
    tenant_id      uuid        NOT NULL REFERENCES tenants (id),
    alert_id       uuid        NOT NULL,
    membership_id  uuid        NOT NULL,
    read_at        timestamptz,
    dismissed_at   timestamptz,
    created_at     timestamptz NOT NULL DEFAULT now(),
    updated_at     timestamptz NOT NULL DEFAULT now(),
    UNIQUE (tenant_id, id),
    UNIQUE (tenant_id, alert_id, membership_id),
    CHECK (read_at IS NOT NULL OR dismissed_at IS NOT NULL),
    -- A receipt goes with its alert (the job removes alerts that no longer apply).
    CONSTRAINT today_alert_receipts_alert_fk FOREIGN KEY (tenant_id, alert_id)
        REFERENCES today_alerts (tenant_id, id) ON DELETE CASCADE,
    CONSTRAINT today_alert_receipts_membership_fk FOREIGN KEY (tenant_id, membership_id)
        REFERENCES user_memberships (tenant_id, id)
);
CREATE INDEX today_alert_receipts_membership ON today_alert_receipts (tenant_id, membership_id);
CREATE TRIGGER today_alert_receipts_updated_at BEFORE UPDATE ON today_alert_receipts
    FOR EACH ROW EXECUTE FUNCTION set_updated_at();
COMMENT ON TABLE today_alert_receipts IS 'Tenant-owned. Read / dismissed state of a today-board alert per user (T-0119).';

-- RLS -------------------------------------------------------------------------------------------

ALTER TABLE today_alerts ENABLE ROW LEVEL SECURITY;
ALTER TABLE today_alerts FORCE ROW LEVEL SECURITY;
CREATE POLICY tenant_isolation ON today_alerts
    USING (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid)
    WITH CHECK (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid);

ALTER TABLE today_alert_receipts ENABLE ROW LEVEL SECURITY;
ALTER TABLE today_alert_receipts FORCE ROW LEVEL SECURITY;
CREATE POLICY tenant_isolation ON today_alert_receipts
    USING (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid)
    WITH CHECK (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid);

-- Grants ----------------------------------------------------------------------------------------
-- Alerts are written and removed by the job only (never updated). Receipts are created and updated by the user.

GRANT SELECT ON today_alerts, today_alert_receipts TO app_user, app_worker;
GRANT INSERT (tenant_id, kind, threshold_days, employee_id, subject_id, detail_code, due_date)
    ON today_alerts TO app_user, app_worker;
GRANT DELETE ON today_alerts TO app_user, app_worker;
GRANT INSERT (tenant_id, alert_id, membership_id, read_at, dismissed_at) ON today_alert_receipts TO app_user, app_worker;
GRANT UPDATE (read_at, dismissed_at) ON today_alert_receipts TO app_user, app_worker;

-- Permission catalog (global, no runtime grant): the code the today crate checks.
INSERT INTO permissions (code, module, description)
VALUES ('today.board.read', 'today', 'View the Today board and its alerts for the people in scope')
ON CONFLICT (code) DO NOTHING;
