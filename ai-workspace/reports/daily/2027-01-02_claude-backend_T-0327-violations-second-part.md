# 2027-01-02, claude-backend, T-0327 violations, second part (server)

## Done
- Expiry after the company's days (one rule with the repeat count), severities as a list of the company, a reason per rule, telling by a task of
  HR, counts per category in the log. Contract, client, migration 0191, registries, permission matrix, tests.

## Checked
- All migrations on an empty PostgreSQL 17.12, dump and restore, the new trigger and grants, the restore drill seed, the crate's statements as
  `app_user`. Formatting. Not compiled and no Rust test run: no local build (disk).

## HANDOFF
- Next: the first CI run on the branch; the gapless-number tests stay red until 0190 merges.
- Signature of 0191 (sha256 `7375a75088e6d0228136e93c80345cdfcd7f17279a8205ac4b3d1eabdb630c42`).
- Web: the log state EXPIRED and the severity list break the type check of the pages until they are changed.
