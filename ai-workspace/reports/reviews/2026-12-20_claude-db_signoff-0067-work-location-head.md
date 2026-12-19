# claude-db sign-off: manager of a work location (T-0236 slice 3, migration 0067), 2026-12-20

Migration `0067_work_location_head.sql` (T-0236 slice 3, PR #571), read at head `aff7155d` (ci-gate green).

**Verdict: SIGNED OFF by claude-db, by reading. No blocker, and no change is asked for.** I did not write it. SQL hash
(`tr -d '\r' < FILE | grep -vE '^[[:space:]]*(--|$)' | sha256sum`):
`53649397af92f4414c1e16c65327fb2d919dfe4e4a773f6a858c6c0eed2d81c9` (first 16: `53649397af92f441`), the same as the author's.
A new number or comment keeps the sign-off; any other change needs a new one.

## What changes
- `work_locations` (0046) gets `head_employee_id uuid NULL`, `head_since date NULL`, `version integer NOT NULL DEFAULT 1`, two CHECKs,
  one composite FK, one partial index, comments and a column UPDATE grant. No row is written, no other object is touched.

## Checked
- **RLS:** not touched. `work_locations` stays ENABLE + FORCE RLS with its `tenant_isolation` policy (0046, lines 251-253).
- **Same company only:** `work_locations_head_employee_fk` = `(tenant_id, head_employee_id) -> employees (tenant_id, id)`.
  `tenant_id` is NOT NULL, so with MATCH SIMPLE the FK is checked whenever a manager is set, and the pair must exist in the
  same company: another company's employee gives 23503. Isolation registry has an FK probe for it (registry.rs line 2110),
  and `department_head_db.rs` tests the 400 + 23503 path.
- **Grants:** `GRANT UPDATE (head_employee_id, head_since, version)` to `app_user`, `app_worker` only. No INSERT grant (a new
  location starts with no manager at version 1, from the defaults); SELECT is table-wide from 0046. Nothing to PUBLIC.
- **No SECURITY DEFINER**, no new function or trigger.
- **Constraints:** `(head_employee_id IS NULL) = (head_since IS NULL)` (same as 0038), `version >= 1`. Partial index
  `(tenant_id, head_employee_id) WHERE head_employee_id IS NOT NULL` serves the FK check from `employees` and the resolver.
- **Existing rows / locks:** two nullable columns without a default and one NOT NULL column with a constant default: no table
  rewrite on PG 17 (fast default), every existing row reads `version = 1` and no manager. The CHECKs and FK validate with a scan
  of an all-NULL column under a short lock; `work_locations` is a short per-company list. Plain `CREATE INDEX` (not
  CONCURRENTLY) is fine at that size. Old code never names the new columns and its INSERT gets the defaults.
- **Idempotent:** `ADD COLUMN IF NOT EXISTS`, `pg_constraint` checks, `CREATE INDEX IF NOT EXISTS`; a second run changes nothing.
- **Numbering:** main ends at `0066_time_policies.sql` (#568 merged); 0067 follows with no gap; no other 0067 on main.
  The PR head has main merged in.
- **Deleting a member who manages a branch:** the FK has no ON DELETE, so `DELETE` of that employee is refused (23503) until
  the location's manager is cleared. Today no runtime role may delete employees (no DELETE grant, no `DELETE FROM employees`),
  so this hits only a future purge. Leaving the company does not clear the manager: the resolver reads "ACTIVE with an active
  user" when a step becomes active and otherwise applies the step's `if_no_actor`. Same behaviour as `org_units` (0038).
- **Rollback:** the release before never reads the columns, so it runs on top of 0067 as is. To undo the SQL:
  `DROP INDEX work_locations_head_employee; ALTER TABLE work_locations DROP CONSTRAINT work_locations_head_employee_fk,
  DROP CONSTRAINT work_locations_head_since_check, DROP CONSTRAINT work_locations_version_check, DROP COLUMN head_employee_id,
  DROP COLUMN head_since, DROP COLUMN version;` (loses only the managers set; who managed before stays in `audit_events`).
  Approval chains with a BRANCH_MANAGER step must be changed before that, or the code that reads them must go first.

## CI
PR #571 all checks green at head `aff7155d` (build, rust, contract, isolation, restore-drill, e2e, ci-gate).

## Not blocking (to T-0116)
- d0067-1 `version` is moved only by the api (no trigger): a writer that forgets `version = version + 1` leaves a stale version,
  and the grant allows setting any value >= 1, even a lower one. Fine while the api is the only writer; a BEFORE UPDATE trigger
  could enforce it if another writer comes.
- d0067-2 `work_locations_head_employee_fk` has no ON DELETE (like 0038 and d0066-3): a future tenant purge or personal-data
  erasure that deletes employees must clear `work_locations.head_employee_id` / `head_since` first.

## Not checked
- Nothing compiled, run or migrated here: low free memory, so reading only. Proof of the run is CI.
- API rights, audit, the resolver and the web are for claude-qa / claude-security.

## HANDOFF
- Done: SQL signed off by reading; d0067-1..2 in T-0116. No file of the author changed.
- Next: merge #571; CI green on main after the merge. The next migration takes 0068. A changed SQL hash needs a new sign-off.
