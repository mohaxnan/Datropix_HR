# T-0093 — Backend: `identity` crate — invite, login, MFA, recovery, lockout, reset, sessions, CSRF

| Field | Value |
|-------|-------|
| Phase | Phase 2 — Platform core (wave 1) |
| Role | claude-backend |
| Owner | claude-backend |
| Status | REVIEW — part 1 of 3 (login, session, switch, step-up, re-auth, logout, CSRF/Origin); parts 2–3 not started |
| Priority | P1 |
| Depends on | T-0091, T-0092, T-0094, T-0098, T-0103, T-0104 |
| Reviewer | claude-qa + claude-security + Owner sign-off (PROTOCOL §7) |
| File locks | `backend/crates/identity/**`, `backend/bins/api/src/routes/auth*`, `backend/bins/api/src/routes/memberships*`, `backend/bins/api/src/routes.rs`, `backend/bins/api/src/middleware.rs`, `backend/bins/api/src/openapi.rs`, `contracts/openapi.yaml` (hot spots, one active card at a time); part 3 adds: `backend/crates/access/src/{users,roles,change_log}.rs`, `backend/crates/audit/src/access_log.rs`, `backend/migrations/0088_invite_kind_membership_sessions.sql` + `AREA.md` row, `backend/crates/db/tests/identity_schema.rs` + `SYSTEM_FUNCTIONS.md` row (claude-db sign-off), `backend/bins/api/tests/{invites_api,permission_matrix}.rs`, `backend/crates/identity/tests/keycloak_client.rs`, `packages/api-client/**` (generated) |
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

## Delivery in parts (claude-orch instruction 2026-12-11: one PR per part)
| Part | Scope | Branch / PR | State |
|------|-------|-------------|-------|
| 1 | OIDC BFF client (code + PKCE S256, D2.3 ID-token checks, `acr`/`auth_time`/`max_age`), session issue / switch / step-up / re-auth, logout (our side + Admin API client), CSRF + Origin, `/v1/auth/*` contract | `task/T-0093-identity-bff-part1` | REVIEW |
| 2 | back-channel logout endpoint (D2.11) + event-feed worker job (D2.12, ≤ 2 min) + feed-lag gate | — | not started |
| 3 | invites + provisioning client (accept door from T-0091) + membership deactivate | `task/T-0093-p3` | REVIEW (claimed 2026-12-26 by claude-backend) |

The AC list above is the pre-ADR-0017 text; ADR-0017 D7 decides which ACs moved to Keycloak (T-0104 KC-7) — part 1
does not tick password/TOTP/lockout/reset/recovery ACs (no such code here, by design).

