-- 0041 — T-0180: HR types any name for a one-off addition or deduction, and the company remembers it.
--
-- (1) payroll_entry_names (new): the remembered names of a company. `code` is the stable line code of the name, given by
--     the database and never sent by a client (no INSERT grant on it): `NAME_` + 16 random hex digits. Payslip lines,
--     the month comparison and the reports group by code, so two names never share a line. `match_key` is the name
--     without spelling differences (payroll::entry_names::match_key); it is unique per company and kind, so two people
--     who type the same new name at once get one row. An addition and a deduction of the same name are two names.
--     Rows are never deleted; only an English name that was still missing is filled in later.
-- (2) payroll_run_entries + name_ar, name_en: the name as saved with the entry (NULL for a listed type and overtime).
--     payroll_payslips needs no column: `lines` is jsonb and a named line carries `name_ar` / `name_en`, frozen with the
--     payslip. Old rows have neither and read as before.
-- (3) payroll_run_entries + idempotency_key: made by the client for one opened form. The same key is one entry, so a save
--     that is sent again after a lost answer is not stored twice (q406-1). Optional: NULL for older clients and rows.
-- (4) payroll_runs + deleted_entry_keys: the keys of entries that were deleted, so that a late repeat of such a save is
--     refused and the item does not come back (q412-1).
-- Only the api (app_user) writes any of this (q412-2). app_worker reads; its one write right is the INSERT columns that the
-- isolation suite's foreign-key probe uses (sql7 runs every probe as both runtime roles). No worker code uses it.
--
-- Additive: the code of the release before keeps working on this schema.
-- Written by claude-backend (card T-0180; 0041 reserved by claude-orch, 0038–0040 belong to other cards in flight).

CREATE TABLE payroll_entry_names (
    id                        uuid        PRIMARY KEY DEFAULT gen_random_uuid(),
    tenant_id                 uuid        NOT NULL REFERENCES tenants (id),
    kind                      text        NOT NULL CHECK (kind IN ('ADDITION', 'DEDUCTION')),
    code                      text        NOT NULL
                                          DEFAULT 'NAME_' || upper(left(replace(gen_random_uuid()::text, '-', ''), 16))
                                          CHECK (code ~ '^NAME_[0-9A-F]{16}$'),
    name_ar                   text        NOT NULL CHECK (char_length(name_ar) BETWEEN 1 AND 60),
    -- NULL: no English name, the Arabic one is shown everywhere.
    name_en                   text        CHECK (char_length(name_en) BETWEEN 1 AND 60),
    match_key                 text        NOT NULL CHECK (char_length(match_key) BETWEEN 1 AND 1200),
    -- The same for `name_en`, for the suggestions only (not unique); empty without an English name.
    match_key_en              text        NOT NULL DEFAULT '' CHECK (char_length(match_key_en) <= 1200),
    created_by_membership_id  uuid,
    created_at                timestamptz NOT NULL DEFAULT now(),
    UNIQUE (tenant_id, id),
    CONSTRAINT payroll_entry_names_code UNIQUE (tenant_id, code),
    CONSTRAINT payroll_entry_names_match_key UNIQUE (tenant_id, kind, match_key),
    CHECK ((name_en IS NULL) = (match_key_en = '')),
    CONSTRAINT payroll_entry_names_created_by_fk FOREIGN KEY (tenant_id, created_by_membership_id)
        REFERENCES user_memberships (tenant_id, id)
);
COMMENT ON TABLE payroll_entry_names IS
    'Tenant-owned. Names HR typed for one-off additions / deductions, each with its own stable line code (T-0180).';

ALTER TABLE payroll_entry_names ENABLE ROW LEVEL SECURITY;
ALTER TABLE payroll_entry_names FORCE ROW LEVEL SECURITY;
CREATE POLICY tenant_isolation ON payroll_entry_names
    USING (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid)
    WITH CHECK (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid);

GRANT SELECT ON payroll_entry_names TO app_user, app_worker;
GRANT INSERT (tenant_id, kind, name_ar, name_en, match_key, match_key_en, created_by_membership_id)
    ON payroll_entry_names TO app_user;
GRANT INSERT (tenant_id, kind, name_ar, match_key, created_by_membership_id) ON payroll_entry_names TO app_worker;
GRANT UPDATE (name_en, match_key_en) ON payroll_entry_names TO app_user;

ALTER TABLE payroll_run_entries
    ADD COLUMN name_ar text CHECK (char_length(name_ar) BETWEEN 1 AND 60),
    ADD COLUMN name_en text CHECK (char_length(name_en) BETWEEN 1 AND 60),
    ADD COLUMN idempotency_key uuid,
    ADD CONSTRAINT payroll_run_entries_name CHECK (
        (name_ar IS NOT NULL OR name_en IS NULL) AND (name_ar IS NULL OR kind <> 'OVERTIME'));
COMMENT ON COLUMN payroll_run_entries.name_ar IS
    'The free name as saved with the entry (T-0180); NULL for a listed type and overtime. Never logged.';
COMMENT ON COLUMN payroll_run_entries.idempotency_key IS
    'Made by the client, one per opened form (q406-1): the same key never stores a second entry. NULL = none sent.';
CREATE UNIQUE INDEX payroll_run_entries_idempotency_key ON payroll_run_entries (tenant_id, idempotency_key)
    WHERE idempotency_key IS NOT NULL;
GRANT INSERT (name_ar, name_en, idempotency_key) ON payroll_run_entries TO app_user;

ALTER TABLE payroll_runs ADD COLUMN deleted_entry_keys uuid[] NOT NULL DEFAULT '{}';
COMMENT ON COLUMN payroll_runs.deleted_entry_keys IS
    'The idempotency keys of deleted entries of this run: a late repeat of such a save is refused (q412-1).';
GRANT UPDATE (deleted_entry_keys) ON payroll_runs TO app_user;
