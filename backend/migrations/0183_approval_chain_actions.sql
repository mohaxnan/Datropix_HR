-- 0183 — T-0236: an approval path can be taken off the list of its request type, and can tell people after the approval.
--
-- (1) approval_chains + removed_at: since when the company does not want the path any more. The row stays, because the requests that
--     were sent on it name it; they carry their own steps and go on. A removed path is off (CHECK), so no new request is sent on it,
--     and the service no longer lists, changes or copies it. The path of a record (a pay group, `bound_to`) goes with its record and is
--     never removed this way (CHECK). The delete of a draft type that was never published takes its paths along as before.
-- (2) approval_chains + after_actions: the notices and e-mails of a path, in order (at most 10; the shape is checked by the service).
--     They may hold a text that the company wrote for them.
--     approval_requests + after_actions: the copy a request takes when it is approved; NULL = none. A later change of the path changes
--     neither who is told nor the text somebody has read.
-- (3) notifications + mail_asked: an e-mail was asked for, so it is mailed also when the company does not mail its kind. Only with a
--     notice that may be mailed at all (CHECK against in_app_only). Still no text in this table (0028).
--
-- No row is written. No new permission: `approvals.type.manage`. Expand only: the release before shows a removed path as one that is
-- switched off; switching it on there is refused by the CHECK. It does not run the actions and does not mail for (3).
--
-- DEPLOY: adding a column with a constant default rewrites no table. The CHECKs of (1) and (2) read approval_chains once, a handful of
-- rows per company. The CHECKs on approval_requests and notifications are added NOT VALID and validated after, as in 0072.
--
-- Written by claude-backend (card T-0236; 0183 given by claude-orch), claude-db sign-off pending.

-- (1) ---------------------------------------------------------------------------------------------------------------

ALTER TABLE approval_chains
    ADD COLUMN removed_at timestamptz,
    ADD CONSTRAINT approval_chains_removed_is_off CHECK (removed_at IS NULL OR (NOT active AND bound_to IS NULL));
COMMENT ON COLUMN approval_chains.removed_at IS
    'Taken off the list of its type; kept because requests name it. Off for good (T-0236).';
GRANT UPDATE (removed_at) ON approval_chains TO app_user;

-- (2) ---------------------------------------------------------------------------------------------------------------

ALTER TABLE approval_chains
    ADD COLUMN after_actions jsonb NOT NULL DEFAULT '[]'::jsonb,
    ADD CONSTRAINT approval_chains_after_actions_list CHECK (
        CASE WHEN jsonb_typeof(after_actions) = 'array' THEN jsonb_array_length(after_actions) <= 10 ELSE false END);
COMMENT ON COLUMN approval_chains.after_actions IS
    'Notices and e-mails after the approval, in order: kind, to whom, text of the company (T-0236).';
GRANT INSERT (after_actions), UPDATE (after_actions) ON approval_chains TO app_user, app_worker;

ALTER TABLE approval_requests
    ADD COLUMN after_actions jsonb,
    ADD CONSTRAINT approval_requests_after_actions_list CHECK (
        after_actions IS NULL OR (status = 'APPROVED' AND jsonb_typeof(after_actions) = 'array')) NOT VALID;
ALTER TABLE approval_requests VALIDATE CONSTRAINT approval_requests_after_actions_list;
COMMENT ON COLUMN approval_requests.after_actions IS
    'The actions of its path as they were at the approval; NULL = none (T-0236).';
GRANT UPDATE (after_actions) ON approval_requests TO app_user, app_worker;

-- (3) ---------------------------------------------------------------------------------------------------------------

ALTER TABLE notifications
    ADD COLUMN mail_asked boolean NOT NULL DEFAULT false,
    ADD CONSTRAINT notifications_mail_asked_may_be_mailed CHECK (NOT (mail_asked AND in_app_only)) NOT VALID;
ALTER TABLE notifications VALIDATE CONSTRAINT notifications_mail_asked_may_be_mailed;
COMMENT ON COLUMN notifications.mail_asked IS
    'An e-mail was asked for: mailed also when the company does not mail its kind (T-0236).';
GRANT INSERT (mail_asked), UPDATE (mail_asked) ON notifications TO app_user, app_worker;
