-- 0186 — T-0299: a company deletes a rule of its violation table that it added and never used.
--
-- Only the right to delete a row, for app_user; app_worker deletes none. The policy tenant_isolation of 0022 holds for DELETE too.
-- Which rule may go is the service's answer: one the company added (never one of the schedule of the law) that no violation and
-- no report names. It locks the row first, and whoever records or reports a violation holds the row of its rule (KEY SHARE) until
-- his commit, so a rule is not deleted while one is written. The number of a deleted rule is not given again (counter of 0182).
--
-- Expand only: no row changes. The release before this one deletes nothing.
-- ROLLBACK: REVOKE DELETE ON discipline_violation_types FROM app_user;
--
-- Written by claude-backend (card T-0299; 0186 given by claude-orch), after 0182.

GRANT DELETE ON discipline_violation_types TO app_user;
