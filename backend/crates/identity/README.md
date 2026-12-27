# identity — layer 1: who the caller is (sign-in through Keycloak, our sessions)

Purpose (architecture/module-boundaries.md): `authenticate()` / `current_user()`. Card T-0093, reduced by
ADR-0017: **Keycloak authenticates** (passwords, MFA, lockout, reset, e-mail verification live there — this crate
holds no credential code); **this crate** is the BFF side: the only OIDC client of the web app and OUR sessions.

| Module | What |
|--------|------|
| `config` | `IdentityConfig` (issuer, login + provisioning clients, redirect URI, web origin). Every outbound URL comes from the issuer (D2.1 allow-list, no discovery fetch). Secrets redacted in `Debug` |
| `crypto` | 256-bit tokens, SHA-256, CSRF token = SHA-256 over a label + the cookie token (stateless, rotates with the session) |
| `keycloak` | the OIDC protocol through the **`openidconnect`** crate: authorize URL (code + PKCE S256, `acr_values`, `max_age`, `prompt`), code exchange (`client_secret_basic`), realm JWKS (unknown `kid` refetch ≤ 1 per 60 s, lock not held during the fetch); plus the Admin API session delete with a cached admin token (client credentials). No discovery, no redirects followed, bodies never logged |
| `id_token` | D2.3 checks: the `openidconnect` verifier (signature, `alg` allow-list RS256 / PS256 / ES256 — never `none`/HS*, `crit` refused, iss exact, aud = ours only, exp, nonce) with our hooks (± 5 min skew, iat, auth_time, acr ∈ {loa1, loa2, loa2-required}), then azp, nbf, sub/sid bounds. Errors keep only a kind (the library's messages quote claims) |
| `store` | the T-0091 SECURITY DEFINER doors (`auth_*`), tenant timeouts from `tenancy` settings (G4 bounds) |
| `service` (+ `service/login`) | `Identity`: `start` (login / step-up / re-auth), `callback`, `authenticate` (session layer), `switch`, `session_view`, `logout` |
| `testing` (feature `test-util`) | ES256 `SigningKey` + `FakeKeycloak` (token / JWKS / Admin API over real HTTP) |

Rules this crate enforces (ADR-0017 D2/D5, T-0040):
- The browser never gets a Keycloak token; we store no access/refresh/ID token. Login state = hashed `state`,
  nonce + verifier ≤ 10 min, bound to a NEW pre-session cookie, single use.
- A login without a live session of ours always sends `prompt=login` + `max_age=0`: a still-alive Keycloak SSO
  session can never silently undo the tenant's idle timeout.
- Session: `__Host-datropix_session` (`Secure; HttpOnly; SameSite=Lax; Path=/`), token stored as SHA-256 only,
  one tenant, idle + absolute timeouts from the tenant settings, absolute counted from `auth_time`; a login that
  leaves < 5 min gets one automatic restart with `prompt=login` (never a seconds-long session).
- MFA: the tenant/role/mirror rule (`auth_list_memberships.mfa_required`) decides; trust is in the checked `acr`,
  with one automatic step-up. Every sign-in asks `acr_values=loa2` (the realm grants it only when the user's own
  OTP / recovery code ran in that authentication, never enrols → a user with OTP is asked once, T-0139); a step-up
  or re-auth into a company that needs MFA asks `loa2-required` (OTP, enrolment if missing). `loa2` and
  `loa2-required` both count as MFA.
- Client kind (T-0245, migration 0075): every session stores `WEB` or `MOBILE_APP`, taken at sign-in from the
  OIDC client id the ID token was checked against through `IdentityConfig.client_kinds` (`ClientKinds`); a client
  id with no kind there opens no session (fail closed). Today the api maps only the login client → `WEB`; a phone-app
  client is added with the Phase 5 app. A company switch keeps the kind; sessions from before 0075 read `WEB`.
  `CurrentSession.client_kind` carries it; api handlers read it with `api::auth::SessionClient`, never from a header,
  query or body.
- CSRF + Origin on every state-changing request that carries our cookies (the api's session layer).
- The login callback never writes `users.email` (mismatch → security event, KC-13). Brokered (SSO) logins are
  refused until the SSO connection exists (D4.3, fail closed).

Parts of T-0093: **part 1 (this)** = login, session, switch, step-up, re-auth, logout, CSRF/Origin. Part 2 =
back-channel logout endpoint + event-feed worker job. Part 3 = invites + provisioning client + membership deactivate.
`invite_standings_in` (T-0264 S4) gives the invitation tracker of the people module the newest invitation per address and
per pre-hire space, read only; the api hands it over (people never reads `user_invites`).

Tests: unit tests in each module; `tests/keycloak_client.rs` (fake realm over HTTP); `tests/live_keycloak.rs`
(ignored; real Keycloak 26.8.2 with the T-0104 realm — run instructions in the file); api `tests/auth_api.rs` +
`tests/auth_logs.rs` (end to end on PostgreSQL).

Must NOT go here: passwords, OTP, recovery codes, lockout or reset (Keycloak); HR data about the person (`people`);
roles/permissions (`access`); tenant data outside RLS.
