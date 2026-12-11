# identity — layer 1: who the caller is (sign-in through Keycloak, our sessions)

Purpose (architecture/module-boundaries.md): `authenticate()` / `current_user()`. Card T-0093, reduced by
ADR-0017: **Keycloak authenticates** (passwords, MFA, lockout, reset, e-mail verification live there — this crate
holds no credential code); **this crate** is the BFF side: the only OIDC client of the web app and OUR sessions.

| Module | What |
|--------|------|
| `config` | `IdentityConfig` (issuer, login + provisioning clients, redirect URI, web origin). Every outbound URL comes from the issuer (D2.1 allow-list, no discovery fetch). Secrets redacted in `Debug` |
| `crypto` | 256-bit tokens, SHA-256, PKCE S256, CSRF token = SHA-256 over a label + the cookie token (stateless, rotates with the session) |
| `jws` | compact JWS parse + verify with `ring`; `alg` allow-list RS256 / PS256 / ES256 (never `none`/HS*), `kid` required, `crit` refused |
| `keycloak` | HTTP client: code exchange, realm JWKS (unknown `kid` refetch ≤ 1 per 60 s), Admin API session delete with a cached admin token; no redirects followed, bodies never logged |
| `id_token` | every D2.3 claim check (iss exact, aud/azp, exp/iat/nbf ± 5 min, nonce, auth_time, acr ∈ {loa1, loa2}, sub/sid) |
| `store` | the T-0091 SECURITY DEFINER doors (`auth_*`), tenant timeouts from `tenancy` settings (G4 bounds) |
| `service` (+ `service/login`) | `Identity`: `start` (login / step-up / re-auth), `callback`, `authenticate` (session layer), `switch`, `session_view`, `logout` |
| `testing` (feature `test-util`) | ES256 `SigningKey` + `FakeKeycloak` (token / JWKS / Admin API over real HTTP) |

Rules this crate enforces (ADR-0017 D2/D5, T-0040):
- The browser never gets a Keycloak token; we store no access/refresh/ID token. Login state = hashed `state`,
  nonce + verifier ≤ 10 min, bound to the pre-session cookie, single use.
- Session: `__Host-datropix_session` (`Secure; HttpOnly; SameSite=Lax; Path=/`), token stored as SHA-256 only,
  one tenant, idle + absolute timeouts from the tenant settings, absolute counted from `auth_time`; a login that
  leaves < 5 min gets one automatic restart with `prompt=login` (never a seconds-long session).
- MFA: the tenant/role/mirror rule (`auth_list_memberships.mfa_required`) decides; trust is in the checked `acr`,
  with one automatic step-up to `loa2`.
- CSRF + Origin on every state-changing request that carries our cookies (the api's session layer).
- The login callback never writes `users.email` (mismatch → security event, KC-13). Brokered (SSO) logins are
  refused until the SSO connection exists (D4.3, fail closed).

Parts of T-0093: **part 1 (this)** = login, session, switch, step-up, re-auth, logout, CSRF/Origin. Part 2 =
back-channel logout endpoint + event-feed worker job. Part 3 = invites + provisioning client + membership deactivate.

Tests: unit tests in each module; `tests/keycloak_client.rs` (fake realm over HTTP); `tests/live_keycloak.rs`
(ignored; real Keycloak 26.8.2 with the T-0104 realm — run instructions in the file); api `tests/auth_api.rs` +
`tests/auth_logs.rs` (end to end on PostgreSQL).

Must NOT go here: passwords, OTP, recovery codes, lockout or reset (Keycloak); HR data about the person (`people`);
roles/permissions (`access`); tenant data outside RLS.
