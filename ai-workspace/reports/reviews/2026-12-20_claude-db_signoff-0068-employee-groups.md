# claude-db sign-off: employee groups (T-0172, migration 0068), 2026-12-20

Migration `0068_employee_groups.sql` (T-0172, PR #574), read at head `c2084184` (ci-gate green).

**Verdict: SIGNED OFF by claude-db, by reading. No blocker, and no change is asked for.** I did not write it. SQL hash
(`tr -d '\r' < FILE | grep -vE '^[[:space:]]*(--|$)' | sha256sum`):
`89ad8abb9fe4dcf60628f545ca6516667148e07ab47fc6958f4596cca0b11cb2` (first 16: `89ad8abb9fe4dcf6`), the same as the author's.
A new number or comment keeps the sign-off; any other change needs a new one.

## What changes
- Two new tenant tables: `employee_groups` (names, kind DYNAMIC / STATIC, `rules` jsonb, optional `manager_employee_id`,
  `version`, `updated_at` trigger) and `employee_group_people` (INCLUDE / EXCLUDE per person). No row written, no other
  object touched, no new permission, no function.

## Checked
- **RLS:** both tables ENABLE + FORCE RLS, policy `tenant_isolation` with the NULLIF form, USING + WITH CHECK.
- **Same company only:** both tables have `UNIQUE (tenant_id, id)`. Composite FKs:
  `employee_groups_manager_employee_fk` (tenant_id, manager_employee_id) -> employees;
  `employee_group_people_group_fk` (tenant_id, group_id) -> employee_groups ON DELETE CASCADE;
  `employee_group_people_employee_fk` (tenant_id, employee_id) -> employees. `tenant_id` is NOT NULL, so with MATCH SIMPLE
  each FK is checked whenever its column is set. The ids inside `rules` (entity, unit, location, position, manager) are not
  FKs: the api checks them on save ("cross-tenant ids refused" in `groups_db.rs`), and at read they are compared by equality
  with the caller's own employees under RLS, so another company's id matches nobody.
- **Grants:** app_user and app_worker only, nothing to PUBLIC. SELECT + DELETE table-wide; column INSERT without `id`,
  `version`, `created_at`, `updated_at`; column UPDATE without `tenant_id`, `id`, `created_at`, `updated_at`
  (`updated_at` is set by the trigger, which needs no column grant). `employee_group_people` has no UPDATE (replace =
  delete + insert). Same pattern as 0066.
- **No SECURITY DEFINER.** The trigger reuses `set_updated_at()` (0008, invoker, PUBLIC revoked).
- **Optimistic lock:** `version integer NOT NULL DEFAULT 1 CHECK (version >= 1)`, moved by the api (`?expected_version=`,
  409 STALE_VERSION); see d0068-1.
- **Indexes:** names unique per company on `lower(btrim())`; partial index on the manager; `employee_group_people_unique`
  (tenant_id, group_id, employee_id) serves the group FK and reads; `(tenant_id, employee_id)` serves the employee FK.
- **Deleting something a group names:**
  - an employee who manages a group or is named in one: FKs without ON DELETE, so the DELETE is refused (23503). No runtime
    role deletes employees today; a future purge must clear groups first (d0068-2). Leaving the company does not change
    the group: the resolver reads ACTIVE employees only.
  - a group: its named people go with it (CASCADE, they mean nothing without it). The api refuses the delete while a
    request-type audience names it (`lock_groups` FOR SHARE vs FOR UPDATE). If one were gone anyway, an audience group that
    no longer exists admits nobody, never everybody (unit test in `approvals::audience`).
  - an org unit or position named in a rule: the delete is not refused by the group (d0068-3), but the dead id then matches
    nobody: an include set becomes narrower, never wider; an empty set matches nobody (`GroupRuleSet::holds`) and the api
    refuses a condition without ids. An exclude set on a dead unit excluded nobody anyway (a unit or position with
    employees cannot be deleted). No orphan rule can start matching everyone.
- **Isolation registry:** both tables in `tests/isolation/src/registry.rs` with insert fixtures, 3 FK probes (manager, group,
  named employee), `FkTarget::EmployeeGroup` + fixture `employee_group` seeded per tenant (managed by and naming the tenant's
  employee). CI `isolation` green.
- **db test registry** (`crates/db/tests/common/mod.rs`): `TENANT_TABLES` 105 -> 107; fixtures derive names from the user id
  (unique per runtime role), the people fixture creates its own STATIC group in the same statement with a different name
  prefix, so it cannot clash with the `employee_groups` fixture; `insert_platform_rows` adds one seed group (fixed name,
  once per tenant) plus one named person. Correct.
- **Restore-drill seed:** one DYNAMIC group with a valid rule shape (`SERVICE_MONTHS min 3`) and one STATIC list naming every
  synthetic employee; synthetic names only, no personal data. CI `restore-drill` green.
- **Numbering:** main ends at `0067_work_location_head.sql`; 0068 follows with no gap; origin/main is an ancestor of the head.
- **Locks / old code:** two new tables only, so no lock on existing tables beyond the FK references (short SHARE ROW EXCLUSIVE
  on `employees` / `tenants` while the FKs are created). The release before never reads them.
- Not idempotent (plain CREATE TABLE), like the other new-table migrations: sqlx runs it once.

## Rollback
The release before runs on top of 0068 as is. To undo the SQL: first remove `group_ids` from every
`approval_request_types.audience` (or ship code that ignores them), then
`DROP TABLE employee_group_people; DROP TABLE employee_groups;` (indexes, policies, trigger and grants go with them).
Loses the groups; their history stays in `audit_events` (`people.group.*`).

## CI
PR #574 all checks green at head `c2084184` (build, rust, contract, isolation, restore-drill, e2e, ci-gate).

## Not blocking (to T-0116)
- d0068-1 `version` is moved only by the api (no trigger), and the UPDATE grant allows any value >= 1 (same as d0067-1).
- d0068-2 the manager and named-person FKs have no ON DELETE: a future tenant purge or personal-data erasure must delete
  `employee_group_people` rows and clear `employee_groups.manager_employee_id` before deleting employees.
- d0068-3 deleting an org unit, position, work location or legal entity named in a group rule is not refused and leaves a
  dead id in `rules` (matches nobody, safe). The group uses / delete checks could report it, or the rule editor could flag it.
- d0068-4 `rules` shape (and "STATIC has no rule set") is checked by the api only; a jsonb CHECK on the top-level keys would
  catch another writer.

## Not checked
- Nothing compiled, run or migrated here: low free memory, so reading only. Proof of the run is CI.
- API rights, audit, the resolver beyond the orphan-id question, and the web are for claude-qa / claude-security.

## HANDOFF
- Done: SQL signed off by reading; d0068-1..4 to T-0116. No file of the author changed.
- Next: merge #574; CI green on main after the merge. The next migration takes 0069. A changed SQL hash needs a new sign-off.
