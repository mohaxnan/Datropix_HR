# ADR-0002 — Tenant isolation with PostgreSQL Row Level Security

**Date:** 2026-12-07
**Status:** ACCEPTED — Owner approved 2026-12-07 ("موافق على توصياتك كلها")
**Proposed by:** claude-orch

## Context
The plan locks PostgreSQL + RLS for per-company isolation. This ADR fixes HOW, so every
agent implements it the same way.

## Proposed decision
1. Shared database, shared schema. Every tenant-owned table has `tenant_id UUID NOT NULL`
   with an index and a foreign key to `tenants`.
2. `ALTER TABLE … ENABLE ROW LEVEL SECURITY` **and** `FORCE ROW LEVEL SECURITY` on every
   tenant-owned table.
3. Policy: `tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid` for USING and WITH CHECK.
   Missing OR empty setting → NULL → zero rows (fail closed). (NULLIF needed: after a pooled connection
   once set the GUC, it reads back as '' not NULL, and `''::uuid` would raise instead of returning nothing.)
   The `db` layer additionally refuses to run a tenant query without a TenantContext → request error.
4. The backend opens a transaction per request and runs
   `SELECT set_config('app.tenant_id', $1, true)` (transaction-local) before any query.
   Never a session-level SET (connection pools would leak it between requests).
5. Roles: `app_user` (runtime: no superuser, no BYPASSRLS, not table owner) ·
   `app_migrator` (owns tables, runs migrations only) · `platform_admin` operations go
   through explicit, audited endpoints — not by bypassing RLS in normal code paths.
6. Defense in depth: queries still filter by tenant in application code; RLS is the
   safety net, the app filter is the first line.
7. Every new tenant-owned table ships with an isolation test (CONSTRAINTS rule 7).

## Alternatives considered
- Separate database / schema per tenant: stronger physical isolation, but many
  migrations, connection pools and higher cost; poor fit for many small Saudi SMEs.
  Can be offered later to enterprise customers if required.

