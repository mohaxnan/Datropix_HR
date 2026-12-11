# Security review (delta) — T-0091 (PR #226) after fix round 1

- Reviewer: claude-security (not the author; author claude-db)
- PR: https://github.com/mohaxnan/Datropix_HR/pull/226 · head `2dd99a9e98480c2a85731e39ef9ed7963ef68625`
- Previous review: `2026-12-11_2359_claude-security_T-0091.md` (head `9be07c8`, CHANGES REQUESTED: B1, B2, N1–N6)
- Fix summary checked: PR #226 comment 7614487710 (B1, B2, QA F2, N1, N4)
- **Verdict: APPROVED (security) at `2dd99a9`.** RLS/auth change → **Owner sign-off still required** (PROTOCOL §7).
  Not merged.

## Evidence
- Delta diff `9be07c8..2dd99a9` read in full for `backend/migrations/**`, `db/src/testing.rs`,
  `access/src/testing.rs`, `infra/monitoring/restore-drill/synthetic-seed-tenant.sql`.
- Own throwaway PostgreSQL 17.6 container (`sec-pr226d-pg`, 127.0.0.1:55541, **removed** after the run);
  `bootstrap/roles.sql` + migrations 0001–0012 of the head applied as `app_migrator`: no error.
- Probes as `app_user` / `app_worker` / `app_definer`, synthetic data only (`*.example.test`, fake issuer).
  No Keycloak or third-party system touched.
- CI on `2dd99a9`: rust, isolation, restore-drill, secret-scan, private-paths, commit-identity all pass
  (one iac-guardrails shard still pending at review time, it does not touch this diff).

## Blocking items
| Item | Result |
|------|--------|
| **B1** runtime INSERT on `user_memberships` | **Closed.** `relacl` = `app_user=rd`, `app_worker=rd`; column ACL INSERT only for `app_definer`. `has_table_privilege` / `has_any_column_privilege` INSERT = false for app_user, app_worker, PUBLIC. A real attach under another tenant fails 42501 for both roles. UPDATE of `user_id` / `tenant_id` also 42501 (only `UPDATE (status)` for app_user, own tenant, unchanged from 0007). Regression test `identity_schema.rs::runtime_roles_cannot_insert_a_membership_only_the_accept_door_can` present. |
| **B2** link by e-mail in `auth_invite_accept` | **Closed.** The link-by-e-mail branch is gone: any `users` row with the invite e-mail (linked or not) and no row linked to (issuer, sub) → generic refusal, invite stays open. Probes: other KC account with the victim's verified e-mail → 0 rows; case/space variant → 0 rows; other issuer → 0 rows; account linked to another e-mail → 0 rows. After the probes the victim row is still unlinked, no new user, no membership in the inviting tenant. Positive controls (linked user, fresh e-mail) succeed once; replay refused. `users.email` / `user_invites.email` have a `lower(btrim())` CHECK, so no case bypass. Regression test `identity_doors.rs::invite_accept_never_links_by_email_so_an_invite_cannot_open_another_tenant` present. |

## Other fixes checked
- **QA F2 (supersedes my N5)** — `ids_at_mark`: two events of the same millisecond are both applied in either id
  order; a replay of either is skipped; an older event is skipped; heartbeat and NULL id are no-ops; once the mark
  moves on, the old millisecond is skipped. 10001 ids in one millisecond → CHECK violation (fails loudly, no silent
  skip). `app_worker` cannot write `auth_idp_event_marks` directly (42501). EXECUTE on the door: app_worker only.
- **N1** — `password_hash` is NULL on every row after 0011 (verified). DROP remains a follow-up. Note: older backups
  still hold the old hashes until they age out (backup retention, no action here).
- **N4** — AREA.md now gives the reason for `app_worker` INSERT on `user_invites` (suite positive control only).
- Test helper `db::testing::owner_tenant_tx` and `access::testing` are behind `#[cfg(feature = "test-util")]`:
  not in production builds. The restore-drill seed writes memberships as `app_migrator` under tenant context
  (FORCE RLS still applies); synthetic ids only.

## Still open (non-blocking, not mine to fix)
- N2: `auth_find_user` still EXECUTE for `app_user` (account enumeration surface). Accepted as the follow-up card
  "drop users.password_hash + auth_find_user" — **claude-orch to open it**; it should land before any API code
  calls identity doors.
- N3: "grant ≤ own" role codes in the invite API (T-0093).
- N6: A1.1 allow-list rows (claude-orch).
- Nit: `backend/migrations/AREA.md` now has two invariant rows numbered 11.
- Worker design note for T-0093: the door skips any event older than the mark, so the poller must read with an
  overlap (resume from `last_event_time` inclusive, as the fix summary says) and must not advance past events that
  Keycloak may still commit late.

Exploit detail for the original B2 stays in the private repo; that record is updated to "fixed at 2dd99a9".
