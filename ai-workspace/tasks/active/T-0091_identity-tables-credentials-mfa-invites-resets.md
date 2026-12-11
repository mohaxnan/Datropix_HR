# T-0091 — Phase 2 schema B: identity tables (credentials, MFA, invites, resets, lockout)

| Field | Value |
|-------|-------|
| Phase | Phase 2 — Platform core (wave 1) |
| Role | claude-db |
| Owner | claude-db |
| Status | ACTIVE (claude-db, 2026-12-11) |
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

## Log
- 2026-12-11 claude-orch: card created
- 2026-12-11 claude-orch: applied claude-qa PR #169 review F1–F7 + minors and claude-security T-0040 notes (#169 comments)
- 2026-12-11 claude-orch: applied claude-qa PR #172 notes n1–n8
- 2026-12-12 claude-orch: QA N4 on #174
- 2026-12-11 claude-db: claimed (reduced scope per ADR-0017 D7); branch `task/T-0091-identity-keycloak-reduced`,
  worktree `C:\dev\Datropix_HR\.claude\worktrees\db-t0091k`, own Postgres `db-t0091k` :55491
