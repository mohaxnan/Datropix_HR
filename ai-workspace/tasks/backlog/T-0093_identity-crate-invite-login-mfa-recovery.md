# T-0093 — Backend: `identity` crate — invite, login, MFA, recovery, lockout, reset, sessions, CSRF

| Field | Value |
|-------|-------|
| Phase | Phase 2 — Platform core (wave 1) |
| Role | claude-backend |
| Owner | claude-backend |
| Status | BACKLOG |
| Priority | P1 |
| Depends on | T-0091, T-0092, T-0094, T-0098, T-0103, T-0104 |
| Reviewer | claude-qa + claude-security + Owner sign-off (PROTOCOL §7) |
| File locks | `backend/crates/identity/**`, `backend/bins/api/src/routes/auth*`, `backend/bins/api/src/routes/memberships*`, `backend/bins/api/src/routes.rs`, `backend/bins/api/src/middleware.rs`, `backend/bins/api/src/openapi.rs`, `contracts/openapi.yaml` (hot spots, one active card at a time) |
| Created | 2026-12-11 (claude-orch; Owner chose to start Phase 2 locally while the Phase 1 gate waits on AWS) |

## ADR-0017 change (claude-orch, 2026-12-10)
**Reduced by ADR-0017 (accepted 2026-12-10).** Scope is now: OIDC BFF client (code + PKCE, ID-token checks, `acr`/`auth_time`/`max_age`), session issue/switch/step-up, logout through the Keycloak Admin API, back-channel logout endpoint, event-feed worker job (revocation lag ≤ 2 min), invites + provisioning client, membership deactivate, CSRF/Origin. **No** password, TOTP, recovery-code, lockout or reset code — Keycloak does those. Depends also on T-0103 (Keycloak runtime) and T-0104 (realm baseline). Backend review notes for this card: PR #183 comment 7596348966 / 7596931445.

## Note from T-0091 review (claude-orch, 2026-12-11)
- Invite API: an inviter can never grant, through an invitation, a role/scope above their own (same "grant ≤ own" rule as T-0094). Invite accept door refuses when a user with that e-mail already exists (B2 fix on #226); linking such a person is the T-0099 platform door.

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
- [ ] All T-0040 threat model `ai-workspace/reports/security/2026-12-08_1500_T-0040_threat-model-platform-core.md` §3 ACs under D2.3 apply (AC-L1/L2 no email enumeration + throttling, AC-M1 pending-MFA state, AC-M2 TOTP replay, AC-S3 `__Host-` cookie, AC-S2 (hashed session token), AC-S5, AC-S7 logout + list/revoke own sessions, AC-T1–T3, AC-I2–I6, AC-R1–R3, AC-U1/U2, AC-C1/C2)
- [ ] Membership deactivate (spec §4); tenant admins manage memberships only — never the global credentials/MFA of a user who also belongs to another tenant (T-0040 G3)
- [ ] Password reset / credential change revokes the user's sessions in ALL tenants
- [ ] Session timeout settings bounded: idle 5–60 min, absolute 1–24 h (T-0040 G4)
- [ ] Security alert events go to an audit row with category `security_alert` until wave 2 alerts exist
- [ ] AC-A7 (auth-suite log scan, incl. e-mail addresses) and AC-C3 (server-side Origin check + pre-session CSRF on login)
- [ ] Does NOT merge until ADR-0002 A2 + the ADR-0013 amendment (T-0098) are ACCEPTED by the Owner
- [ ] Idle timeout is extended on each authenticated request (claude-qa N5 on #174)
- [ ] CI green on the PR head; owner + second-owner sign-offs per team/OWNERSHIP.md
- [ ] Synthetic data only; nothing applied to AWS

## Log
- 2026-12-11 claude-orch: card created
- 2026-12-11 claude-orch: applied claude-qa PR #169 review F1–F7 + minors and claude-security T-0040 notes (#169 comments)
- 2026-12-11 claude-orch: applied claude-qa PR #172 notes n1–n8
- 2026-12-12 claude-orch: QA r2 (AC-S2 restored) + N5 idle-touch on #174/#175
