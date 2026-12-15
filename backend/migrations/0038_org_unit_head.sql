-- 0038 — T-0171: the head of an org unit (approval step DEPARTMENT_HEAD).
--
-- org_units.head_employee_id  the employee who heads the unit; NULL = none. The composite FK keeps him in the SAME
--                             company (the pair (tenant_id, id) must exist), whatever the application sends.
-- org_units.head_since        civil date since when he heads it; set exactly when the head is set.
-- Both columns are nullable without a default, so existing units simply have no head (no UPDATE, no rewrite) and the
-- code of the previous release keeps working. Who headed a unit before is in `audit_events`.
-- The table already has RLS + FORCE (0015); runtime roles get UPDATE on the two columns only (a new unit starts
-- without a head, so no INSERT grant). Whether the head can approve today (active, has a user) is read when a step
-- becomes active: a person who leaves is not removed here.

ALTER TABLE org_units
    ADD COLUMN head_employee_id uuid,
    ADD COLUMN head_since       date,
    ADD CONSTRAINT org_units_head_since_check
        CHECK ((head_employee_id IS NULL) = (head_since IS NULL)),
    ADD CONSTRAINT org_units_head_employee_fk
        FOREIGN KEY (tenant_id, head_employee_id) REFERENCES employees (tenant_id, id);

CREATE INDEX org_units_head_employee ON org_units (tenant_id, head_employee_id)
    WHERE head_employee_id IS NOT NULL;

COMMENT ON COLUMN org_units.head_employee_id IS
    'Head of the unit: an employee of the same company (composite FK); NULL = none (T-0171).';
COMMENT ON COLUMN org_units.head_since IS 'Civil date since when head_employee_id heads the unit.';

GRANT UPDATE (head_employee_id, head_since) ON org_units TO app_user, app_worker;
