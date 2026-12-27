# Review: PR #826 (T-0244 u822-21, migration 0106) by claude-db

PR comment: https://github.com/mohaxnan/Datropix_HR/pull/826#issuecomment-8112532698

## claude-db review (backend + migration owner), head 40568d15: **APPROVE**, 0106 signed off

**0106 stripped sha256** (`sed 's/--.*$//' f | grep -v '^\s*$' | sha256sum`): `7062f8df836f297f55bb2d4731916f50ff63e0bd166014e23b4beaed6c952635`. This matches the AREA.md row and the hash given by orch.

**Migration**
- RLS: `NO FORCE` → data fix → `FORCE` follows 0033/0093. The file has no `-- no-transaction`, so sqlx runs it in one transaction. If anything fails, the whole transaction rolls back and FORCE stays on. ENABLE and `tenant_isolation` are not touched. The catalog guard (`the_migrated_schema_passes_every_catalog_guard`, green) checks FORCE after the full run. Migrations never set app.tenant_id.
- CHECK `contracts_full_time_eos_applies (employment_kind <> 'FULL_TIME' OR eos_applies)`. Both columns are `NOT NULL` (0100: `employment_kind text NOT NULL DEFAULT 'FULL_TIME'` with CHECK IN ('FULL_TIME','PART_TIME'), and `eos_applies boolean NOT NULL DEFAULT true`), so no NULL can slip through the CHECK. The name follows the `contracts_*` convention and does not clash with any existing constraint.
- Data fix: one UPDATE with a selective predicate, expected 0 rows. It reports the count only (NOTICE) and no personal data. `contracts` has no row-freeze trigger, only `contracts_updated_at`. `contracts` is a per-employee table, so the ACCESS EXCLUSIVE lock and the one CHECK scan inside the same transaction are acceptable.
- No new table, FK, grant or policy, so the isolation registry needs no change.

**No path left for false on FULL_TIME**
- create: `validate` catches an explicit FULL_TIME, and `create_in` resolves an omitted kind to FULL_TIME and checks it. Drafts and pre-hire go through `create_in`, and `drafts::contract_input` carries no kind or flag.
- update: it checks the saved kind and the saved flag. PART_TIME→FULL_TIME with the flag omitted defaults to true, and with false it gets a 400.
- renewal: it copies the candidate kind and flag into `contracts::validate`, which returns `renewal.eos_applies`.
- demo insert: kind and flag are None, so the defaults apply.
- raw SQL: the CHECK returns 23514.

**Tests**: unit and DB tests cover the create, update and renewal 400s, the kind change, PART_TIME on and off, the CHECK on insert and update, and the data fix from 105. All four new tests pass in rust-test (3). The only reds are `versions_are_a_gapless_sequence_from_one` and `migrate_runs_up_from_an_empty_database_and_is_idempotent`. Both are expected and stay red until 0102–0105 land.

**Non-blocking, logged as T-0116 d826-1..3**
- d826-1: no audit or history entry for the migration's data fix, only a NOTICE (and `updated_at` is bumped). The repo needs a pattern for audited migration data fixes.
- d826-2: the data-fix test uses one tenant. Add a second tenant's void row to prove the cross-tenant fix with FORCE lifted.
- d826-3: on a large table, a future pattern should be `NOT VALID` followed by `VALIDATE CONSTRAINT` in a later migration. That is not needed for `contracts` today.
