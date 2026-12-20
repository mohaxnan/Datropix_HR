# claude-db sign-off: employee custom fields (T-0238, migration 0069), 2026-12-20

Migration `0069_employee_custom_fields.sql` (T-0238 slice 1, PR #575), read at head `e2ec9686` (main with 0068 merged in,
ci-gate green).

**Verdict: SIGNED OFF by claude-db, by reading. No blocker, and no change is asked for.** I did not write it. SQL hash
(`tr -d '\r' < FILE | grep -vE '^[[:space:]]*(--|$)' | sha256sum`):
`bf7131f17548688aa4df424396dbce6b45c50b4c248b709b8790de84afdc749b` (first 16: `bf7131f17548688a`), the same as the author's.
A new number or comment keeps the sign-off; any other change needs a new one.

## What changes
- Two new tenant tables: `employee_field_definitions` (type, category PERSONAL / JOB, AR + EN label, required, position,
  `options` jsonb array of choices, `archived_at`, `version`, `updated_at` trigger) and `employee_field_values` (one jsonb
  value per employee and field, `version`, `updated_at` trigger). No row written, no other object touched, no new
  permission, no function.

## Checked
- **RLS:** both tables ENABLE + FORCE RLS, policy `tenant_isolation` with the NULLIF form, USING + WITH CHECK.
- **Same company only:** both tables have `UNIQUE (tenant_id, id)`. Composite FKs:
  `employee_field_values_employee_fk` (tenant_id, employee_id) -> employees;
  `employee_field_values_field_fk` (tenant_id, field_id) -> employee_field_definitions. All columns NOT NULL, so each FK is
  always checked. Choices are not a table: they live inside the definition row (`options`), so a choice cannot belong to
  another company; value -> choice id is checked by the api (`CustomFieldType::store`: every id must be in `options`).
- **Grants:** app_user and app_worker only, nothing to PUBLIC. SELECT + DELETE table-wide; column INSERT without `id`,
  `version`, `archived_at`, `created_at`, `updated_at`; column UPDATE without `tenant_id`, `id`, **`field_type`**,
  `created_at`, `updated_at` (values: UPDATE of `value`, `version` only, so a value cannot move to another employee or
  field). Same pattern as 0066 / 0068.
- **No SECURITY DEFINER.** The triggers reuse `set_updated_at()` (0008, invoker, PUBLIC revoked).
- **Type lock: enforced in the DB and the api.** DB: no UPDATE grant on `field_type` (42501, test in
  `custom_fields_db.rs`); since INSERT has no `id` grant, a delete + insert cannot bring back the same id with another
  type. Api: `update` returns 400 TYPE_LOCKED before any write.
- **Choice in use: enforced in the api only.** `update` locks the definition (FOR UPDATE), then refuses (409
  OPTION_IN_USE) when a left-out choice id is held (`value ?| removed`, works for the single-choice string and the
  multi-choice array). See d0069-1 for the race with a value write.
- **Only a choice field has choices:** CHECK `employee_field_definitions_options_only_choices`; `options` must be an array.
- **Typed values:** the DB allows only string / number / boolean / array (CHECK on `jsonb_typeof`); the shape per type is
  the api's (`store`): TEXT = trimmed string, NUMBER = JSON number (decimal text in the contract, parsed to a number,
  NaN / inf refused), DATE = ISO `YYYY-MM-DD` string, SINGLE_CHOICE = one id string, MULTI_CHOICE = array of known unique
  ids in choice order, YES_NO = boolean. Numbers are not stored as text: the filter compares `::numeric` only when
  `jsonb_typeof = 'number'`; dates compare as ISO text (`COLLATE "C"`), which orders correctly for `YYYY-MM-DD`.
  The value shape vs the field type is not tied in the DB (d0069-2).
- **Indexes:** labels unique per company on `lower(btrim())` (archived included); `employee_field_values_one`
  (tenant_id, employee_id, field_id) serves the employee FK and the filter (`matching_ids` probes per employee + field);
  `employee_field_values_field` (tenant_id, field_id) serves the field FK, "choice in use" and "has values". No index on
  `value` contents (d0069-4); fine for one company's employee count.
- **No silent data loss:**
  - a field with values: the field FK has no ON DELETE, so its DELETE fails (23503); the api archives it instead
    (`value_count > 0`), and a value that arrives between the count and the DELETE makes the DELETE fail, not vanish.
    Restore shows it again with its values. Archived fields are hidden from reads and refused on write (NOT_FOUND).
  - an employee with values: the employee FK has no ON DELETE, so the DELETE is refused. No runtime role deletes employees
    today; a future purge must delete the values first (d0069-3).
  - clearing a value deletes its row by design (no row = empty); a required field cannot be cleared (REQUIRED).
- **Optimistic lock:** `version integer NOT NULL DEFAULT 1 CHECK (version >= 1)` on both tables, moved by the api
  (`expected_version`, 409 STALE_VERSION; values: 0 = no row yet).
- **Isolation registry:** both tables in `tests/isolation/src/registry.rs` with insert fixtures, 2 FK probes (employee,
  field), `FkTarget::CustomField` + fixture. CI `isolation` green.
