# T-0105 — Docs: spec + domain model update for identity by Keycloak

| Field | Value |
|-------|-------|
| Phase | Phase 2 — Platform core (wave 1) |
| Role | claude-orch |
| Owner | claude-orch |
| Status | REVIEW (PR, claude-orch 2026-12-11) |
| Priority | P2 |
| Depends on | T-0100 (ADR-0017 accepted) |
| Reviewer | claude-security + claude-qa |
| File locks | `ai-workspace/specs/platform-core.md` (§5, §13), `ai-workspace/architecture/domain-model.md` (§1 users) |
| Created | 2026-12-10 (claude-orch, from ADR-0017 "Cards") |

## Goal
Make the spec and domain model say what ADR-0017 decided.

## Acceptance criteria
- [x] `specs/platform-core.md` §5: authentication by Keycloak (BFF, OIDC code + PKCE), our session/CSRF unchanged; §13 G7 items that Keycloak now owns marked as realm settings (T-0104).
- [x] `domain-model.md` `users`: no password/TOTP fields; (issuer, `sub`) link; `mfa_enabled` is a mirror.
- [x] Status lines in ADR-0002 (A2), ADR-0013 (A1) and ADR-0016 note "partly superseded by ADR-0017" per its D7 (orch batch 22).

## Log
- 2026-12-10 created by claude-orch.
