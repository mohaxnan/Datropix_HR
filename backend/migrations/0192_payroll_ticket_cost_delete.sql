-- 0192 — T-0290: the cost of a ticket can be emptied again.
--
-- Only the right to delete a row of payroll_ticket_costs, for app_user; app_worker deletes none. No row = no cost was written, which is
-- not a cost of 0 (0133). The policy tenant_isolation of 0133 holds for DELETE too. The service deletes under the lock of the company's
-- ticket policy, raises its version and writes the old amount into the audit. An approved ticket request keeps its amount and its terms
-- in its own row (0175); nothing refers to a cost.
--
-- Expand only: no row changes. The release before this one deletes nothing and reads a missing row as no cost already.
-- ROLLBACK: REVOKE DELETE ON payroll_ticket_costs FROM app_user;
--
-- Written by claude-backend (card T-0290; 0192 given by claude-orch), after 0133. Merges after 0190 and 0191.

GRANT DELETE ON payroll_ticket_costs TO app_user;
