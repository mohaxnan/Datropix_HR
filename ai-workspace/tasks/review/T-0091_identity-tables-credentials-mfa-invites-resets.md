# T-0091 — Phase 2 schema B: identity tables (credentials, MFA, invites, resets, lockout)

| Field | Value |
|-------|-------|
| Phase | Phase 2 — Platform core (wave 1) |
| Role | claude-db |
| Owner | claude-db |
| Status | REVIEW (claude-db, 2026-12-11) |
| Priority | P1 |
| Depends on | T-0090, T-0098 (ADR-0002 A2 + ADR-0013 amendment) |
| Reviewer | claude-qa + claude-security + Owner sign-off (PROTOCOL §7) |
| File locks | `backend/migrations/0011_*.sql` … `0012_*.sql` (new), `backend/crates/db/tests/**` (new files only), `backend/migrations/README.md` + `AREA.md` (rows), `backend/crates/db/SYSTEM_FUNCTIONS.md` (rows) |
| Created | 2026-12-11 (claude-orch; Owner chose to start Phase 2 locally while the Phase 1 gate waits on AWS) |

## ADR-0017 change (claude-orch, 2026-12-10)
**Reduced by ADR-0017 (accepted 2026-12-10).** Scope is now only: OIDC login-state table, event-feed high-water mark, `jti` replay cache, `users` linked by (issuer, `sub`) with `password_hash` dropped, `mfa_enabled` as a mirror of Keycloak, the changed/new doors and column grants in ADR-0017 D7, and the A2.5 tests that still apply. Everything ADR-0017 D7 marks superseded is out of scope. Paused work in worktree `backend`/`db-t0091` is reused only where it matches this list.

## Goal
Tables and SECURITY DEFINER helpers the `identity` crate needs (spec §5).

Sources: spec `ai-workspace/specs/platform-core.md`, plan `ai-workspace/phases/PHASE2_PLATFORM_CORE.md`, `architecture/domain-model.md` §1, `architecture/module-boundaries.md` (layer 1), ADR-0002 (RLS), ADR-0013 (field encryption), threat model T-0040.

