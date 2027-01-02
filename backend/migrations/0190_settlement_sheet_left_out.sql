-- 0190 — T-0326: the attendance sheet of a settlement has two ways out, and the system can ask for it.
--
-- eos_settlement_sheets gets
--   by_system   the system asked, because the company wants a sheet for every final settlement. `asked_by_membership_id` is then the one
--               whose change made it ask, and may be NULL when nobody is known.
--   first_day   the first day of the sheet, kept when it is decided.
--   left_out    sums of a dismissed sheet: days, absences, minutes. No punch, no kind of leave and no amount. It stands under RLS and is
--               never logged.
-- A dismissal now has `last_day` and `days` as a confirmation has: the settlement goes on without these days. A dismissal from before
-- has neither: it keeps its meaning ("not now"), stops what it stopped and may be asked for again. No stored row changes.
-- The CHECK `eos_settlement_sheets_confirmed` of 0170 (its only definition so far) is replaced. Triggers, policy and RLS stay: one
-- waits per settlement, a decided row never changes.
--
-- GRANTS: app_user inserts `by_system` and updates `first_day`, `left_out`. app_worker may INSERT a request: the job that asks for the
-- sheets of the waiting drafts when a company turns the condition on. It decides none: no UPDATE, no DELETE.
--
-- OLD RELEASE, while both run: it writes neither column, and its own dismissal (no days) is allowed. It takes every dismissal for "not
-- now": a settlement whose sheet was left out stays stopped there. It cannot read a request without `asked_by_membership_id`; only the
-- job writes one, for a settlement whose maker is not known. A settlement calculated by this release can have the month state LEFT_OUT,
-- which the old one cannot read: API and worker go out together, as always.
-- ROLLBACK of the service: the columns stay and are read by nobody. The old CHECK cannot come back while dismissals with days exist.
--
-- DEPLOY: short ACCESS EXCLUSIVE on `eos_settlement_sheets` (small: some rows per leaver). No rewrite: the default is a constant. Each
-- CHECK is added NOT VALID and validated after.
--
-- Written by claude-backend (card T-0326; 0190 given by claude-orch), sign-off pending.

ALTER TABLE eos_settlement_sheets
    ADD COLUMN by_system boolean NOT NULL DEFAULT false,
    ADD COLUMN first_day date,
    ADD COLUMN left_out  jsonb,
    ALTER COLUMN asked_by_membership_id DROP NOT NULL,
    DROP CONSTRAINT eos_settlement_sheets_confirmed,
    ADD CONSTRAINT eos_settlement_sheets_confirmed CHECK (
        (last_day IS NULL) = (days IS NULL)
        AND CASE state WHEN 'CONFIRMED' THEN last_day IS NOT NULL WHEN 'PENDING' THEN last_day IS NULL ELSE true END) NOT VALID,
    ADD CONSTRAINT eos_settlement_sheets_first_day CHECK (
        first_day IS NULL OR (last_day IS NOT NULL AND first_day <= last_day)) NOT VALID,
    ADD CONSTRAINT eos_settlement_sheets_left_out CHECK (
        (left_out IS NOT NULL) = (state = 'DISMISSED' AND last_day IS NOT NULL)
        AND (left_out IS NULL OR jsonb_typeof(left_out) = 'object')) NOT VALID,
    ADD CONSTRAINT eos_settlement_sheets_asked_by CHECK (by_system OR asked_by_membership_id IS NOT NULL) NOT VALID;
ALTER TABLE eos_settlement_sheets
    VALIDATE CONSTRAINT eos_settlement_sheets_confirmed,
    VALIDATE CONSTRAINT eos_settlement_sheets_first_day,
    VALIDATE CONSTRAINT eos_settlement_sheets_left_out,
    VALIDATE CONSTRAINT eos_settlement_sheets_asked_by;

-- Sheets that wait or were decided, the one asked for last first: the list of them.
CREATE INDEX eos_settlement_sheets_listed ON eos_settlement_sheets (tenant_id, asked_at DESC, id DESC);

GRANT INSERT (by_system) ON eos_settlement_sheets TO app_user;
GRANT UPDATE (first_day, left_out) ON eos_settlement_sheets TO app_user;
GRANT INSERT (tenant_id, settlement_id, asked_by_membership_id, by_system) ON eos_settlement_sheets TO app_worker;