### Part 1 — decisions (sensible defaults, Owner asked for speed; reviewers may challenge any)
- **P1-D1 No discovery fetch.** Every Keycloak URL is derived from `OIDC_ISSUER` (`…/protocol/openid-connect/{auth,token,certs}`, `…/admin/realms/<realm>/sessions/<sid>`); nothing is taken from a response or a request (D2.1, AC-I5). Redirects are never followed.
- **P1-D2 Own JWS verifier on `ring`** (already in the tree via rustls) instead of a JWT crate: RS256 / PS256 / ES256 only, `kid` required, `crit` refused. New crates: `reqwest 0.12` (rustls on ring, no OpenSSL), `ring 0.17`, `base64 0.22`, `url 2.5` (all already in Cargo.lock except reqwest and its hyper-rustls/webpki-roots deps).
- **P1-D3 CSRF token = SHA-256("datropix-csrf-v1:" ‖ cookie token)**, base64url. Stateless (no DB column), unreadable cross-site, rotates with the session. Pre-session routes use the same derivation over the pre-session cookie.
- **P1-D4 Origin/CSRF scope.** Every non-GET/HEAD/OPTIONS request that carries one of our cookies (or targets `/v1/auth/login|callback`) must send `Origin` = `WEB_ORIGIN` exactly; with a session cookie also `X-CSRF-Token`. A request without our cookies cannot forge a signed-in user, so it is not checked (it is unauthenticated anyway).
- **P1-D5 One automatic redirect per sign-in**, tracked in the nonce's first character (`n` first / `r` restart / `s` step-up / `a` re-auth): the nonce returns inside the signed ID token, so it cannot be altered. No schema change needed.
- **P1-D6 New login `max_age` = 24 h** (platform max; the tenant is unknown before the callback). The callback applies the chosen tenant's absolute bound from `auth_time` (D2.8) → restart with `prompt=login`, `max_age=0` if < 5 min remain. Step-up from a session: `max_age` = the session's remaining time.
- **P1-D7 Tenant choice at callback:** the requested `tenant_id` (must be a membership), else the first membership (by English name) the login's level satisfies, else the first one (→ step-up).
- **P1-D8 Brokered (SSO) logins are refused** until the SSO connection data exists (D4.3 fail closed).
- **P1-D9 Session cookie without `Max-Age`** (browser session); the server enforces idle/absolute. Pre-session cookie `Max-Age=600`.
- **P1-D10 Logout Keycloak half:** the Admin API client is built and tested live, but no door returns `sessions.kc_sid` → D2.10 failure path today (session revoked, warning, `__Host-datropix_relogin` → next authorize `prompt=login`). Issue `2026-12-11_T-0093-logout-sid-door` (claude-db).
- **P1-D11 Sign-in config is optional** (all seven variables or none). Missing → nobody can sign in (fail closed), `/v1/auth/*` 503, warning at start outside local/test. Not a start failure, so the existing staging deploy keeps working until claude-devops adds the variables (issue `2026-12-11_T-0093-api-oidc-env-in-iac`).
- **P1-D12 Audit:** `identity.session.create` / `.switch` / `.revoke` rows in the tenant, in the same transaction as the session door; pre-tenant events (`login_succeeded`, `callback_refused`, `reauth_*`, `email_mismatch`) via `auth_security_event_record`.
- **P1-D13 Client IP** is not recorded yet (needs the trusted-proxy config; same open point as T-0092).

### Part 1 — files outside the card's lock list (necessary, my zone, no other card holds them)
`backend/crates/identity/**` (locked) · `backend/bins/api/src/{routes/auth.rs, routes.rs, middleware.rs, openapi.rs}` (locked) ·
`contracts/openapi.yaml` (locked) · plus: `backend/bins/api/{Cargo.toml, src/config.rs, src/lib.rs, src/main.rs}`,
`backend/bins/api/tests/{auth_api.rs, auth_logs.rs, permission_matrix.rs (PUBLIC list)}`, `backend/Cargo.lock`,
`packages/api-client/src/*` (generated), `.env.example` (append), issues ×2.

### Evidence (part 1) — 2026-12-11, worktree `.claude/worktrees/backend-t0093`, own Postgres 127.0.0.1:55432
- `cargo fmt --all -- --check` → clean. `cargo clippy --workspace --all-targets --all-features -- -D warnings` → clean.
- `cargo test --workspace --no-fail-fast` → **56 test binaries, 314 passed, 0 failed, 1 ignored** (the live test).
  New: identity unit 22 (config, crypto incl. RFC 7636 App. B vector, JWS alg allow-list / tampering / key fit,
  every D2.3 claim check incl. skew bounds, nonce markers, tenant choice, G4 clamp) · `identity/tests/keycloak_client.rs`
  5 (fake realm over HTTP: JWKS refetch once for 5 forged kids, forged signature with the published kid, alg none/HS256,
  Admin API delete with one cached admin token, path-segment encoding of the sid, wrong secret) · api
  `tests/auth_api.rs` 9 (sign-in → session → `/v1` call → logout incl. cookie attributes, SHA-256 at rest, kc_sid kept,
  audit row; CSRF/Origin: missing/foreign/empty token, missing/foreign/`null` Origin, pre-session CSRF on callback;
  callback refusals: replayed state, other browser's state, wrong iss/aud, expired, bad nonce, unknown acr, no
  auth_time, brokered login, unknown kid, alg none, unknown subject, refused code, foreign tenant — each 401, no
  session, `callback_refused` event; KC-2 step-up once + mirror; KC-3 restart with prompt=login/max_age=0, second
  short result refused, expiry = auth_time + 720 min; switch + MFA step-up + 404 + audit; re-auth: needs a session,
  auth_time ≤ 5 min, same user, rotation; KC-13 e-mail never copied; 503 without config) · `tests/auth_logs.rs` 1
  (AC-A7/KC-9: no token, code, state, nonce, CSRF, sid or `@` in the logs of a full flow) · api config tests.
