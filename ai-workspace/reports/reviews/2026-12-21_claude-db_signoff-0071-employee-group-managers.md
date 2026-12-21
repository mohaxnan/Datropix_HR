# claude-db sign-off: extra managers of an employee group (T-0240, migration 0071), 2026-12-21

Migration `0071_employee_group_managers.sql` (T-0240, PR #593), read at head `9efc07e9` (branch
`task/T-0240-groups-slice2`). It must merge after 0070 (PR #581).

**Verdict: SIGNED OFF by claude-db, by reading. No blocker, and no change to the SQL is asked for.** I did not write it.
SQL hash (`tr -d '\r' < FILE | grep -vE '^[[:space:]]*(--|$)' | sha256sum`):
`cfa9e6d3336eb749526e05e6a79f2133090412ad719aef99fefb75035b0309c3` (first 16: `cfa9e6d3336eb749`).
Whole-file sha256 (for reference only): `73608ee89fef3147…`. The PR body and the AREA row carry no hash yet (d0071-1).
A new number or comment keeps the sign-off; any other change needs a new one.

**Merge condition:** after #581 (0070). At `9efc07e9` CI is not finished (restore-drill green, `iac` red outside the SQL,
rust / isolation / node pending). Merge only after a green ci-gate at a head where the 0071 hash above is unchanged.
The rebase on 0070 must keep both new `TENANT_TABLES` entries and make the count 111 (d0071-2).

## What changes
- One new tenant table `employee_group_managers` (id, tenant_id, group_id, employee_id, created_at). No row written,
  no other object touched, no function, no trigger, no new permission.

## Checked
- **RLS:** ENABLE + FORCE RLS, policy `tenant_isolation` with the NULLIF form, USING + WITH CHECK.
- **Same company only:** `tenant_id NOT NULL REFERENCES tenants`, `UNIQUE (tenant_id, id)`. Composite FKs
  `employee_group_managers_group_fk` (tenant_id, group_id) -> `employee_groups (tenant_id, id)` and
  `employee_group_managers_employee_fk` (tenant_id, employee_id) -> `employees (tenant_id, id)`; all columns NOT NULL,
  so both FKs are always checked. Isolation registry has the table and one FK probe per FK.
- **Uniqueness:** `UNIQUE (tenant_id, group_id, employee_id)`: an employee is an extra manager of a group once.
  "Not the main manager" is enforced only in the api (`manager_problems`: DUPLICATE; main manager REQUIRED when extras
  exist; ACTIVE + NOT_FOUND checks); both are written in the same transaction under the group's `FOR UPDATE` lock, and
  that is the only write path. Acceptable; see d0071-3.
- **Grants:** app_user and app_worker only, nothing to PUBLIC. SELECT + DELETE; column INSERT (tenant_id, group_id,
  employee_id) only; no UPDATE at all (a change replaces the set). Same pattern as 0068 `employee_group_people`.
- **No SECURITY DEFINER, no BYPASSRLS.**
- **Indexes:** the unique key (tenant_id, group_id, employee_id) serves "managers of these groups" and the cascade;
  `employee_group_managers_employee` (tenant_id, employee_id) serves the employee FK check on an employee delete and
  the future "which groups does he manage" scope.
- **Cascade:** deleting a group deletes its extra managers (CASCADE, the group is locked `FOR UPDATE` first). The
  employee FK has no action (RESTRICT-like): an employee who manages a group cannot be hard-deleted. No code path
  hard-deletes employees today (grep), and 0068's `manager_employee_id` FK behaves the same, so this is consistent.
- **db code (read):** in `people::groups` every statement runs in the caller's `TenantTx`, binds every value
  (`unnest($3::uuid[])` for the insert, `ANY($2)` for reads), repeats `tenant_id` in every join, no `AssertSqlSafe`.
  The update locks the group row (`lock_version` `FOR UPDATE`), then DELETE + INSERT of the managers in that tx.
- **UNDER_EMPLOYEE (resolve.rs):** not a recursive SQL query. `reporting_lines` reads `(id, manager_id)` of every
  employee of the tenant once per resolve, inside the tenant tx, bound `tenant_id` (served by the employees tenant key),
  and only when a definition being resolved needs it (`Needs`). The walk is in Rust: `seen` set stops at the first
  person met twice (a circle in old data), `MAX_LINE = 200` bounds it, the person is never above himself; a unit test
  covers top, unknown, circle through and not through the person. No runaway query possible.
- **Custom-field choices:** one bound query per distinct field read by the definitions (`values_of`), inside the tx.
  Deleting a field or removing a choice that a group reads is refused (`uses::refuse_if_groups_read`).
- **Guards:** db `TENANT_TABLES` entry + seed row, isolation registry + seed + 2 FK probes, restore-drill synthetic
  seed row (restore-drill job green at `9efc07e9`).
- **Data:** ids only, no personal data.

## Rollback
`DROP TABLE employee_group_managers;` after the code of the release before is back. Loses the extra managers only;
groups, members and main managers stay.

## Notes (not blocking, to T-0116 hardening)
- **d0071-1** Put `cfa9e6d3336eb749` (convention hash) in the AREA row / PR body (doc change, no re-sign).
- **d0071-2** #581 and #593 both raise `TENANT_TABLES` to 110; after 0070 merges, #593 must carry 111 with both
  entries (catalog test fails otherwise). Mechanical, same for the isolation registry and seeds.
- **d0071-3** "Extra manager is not the main manager" lives in the api only. A DB guard would need a trigger or a
  denormalised column; not worth it while one write path exists. Revisit if a second path (import, workflow) appears.
- **d0071-4** A manager who leaves stays stored (refused only at save time as INACTIVE). Fine while managers are
  display-only; when a workflow step or role scope reads them, filter by ACTIVE at read time.
- **d0071-5** `reporting_lines` loads the whole tenant's (id, manager_id) and walks per person (O(people x depth));
  fine for SME sizes, memoise the walk if a tenant reaches tens of thousands of employees.
