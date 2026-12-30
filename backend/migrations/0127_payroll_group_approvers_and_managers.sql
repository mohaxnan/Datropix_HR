-- 0127 — T-0250 S3 / T-0280: a pay group has its own approvers for its runs, and its own payroll managers.
--
-- (1) payroll_pay_groups + own_approval, approval_chain_id, people_version
--       own_approval       true = the runs of this group are approved by the group's own chain; false (every row from
--                          before) = the company's payroll approval path, as today. Never "no approval".
--       approval_chain_id  the group's own chain; NULL = nobody is named. Kept while the switch is off.
--       people_version     one more with every change of the group's approvers or managers (two people saving at once).
-- (2) approval_chains + bound_to: the record a chain belongs to (here: the pay group). A bound chain is chosen only by the
--       module that names it, never by the priority selection of its type: it is always `active = false` (CHECK), which is
--       also what makes the release before this one pass it over. One chain per type and record; `bound_to` never changes
--       (no UPDATE grant).
-- (3) payroll_pay_group_managers (new): a member with one role in one pay group. What a role may do is code
--       (`payroll::group_rights`), and it counts for the runs of this group only.
--
-- Expand only: no row is written or changed, and with no row here everything reads as before. The release before it sends
-- every run on the company's path and knows no manager of a group: the page is used once api and worker both run this
-- release. No new permission. payroll_runs is not touched; payroll_pay_groups is locked before approval_chains, the order
-- in which sending a run reads them.
--
-- Written by claude-backend (cards T-0250 S3, T-0280; 0127 given by claude-orch), claude-db sign-off pending.

-- (1) and (2) -------------------------------------------------------------------------------------------------------

ALTER TABLE payroll_pay_groups
    ADD COLUMN own_approval      boolean NOT NULL DEFAULT false,
    ADD COLUMN approval_chain_id uuid,
    ADD COLUMN people_version    integer NOT NULL DEFAULT 1
        CONSTRAINT payroll_pay_groups_people_version CHECK (people_version >= 1),
    ADD CONSTRAINT payroll_pay_groups_own_approval CHECK (NOT own_approval OR approval_chain_id IS NOT NULL);

ALTER TABLE approval_chains
    ADD COLUMN bound_to uuid,
    ADD CONSTRAINT approval_chains_bound_inactive CHECK (bound_to IS NULL OR NOT active);
CREATE UNIQUE INDEX approval_chains_bound_to ON approval_chains (tenant_id, request_type_id, bound_to)
    WHERE bound_to IS NOT NULL;
COMMENT ON COLUMN approval_chains.bound_to IS
    'The record the chain belongs to (a pay group): chosen only by the module that names it (T-0250). NULL = a path of the '
    'request type, chosen by priority and condition. Never changes.';
GRANT INSERT (bound_to) ON approval_chains TO app_user, app_worker;

ALTER TABLE payroll_pay_groups
    ADD CONSTRAINT payroll_pay_groups_approval_chain_fk FOREIGN KEY (tenant_id, approval_chain_id)
        REFERENCES approval_chains (tenant_id, id);
COMMENT ON COLUMN payroll_pay_groups.own_approval IS
    'The runs of this group are approved by its own chain; false = the company''s payroll approval path (T-0250).';
GRANT UPDATE (own_approval, approval_chain_id, people_version) ON payroll_pay_groups TO app_user, app_worker;

-- (3) ---------------------------------------------------------------------------------------------------------------

CREATE TABLE payroll_pay_group_managers (
    id                       uuid        PRIMARY KEY DEFAULT gen_random_uuid(),
    tenant_id                uuid        NOT NULL REFERENCES tenants (id),
    pay_group_id             uuid        NOT NULL,
    membership_id            uuid        NOT NULL,
    role                     text        NOT NULL CONSTRAINT payroll_pay_group_managers_role
        CHECK (role IN ('PAYROLL_ADMIN', 'RUN_EXECUTOR', 'RUN_VIEWER', 'PAYROLL_ACCOUNTANT', 'PAYMENT_OFFICER')),
    created_by_membership_id uuid        NOT NULL,
    created_at               timestamptz NOT NULL DEFAULT now(),
    UNIQUE (tenant_id, id),
    -- One role for a member in a group; other roles in other groups. Also the index of the list of a group.
    CONSTRAINT payroll_pay_group_managers_member UNIQUE (tenant_id, pay_group_id, membership_id),
    CONSTRAINT payroll_pay_group_managers_group_fk FOREIGN KEY (tenant_id, pay_group_id)
        REFERENCES payroll_pay_groups (tenant_id, id),
    CONSTRAINT payroll_pay_group_managers_membership_fk FOREIGN KEY (tenant_id, membership_id)
        REFERENCES user_memberships (tenant_id, id),
    CONSTRAINT payroll_pay_group_managers_created_by_fk FOREIGN KEY (tenant_id, created_by_membership_id)
        REFERENCES user_memberships (tenant_id, id)
);
-- The permission check: every group of one member.
CREATE INDEX payroll_pay_group_managers_membership_idx ON payroll_pay_group_managers (tenant_id, membership_id);
COMMENT ON TABLE payroll_pay_group_managers IS
    'Tenant-owned. Payroll managers of a pay group, each with a role that counts for the runs of that group only (T-0250).';

ALTER TABLE payroll_pay_group_managers ENABLE ROW LEVEL SECURITY;
ALTER TABLE payroll_pay_group_managers FORCE ROW LEVEL SECURITY;
CREATE POLICY tenant_isolation ON payroll_pay_group_managers
    USING (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid)
    WITH CHECK (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid);

-- The history of a change is the audit log. A row is never changed: a new role is a new row. Both runtime roles get the same
-- rights, as for the other payroll tables (ADR-0002 A1.2); the worker only reads them, for the runs it calculates and sends.
GRANT SELECT, DELETE ON payroll_pay_group_managers TO app_user, app_worker;
GRANT INSERT (tenant_id, pay_group_id, membership_id, role, created_by_membership_id) ON payroll_pay_group_managers
    TO app_user, app_worker;
