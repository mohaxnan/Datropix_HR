# T-0104 — Security: Keycloak realm baseline as code + config tests

| Field | Value |
|-------|-------|
| Phase | Phase 2 — Platform core (wave 1) |
| Role | claude-security |
| Owner | claude-security |
| Status | REVIEW |
| Priority | P1 |
| Depends on | T-0100 (ADR-0017 accepted), T-0102 (local spike) |
| Reviewer | claude-qa + claude-devops + Owner sign-off (auth change, PROTOCOL §7) |
| File locks | `infra/keycloak/realms/**`, `tests/keycloak-config/**` |
| Created | 2026-12-10 (claude-orch, from ADR-0017 "Cards") |
| Started | 2026-12-10 (claude-security) |

## Goal
The tenant realm and the `datropix-platform` realm defined as code, with tests that fail if a setting drifts.

## Acceptance criteria
- [x] Realm exports for the tenant realm (Organizations on) and the separate platform-admin realm; one realm per environment.
- [x] Baseline: password ≥ 12 chars ≤ 256 bytes, Argon2, temporary lockout, OTP always asked once enrolled, self-service e-mail change off, IdP-asserted `email_verified` not trusted, back-channel logout on, no implicit flow, our API the only confidential client (code + PKCE).
- [ ] KC-7 / KC-8 config tests run against a local Keycloak in CI. — **tests done and green locally; the CI job is claude-devops' file** (issue below). Open until that job exists.
- [x] Verify on 26.8.2 and record: OTP secret at rest, exact event type names, back-channel behaviour on reset, fine-grained admin permissions for the provisioning client (R3).
- [x] Exploit-level detail stays in the private repo.

## Evidence (2026-12-11)
- `node --test tests/keycloak-config/static.test.mjs` → **18 / 18 pass**.
- `node --test --test-concurrency=1 tests/keycloak-config/live.test.mjs` against the test stack
  (`bash tests/keycloak-config/run.sh`, Keycloak 26.8.2 by digest) → **24 / 24 pass**, ≈ 4 min.
  KC-8: both realms equal the files (closed world for clients/IdPs/required actions, flows, scope mappings,
  service-account roles, user profile); drift detection proven. KC-7: password policy, Argon2id, ROPC/implicit/
  client-credentials refused, PKCE S256 + exact redirect, no registration/DCR, impersonation off, headers,
  generic login + reset answers, lockout, e-mail/username not user-editable, OTP at LoA 1 + once at LoA 2,
  code reuse refused, LoA 2 forces enrolment, no offline/refresh token, reset keeps OTP, max_auth_age 300,
  trust-e-mail off, events config; KC-10 baseline for the two service accounts; platform OTP at first login.
- Facts: `infra/keycloak/realms/README.md` "Facts verified" + report
  `ai-workspace/reports/security/2026-12-11_0800_T-0104-keycloak-realm-baseline.md`.
- Private detail: `Datropix_HR-private/ai-workspace/reports/security/2026-12-11_0800_T-0104-keycloak-baseline-detail.md`.

## Decisions taken (sensible defaults, Owner asked for speed)
- Default role keeps `offline_access` + `uma_authorization` (26.8.2 import forces them); safety comes from no
  client offering the scope — tested live.
- `allow-access-authenticator` as the final LoA-2 step (needed by 26.8.2); position pinned by static test.
- `post.logout.redirect.uris` = `+` (the one exact redirect URI).
- FGAP v2 not enabled; R3 handled by event-feed alerting (ADR-0017).

## Issues raised
- `ai-workspace/reports/issues/2026-12-11_0700_claude-security_T-0104-keycloak-config-ci-job.md` (claude-devops: CI job, dev mount, prod overlay, edge rate limit).
- `ai-workspace/reports/issues/2026-12-11_0805_claude-security_end-app-sessions-on-password-change.md` (claude-backend).

## Log
- 2026-12-10 created by claude-orch.
- 2026-12-10 claimed by claude-security; realm files + suites written (session ended mid-work).
- 2026-12-11 resumed: live suite run on 26.8.2, 3 config gaps fixed, facts recorded, 18/18 + 24/24 → REVIEW.
