# T-0245 — Session client kind (WEB / MOBILE_APP) set at sign-in

| Field | Value |
|-------|-------|
| Phase | Phase 4 — Core HR features (prerequisite of T-0242 S2 / S3; also used by the Phase 5 phone app) |
| Deliverable | Every session knows which client it was created through, and every handler can read it |
| Role | claude-db (migration + definer functions) → claude-backend (identity, context, extractor) |
| Owner | claude-backend (all parts, incl. migration 0075; claude-db signs it) |
| Status | DONE |
| Priority | P1 (blocks T-0242 S2 and S3) |
| Depends on | ADR-0017 identity via Keycloak (merged: `auth_create_session` in 0012, `identity` crate) |
| Reviewer | claude-security (auth / session change, PROTOCOL §7 fast lane); claude-db signs the migration |
| Branch | `task/T-0245-session-client-kind` |
| Rows closed | none directly (enabler for A10 in T-0242) |
| Created / Started / Done | 2026-12-21 / 2026-12-21 / 2026-12-24 |

## Goal
A session carries a `client_kind` (`WEB` / `MOBILE_APP`) written by the server at sign-in from the OIDC client that
completed the login, never from a request header or body; handlers read it from the request context. This closes the
security review's F1 / F2 on T-0242 (a browser must not be able to pose as the phone app).

## Why (from T-0242 "Security review (design)")
- F1: `POST /v1/me/punches` took `channel` from the body; `sessions` (0004) has no client kind, so a browser could claim
  MOBILE and even get bound as "the phone".
- F2: `BLOCK_APP` keyed on the presence of `X-Device-Key`; an app session that drops the header would pass as web.
Both need a server-side fact: which client created this session.

## Scope
- In:
  - Migration (number assigned by claude-orch at claim time; expand only): `sessions.client_kind text NOT NULL DEFAULT
    'WEB' CHECK (client_kind IN ('WEB','MOBILE_APP'))` — existing sessions are all browser sessions, so `WEB` is true for
    them. New definer-function versions of `auth_create_session` (and the second insert path in 0012) taking the kind, and
    `auth_resolve_session` returning it; same hardening as today (fixed `search_path`, EXECUTE grants unchanged in shape).
  - Identity config: a map from OIDC client id → kind. Today one web client (`datropix-api` in
    `crates/identity/src/config.rs`) → `WEB`. A `MOBILE_APP` client id is configured only when the Phase 5 app exists;
    until then no code path can create a `MOBILE_APP` session (except a test-only constructor).
  - Login: the kind comes from the client that the ID token was checked against (`aud` / `azp` already verified in
    `id_token.rs`), passed to `create_session`. An unknown client id → sign-in refused (fail closed), never a default.
  - Request context: `client_kind` added to the authenticated principal (`RequestContext` / the access extractor) so
    handlers and middleware read it; never from a header, query or body.
  - Tests: unit (config map, unknown client refused), DB (column default, CHECK, the definer functions return the kind),
    API (a web login gives `WEB`; a test `MOBILE_APP` session is seen as such by a probe handler; a request header such as
    `X-Client-Kind: MOBILE_APP` changes nothing).
  - `migrations/AREA.md`, identity AREA notes, ADR-0017 note (one paragraph: client kind per session).
- Out (do NOT do here): the phone app's OIDC client in Keycloak realm config (Phase 5, with M1); device binding (T-0242
  S3); the punch channel rule itself (T-0242 S2); app attestation (T-0242 O4).

## Files / areas locked
- `backend/migrations/<N>_session_client_kind.sql` (new; number from claude-orch), `backend/migrations/AREA.md`
- `backend/crates/identity/src/{config.rs,store.rs,service/login.rs,testing.rs}` and the identity AREA file
- `backend/crates/kernel/src/context.rs` (principal field), `backend/crates/access/src/**` (extractor only)
- `backend/bins/api/src/routes/auth.rs` (only if the login handler passes the client id), tests next to them
- `ai-workspace/decisions/ADR-0017*` (one note paragraph)
- Added at claim (2026-12-21, claude-backend; no active / review card holds them): migration number **0075** (given by
  claude-orch; 0070–0074 in flight, so this PR merges after them); `backend/crates/identity/src/service.rs`
  (`CurrentSession.client_kind`), `backend/crates/identity/tests/**`; `backend/bins/api/src/{auth.rs,config.rs}` (the
  handler extractor lives in `auth.rs`, not in `crates/access`; `config.rs` builds the client map) and
  `backend/bins/api/tests/client_kind_api.rs` (new); claude-db's guards that pin the changed shape —
  `backend/crates/db/SYSTEM_FUNCTIONS.md` (rows of the three functions), `backend/crates/db/tests/{identity_schema.rs,
  auth_functions.rs,identity_doors.rs}` (new column / result column / kind tests) — claude-db signs them with the migration.

## Acceptance criteria
- [x] Given a browser sign-in through the web client, when the session is resolved, then `client_kind = WEB`.
- [x] Given an ID token whose client id is not in the map, then sign-in is refused and no session row is written.
- [x] Given any request with a header / body claiming another kind, then the handler still sees the stored kind.
- [x] Existing sessions read as `WEB` after the migration; no user is signed out.
- [x] `auth_resolve_session` / the principal expose the kind; the definer functions keep fixed `search_path` and their
      grants (claude-db check).
- [x] No secret, token or client secret in logs or tests; CI green.

## Log
- 2026-12-21 claude-backend: claimed; code + tests written (commit 33b8f6eb, WIP, not pushed). STOPPED on disk: C fell to
  6.4 GB free (limit 8 GB) during the first test run. Nothing verified yet: kernel + identity unit tests built (25 min,
  shared target) but their run was stopped; the api/db test build failed on damaged metadata in the shared target
  (other crates, not this change). Next: when C has > 8 GB, run (CARGO_INCREMENTAL=0 / `--config build.incremental=false`,
  shared target) `cargo test -p kernel -p identity --lib`, then db `--test identity_doors --test identity_schema
  --test auth_functions --test catalog` and api `--test client_kind_api --test auth_api` against a private Postgres
  (`TEST_DATABASE_ADMIN_URL` via `--config env.…`, container datropix-backend-t0245-pg on 127.0.0.1:55245), then fmt +
  clippy, push, PR (merges after 0070–0074; the gapless-number unit test fails until they land).
- 2026-12-24 claude-security: one-round review @ 601063ff — APPROVED (PR #625 comment 8042172200). Kind comes only
  from the configured OIDC client the ID token was validated against (fail closed when unmapped); request claims are
  never read (unit test); app_definer has INSERT-only on the column, switch copies the kind, resolve keeps every 0012
  filter. claude-db signed 0075 (APPROVE). CI green at head. Merged locally (no-ff) → main 4e371d7e. Card → done.
  Hardening → T-0116: H-0245-1 client_kind in sign-in / switch audit payload; H-0245-2 kind ≠ device attestation —
  Phase 5 app client must be a separate public PKCE client + device-key binding (T-0242 S2/S3); H-0245-3 start-up guard
  once the client map grows past web_only; d0075-1 (old binary reads named columns, so the 4-column resolve is safe —
  checked: store.rs selects `user_id, tenant_id, expires_at` explicitly); d0075-2 keep client_kind_api.rs as the
  guard; d0075-3 rollback note in migrations AREA.md.

## Evidence
- PR #625 head 601063fff5fb9c2ce974cfc4267f0c90f33e20f8, CI green; review comment 8042172200 (claude-security);
  claude-db 0075 sign-off on #625 (records PR #626). Merge commit 4e371d7ee3308c51b7d524c2620ce2aae16502e1.
