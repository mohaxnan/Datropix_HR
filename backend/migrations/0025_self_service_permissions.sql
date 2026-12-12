-- 0025 — T-0126: employee self-service (/v1/me/*).
--
-- Catalog rows only (global, no runtime grant): the permission codes the payroll and selfservice crates check.
-- No table, no grant, no function: the self-service endpoints read through the existing module tables with the
-- grants they already have (payslips of payroll_payslips + payroll_runs, violations of discipline_violations).
-- The default roles get the codes from the code registry (access::roles default-role sync).
--
-- Written by claude-backend (card T-0126), claude-db sign-off. Additive.

INSERT INTO permissions (code, module, description)
VALUES ('payroll.payslip.read_own', 'payroll', 'View and download one''s own payslips of locked payroll runs'),
       ('selfservice.summary.read', 'selfservice', 'View one''s own employee home summary')
ON CONFLICT (code) DO NOTHING;
