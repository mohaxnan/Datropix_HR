-- 0183 — T-0236: an approval path can be taken off the list of its request type.
--
-- approval_chains + removed_at: since when the company does not want the path any more. The row stays, because the requests that were
-- sent on it name it; they carry their own steps and go on. A removed path is off (CHECK), so no new request is sent on it, and the
-- service no longer lists, changes or copies it. The path of a record (a pay group, `bound_to`) goes with its record and is never
-- removed this way (CHECK). The delete of a draft type that was never published takes its paths along as before.
--
-- No row is written. No new permission: `approvals.type.manage`. Expand only: the release before shows a removed path as one that is
-- switched off; switching it on there is refused by the CHECK.
--
-- DEPLOY: the CHECK reads approval_chains once under a short exclusive lock; the table holds a handful of rows per company.
--
-- Written by claude-backend (card T-0236; 0183 given by claude-orch), claude-db sign-off pending.

ALTER TABLE approval_chains
    ADD COLUMN removed_at timestamptz,
    ADD CONSTRAINT approval_chains_removed_is_off CHECK (removed_at IS NULL OR (NOT active AND bound_to IS NULL));
COMMENT ON COLUMN approval_chains.removed_at IS
    'Taken off the list of its type; kept because requests name it. Off for good (T-0236).';
GRANT UPDATE (removed_at) ON approval_chains TO app_user;
