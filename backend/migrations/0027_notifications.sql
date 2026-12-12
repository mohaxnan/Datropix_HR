-- T-0130 · In-app notifications + proactive alerts (module `alerts`, layer 2).
--   notifications   one row per (recipient, event): what happened to which record, for whom, read or not.
-- Tenant-owned and follows the 0015 pattern: tenant_id NOT NULL + FK, UNIQUE (tenant_id, id), composite FK to the
-- recipient's membership, ENABLE + FORCE RLS, policy tenant_isolation, column grants. app_user and app_worker get
-- the same rights (events are written by API requests AND by jobs; the reader marks read as app_user).
-- NO TEXT IS STORED: a row holds a kind code, an entity reference and a few ids / codes / dates (`params`); the UI
-- renders the Arabic / English sentence and reads names live. Never an IBAN, an amount, a name or a document number.

CREATE TABLE notifications (
    id                       uuid        PRIMARY KEY DEFAULT gen_random_uuid(),
    tenant_id                uuid        NOT NULL REFERENCES tenants (id),
    recipient_membership_id  uuid        NOT NULL,
    kind                     text        NOT NULL CHECK (kind ~ '^[A-Z][A-Z0-9_]{0,40}$'),
    entity_type              text        NOT NULL CHECK (entity_type ~ '^[A-Z][A-Z0-9_]{0,40}$'),
    entity_id                uuid        NOT NULL,
    -- The employee the event is about, when there is one (the UI shows his name, read live). No FK: a
    -- notification outlives nothing it points to, and the name lookup simply finds no employee.
    employee_id              uuid,
    -- Codes, dates and small integers only (shape checked by the alerts crate); at most 1 KiB.
    params                   jsonb       NOT NULL DEFAULT '{}'::jsonb
                                         CHECK (jsonb_typeof(params) = 'object' AND octet_length(params::text) <= 1024),
    -- One notification per recipient and event: re-running a job or re-delivering an event adds nothing.
    dedupe_key               text        NOT NULL CHECK (dedupe_key ~ '^[A-Za-z0-9_:.-]{1,200}$'),
    read_at                  timestamptz,
    created_at               timestamptz NOT NULL DEFAULT now(),
    UNIQUE (tenant_id, id),
    UNIQUE (tenant_id, recipient_membership_id, dedupe_key),
    CONSTRAINT notifications_recipient_fk FOREIGN KEY (tenant_id, recipient_membership_id)
        REFERENCES user_memberships (tenant_id, id)
);
-- The list: unread first, newest first (cursor on (unread, created_at, id)).
CREATE INDEX notifications_inbox
    ON notifications (tenant_id, recipient_membership_id, (read_at IS NULL) DESC, created_at DESC, id DESC);
-- The unread counter.
CREATE INDEX notifications_unread
    ON notifications (tenant_id, recipient_membership_id) WHERE read_at IS NULL;
COMMENT ON TABLE notifications IS
    'Tenant-owned. In-app notifications per user: kind + entity reference + minimal params, no text (T-0130).';

ALTER TABLE notifications ENABLE ROW LEVEL SECURITY;
ALTER TABLE notifications FORCE ROW LEVEL SECURITY;
CREATE POLICY tenant_isolation ON notifications
    USING (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid)
    WITH CHECK (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid);

-- Written once, never changed except the read mark; never deleted by the runtime roles.
GRANT SELECT ON notifications TO app_user, app_worker;
GRANT INSERT (tenant_id, recipient_membership_id, kind, entity_type, entity_id, employee_id, params, dedupe_key)
    ON notifications TO app_user, app_worker;
GRANT UPDATE (read_at) ON notifications TO app_user, app_worker;

-- Permission catalog (global, no runtime grant): the code the alerts crate uses to pick HR recipients, and the
-- gate of one's own notifications (every default role; refuses a member without a role or a suspended one).
INSERT INTO permissions (code, module, description)
VALUES ('alerts.hr_alert.receive', 'alerts',
        'Receive HR alerts (expiring documents, contract / probation ends, custody, bank account changes) for the people in scope'),
       ('alerts.notification.read_own', 'alerts', 'Read and mark your own in-app notifications')
ON CONFLICT (code) DO NOTHING;
