-- 0052 — T-0206 slice 3: the approver is away.
--
-- One catalog row (global, no runtime grant): the right to give a waiting approval step to another person or to decide it
-- in the approver's place. No table, column, grant or function: both acts are rows of approval_history (DELEGATE and
-- APPROVE / REJECT / RETURN with on_behalf_of_membership_id and a reason code) and of audit_events, as they are.
-- The default roles get the code from the code registry (access::roles default-role sync): owner and HR admin.
--
-- Written by claude-backend (card T-0206; 0052 given by claude-orch; 0049 = T-0154 B2, 0050 = T-0208, 0051 = T-0207), claude-db sign-off pending. Additive.

INSERT INTO permissions (code, module, description)
VALUES ('approvals.request.act_for', 'approvals',
        'Give a waiting approval step to another person or decide it in the approver''s place')
ON CONFLICT (code) DO NOTHING;
