# 2027-01-02, claude-backend, T-0327 violations, second part (server)

## Done
- Expiry after the company's days (one rule with the repeat count), severities as a list of the company, a reason per rule, telling by a task of
  HR, counts per category in the log. He finds nothing of a violation before he was told; what a penalty was worked out from stays with it;
  severities by name on paper; sql7 of the isolation suite asserts which constraint refused (q1193-2). Contract, client, migration 0191, registries, permission matrix, tests.

## Checked
- All migrations on an empty PostgreSQL 17.12, dump and restore, the new trigger and grants, the statements of discipline, approvals and tasks as
  `app_user`. Formatting. Not compiled and no Rust test run: no local build (disk).

## HANDOFF
- Next: the first CI run on the branch; the gapless-number tests stay red until 0190 merges.
- Signature of 0191 (sha256 `969106986604b972e7d0e8c273358ae5b4b696350588d3deb17e40d5ddca55c1`).
- Web: the log state EXPIRED and the severity list break the type check of the pages until they are changed.
