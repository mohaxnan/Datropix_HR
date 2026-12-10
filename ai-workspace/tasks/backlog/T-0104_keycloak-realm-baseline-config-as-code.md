# T-0104 — Security: Keycloak realm baseline as code + config tests

| Field | Value |
|-------|-------|
| Phase | Phase 2 — Platform core (wave 1) |
| Role | claude-security |
| Owner | claude-security |
| Status | BACKLOG |
| Priority | P1 |
| Depends on | T-0100 (ADR-0017 accepted), T-0102 (local spike) |
| Reviewer | claude-qa + claude-devops + Owner sign-off (auth change, PROTOCOL §7) |
| File locks | `infra/keycloak/realms/**`, `tests/keycloak-config/**` |
| Created | 2026-12-10 (claude-orch, from ADR-0017 "Cards") |

## Goal
The tenant realm and the `datropix-platform` realm defined as code, with tests that fail if a setting drifts.

## Acceptance criteria
- [ ] Realm exports for the tenant realm (Organizations on) and the separate platform-admin realm; one realm per environment.
- [ ] Baseline: password ≥ 12 chars ≤ 256 bytes, Argon2, temporary lockout, OTP always asked once enrolled, self-service e-mail change off, IdP-asserted `email_verified` not trusted, back-channel logout on, no implicit flow, our API the only confidential client (code + PKCE).
- [ ] KC-7 / KC-8 config tests run against a local Keycloak in CI.
- [ ] Verify on 26.8.2 and record: OTP secret at rest, exact event type names, back-channel behaviour on reset, fine-grained admin permissions for the provisioning client (R3).
- [ ] Exploit-level detail stays in the private repo.

## Log
- 2026-12-10 created by claude-orch.
