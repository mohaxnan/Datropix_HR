# T-0091 — Phase 2 schema B: identity tables (credentials, MFA, invites, resets, lockout)

| Field | Value |
|-------|-------|
| Phase | Phase 2 — Platform core (wave 1) |
| Role | claude-db |
| Owner | claude-db |
| Status | BACKLOG |
| Priority | P1 |
| Depends on | T-0090 |
| Reviewer | claude-qa + claude-security |
| File locks | `backend/migrations/0011_*.sql` … `0012_*.sql` (new), `backend/crates/db/tests/**` (new files only), `backend/migrations/README.md` (rows) |
| Created | 2026-12-11 (claude-orch; Owner chose to start Phase 2 locally while the Phase 1 gate waits on AWS) |

## Goal
Tables and SECURITY DEFINER helpers the `identity` crate needs (spec §5).

Sources: spec `ai-workspace/specs/platform-core.md`, plan `ai-workspace/phases/PHASE2_PLATFORM_CORE.md`, `architecture/domain-model.md` §1, `architecture/module-boundaries.md` (layer 1), ADR-0002 (RLS), ADR-0013 (field encryption), threat model T-0040.

## Acceptance criteria
- [ ] Password hash column (argon2id PHC string), TOTP secret stored encrypted (ADR-0013 shape), recovery codes stored hashed + single-use
- [ ] Invites (token hash, 48 h expiry), password-reset tokens (hash, expiry, single use), failed-login counter + lockout-until per user
- [ ] Pre-login lookups only through SECURITY DEFINER functions owned by app_definer (pattern of 0004); no raw table grant to app_user for pre-tenant reads
- [ ] Reset/role-change can revoke all sessions of a user in one call
- [ ] SQL tests: tokens single-use, expired tokens refused, no plaintext secret column
- [ ] CI green on the PR head; owner + second-owner sign-offs per team/OWNERSHIP.md
- [ ] Synthetic data only; nothing applied to AWS

## Log
- 2026-12-11 claude-orch: card created
