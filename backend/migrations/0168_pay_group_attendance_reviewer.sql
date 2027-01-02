-- 0168 — T-0288 S2b: who reviews the attendance sheet of a pay group.
--
-- A pay group with a cut-off day has its own attendance sheet (0163). The company may name one member for it: he reads, corrects and
-- confirms the sheets of this group only, beside everybody who has these permissions anyway. NULL (every row of today) = nobody is
-- named. Saved with the managers of the group, so against the same `people_version` (0127). The history is the audit log.
--
-- Expand only: no row changes. The release before this one does not know the column, and the person named can do nothing there.
-- ROLLBACK: drop the column.
ALTER TABLE payroll_pay_groups
    ADD COLUMN attendance_reviewer_membership_id uuid,
    ADD CONSTRAINT payroll_pay_groups_attendance_reviewer_fk FOREIGN KEY (tenant_id, attendance_reviewer_membership_id)
        REFERENCES user_memberships (tenant_id, id);
COMMENT ON COLUMN payroll_pay_groups.attendance_reviewer_membership_id IS
    'The member who reviews and confirms the attendance sheets of this group, beside whoever has the permission (T-0288 S2b); NULL = nobody is named.';
-- The permission check: the groups of one member.
CREATE INDEX payroll_pay_groups_attendance_reviewer ON payroll_pay_groups (tenant_id, attendance_reviewer_membership_id)
    WHERE attendance_reviewer_membership_id IS NOT NULL;
GRANT UPDATE (attendance_reviewer_membership_id) ON payroll_pay_groups TO app_user;
