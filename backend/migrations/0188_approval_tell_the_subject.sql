-- 0188 — T-0236: the switches "tell the person the request is about" begin to count; whoever was told so far stays told.
--
-- Until now he was told of every approval and every refusal, whatever `approval_request_types.after_approval` said. A type whose
-- settings were saved once holds `false` for both switches, mostly because the page showed them so, not because somebody chose it.
-- From this release on the server follows them, so every stored row says true once. A type without stored settings (NULL) needs
-- nothing: the server reads a missing value as true. A company that wants silence says so afterwards.
--
-- Nothing else of the row changes, `updated_at` neither: no person edited the type. Expand only: the release before reads the same
-- keys and does not follow them. Rollback: none needed.
--
-- Written by claude-backend (card T-0236; 0188 given by claude-orch), sign-off pending.

-- FORCE RLS would hide every row from the migrator; restored in this transaction (pattern of 0033 and 0130).
ALTER TABLE approval_request_types NO FORCE ROW LEVEL SECURITY;
ALTER TABLE approval_request_types DISABLE TRIGGER approval_request_types_set_updated_at;
UPDATE approval_request_types
SET after_approval = after_approval || '{"notify_subject_on_approve": true, "notify_subject_on_reject": true}'::jsonb
WHERE after_approval IS NOT NULL;
ALTER TABLE approval_request_types ENABLE TRIGGER approval_request_types_set_updated_at;
ALTER TABLE approval_request_types FORCE ROW LEVEL SECURITY;