- **db test registry** (`crates/db/tests/common/mod.rs`): `TENANT_TABLES` 107 -> 109 (the PR body says 107; the file has 109), seed adds one
  SINGLE_CHOICE field and one value per employee with a valid choice id. Restore-drill seed: same shape, synthetic labels,
  no personal data. CI `restore-drill` green.
- **Numbering:** origin/main ends at `0068_employee_groups.sql`; 0069 follows with no gap; origin/main is an ancestor of the
  head; the only other migrations-folder change is one line in `AREA.md`.
- **Locks / old code:** two new tables only; short SHARE ROW EXCLUSIVE on `employees` / `tenants` while the FKs are created.
  The release before never reads them.
- Not idempotent (plain CREATE TABLE), like the other new-table migrations: sqlx runs it once.

## Rollback
The release before runs on top of 0069 as is. To undo the SQL:
`DROP TABLE employee_field_values; DROP TABLE employee_field_definitions;` (indexes, policies, triggers and grants go with
them). Loses the fields and every value; their history stays in `audit_events` (JOB values before/after; PERSONAL values
by field id only). Groups (T-0172) do not store field conditions yet, so nothing else depends on them.

## CI
PR #575 all checks green at head `e2ec9686` (build, rust, contract, isolation, restore-drill, e2e, ci-gate).

## Not blocking (to T-0116)
- d0069-1 `update_values` reads the definitions without a lock, so a value write and a field update that removes a choice
  can pass each other (READ COMMITTED): the value is checked against the old `options`, the update's "in use" check does not
  see the uncommitted value, and a value can end up holding a removed choice id. Not a cross-company or loss problem; the
  fix is `FOR SHARE` on the definitions read in `update_values` (the update already takes FOR UPDATE).
- d0069-2 the value shape per field type is checked by the api only; another writer could store e.g. a string in a NUMBER
  field (the filter then skips it, no error). A trigger or a check joined to the type would close it.
- d0069-3 the employee FK has no ON DELETE (as d0068-2): a future tenant purge or personal-data erasure must delete
  `employee_field_values` before employees. PERSONAL values are personal data and belong in that erasure list.
- d0069-4 no index on `value`; when lists of thousands are filtered by a field, consider an expression or GIN index per
  test. `version` is moved by the api only and the UPDATE grant allows any value >= 1 (same as d0067-1 / d0068-1).
- d0069-5 NUMBER goes through f64: more than ~15 significant digits are rounded. Fine for HR fields; say it in the field
  help if money-like numbers are expected.

## Not checked
- Nothing compiled, run or migrated here: low free memory, so reading only. Proof of the run is CI.
- API rights (PERSONAL vs JOB), audit content, the contract and the web are for claude-qa / claude-security.

## HANDOFF
- Done: SQL signed off by reading; d0069-1..5 to T-0116 (d0069-1 is a small fix worth doing in slice 2). No file of the
  author changed.
- Next: merge #575; CI green on main after the merge. The next migration takes 0070. A changed SQL hash needs a new sign-off.

## Re-sign (q575-1, category locked), 2026-12-20

Read at PR #575 head `53de9a36` (all checks green: ci-gate, rust, isolation, restore-drill, e2e, contract, build).

**Verdict: SIGNED again by claude-db, by reading.** New SQL hash (same command as above):
`cf96b1b970d7f6558dc89fe77eec47eb1b548bc9557526c03f88094838294262` (first 16: `cf96b1b970d7f655`), the same as the
author's in the PR body. The signed version `e2ec9686` still hashes to `bf7131f1…`, so the base is the one I signed.

- **Only change in 0069** (`git diff e2ec9686 53de9a36 -- backend/migrations/`): the UPDATE column grant on
  `employee_field_definitions` drops `category`: `(category, label_ar, label_en, required, position, options, archived_at,
  version)` -> `(label_ar, label_en, required, position, options, archived_at, version)`, to app_user and app_worker as
  before, plus its comment. INSERT grant (still has `category`), SELECT/DELETE, every `employee_field_values` grant, RLS,
  FKs, CHECKs, indexes, triggers: unchanged. Other migrations-folder change: the 0069 row of `AREA.md` only.
- **Effect:** the category is now locked in the DB like `field_type` (UPDATE of it = 42501); with no `id` INSERT grant a
  delete + insert cannot bring the same id back with another category. This closes the path where moving a field
  PERSONAL -> JOB would hand its values to readers without `people.personal.read`.
- **The legitimate write still works:** create = `INSERT … (tenant_id, field_type, category, …)` in
  `people::custom_fields` (line ~640), covered by the INSERT grant. No app UPDATE sets `category`: `update` sets labels,
  required, position, options, version; `set_archived` sets archived_at, version. No `ON CONFLICT DO UPDATE` on the table.
  Seeds (db test registry, permission matrix, restore-drill SQL) only INSERT. Guard test:
  `the_category_is_locked_and_a_personal_field_belongs_to_the_personal_right` (UPDATE `SET category` -> 42501).
- Rollback and d0069-1..5 unchanged. Not checked: nothing run here; the API rights change is claude-qa's.
