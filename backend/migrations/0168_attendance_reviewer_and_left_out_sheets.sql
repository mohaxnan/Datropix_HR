-- 0168 — T-0288 S2b and S2c: who reviews the attendance sheet of a pay group, and a whole sheet left out of pay.
--
-- (1) payroll_pay_groups.attendance_reviewer_membership_id (S2b). A pay group with a cut-off day has its own attendance sheet (0163). The
--     company may name one member for it: he reads, corrects and confirms the sheets of this group only, beside everybody who has these
--     permissions anyway. NULL (every row of today) = nobody is named. Saved with the managers of the group, so against the same
--     `people_version` (0127). The history is the audit log.
-- (2) time_sheet_versions.left_out (S2c). "Without effect" (0039) is for a month nobody punched in. `left_out` is a version without effect
--     that somebody confirmed on purpose although there are punches: pay takes nothing from attendance for anybody on it, and a day
--     corrected later opens no difference. Opening the sheet again undoes it, as for every version. false for every row of today.
--
-- Expand only: no row changes. DEPLOY: this file, then the release. A release before S2b does not know the column of (1), and the person
-- named can do nothing there; one before S2c reads a version of (2) as one without effect and would only open differences for days corrected
-- later. So both are used once api and worker run the release.
-- ROLLBACK: (2) with no row that is true. Drop the two columns.

-- (1) ------------------------------------------------------------------------------------------------------------------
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

-- (2) ------------------------------------------------------------------------------------------------------------------
ALTER TABLE time_sheet_versions
    ADD COLUMN left_out boolean NOT NULL DEFAULT false,
    ADD CONSTRAINT time_sheet_versions_left_out CHECK (NOT left_out OR without_effect);
COMMENT ON COLUMN time_sheet_versions.left_out IS
    'The whole sheet was left out of pay on purpose although people punched (T-0288 S2c); always without effect, with its reason.';
GRANT INSERT (left_out) ON time_sheet_versions TO app_user, app_worker;