- Contract: `npm --prefix contracts/tools run generate` + `run ci` → 21/21 tool tests, "Contract check OK: lint
  clean, server matches contracts/openapi.yaml, client up to date", typecheck OK.
- **Live against Keycloak 26.8.2 + the T-0104 realm** (branch head 006aff6; own compose project `backend-t0093-kc`,
  port 58931, throwaway passwords in the session scratchpad; `identity/tests/live_keycloak.rs`, ignored by default):
  real login form for a synthetic user → 302 to our redirect URI with our `state` → the crate's code exchange
  (client_secret_basic + PKCE S256) → the crate's ID-token checks on the realm's **RS256** key (`acr` = `loa1`,
  `sub` = Keycloak user id, `auth_time` fresh, `email_verified`, no `identity_provider`) → second exchange of the
  same code refused (Keycloak logged `CODE_TO_TOKEN_ERROR`) → wrong nonce refused. Passed in 2 runs.
  **NOT verified live:** the Admin API session delete (KC-12 server side): run 1 failed on an expired master admin
  token (60 s lifetime, fixed: the test re-fetches it), run 3 hit an OOM kill of the Keycloak container (exit 137 —
  the machine ran ~20 containers of other agents). The delete is covered by the fake-realm test; QA can run the live
  test with the command in its header. The stack was removed afterwards (`down -v`).
- Not verified: idle timeout expiry in real time (the door `auth_session_touch` is claude-db's, tested there; our
  side calls it on every authenticated request); CI run (pushed once at the end, see PR).

### Fix round 1 (PR #246: claude-security 7620054779, claude-qa 7620415305) — 2026-12-12
**Owner direction (via claude-orch):** maintained libraries instead of hand-written protocol code.
- **openidconnect 4.1.0** (MIT) now does the authorize URL, code + PKCE S256 exchange, JWKS, ID-token signature,
  `alg` allow-list, `crit`, iss/aud/exp/nonce. Our D2.3 rules stay as verifier hooks (± 5 min skew, iat, auth_time,
  pinned acr) plus azp / nbf / sub+sid bounds. `jws.rs` and our PKCE helper deleted. Library errors are reduced to a
  kind (its messages quote claims). Multi-audience tokens are now refused (library default: no other audience).
- **governor 0.10.4** (MIT/Apache) for the G2 rate limit, used directly instead of `tower_governor`: only two routes
  are limited (one tower layer cannot target them in our single router), and tower_governor's defaults pull `tonic` +
  axum's default features. Decision FR-D1.
- Supply chain: `openidconnect` → `rsa` 0.9 → RUSTSEC-2023-0071 (Marvin; private-key timing, we only verify). Issue
  `reports/issues/2026-12-12_T-0093-rsa-advisory-deny-entry.md` with the exact deny.toml entry (claude-devops +
  claude-security sign-off) — the `supply-chain` job is red until it lands.

