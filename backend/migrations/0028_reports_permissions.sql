-- 0028 — T-0129: the permission codes of the reports module (Phase 4 "Reports & analytics").
--
-- Reports are read-only queries over the existing tables, through the public read functions of each
-- module; no table, column or index is needed (the filters use existing indexes: employees by legal
-- entity / org unit, leave_requests by employee, loans by employee, discipline_violations by employee).
-- The default roles get these codes from the reports crate's PermissionDef list (roles::sync_system_roles);
-- payroll / eos / loans / discipline reports also check the module's own read permission in code.
--
-- Written by claude-backend (card T-0129). Additive.

-- Permission catalog (global, no runtime grant): the codes the reports crate checks.
INSERT INTO permissions (code, module, description)
VALUES ('reports.headcount.read', 'reports', 'View and export the headcount report of the people in scope'),
       ('reports.attendance.read', 'reports', 'View and export the attendance summary report of the people in scope'),
       ('reports.leave.read', 'reports', 'View and export the leave balances and usage report of the people in scope'),
       ('reports.payroll.read', 'reports', 'View and export the payroll summary report of a run (also needs payroll.run.read)'),
       ('reports.documents.read', 'reports', 'View and export the expiring documents and contracts report of the people in scope'),
       ('reports.eos.read', 'reports', 'View and export the end-of-service liability report (also needs eos.settlement.read)'),
       ('reports.loans.read', 'reports', 'View and export the outstanding loans report (also needs loans.loan.read)'),
       ('reports.discipline.read', 'reports', 'View and export the discipline summary report (also needs discipline.violation.read)')
ON CONFLICT (code) DO NOTHING;