## Acceptance criteria
- [ ] Password hash column (argon2id PHC string), TOTP secret stored encrypted (ADR-0013 shape), recovery codes stored hashed + single-use
- [ ] Invites (token hash, 48 h expiry), password-reset tokens (hash, expiry, single use), failed-login counter + lockout-until per user
- [ ] Pre-login lookups only through SECURITY DEFINER functions owned by app_definer (pattern of 0004); no raw table grant to app_user for pre-tenant reads
- [ ] Reset/role-change can revoke all sessions of a user in one call
- [ ] SQL tests: tokens single-use, expired tokens refused, no plaintext secret column
- [ ] All T-0040 threat model `ai-workspace/reports/security/2026-12-08_1500_T-0040_threat-model-platform-core.md` §3 ACs under D2.3 (login, MFA/recovery, invite, reset) that concern the schema apply: AC-L1/L2, AC-M1 (pending-MFA ticket state), AC-M2 (TOTP replay), AC-S2 (hashed session token), AC-M3 (recovery codes keyed hash, one-use race), AC-M6 (TOTP seed under the platform key), AC-I2 (invite token hashed; cancel/resend invalidates), AC-I6 (invite-acceptance definer door), AC-R1–R3, AC-A6 (pre-tenant security events)
- [ ] Reset token TTL 30 min; invite token bound to (tenant, email, role)
- [ ] Global-state WRITES only through definer functions (failed-login counter, lockout, password set, token consume); runtime roles have no write on global tables
- [ ] Throttle/lockout keyed per account AND per source, not per user only
- [ ] One definer call revokes a user's sessions in ALL tenants (reset, credential change)
- [ ] Does NOT merge until ADR-0002 A2 + the ADR-0013 amendment (T-0098) are ACCEPTED by the Owner
- [ ] Deletion-ledger entry is written only AFTER the DB deletion commits (claude-qa N4 on #174)
- [ ] CI green on the PR head; owner + second-owner sign-offs per team/OWNERSHIP.md
- [ ] Synthetic data only; nothing applied to AWS

## Reduced-scope checklist (ADR-0017 D7) — claude-db
- [x] OIDC login state `auth_login_states` (ADR-0016 D6.2 shape): state + browser binding as SHA-256, nonce + PKCE
  verifier ≤ 10 min (CHECK), single use (DELETE on take) — `identity_doors.rs::login_state_is_single_use_bound_to_the_browser_and_expires_in_10_minutes`, `::login_state_under_concurrency_is_taken_exactly_once`
- [x] Event-feed high-water mark `auth_idp_event_marks` + door `auth_idp_event_apply` (revoke by (issuer, `sub`) in
  every tenant, `mfa_enabled` mirror, mark only forward) + `auth_idp_event_mark` (lag read) — `::event_feed_revokes_everywhere_sets_the_mirror_and_never_replays_an_old_event`
- [x] `jti` replay cache `auth_backchannel_jti` + `auth_backchannel_jti_use`; `auth_revoke_sessions_by_kc_sid` — `::backchannel_logout_revokes_by_sid_for_that_issuer_only_and_jti_is_single_use`
- [x] `users` linked by (`kc_issuer`, `kc_subject`) UNIQUE, set once (trigger); `password_hash` nullable + unreadable
  by every app role (DROP = follow-up, see D1); `mfa_enabled` = mirror — `identity_schema.rs::identity_tables_hold_exactly_the_reviewed_columns_and_no_plaintext_secret`, `::app_definer_column_grants_on_users_are_exactly_the_d7_set`
- [x] D7 doors: changed `auth_create_session` (issuer+sub, `auth_time`, `acr`→`mfa_verified`, `sid`, < 5 min → none),
  `auth_invite_accept` (one door, verified e-mail = invite e-mail, creates `users` with DB id); kept `auth_list_memberships`
  (+ `mfa_required`), `auth_resolve_session` (idle + MFA rule), `auth_switch_session`, `auth_session_touch`,
  `auth_revoke_session`, `auth_revoke_user_sessions`, `auth_invite_lookup`, `auth_purge_expired` (also login state + jti),
  `auth_security_event_record`; new `auth_login_state_put/take`, `auth_find_user_by_subject` — all in `SYSTEM_FUNCTIONS.md`
- [x] Column grants (D7 A2.4 rule 1 changed): app_definer UPDATE on `users` only `mfa_enabled` + link; INSERT only
  (email, link); never `email`/`status` UPDATE; no grant on `password_hash`; runtime roles nothing on global tables —
  `identity_schema.rs::runtime_roles_have_no_privilege_on_identity_tables` + catalog guard
- [x] A2.5 tests that stay: (g) catalog + SYSTEM_FUNCTIONS; (h) invites + login state single use; (i) identical refusals
  `::create_session_refuses_every_wrong_state_alike`; (l) switch never extends `::switch_session_never_extends_…`;
  (m→KC-6 DB part) `::one_call_revokes_a_users_sessions_in_every_tenant`; (n) idle `::idle_timeout_and_touch`;
  (o)/(q) identity_schema; (p) MFA rule `::the_mfa_rule_needs_a_checked_acr_…`; (r) rotation `::replace_token_rotates_only_…`;
  (s) security events `::security_events_keep_only_a_source_prefix_…`; (u-memberships) accept writes under tenant RLS;
  (w) `::invite_accept_creates_the_user_with_a_db_id_and_is_single_use`, `::invite_accept_links_an_existing_person_once_…`
- [x] New tenant table `user_invites`: tenant_id + composite FK + ENABLE+FORCE RLS + NULLIF policy; registered in
  `tests/common/mod.rs` TENANT_TABLES, `tests/isolation` registry (tenant table, FK probe, `definer_read` allow-list), drill seed
- Original ACs above: credential/TOTP/recovery/reset/throttle/lockout items are **superseded** by ADR-0017 D7 (Keycloak) and
  were not built; invite ACs (hash, 48 h, bound to tenant+email+roles, cancel/resend invalidates, definer accept door,
  single use) are met; "revoke all sessions in all tenants in one call" met (`auth_revoke_user_sessions` /
  event feed); deletion-ledger ordering is a crate concern (T-0093), no ledger table in this card; merge gate
  "ADR-0002 A2 + ADR-0013 amendment" replaced by ADR-0017 (ACCEPTED 2026-12-10).

## Decisions (claude-db, defaults chosen for speed — reviewers may overrule)
- **D1** `users.password_hash`: made nullable and unreadable now (column grants: app_definer has no SELECT on it), **DROP
  in a follow-up card**. Reason: release policy expand/contract (N-1 code runs on schema N); the column is still written
  by fixtures outside my zone (`backend/crates/access/src/testing.rs`, `tests/isolation` fixture, drill `synthetic-seed.sql`).
  `auth_find_user` stays (returns NULL hash) until the same follow-up drops it. Follow-up for orch: one small card
  (db + backend + qa + devops files) "drop users.password_hash + auth_find_user".
- **D2** Link columns named `kc_issuer` / `kc_subject` (text, length-checked, pair-or-none, UNIQUE); set-once trigger
  (change = platform action T-0099 with its own migration).
- **D3** Sessions: `authenticated_at` (= `auth_time`), `mfa_verified`, `idle_timeout_s` (300–3600), `idle_expires_at`,
  `last_seen_at`, `kc_sid`; a BEFORE INSERT trigger fills safe values for rows written without the doors (fixtures, drill seed).
- **D4** Login-state `flow` ∈ login / reauth / invite_accept; invite_accept carries the invite token SHA-256 across the round trip.
- **D5** `jti` stored as SHA-256 (caller hashes issuer+jti); kept 1–60 min (clamped).
- **D6** Event mark per (issuer, feed ∈ user_events/admin_events); order key (event time, event id); `polled_at` =
  last successful poll (API lag check); NULL event time = heartbeat.
- **D7** `auth_security_events`: no account MAC (D7); source stored only as /24 (IPv4) or /64 (IPv6) prefix, cut by the door.
- **D8** `user_invites` tenant-owned with an extra `definer_read` SELECT policy for app_definer (ADR-0002 A2.4 rule 3) →
  allow-listed in catalog.rs + isolation registry; **needs claude-security confirmation**. Close-only trigger (revoke or
  accept once, nothing else changes); one open invite per (tenant, e-mail); per-tenant unique token hash and doors refuse
  a hash matching > 1 row.
- **D9** MFA rule privileged role codes v1 hard-coded `owner`, `hr_admin` (catalog flag later, T-0094 follow-up).
- **D10** `auth_list_memberships` result gains `mfa_required` → DROP + CREATE (new signature, SYSTEM_FUNCTIONS rule).
- **D11** Restore drill (claude-devops files, sign-off needed): seed rows for `user_invites` in `synthetic-seed-tenant.sql`,
  and `drill.sh` fingerprint compares a NULL `relacl` as `acldefault()` — after `REVOKE SELECT ON users FROM app_definer`
  the ACL equals the owner default, pg_dump writes nothing, restore shows NULL (same rights). Negative control
  (`REVOKE ALL ON users FROM app_migrator` at restore) still FAILS the drill. Issue: `reports/issues/2026-12-11_claude-db_T-0091-drill-acl-default.md`.
- **D12** `tests/isolation` (T-0041 lock, claude-qa): registry rows only (tenant table, 4 global tables, FK probe,
  `definer_read`), plus `mfa_verified` on one coverage fixture session — as orch asked ("register any new tenant table").
- **D13** ADR-0002 A1.1 allow-list text for the 4 new global tables is orch/security's (D7 "need A1.1 allow-list rows").

## Evidence (2026-12-11, own Postgres 17.6 `db-t0091k` :55491, branch rebased on origin/main b9144f2)
- `cargo test -p db` → **90 passed, 0 failed** (incl. identity_schema 6, identity_doors 16, catalog, isolation, auth_functions)
- `tests/isolation` suite → **38 passed, 0 failed** (catalog_hardening 5, coverage 12, pool_leak 4, role_canary 1, sql_layer 10, static_scan 5, unit 1)
- rest of workspace (`--workspace --exclude db`) → all green
- `cargo clippy -D warnings` (db, isolation) clean; `cargo fmt --check` clean (backend, isolation)
- Restore drill (`drill.sh` in postgres:17.6 image, network none) → **PASS**; negative control → FAIL as expected
- Not applied to AWS; synthetic data only.

## Log
- 2026-12-11 claude-orch: card created
- 2026-12-11 claude-orch: applied claude-qa PR #169 review F1–F7 + minors and claude-security T-0040 notes (#169 comments)
- 2026-12-11 claude-orch: applied claude-qa PR #172 notes n1–n8
- 2026-12-12 claude-orch: QA N4 on #174
- 2026-12-11 claude-db: claimed (reduced scope per ADR-0017 D7); branch `task/T-0091-identity-keycloak-reduced`,
  worktree `C:\dev\Datropix_HR\.claude\worktrees\db-t0091k`, own Postgres `db-t0091k` :55491
- 2026-12-11 claude-db: done → REVIEW (claude-qa + claude-security; claude-devops sign-off on drill files; Owner sign-off)
