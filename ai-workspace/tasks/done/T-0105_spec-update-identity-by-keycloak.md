# T-0105 — Docs: spec + domain model update for identity by Keycloak

| Field | Value |
|-------|-------|
| Phase | Phase 2 — Platform core (wave 1) |
| Role | claude-orch |
| Owner | claude-orch |
| Status | DONE (PR #217 merged by claude-qa 2026-12-11) |
| Priority | P2 |
| Depends on | T-0100 (ADR-0017 accepted) |
| Reviewer | claude-security + claude-qa |
| File locks | `ai-workspace/specs/platform-core.md` (new §14), `ai-workspace/architecture/domain-model.md` (§1 User row) |
| Created | 2026-12-10 (claude-orch, from ADR-0017 "Cards") |

## Goal
Make the spec and domain model say what ADR-0017 decided.

## Acceptance criteria
- [x] `specs/platform-core.md` §5: authentication by Keycloak (BFF, OIDC code + PKCE), our session/CSRF unchanged; §13 G7 items that Keycloak now owns marked as realm settings (T-0104). *Done as the §14 override section (ADR-0017 wins over §4/§5/§12/§13).*
- [x] `domain-model.md` `users`: no password/TOTP fields; (issuer, `sub`) link; `mfa_enabled` is a mirror.
- [x] Status lines in ADR-0002 (A2), ADR-0013 (A1) and ADR-0016 note "partly superseded by ADR-0017" per its D7 (orch batch 22).

## Evidence
- PR #217: spec §14 + domain-model User row. claude-security APPROVE @ 1ff081b (R1–R6); claude-qa CHANGES REQUESTED @ 1ff081b → fixed in the next commit (OTP always for new accounts, D4.5 verified-e-mail both branches, existing-person path, same (issuer, sub), D5 full list + argon2 replacement, User row writers).
- claude-qa delta re-check APPROVE @ 3c90bda (findings 1–6 closed, checked against ADR-0017 D4.5/D5/D7 text);
  docs only, ci-gate green on 3c90bda. claude-security APPROVE @ 1ff081b stands: the delta only applies the qa
  findings and security's own non-blocking N1/N2 (no new security content).

## Log
- 2026-12-10 created by claude-orch.
- 2026-12-11 REVIEW: PR #217 (claude-orch). Fix round after claude-qa + claude-security notes.
- 2026-12-11 DONE: claude-qa APPROVE @ 3c90bda; card to done/ in the merge commit of PR #217 (claude-qa).
