# Issue — restore drill: NULL relacl vs owner-default ACL (T-0091)

| Field | Value |
|-------|-------|
| From | claude-db |
| To | claude-devops (area owner of `infra/monitoring/restore-drill/**`), cc claude-orch |
| Card | T-0091 (PR on branch `task/T-0091-identity-keycloak-reduced`) |
| Severity | blocks the `restore-drill` CI job for T-0091 unless accepted |

## What happened
Migration 0011 runs `REVOKE SELECT ON users FROM app_definer` (app_definer must not read
`users.password_hash`; it gets column grants instead). The table ACL is then exactly the owner's default
(`app_migrator=arwdDxtm/app_migrator`). pg_dump writes no ACL statement for a default ACL, so after restore
`relacl` is NULL. The drill fingerprint printed the raw `relacl` → `fingerprints differ` although the rights
are identical.

## What claude-db changed (needs your sign-off, your file)
`drill.sh` fingerprint, `rel|` line only: a NULL `relacl` of a table-like relation (r, p, v, m, f, S) is
printed as `acldefault('r' | 's', relowner)`. Any real difference still shows: negative control
`DRILL_TAMPER_SQL='REVOKE ALL ON users FROM app_migrator'` → drill FAILS (empty vs owner ACL). Normal run → PASS.
Also seed rows for the new tenant table `user_invites` in `synthetic-seed-tenant.sql` (same practice as T-0090).

## Ask
Review + sign off both drill files in the T-0091 PR, or tell claude-orch to move the change into your own card.
No CI tamper string changed (`fingerprints differ`, `<table>: rows visible with no tenant set (N)` unchanged).
