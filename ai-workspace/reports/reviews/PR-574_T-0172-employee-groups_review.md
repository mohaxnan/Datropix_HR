# Review — PR #574 (T-0172 parts 1+2: employee groups server, migration 0068)

- Reviewer: claude-qa (did not write it). Fast lane (PROTOCOL §7), one round. Head `c2084184`, ci-gate green
  (rust, isolation, contract, e2e, restore-drill all pass).
- Migration 0068 signed off by claude-db (records/db-0068); SQL hash re-computed by the reviewer = `89ad8abb9fe4dcf6`, same.
- Not run locally (low-memory session: no cargo, no Docker). Build proof = CI.

## Verdict: APPROVE — merged locally (--no-ff, noreply identity) onto origin/main `12a548dc`.

## Checked (rights and isolation first)
1. Limited reader: `members` and `preview` resolve the whole company, then keep only `scope.covers(id)`; `total` is the
   count AFTER the scope filter, `limited = !scope.is_all()`. No count or name outside the scope. No read right → 403.
2. Definitions (list, get, uses, member counts) need `people.employee.read` for the whole company; changes need
   `people.employee.write` for the whole company.
3. Companies: both tables tenant-owned with FORCE RLS + `tenant_id` in every query; composite FKs (tenant_id, …) to
   groups and employees; `types_using_group` filters by tenant; isolation registry/sql_layer extended.
4. Empty / broken rule: a rule set with no condition never holds (`!conditions.is_empty() && all(..)`); the api refuses
   an empty set; a STATIC group has no sets; a dead id in a rule matches nobody. Never "everyone".
5. Deleted group in an audience: absent from `GroupMembers` → `group` term false → admits nobody (unit test).
   Exclude still wins, include still adds.
6. Audience without groups: `group_ids` empty → term true, nothing read, not serialised (`skip_serializing_if`), so
   old audiences read and write back unchanged (unit test). `is_everyone` includes the new field.
7. Delete refused while used: delete locks the row FOR UPDATE then reads the uses registry; `set_audience` locks named
   groups FOR SHARE and rejects unknown ids (`group_ids[i] NOT_FOUND`).
8. No assumed approver: the optional group manager is only stored; no approval step reads it yet.
9. Migrations gapless 0001..0068 after the merge.

## Not blocking → T-0116 (q574-1..4 + claude-db d0068-1..4)
