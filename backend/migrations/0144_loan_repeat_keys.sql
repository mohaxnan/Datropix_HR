-- 0144 — T-0279 S3: a loan request or an early payment that is sent twice is stored once.
--
-- loans and loan_payments each get two columns:
--   idempotency_key   a UUID the client makes once per opened form and sends again with every retry. NULL = sent without one.
--   request_hash      SHA-256 of what was sent with it, so the same key with other content is refused (crate loans::repeat).
-- The key is unique per company in each table, so one action never meets the key of another. Same pattern as 0079 (punches).
--
-- No existing row changes: both columns are NULL there. Expand only: the release before this one writes neither and goes on.
-- Nobody gets an UPDATE: a key never moves. No new table, no new permission. Rollback: drop the indexes and the columns.
--
-- Written by claude-backend (card T-0279; 0144 given by claude-orch: 0142 and 0143 belong to open branches, so the gapless test stays
-- red until they merge). The claude-db sign-off and the sha256 of this file are in AREA.md.

ALTER TABLE loans
    ADD COLUMN idempotency_key uuid,
    ADD COLUMN request_hash    bytea,
    ADD CONSTRAINT loans_idempotency_check CHECK (
        (idempotency_key IS NULL) = (request_hash IS NULL) AND (request_hash IS NULL OR octet_length(request_hash) = 32));
CREATE UNIQUE INDEX loans_idempotency ON loans (tenant_id, idempotency_key) WHERE idempotency_key IS NOT NULL;
COMMENT ON COLUMN loans.idempotency_key IS
    'Made by the client per opened form; the same key is one request (T-0279). NULL = sent without one.';
COMMENT ON COLUMN loans.request_hash IS 'SHA-256 of the request sent with idempotency_key; never returned, never logged (T-0279).';

ALTER TABLE loan_payments
    ADD COLUMN idempotency_key uuid,
    ADD COLUMN request_hash    bytea,
    ADD CONSTRAINT loan_payments_idempotency_check CHECK (
        (idempotency_key IS NULL) = (request_hash IS NULL) AND (request_hash IS NULL OR octet_length(request_hash) = 32));
CREATE UNIQUE INDEX loan_payments_idempotency ON loan_payments (tenant_id, idempotency_key) WHERE idempotency_key IS NOT NULL;
COMMENT ON COLUMN loan_payments.idempotency_key IS
    'Made by the client per opened form; the same key is one payment (T-0279). NULL = sent without one.';
COMMENT ON COLUMN loan_payments.request_hash IS 'SHA-256 of the payment sent with idempotency_key; never returned, never logged (T-0279).';

GRANT INSERT (idempotency_key, request_hash) ON loans TO app_user, app_worker;
GRANT INSERT (idempotency_key, request_hash) ON loan_payments TO app_user, app_worker;
