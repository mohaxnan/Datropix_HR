# SYSTEM_FUNCTIONS — the only cross-tenant doors (ADR-0002 A1.3 / A1.7)

Every `SECURITY DEFINER` function in the database is listed here, and only these exist.
`tests/catalog.rs` parses the table below and fails CI when the database and this file disagree:
a definer function missing here, a row here with no function, a different result signature, or a
different EXECUTE grant.

Rules every definer function follows (also checked by `tests/catalog.rs`):
- owned by `app_definer` (NOLOGIN) — assigned with
  `SELECT migration_assign_definer('fn(args)', ARRAY['app_user'])`, which also sets EXECUTE (it must:
  a GRANT issued after the owner change is silently ignored — found by the catalog test)
- `SET search_path = pg_catalog, public, pg_temp` and schema-qualified table names
- `EXECUTE` revoked from PUBLIC; granted only to the role(s) listed below
- returns the minimal columns listed below — no payload, no HR data
- has tests (file in the last column)

| function | returns | execute | purpose | tests |
|----------|---------|---------|---------|-------|
| auth_find_user | TABLE(user_id uuid, password_hash text, mfa_enabled boolean, status text) | app_user | **Superseded** by `auth_find_user_by_subject` (ADR-0017 D7). Kept until the T-0091 follow-up drops it with `users.password_hash`; `password_hash` is always NULL since 0012. | tests/auth_functions.rs |
| auth_list_memberships | TABLE(tenant_id uuid, tenant_name_ar text, tenant_name_en text, role_codes text[], mfa_required boolean) | app_user | After the callback: tenants the user may enter (active membership, active tenant) + whether the MFA rule needs a step-up there (0012). | tests/auth_functions.rs, tests/identity_doors.rs |
| auth_resolve_session | TABLE(user_id uuid, tenant_id uuid, expires_at timestamp with time zone, client_kind text) | app_user | Each request: token SHA-256 → user, tenant, expiry, client kind (WEB / MOBILE_APP, 0075). Unknown / expired / idle-expired / revoked / disabled / MFA now required but not verified → no row (0012). | tests/auth_functions.rs, tests/identity_doors.rs |
| auth_login_state_put | void | app_user | OIDC login start (ADR-0016 D6.2, ADR-0017 D2.4): state SHA-256, browser binding SHA-256, nonce, PKCE verifier, flow; TTL 10 min set by the DB. | tests/identity_doors.rs |
| auth_login_state_take | TABLE(nonce text, code_verifier text, flow text, invite_token_hash bytea, created_at timestamp with time zone) | app_user | Callback: deletes the row on every use; answers only for the same binding before expiry (single use). | tests/identity_doors.rs |
| auth_find_user_by_subject | TABLE(user_id uuid, email text, mfa_enabled boolean, status text) | app_user | Our user for a Keycloak (issuer, sub) (ADR-0017 D4.1). | tests/identity_doors.rs |
| auth_create_session | TABLE(session_id uuid, user_id uuid, expires_at timestamp with time zone, idle_expires_at timestamp with time zone) | app_user | Session after a validated ID token: user by (issuer, sub), active membership in an active tenant, MFA rule via the checked `acr`, absolute expiry from `auth_time`, < 5 min left → refused; optional same-user rotation. Records the client kind the caller passes (from the checked OIDC client; last parameter, default WEB, the CHECK refuses anything else — 0075). | tests/identity_doors.rs |
| auth_switch_session | TABLE(session_id uuid, tenant_id uuid, expires_at timestamp with time zone, idle_expires_at timestamp with time zone) | app_user | Tenant switch = new session; never extends the login; MFA rule for the target; old session revoked; the new session keeps the client kind (0075). | tests/identity_doors.rs |
| auth_session_touch | TABLE(idle_expires_at timestamp with time zone) | app_user | Idle timeout: extends a live session, ≤ 1 write / 60 s, never past `expires_at`. | tests/identity_doors.rs |
| auth_revoke_session | void | app_user | Logout (our session). | tests/identity_doors.rs |
| auth_revoke_user_sessions | integer | app_user | Revokes the user's sessions in every tenant (optionally keeping one). | tests/identity_doors.rs |
| auth_revoke_membership_sessions | integer | app_user | Membership deactivate (T-0093 part 3, 0088): revokes the sessions of that membership's user in the current tenant only, and only while the membership is not active. | bins/api/tests/invites_api.rs |
| auth_revoke_sessions_by_kc_sid | integer | app_user | Back-channel logout (ADR-0017 D2.11): sessions opened by that Keycloak `sid`, users of that issuer only. | tests/identity_doors.rs |
| auth_backchannel_jti_use | boolean | app_user | `logout_token` `jti` single use (hashed, kept 1–60 min). | tests/identity_doors.rs |
| auth_idp_event_apply | TABLE(applied boolean, sessions_revoked integer) | app_worker | Keycloak event feed (D2.12): per event, in order — revoke the subject's sessions in every tenant, set the `mfa_enabled` mirror, advance the high-water mark. Nothing else. Skips an event older than the mark or already applied at the mark's time (`ids_at_mark`): events of one millisecond are each applied once, in any id order. | tests/identity_doors.rs |
| auth_idp_event_mark | TABLE(feed text, last_event_time timestamp with time zone, last_event_id text, polled_at timestamp with time zone) | app_user, app_worker | Where the event feed stands (worker resume point; API lag check before sensitive actions). | tests/identity_doors.rs |
| auth_security_event_record | void | app_user, app_worker | Insert-only pre-tenant security event; source cut to /24 or /64 by the door. | tests/identity_doors.rs |
| auth_invite_lookup | TABLE(invite_id uuid, tenant_id uuid, tenant_name_ar text, tenant_name_en text, email text, role_codes text[], expires_at timestamp with time zone) | app_user | Pre-auth read of one open invite. Nothing about the inviter or an existing account. | tests/identity_doors.rs |
| auth_invite_accept | TABLE(user_id uuid, tenant_id uuid, membership_id uuid) | app_user | Accept after a Keycloak login: verified e-mail = invite e-mail; uses the row linked to (issuer, sub) or creates a new `users` row (DB id) — never links an existing row by e-mail (D4.1; an existing row with that e-mail refuses, T-0099 platform door links it); the only way a membership is created (runtime roles have no INSERT, A2.4 rule 1); membership + roles under the invite tenant's RLS; single use. Kind `prehire` (T-0264 S1, 0090): the invitation's pre-hire space must be OPEN with nobody linked; the membership gets kind `prehire`, no role, and is linked to the space; any other kind refuses. | tests/identity_doors.rs, bins/api/tests/prehire_api.rs |
| auth_purge_expired | TABLE(login_states bigint, backchannel_jti bigint, security_events bigint) | app_worker | Retention: expired login states and jti rows, security events after 90 days. | tests/identity_doors.rs |
| jobs_claim | TABLE(job_id uuid, tenant_id uuid, kind text, lease_token uuid) | app_worker | Worker takes due jobs (`FOR UPDATE SKIP LOCKED` on `job_claims`). Ids + a fresh random lease token per claim; payload is read under tenant RLS. | tests/jobs.rs |
| jobs_finish | text | app_worker | Worker reports done / retry / dead for a claim it holds, proven by the claim's lease token (worker id is only a label); writes the result into `jobs` under that job's tenant. | tests/jobs.rs |
| secrets_register_tenant_kek | text | app_user, app_worker | T-0109 (migration 0014): records the transaction tenant's KMS key reference on first key use / tenant creation; returns the STORED reference (race-safe) or NULL after a shred. Own tenant only (`app.tenant_id`), shared shred lock. | ../secrets/tests/keyring_db.rs |
| secrets_shred_tenant | TABLE(versions_destroyed integer, kek_ref text) | app_worker | T-0109: the ONLY crypto-shred path (security review H1, PR #247). Requester must be an active company-wide `owner` of the transaction tenant, else no row. Destroys every data key version, marks the KEK shredded (tombstone), writes `security_alert.data_key.destroy`. Idempotent; exclusive per-tenant lock. | ../secrets/tests/keyring_db.rs |
| secrets_record_kek_deletion | boolean | app_worker | T-0109: after KMS ScheduleKeyDeletion of a shredded tenant's KEK, records requested/due time (7..30 days), once. | ../secrets/tests/keyring_db.rs |
| jobs_heartbeat | boolean | app_worker | Worker extends the lease (`locked_at`) of a running claim it holds, proven by the lease token; FALSE when the token no longer holds it (0013). | crates/jobs tests/queue.rs |
| jobs_recover_stale | TABLE(job_id uuid, tenant_id uuid, kind text, status text) | app_worker | Releases running claims whose lease is older than 60 s..1 day (SKIP LOCKED, ≤ 100): `queued` when attempts are left, else `dead`. A dead external write (`job_external_actions`) goes `running` → `outcome_unknown` + one `jobs.external.reconcile` job, `pending` → `failed`; a dead queued occurrence of an enabled schedule → one `jobs.schedule.advance` job (reads `job_schedules`); written under the job's tenant (0013). | crates/jobs tests/queue.rs, tests/external.rs, tests/kill_recovery.rs |
| letters_verify | TABLE(letter_type text, issued_on date, valid boolean) | app_user | T-0123: the PUBLIC check of a printed HR letter (no session, no tenant). Input = SHA-256 of the printed code (never the code). One row for an ISSUED (valid) or REVOKED (not valid) letter, none otherwise — unknown / pending / rejected look alike. Reads `hr_letters` through policy `definer_read` + a column grant on exactly (verification_hash, letter_type, issued_on, status): never the PDF, the employee or the tenant (0023). | ../letters/tests/letters_db.rs |
| alerts_member_email | text | app_worker | T-0173: the address a notice e-mail goes to. One member of the TRANSACTION tenant (`app.tenant_id`; none set → NULL) by membership id → `lower(users.email)` only when the membership and the user are both active; any other member, another company's member, a suspended member, a pre-hire membership (kind `prehire`, 0090) or a disabled user → NULL. Reads `user_memberships` through policy `definer_read` and `users` through the 0011 column grant (email, status). Worker only: the api never sees the address (0092). | ../alerts/tests/email_db.rs |
| jobs_enqueue_claim | trigger | — | AFTER INSERT trigger on `jobs`: creates the `job_claims` row with `NEW.tenant_id` and `greatest(run_at, clock_timestamp())` (wall clock, migration 0007). Not callable directly. | tests/jobs.rs |

Adding a function: new migration + a row here + tests + review by claude-security (it widens a
cross-tenant path). `platform_*` functions (tenant create/suspend, usage counts) arrive in Phase 2.

Changing a function's body (example: migration 0007): in a NEW migration, `GRANT CREATE ON SCHEMA public
TO app_definer; SET LOCAL ROLE app_definer;` → `CREATE OR REPLACE FUNCTION …` with the same signature
and the same `SET search_path` → `RESET ROLE; REVOKE CREATE ON SCHEMA public FROM app_definer;`.
`CREATE OR REPLACE` keeps the owner, the EXECUTE grants and any trigger. A changed signature is a new
function: drop the old one and go through `migration_assign_definer` again.