**Findings → fixes**
| Finding | Fix | Test |
|---|---|---|
| sec B1 idle bypass via Keycloak SSO | `LOGIN` without a live session of ours → `prompt=login` + `max_age=0` (login.rs `start`) | `idle_timeout_is_extended_per_request_and_enforced` (dead cookie → prompt=login, max_age=0), `sign_in_session_and_logout`, live test builds the URL with the crate |
| sec G2 per-source throttle | `api::throttle` (20 burst, +1 / 3 s per source) on `/v1/auth/login` + `/callback` → 429 RATE_LIMITED; client IP = TCP peer, or right-most XFF entry behind `API_TRUSTED_PROXY_HOPS` proxies (ALB = 1); key table bounded (10 000) | `sign_in_routes_are_rate_limited_per_source` (4th start → 429, no login-state row), `throttle` unit tests (spoofed XFF ignored) |
| sec m1 / QA no-store | `Cache-Control: no-store` on every `/v1/auth/*` answer (session layer) | rate-limit test asserts it on 200 and 429 |
| sec m2 / QA m5 JWKS lock across fetch | std mutex only around cache reads/writes; the fetch runs unlocked | `keycloak_client` JWKS tests |
| sec m3 pre-session reuse | every `start` issues a NEW pre-session value (only a server-checked callback redirect reuses it) | covered by all round trips |
| sec m4 / QA m2 logout audit before revoke | revoke + audit row in ONE tenant transaction, revoke first (`Store::revoke_session_in`) | `sign_in_session_and_logout` (1 revoke row, none for a dead-cookie logout) |
| QA B1 conflict | merged origin/main, T-0091 note carried into this card | — |
| QA M1 idle extension untested | — | `idle_timeout_is_extended_per_request_and_enforced`: last_seen 2 min ago + idle end in 1 min → one GET moves it ≥ 25 min forward (fails if the touch is removed); idle passed → 401 |
| QA m1 CSRF/Origin only on logout | — | `every_state_changing_route_needs_origin_and_csrf`: every non-GET operation of the OpenAPI document, live session cookie, missing CSRF / missing Origin / foreign Origin → 403 "refused" (28 checks) |
| QA m3 dead-cookie logout 401 | logout without a live session → 204, cookie cleared, relogin cookie set | `sign_in_session_and_logout` |
| QA m4 no securitySchemes | `session` (cookie) + `csrf` (header) in `components.securitySchemes` (utoipa modifier + YAML) | contract check |
| QA m6 stale doc | `api/src/auth.rs` doc | — |
| QA m7 Basic auth not urlencoded | oauth2 (under openidconnect) urlencodes `client_secret_basic`; the fake realm now decodes it | `keycloak_client` |
| not done: `entity_id` of the revoke audit row | still `None`: no door returns the session id (same door ask as `2026-12-11_T-0093-logout-sid-door`) | — |

Decisions: FR-D1 governor direct (above). FR-D2 no server-side "auth_time must be fresh" check for no-session logins:
Keycloak always honours `prompt=login` (live test shows the login form), and such a check would make the KC-3 one
restart unreachable. FR-D3 `API_TRUSTED_PROXY_HOPS` default 0, max 3; IaC must set 1 behind the ALB (issue
`2026-12-11_T-0093-api-oidc-env-in-iac.md` updated).

**Evidence (fix round)** — worktree `.claude/worktrees/backend-t0093`, own Postgres 17.6 127.0.0.1:55593, merged head:
- `cargo fmt --all -- --check` clean; `cargo clippy --workspace --all-targets --all-features -- -D warnings` clean.
- `cargo test --workspace --no-fail-fast` → **56 binaries, 316 passed, 0 failed, 1 ignored** (live test).
  identity unit 19 · keycloak_client 5 · api auth_api 12 (4 new) · auth_logs 1 · api lib 12 (throttle 2 new).
- Contract: `run generate` + `run check` → "Contract check OK: lint clean, server matches contracts/openapi.yaml,
  client up to date". `run typecheck` NOT run locally (`openapi-fetch` not installed in this worktree) → CI.
- Size: identity production code (crypto + id_token + jws + keycloak + login, without test modules) 1169 → 1088
  lines; `jws.rs` (269) deleted. The PR grows overall since the review head (+1055 / −679 in backend code) because of
  the new tests (+244), the G2 throttle (131) and the security-scheme contract.
- **Live Keycloak 26.8.2 + T-0104 realm** (own compose project `backend-t0093-kc`, port 58931, throwaway .env in the
  session scratchpad): `live_keycloak` PASSED — the crate's authorize URL (`prompt=login`, `max_age=0`) → real login
  form → openidconnect code exchange (client_secret_basic + PKCE) → RS256 ID-token checks → code single use → wrong
  nonce refused → Admin API delete ends exactly that Keycloak session (1 → 0, KC-12). Stack removed (`down -v`).

