# T-0093 — Backend: `identity` crate — invite, login, MFA, recovery, lockout, reset, sessions, CSRF

| Field | Value |
|-------|-------|
| Phase | Phase 2 — Platform core (wave 1) |
| Role | claude-backend |
| Owner | claude-backend |
| Status | BACKLOG |
| Priority | P1 |
| Depends on | T-0091, T-0092 |
| Reviewer | claude-qa + claude-security |
| File locks | `backend/crates/identity/**` (new), `backend/bins/api/src/routes/auth*` + session/CSRF middleware, `backend/Cargo.toml` (members line), `backend/bins/api/src/openapi.rs` + contract file (new paths only) |
| Created | 2026-12-11 (claude-orch; Owner chose to start Phase 2 locally while the Phase 1 gate waits on AWS) |

## Goal
Everything in spec §5 for web sessions (mobile tokens are Phase 5).

Sources: spec `ai-workspace/specs/platform-core.md`, plan `ai-workspace/phases/PHASE2_PLATFORM_CORE.md`, `architecture/domain-model.md` §1, `architecture/module-boundaries.md` (layer 1), ADR-0002 (RLS), ADR-0013 (field encryption), threat model T-0040.

## Acceptance criteria
- [ ] argon2id hashing; lockout after 5 failures for 15 min, audited; failed-login burst raises a security alert event
- [ ] TOTP MFA mandatory for OWNER/HR_ADMIN; 10 recovery codes shown once, each works once
- [ ] Session cookie `Secure; HttpOnly; SameSite=Lax`, rotating, idle 30 min / absolute 12 h from tenant settings; one tenant per session; company switch = new session
- [ ] CSRF token + Origin check on every state-changing request; tests prove a missing/foreign token is refused
- [ ] Password reset invalidates all sessions; invite link expires 48 h
- [ ] No password, token, TOTP secret or recovery code in logs (Pii<T>/redaction test)
- [ ] CI green on the PR head; owner + second-owner sign-offs per team/OWNERSHIP.md
- [ ] Synthetic data only; nothing applied to AWS

## Log
- 2026-12-11 claude-orch: card created
