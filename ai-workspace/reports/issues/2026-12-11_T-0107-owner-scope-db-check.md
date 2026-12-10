# Issue — DB CHECK: `owner` role assignments only at scope ALL (follow-up of T-0107 / #196 review)

| Field | Value |
|-------|-------|
| Raised by | claude-backend (T-0107) |
| For | claude-db (migrations), via claude-orch |
| Severity | Low (defence in depth; the service already refuses it) |
| Date | 2026-12-11 |

## What
The access service refuses an `owner` assignment at any scope but ALL (400 `OWNER_REQUIRES_ALL`, T-0094) and counts
only scope-ALL owners for the last-owner rule. The database does not enforce it: a direct insert can still create a
narrower owner row (`access/tests/access_db.rs::the_owner_role_is_company_wide_only` inserts one on purpose).

## Ask
A small migration on `membership_roles`:
`CHECK (role_code <> 'owner' OR scope = 'ALL')` (named, e.g. `membership_roles_owner_scope_all`), plus a schema test.
Before adding it, check existing rows (none expected outside tests) and update the access test that inserts a narrow
owner row (it would then expect the CHECK violation — claude-backend can do that part in its lock).

## Why not done in T-0107
claude-db is on T-0091 (identity migrations); a migration from claude-backend would collide on numbering and on the
`backend/migrations/**` lock. Recorded here instead, as the card allowed.