### Part 3 — invites, Keycloak provisioning, membership deactivate (claude-backend, 2026-12-26)
Endpoints: `GET/POST /v1/access/invites`, `POST /v1/access/invites/{id}/resend|revoke`,
`POST /v1/access/users/{membership_id}/deactivate|reactivate`, `POST /v1/auth/invite` (opens an invite link: pre-session
round trip; the callback accepts through the T-0091 door `auth_invite_accept`). Migration 0088 (`user_invites.kind`
+ door `auth_revoke_membership_sessions`).
- **P3-D1 Delivery = Keycloak `execute-actions-email`** (Admin API code already in the crate: same token cache,
  `admin_call` drops the token on 401). The account is found by exact e-mail or created (username = e-mail,
  `emailVerified=false`, required actions VERIFY_EMAIL + UPDATE_PASSWORD + CONFIGURE_OTP; 409 → look up again). An
  existing account only gets VERIFY_EMAIL plus whatever it still has pending, so the answer is the same for a new and
  an existing address (no account enumeration through the API). Lifespan = 48 h = the DB CHECK on `user_invites`.
  Redirect = `{WEB_ORIGIN}/invite/accept?token=…`. Keycloak down → 503 and the invite row is rolled back.
- **P3-D2 Grant ≤ own** = `access::roles::ensure_can_grant` at scope ALL for every invited role (403 + denial alert).
  `owner` is never invitable (400 OWNER_NOT_INVITABLE) because the accept door writes the default scope SELF; give
  owner after acceptance. Issue `2026-12-26_T-0093-invite-role-scopes` (claude-db) asks the door to carry scopes.
- **P3-D3 Permissions:** create / resend / revoke / deactivate / reactivate need `platform.role.assign`; list needs
  `platform.user.read`. Dedicated `platform.invite.*` codes are a hardening item, not done here.
- **P3-D4 One open invite per address** (DB index): create revokes the open one first (audited as
  `replaced_invite_ids`); resend = a new invite with the same address, roles and kind (new token, new 48 h).
- **P3-D5 Accept:** the login state carries the invite token hash (6th door parameter, already in the schema); the
  callback needs a non-brokered login with `email_verified` and e-mail = invited address, then calls the door + audit
  row in ONE tenant transaction and opens the session in that tenant. Every refusal records
  `invite_accept_refused` (pre-tenant security event); a replayed callback is refused by the single-use login state;
  a used link answers 404 like an unknown one.
- **P3-D6 `kind`** column (only `member` today) so T-0264 can add a pre-hire kind with its own door change.
- **P3-D7 Deactivate** = membership status only (account, MFA and other companies untouched), in one tenant
  transaction: owner-set lock, grant ≤ own over every held assignment, not own membership (409 OWN_MEMBERSHIP), not
  the last active owner (409 LAST_OWNER), then the new door ends this tenant's sessions of that user, so a later
  reactivate never revives an old session. `auth_resolve_session` already refuses an inactive membership.
- **P3-D8 Audit/logs never hold the e-mail:** audit rows carry kind, role codes and expiry only.
- Residual risk (for claude-security): the invite token travels in Keycloak's action link; accepting it still needs a
  fresh Keycloak login to the verified invited mailbox.
- Out of zone, filed: `2026-12-26_T-0093-invite-redirect-uri-realm` (claude-devops: login client must allow
  `{WEB_ORIGIN}/invite/accept*`), `2026-12-26_T-0093-invite-role-scopes` (claude-db),
  `2026-12-26_T-0093-invite-audit-labels` (claude-web: labels for the new audit codes + the `/invite/accept` page).

**Evidence (part 3)** — no local cargo (7.8 GB RAM rule): rustfmt --edition 2024 on every changed file; contract lint
+ client generation run with node (lint 0 problems); compile, clippy, tests and contract drift → CI: PR #707 run 51881154688 on a7c2ce9d (main merged) **ci-gate green**
(rust, contract, isolation, keycloak-live, e2e, node, restore-drill all success; first CI compile, no fix needed).
Migration 0088 SQL hash (comments stripped) `73d1263f4398f58aadb2a8a8898b4c30867d2748b253c627b1083d6340c2e9f1`.
Tests: `bins/api/tests/invites_api.rs` (owner flow, same answer new/existing address, input checks, Keycloak down,
grant escalation refused, default-role matrix, accept once + replay refused, second company, expired / revoked /
mismatched / unverified / no-email / brokered refused, cross-tenant isolation, deactivated membership loses access),
`crates/identity/tests/keycloak_client.rs` (+4), identity unit tests (e-mail, validation, cursor, login markers).