## Open points for the Owner
- Database access library: **decided — `sqlx`** (compile-time checked SQL, explicit transactions),
  chosen in T-0009 (PR #14) and recorded in its card and backend/crates/db README. SeaORM not used.

## Amendment A1 — system paths & integrity (2026-12-07, from claude-qa review B1/B2)
Status: ACCEPTED as part of the blueprint approval (technical refinement of the accepted ADR; no new direction).

**A1.1 Global tables (no tenant_id, no RLS; read-only to app_user except via named functions):**
`tenants`, `users` (login identity only: email, password hash, MFA), `plans`, `permissions` catalog, `sessions` (token hash, user_id, tenant_id, expiry; reachable only via `auth_resolve_session`),
reference data (SSCO occupations, nationality codes, banks/SARIE, Hijri calendar table), labor-rule tables
(GOSI rates, legal parameters — dated rows), `job_claims`. Anything else is tenant-owned. Adding a global table needs an ADR.

**A1.2 Roles:** `app_migrator` (owns everything, migrations only) · `app_user` (runtime API) ·
`app_worker` (runtime worker; same rights as app_user + EXECUTE on the claim function) ·
`app_definer` (NOLOGIN, owns the SECURITY DEFINER functions below). No runtime role is superuser,
BYPASSRLS, or table owner. No other cross-tenant path exists.

**A1.3 Narrow SECURITY DEFINER functions (the ONLY cross-tenant doors):** each has `SET search_path`,
returns minimal columns, is unit-tested, and is listed in `backend/crates/db/SYSTEM_FUNCTIONS.md`.
- `auth_find_user(email)` → id, password hash, mfa flags, status (no tenant data).
- `auth_list_memberships(user_id)` → tenant_id, tenant name, role codes.
- `jobs_claim(worker_id, kinds[], limit)` → (job_id, tenant_id, kind) using `FOR UPDATE SKIP LOCKED` on
  `job_claims` (no payload, no PII). The worker then opens a tx, sets `app.tenant_id` = that tenant, and reads
  the payload from the tenant-RLS `jobs` table. Scheduled jobs are expanded per tenant by the same function.
- `platform_*` (tenant create/suspend, usage counts) — audited; never return HR data.

**A1.4 Tenant selection:** a session is bound to exactly ONE tenant (chosen after login when the user has
several memberships). "Switch company" = issue a new session. The tenant is never taken from a request header/body.

**A1.5 Cross-tenant FK safety:** every tenant-owned table has `UNIQUE (tenant_id, id)`; every FK between
tenant-owned tables is composite `(tenant_id, parent_id) REFERENCES parent (tenant_id, id)`.

**A1.6 Mandatory tests (CI):** (a) catalog test: every table with a `tenant_id` column has ENABLE + FORCE RLS
and a policy; fails CI otherwise · (b) app_user/app_worker own no table and are not superuser/BYPASSRLS ·
(c) isolation per table: A cannot read/write B · (d) no context → error + zero rows · (e) each definer
function returns only its documented columns · (f) composite-FK test: cross-tenant reference is rejected.

**A1.7 Remaining system paths (from claude-qa re-check N1):**
- **Enqueue:** `app_user` and `app_worker` have NO direct rights on `job_claims`. An AFTER INSERT trigger on the tenant-RLS `jobs` table calls a definer function owned by `app_definer`. That function writes the claim row with `NEW.tenant_id`, so a tenant can only create claims for its own jobs.
- **Job state:** `jobs_finish(job_id, worker_id, outcome, error)` is EXECUTE for `app_worker` only. It checks that the claim belongs to this worker, then sets DONE, RETRY (with run_at) or DEAD.
- **Session lookup:** `auth_resolve_session(token_hash)` returns user_id, tenant_id and expiry only. `sessions` has no direct grants.
- Tests: tenant A cannot create a claim for tenant B · a worker cannot finish another worker's claim · an expired or unknown session resolves to nothing.

## Amendment A2 — pre-tenant global state and identity write doors (2026-12-11, T-0098)
Status: **ACCEPTED** (Owner 2026-12-12, PR #174). · **Partly superseded by ADR-0017** (accepted 2026-12-10, identity via Keycloak) — see ADR-0017 D7 for which parts. Proposed by claude-security (lead) with claude-db's
definer-door pattern (migrations 0002–0004, `backend/crates/db/SYSTEM_FUNCTIONS.md`). Closes T-0040 gap **G1**
(`reports/security/2026-12-08_1500_T-0040_threat-model-platform-core.md` §4). T-0091 (schema) and T-0093
(identity crate) may build on this text once claude-qa approves it and the Owner has not objected.

**Why.** Identity is global (A1.1: `users` has no tenant). Login, MFA, password reset, throttling and invite
acceptance all run **before** a tenant is chosen, so RLS cannot protect them. A1.1 says a new global table needs
an ADR, and A1.3 says definer functions are the only cross-tenant doors. A2 names the exact tables and doors.

**A2.1 New global tables.** They join the A1.1 allow-list. No `tenant_id`, no RLS, and **no direct grant of any
kind to `app_user` or `app_worker`**. They are read and written only through the A2.3 doors. Owner is
`app_migrator`; `app_definer` gets only the privileges its doors need.

| Table | Holds (minimum columns) | Retention |
|-------|-------------------------|-----------|
| `users` (existing, new columns) | `mfa_enabled`, `totp_secret_enc` + `totp_key_version` (ADR-0013 A1), `totp_last_step` (replay guard), `password_changed_at` | life of the account |
| `tenants` (existing, new column) | `mfa_required boolean NOT NULL DEFAULT false` — the tenant MFA policy (see "MFA rule" under A2.3) | life of the tenant |
| `sessions` (existing tenant-keyed table from 0004, new columns) | `authenticated_at` (time of the password check that started the chain, carried over on switch), `mfa_verified boolean`, `idle_timeout_s` (clamped), `idle_expires_at`, `last_seen_at` | as today (0004) |
| `user_recovery_codes` | user_id, `code_mac` (HMAC, ADR-0013 A1), `mac_key_version`, `used_at` | until regenerated or the account is deleted |
| `auth_login_tickets` | `ticket_hash` (SHA-256), user_id, state `password_ok` → `mfa_ok` → `consumed`, `attempts`, `expires_at` (≤ 5 min) | purged 24 h after expiry |
| `password_reset_tokens` | `token_hash` (SHA-256), user_id, `expires_at` (30 min), `used_at`, `revoked_at` | purged 7 days after expiry |
| `auth_throttle` | `key_kind` ∈ {`account`, `source`, `account_source`}, `key_mac` (HMAC, never a plain e-mail or IP), window start, count, `locked_until` | purged when the window and the lock end |
| `auth_security_events` | `occurred_at` (clock_timestamp), `kind` (fixed code list), `user_id` (NULL if unknown), `account_mac` (when the user is unknown), `source_ip`, `request_id` | **90 days**, then purged |
| `platform_data_keys` | purpose, version, **wrapped** key, status (ADR-0013 A1.3) | retired versions kept until no row uses them |

Invites are **not** global. `user_invites` stays tenant-owned: tenant_id, normalized `email`, role codes,
`token_hash`, `expires_at` (48 h), `accepted_at`, `revoked_at`, `invited_by_membership_id`. It gets RLS like every
tenant table, and an inviter with `users.invite` creates it under tenant context. Only the **pre-auth lookup and
the acceptance** cross the tenant line, through A2.3 doors.

Data minimisation: no A2.1 table stores a plaintext token, the e-mail of an unknown account, a TOTP seed or a
recovery code. `source_ip` is kept only in `auth_security_events` (needed for incident response) and expires
with it. Throttle keys are HMACs of the normalized e-mail and of the source address (IPv4 /32 and /24, IPv6 /64).

**A2.2 What the database enforces and what the app enforces.** Password and TOTP checks happen in the identity
crate: argon2id verification and the decrypted seed never enter SQL. So the doors cannot know whether a password
was right. They enforce what SQL can enforce: which rows and columns change, single use, expiry against
`clock_timestamp()`, state order (ticket → MFA → session), membership and tenant status, and the "revoke
everything" side effects.
Residual **R1**: an attacker who can run arbitrary SQL as `app_user` can drive identity state for any user.
Mitigations: SQL is bind-only (QUALITY §D), the doors below are the only write path, and open point **O1** (a
separate `app_auth` login role) narrows it further.

**A2.3 New SECURITY DEFINER doors.** Each one: owner `app_definer`, `SET search_path = pg_catalog, public, pg_temp`,
schema-qualified names, EXECUTE revoked from PUBLIC and granted as listed, a row in `SYSTEM_FUNCTIONS.md`, an
A1.6(e) column test, and the A2.5 state tests. Exact signatures are claude-db's call in T-0091. The behaviour and
the returned columns below are binding.

**Input rule.** A door never takes an id it will **create**: `users.id`, membership, role, session, ticket and
invite ids are generated in the database (migration 0007 S3), and a door returns the ids the caller needs. Ids
in the input are lookup keys only. Secrets reach SQL as hashes or MACs only — the one exception is the existing
`auth_find_user(email)` (0004), which takes the normalized e-mail.

**MFA rule** (used by every door that says "under the MFA rule"). MFA is required for a session in tenant T when
the user has MFA enabled, **or** `tenants.mfa_required` is true for T, **or** the user's membership in T holds a
privileged role code. v1: the privileged codes are a fixed list inside the door (T-0091 names it; at least the
owner and admin codes); the Phase 2 roles catalog replaces the list with a `privileged` flag. The door reads
`membership_roles` through its existing `definer_read` policy (0003, already in `DEFINER_READ_POLICIES`) and
`tenants` directly (global). When MFA is required, the door needs an `mfa_ok` ticket (or, for switch, a session
with `mfa_verified = true`); otherwise `password_ok` is enough.

**Ticket rule** (every door that takes a `ticket_hash`). The door checks the ticket belongs to the expected user,
is not expired (`clock_timestamp()`), not consumed, and in the state it needs. A failed check of a secret on a
ticket (TOTP or recovery code, TM-08) increments the same `attempts` counter and is refused after 5. A door that
grants anything **consumes** the ticket in the same transaction.

| Door | Grant | Does | Returns (only) |
|------|-------|------|----------------|
| `auth_throttle_hit(keys, …)` | app_user | Atomically counts one attempt for each (kind, key_mac). Applies the per-(account, source) lockout (5 fails → 15 min, spec §5) and a softer per-account ceiling (T-0040 TM-14) | allow / delay seconds / `locked_until` |
| `auth_throttle_reset(account_source_key_mac)` | app_user | After a success, clears the row with `key_kind = 'account_source'` and that MAC only. Never clears the per-account ceiling or a per-source counter | nothing |
| `auth_security_event_record(kind, …)` | app_user | Insert-only into `auth_security_events`; `kind` from the fixed list | nothing |
| `auth_ticket_issue(user_id, ticket_hash)` | app_user | After a correct password: a new ticket in `password_ok`, only for a user with `status = 'active'`. Revokes the user's older open tickets | nothing |
| `auth_ticket_mfa_material(ticket_hash)` | app_user | Increments `attempts` (the increment is committed even when it refuses, see "Refusals"). Refuses when attempts > 5, expired, or not `password_ok` | user_id, `totp_secret_enc`, `totp_key_version`, `totp_last_step` |
| `auth_ticket_mfa_pass(ticket_hash, step)` | app_user | Sets `mfa_ok` and `totp_last_step = step` **only if step > totp_last_step**, in one conditional UPDATE (replay-safe) | ok / refused |
| `auth_recovery_code_consume(ticket_hash, code_mac)` | app_user | One conditional `UPDATE … WHERE used_at IS NULL`, so two parallel uses cannot both pass. Sets `mfa_ok`. A wrong code counts against the ticket's `attempts` (Ticket rule) | ok / refused |
| `auth_create_session(ticket_hash, tenant_id, token_hash, idle_s, absolute_s, replace_token_hash)` | app_user | Needs a ticket under the MFA rule (T-0040 TM-11) of a user with `status = 'active'`. Needs an **active membership** of that user in an **active** tenant: the tenant comes from that check, never from input alone (closes private finding I3). Consumes the ticket. Clamps the timeouts to the platform bounds (T-0040 G4). Sets `authenticated_at`, `mfa_verified`, `idle_timeout_s`, `idle_expires_at`. Optional `replace_token_hash` (re-auth rotation, T-0040 AC-S1): revokes that session in the same transaction, only if it belongs to the same user | session id, expires_at, idle_expires_at |
| `auth_switch_session(old_token_hash, tenant_id, new_token_hash)` | app_user | Tenant switch (A1.4 "switch company = new session", AC-S1). Needs a live old session (not revoked, before `expires_at` and `idle_expires_at`) of an active user, and an active membership in the active target tenant. The MFA rule is checked for the **target** tenant against the old session's `mfa_verified`; if MFA is now required and the old session has none, it refuses (the user signs in again). The new session carries over `authenticated_at` and `mfa_verified`; its absolute expiry counts from `authenticated_at`, clamped by the target tenant's bounds, so switching never extends a login. Revokes the old session in the same transaction | session id, tenant_id, expires_at, idle_expires_at |
| `auth_session_touch(token_hash)` | app_user | Idle timeout (AC-S1, G4). For a live session only: sets `last_seen_at` and `idle_expires_at = least(clock_timestamp() + idle_timeout_s, expires_at)`. Write limit: does nothing when `last_seen_at` is less than 60 s old, so one session causes at most one write per minute. `auth_resolve_session` (stays STABLE, read-only) refuses a session past `idle_expires_at`, and a session whose tenant/roles now require MFA (MFA rule) while `mfa_verified` is false | idle_expires_at, or nothing |
| `auth_revoke_session(token_hash)` | app_user | Logout | nothing |
| `auth_revoke_user_sessions(user_id, keep_token_hash)` | app_user | Revokes the user's sessions in **every** tenant (optionally keeping the caller's), plus all open tickets and reset tokens | count |
| `auth_reset_issue(user_id, token_hash)` | app_user | Revokes the user's older reset tokens and inserts the new one (TTL 30 min) | nothing |
| `auth_reset_consume(token_hash, new_password_hash)` | app_user | Single use. Sets the password and `password_changed_at`. Revokes all sessions, tickets and reset tokens of the user. **Does not** touch MFA and creates **no** session | user_id |
| `auth_password_change(ticket_hash, keep_token_hash, new_password_hash)` | app_user | Needs a fresh ticket (re-auth ≤ 5 min, T-0040 TM-12): in `mfa_ok` when the user has MFA enabled (password **and** current factor, the same bar as `auth_mfa_disable`), `password_ok` only when the user has no MFA. `keep_token_hash` must be a live session of the **same** user, else refused. Consumes the ticket. Same revocations as reset (all sessions in every tenant, tickets, reset tokens) except the `keep_token_hash` session | ok / refused |
| `auth_mfa_enroll(ticket_hash, seed_enc, key_version, code_macs[])` · `auth_mfa_disable(ticket_hash)` | app_user | Need a fresh `mfa_ok` ticket (or `password_ok` for the first enrolment). Enrol replaces the seed and the whole recovery-code set. Disable revokes other sessions | ok / refused |
| `auth_invite_lookup(token_hash)` | app_user | Pre-auth read of one open, unexpired, unrevoked invite | invite_id, tenant_id, tenant_name_ar, tenant_name_en, invited e-mail, role_codes, expires_at. **Nothing about the inviter and nothing about whether the e-mail already has an account** |
| `auth_invite_accept_new(token_hash, password_hash)` | app_user | Only when **no** user has the invited e-mail. Creates the user with exactly that e-mail and a **DB-generated** `users.id` (Input rule, 0007 S3), plus the membership and its roles in the invite's tenant (ids also DB-generated). Marks the invite accepted (single use) | user_id, tenant_id |
| `auth_invite_accept_existing(token_hash, ticket_hash)` | app_user | Only for an existing account. The ticket must be a fresh `mfa_ok` ticket (or `password_ok` under the MFA rule above) **of the user whose e-mail equals the invite e-mail**. Adds the membership and its roles. Never changes credentials (T-0040 TM-32) | tenant_id |
| `platform_keys_wrapped()` | app_user, app_worker | Startup read of the platform key blobs (ADR-0013 A1.3) | purpose, version, wrapped key, status |
| *not a door:* `migrate platform-keys` (ops command of the `migrate` binary) | runs as **`app_migrator`** (table owner) in the bootstrap/deploy task only; no runtime role | The **only** write path to `platform_data_keys`: first provisioning in a new environment and rotation (ADR-0013 A1.3a). Idempotent: inserts a version for a purpose only when none is `active`, or when an explicit `--rotate <purpose>` is given | — |
| `auth_purge_expired()` | app_worker | Deletes expired tickets, tokens and throttle rows, and security events past the retention above. Global work with no tenant, so it runs from a plain worker timer, **not** a queued job (`jobs` rows always carry a tenant) | counts |

**Refusals.** Every door gives the **same** refusal for unknown, expired, used, revoked and wrong-state input, so
there is no existence oracle. Doors that **count** (`auth_throttle_hit`, `auth_ticket_mfa_material`,
`auth_recovery_code_consume`) report a refusal as a **return value** and never RAISE, so
the counter increment commits (an exception would roll it back and test (k) could never pass). Other doors may
return a refusal value or RAISE one fixed SQLSTATE, as long as all refusal kinds of that door look the same.
Only `auth_find_user` returns a password hash. Only `auth_ticket_mfa_material` returns the seed ciphertext.

**A2.4 Rules that come with A2**
1. `users`, `sessions`, `user_recovery_codes`, `password_reset_tokens`, `platform_data_keys` and the `auth_*`
   tables: no INSERT, UPDATE or DELETE for any runtime role. New accounts appear only through `auth_invite_accept_new`, and the first tenant OWNER through
   the `platform_*` door of T-0099. Global e-mail change and global user disable are **not** part of A2: they are
   platform or break-glass only (T-0040 G3 and G5 → T-0099). Tenant admins change memberships only.
   **Memberships:** T-0091 **revokes runtime INSERT on `user_memberships`** from `app_user` and `app_worker` (the
   "rest" of 0007 S2). A membership then appears only through `auth_invite_accept_*` and the T-0099 platform door
   for the first OWNER; tenant admins may still suspend or end a membership and change its roles under RLS.
   `app_definer` gets **column-level** UPDATE on `users` only (`password_hash`, `password_changed_at`,
   `mfa_enabled`, `totp_*`), never `email` or `status`, and INSERT on `users` only for `auth_invite_accept_new`.
   All doors compare times with `clock_timestamp()`; T-0091 aligns `auth_resolve_session` (0004 uses `now()`)
   with CREATE OR REPLACE, as 0007 did.
2. The A1.6(a) catalog test stays exact: the A2.1 tables join the global allow-list, and any other table without
   `tenant_id` still fails CI.
3. `user_invites` follows the full tenant-table pattern (ENABLE + FORCE RLS, composite FKs, UNIQUE (tenant_id, id)).
   Its `definer_read` policy for `app_definer` must be added to the `DEFINER_READ_POLICIES` allow-list in
   `tests/catalog.rs` (the guard from the T-0009 review). The accept doors write the membership, its roles and
   the invite's `accepted_at` the way `jobs_finish` writes `jobs`: they set `app.tenant_id` to the invite's
   tenant for those writes and restore the caller's value afterwards, so the normal RLS WITH CHECK applies.
   No write policy for `app_definer` on any tenant table. Constraints: `email` with the same normalization CHECK
   as `users.email`; each `role_codes` element matches the `membership_roles.role_code` regex; one open invite per
   `(tenant_id, email)` (partial UNIQUE); `token_hash bytea` of length 32, UNIQUE; ids DB-generated.
4. Pre-tenant events are visible to the platform only. When a known user's event concerns a tenant they belong
   to (for example a lockout), the identity crate also writes an `audit_events` row in **that** tenant only, with
   kind and time and no data about the user's activity in other tenants. A shared identity must not leak one
   tenant's activity to another.
5. Any later door in this family needs a new migration, a `SYSTEM_FUNCTIONS.md` row and a claude-security review
   (the A1.3 rule, unchanged).

**A2.5 Mandatory tests (added to A1.6)**
- (g) each door returns only its documented columns (A1.6(e) style)
- (h) single use under concurrency: two parallel consumes of one reset token, recovery code, invite or ticket →
  exactly one succeeds
- (i) expired, used, revoked and unknown input give identical results
- (j) a replayed TOTP step is refused
- (k) ticket attempt limit: the 6th attempt is refused
- (l) `auth_create_session` refuses a tenant without an active membership, a suspended tenant, a `password_ok`
  ticket where MFA is required, and a consumed ticket
- (m) reset and password change revoke sessions in **all** tenants (test with a two-tenant user)
- (n) invite accept: e-mail mismatch refused, `accept_new` refused when the e-mail exists, `accept_existing`
  refused with another user's ticket
- (o) catalog: runtime roles have no direct privilege on any A2.1 table
- (p) `auth_purge_expired` removes expired rows only
- (q) schema: no A2.1 column holds a plaintext token, the e-mail of an unknown account, a seed or a recovery code
- (r) `auth_switch_session`: refuses a revoked, expired or idle-expired old session, a target tenant without an
  active membership or suspended, and a target that needs MFA when the old session has `mfa_verified = false`;
  on success the old token no longer resolves and the new `expires_at` is not later than `authenticated_at` +
  the target's absolute bound; `auth_create_session` with `replace_token_hash` revokes only a session of the same user
- (s) idle timeout: a session past `idle_expires_at` does not resolve; `auth_session_touch` extends it, writes at
  most once per 60 s, never past `expires_at`, and does nothing for a revoked or expired session
- (t) `auth_password_change`: refused with a `password_ok` ticket when the user has MFA; refused when
  `keep_token_hash` belongs to another user; after success only the kept session resolves (two-tenant user)
- (u) catalog: `app_user` and `app_worker` have no INSERT on `user_memberships`; no runtime role has any write
  privilege on `platform_data_keys` and no function they can EXECUTE writes it; `app_definer` UPDATE on `users`
  is limited to the listed columns
- (v) counting doors: the 6th wrong attempt is refused **and** the counter value after a refusal is committed
  (checked from a second connection); refusal values for unknown / expired / used / wrong-state input are equal
- (w) no door takes a creatable id: `auth_invite_accept_new` returns a `user_id` the caller did not supply

**A2.6 Open point for the Owner**
- **O1 — a separate login role for identity writes (recommended, does not block v1).** Every door above is granted
  to `app_user`, the role every HR endpoint uses, so an SQL injection anywhere could call them (R1). A dedicated
  `app_auth` login role, used only by the identity crate through its own pool and secret, would confine the write
  doors. Cost: one bootstrap role, one secret, one pool, catalog test updates. Recommendation: do it before the
  first external tenant. The v1 pilot may run with `app_user`.

**Alternatives considered**
- *In-process throttling only:* cheap, but it resets on every deploy and does not hold across instances, and the
  per-account counter must be shared. Rejected for the account counter. An in-process limiter may still sit in
  front of the DB one.
- *Redis for throttling:* ADR-0010 keeps the infrastructure Postgres-only at the start. Rejected for now.
- *Invites as a global table:* this would put tenant-chosen data (role codes, inviter) outside RLS. Rejected: keep
  invites tenant-owned and open only the lookup and accept doors.
