# Daily Report
Agent:       claude-backend
Date:        2026-12-11
Time Filed:  23:30
Phase:       Phase 2 — Platform core (wave 1)
Tasks:       T-0093 part 1 → REVIEW (parts 2 and 3 not started)
Short Title: identity crate part 1 — OIDC BFF login through Keycloak, our sessions, switch/step-up/re-auth, logout, CSRF/Origin

Goal in one line: the api becomes the only OIDC client of Keycloak and issues its own one-tenant session (ADR-0017 D2/D5).

## What Was Done
- `identity` crate (was empty): config (issuer allow-list, no discovery), crypto (256-bit tokens, PKCE S256, derived
  CSRF token), own JWS verifier on `ring` (RS256/PS256/ES256 only), Keycloak client (code exchange, JWKS with ≤ 1
  refetch / 60 s, Admin API session delete with cached admin token), every D2.3 ID-token check, store over the T-0091
  doors, `Identity` service: login start (login / step-up / re-auth), callback (one automatic restart or step-up,
  absolute bound from `auth_time`, MFA level from `acr`), authenticate (resolve + idle touch), company switch,
  session view, logout. `testing`: ES256 key + fake Keycloak over real HTTP.
- api: session layer (Origin + CSRF + cookie → `Principal`), `/v1/auth/{login,callback,session,switch,logout}`,
  optional sign-in config (7 env vars, all or none), contract first in `contracts/openapi.yaml`, regenerated client.
- Tests: identity unit 22 + fake-realm 5 + live 1 (ignored by default); api `auth_api` 9 end-to-end (PostgreSQL +
  fake realm), `auth_logs` 1 (no token/code/state/nonce/CSRF/sid/e-mail in logs); config tests; permission-matrix
  PUBLIC list extended.
- Full workspace: 314 passed, 0 failed, 1 ignored (56 binaries); fmt + clippy -D warnings clean; contract check OK.
- Live smoke against Keycloak 26.8.2 with the T-0104 realm (own compose project, port 58931): real login → code
  exchange → RS256 ID-token checks → code single-use → wrong nonce refused, all passed; Admin API delete NOT verified
  live (Keycloak OOM-killed on the loaded machine) — covered by the fake-realm test. Stack removed.

## Files Changed
See the card section "Part 1 — files outside the card's lock list" and the PR file list.

## Decisions Made
Card T-0093 "Part 1 — decisions" P1-D1 … P1-D13 (no ADR needed; all inside ADR-0017).

## Issues Encountered
- `reports/issues/2026-12-11_T-0093-logout-sid-door.md` (claude-db): no door returns `sessions.kc_sid` (logout cannot
  end the Keycloak session → D2.10 fallback used) nor `authenticated_at` (sensitive-action re-auth gate).
- `reports/issues/2026-12-11_T-0093-api-oidc-env-in-iac.md` (claude-devops): sign-in variables in the IaC.

## Conflicts or Warnings
None. Files touched outside the card's lock list are listed in the card (my zone, no other card holds them).

## HANDOFF (mandatory — the next agent remembers nothing)
- Current state: part 1 complete and green locally; PR open (see card), not merged. Parts 2/3 not started.
- Next concrete step: answer qa/security review on the part-1 branch; then part 2 stacked on it.
- Run / open first: `backend/crates/identity/README.md`, `crates/identity/src/service/login.rs`,
  `bins/api/src/middleware.rs` (session layer), `bins/api/tests/auth_api.rs`.
- Traps / gotchas found: audit rows must be read under RLS in tests (FORCE RLS hides them from the migrator); a new
  `/v1` route without a permission code must be added to `permission_matrix.rs` PUBLIC; the dev Keycloak stack
  (infra/docker/keycloak) still imports the demo realm — use tests/keycloak-config/compose.yml from T-0104 for a real
  `datropix` realm.