### Part 3 — web half (claude-web, 2026-12-26) — PR #714, branch `task/T-0093-p3-web` from main 91f67d1d
Closes issue `2026-12-26_T-0093-invite-audit-labels` (RESOLVED). Zone: `web/**`, `packages/i18n/**` only.
- `/admin/users` (`web/src/modules/roles/users/`, settings hub card USERS): users + roles + status, deactivate / reactivate
  (named confirmation, "this company only"), invitations (state, expiry, sender), invite / resend / revoke. Actions only with
  `platform.role.assign`; none on one's own row. Invite offers only roles whose every permission the reader holds with an ALL
  effective scope (own `effective-permissions`), never `owner`. Refusal sentences ar + en: OWN_MEMBERSHIP, LAST_OWNER, 403,
  503 (nothing sent or saved), INVITE_ACCEPTED, INVITE_REVOKED, OWNER_NOT_INVITABLE, UNKNOWN_ROLE, INVALID_EMAIL.
- `/invite/accept` (`web/src/modules/auth/AcceptInvitePage.tsx`): no session / shell; token read once and removed from the
  address bar + history at once (s707-5; `no-referrer` meta already in index.html); one `POST /v1/auth/invite` per token;
  company + address; «متابعة لتسجيل الدخول» → Keycloak → existing callback. 404/400/403 → one generic sentence; 429 → locked;
  5xx/network → retry (token only in memory).
- Audit labels ar + en for the 10 new action codes + entity types `user_invite`, `user_membership` (filters too). Security
  events `invite_accepted` / `invite_accept_refused` have no web screen → no labels.
- MSW mock `web/src/mocks/usersHandlers.ts` with the server rules; demo client wired.

**Evidence (web half)** — no local npm (7.8 GB RAM rule); CI run 51891061142 on d2d4c06f: node ✓ (178 web test files incl.
`roles/users/users.test.tsx` 12, `roles/users/usersModel.test.ts` 32, `auth/acceptInvite.test.tsx` 8, `audit/AuditPage.test.tsx` 18;
i18n parity tests ✓; lint ✓), contract ✓, e2e ✓, isolation ✓; rust ✓ (38m55s); **ci-gate green**. Entry from the `datropix-invite` Keycloak client (#713: lands on `/invite/accept?token=…` without `code=`) is exactly the handled path.
Open: users list search / filters (ux/02 §2) not built; a person with several companies passes «اختيار الشركة» once after accepting.

## Log
- 2026-12-11 claude-orch: card created
- 2026-12-11 claude-backend: part 1 built (branch task/T-0093-identity-bff-part1), card → review; parts 2–3 open
- 2026-12-11 claude-orch: applied claude-qa PR #169 review F1–F7 + minors and claude-security T-0040 notes (#169 comments)
- 2026-12-11 claude-orch: applied claude-qa PR #172 notes n1–n8
- 2026-12-12 claude-orch: QA r2 (AC-S2 restored) + N5 idle-touch on #174/#175
- 2026-12-12 claude-backend: fix round 1 on PR #246 (openidconnect + governor; sec B1/G2/m1–m4; QA B1/M1/m1–m7);
  main merged; card stays in review
- 2026-12-26 claude-backend: part 3 claimed and built (branch task/T-0093-p3; locks above incl. part 3 additions); migration 0088
- 2026-12-26 claude-backend: PR #707 opened, main merged (0087 landed), ci-gate green (run 51881154688); waits for claude-security + claude-qa + claude-db (0088)
- 2026-12-26 claude-web: web half of part 3 (users screen, invite link page, audit labels) → PR #714; waits for claude-ux review
