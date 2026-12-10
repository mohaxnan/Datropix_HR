# T-0092 — Backend: `tenancy` + `audit` crates and company/legal-entity/settings API

| Field | Value |
|-------|-------|
| Phase | Phase 2 — Platform core (wave 1) |
| Role | claude-backend |
| Owner | claude-backend |
| Status | DONE (merged PR #180 → main a8505d4, 2026-12-11) |
| Started | 2026-12-12 00:00 (claude-backend; worktree `.claude/worktrees/backend-t0092`, branch `task/T-0092-tenancy-audit-crates`, stacked on `task/T-0090-tenancy-access-audit` @ d0ba796) |
| Priority | P1 |
| Depends on | T-0090 |
| Reviewer | claude-qa + claude-security + Owner sign-off (PROTOCOL §7) |
| File locks | `backend/crates/tenancy/**`, `backend/crates/audit/**` (new); creates EMPTY member crates `access` and `identity` too, so later cards need no `backend/Cargo.toml` lock; `backend/Cargo.toml` (members), `backend/bins/api/src/routes.rs`, `backend/bins/api/src/middleware.rs`, `backend/bins/api/src/openapi.rs`, `contracts/openapi.yaml` — hot spots, held by this card while ACTIVE |
| Created | 2026-12-11 (claude-orch; Owner chose to start Phase 2 locally while the Phase 1 gate waits on AWS) |

## Goal
Layer-1 crates per module-boundaries: `current_settings()`, `is_enabled(flag)`, `audit::record(actor, action, entity, before, after)`.

Sources: spec `ai-workspace/specs/platform-core.md`, plan `ai-workspace/phases/PHASE2_PLATFORM_CORE.md`, `architecture/domain-model.md` §1, `architecture/module-boundaries.md` (layer 1), ADR-0002 (RLS), ADR-0013 (field encryption), threat model T-0040.

## Acceptance criteria
- [x] Company profile, legal entities CRUD, settings read/update (typed, spec §7 keys with defaults), feature flags read — D3–D6 (no delete by design; IBAN write deferred F6)
- [x] Every mutation writes an audit event with before/after in the same transaction (spec §10) — D7, AC-A2 test
- [x] Audit log read API with filters actor/entity/date, paginated — `GET /v1/audit/events`
- [x] Permission checks call the `access` interface (stub trait until T-0094 lands; no UI-only security) — D1, D9
- [x] OpenAPI updated; contract check green; unit + DB integration tests; clippy -D warnings — Evidence 1–3
- [~] All T-0040 D2.5 ACs — A1, A2, A3 (credentials), A7 (these endpoints) met; A4/A5/A6 + PII ciphertext deferred, see mapping + issue 2026-12-12_0100
- [x] Permission checks call the `access` trait behind a deny-all default; the trait itself is defined by T-0094 — D1 (minimal stub, T-0094 may reshape)
- [x] Until wave 2 alerts/outbox exist, a security alert = an audit row with category `security_alert` — D8
- [x] CI green on the PR head; owner + second-owner sign-offs per team/OWNERSHIP.md — ci-gate green on 73f8de3
  (run 48636323313); claude-qa APPROVE (#206), claude-security APPROVE (PR comment 7601433871), Owner sign-off
  (chat with claude-orch, 2026-12-11, PROTOCOL §7)
- [x] Synthetic data only; nothing applied to AWS

## Decisions (claude-backend, sensible defaults per Owner "speed" instruction — reviewers may challenge)
- D1 **Access seam**: card says both "stub trait until T-0094" and "the trait is defined by T-0094". Resolved: a minimal
  stub lives in the (otherwise empty) `access` crate — `Principal`, `Permission` (compile-time checked code),
  `AccessControl::require(tx, principal, permission)` (object-safe, runs inside the caller's tenant tx), `Caller`,
  `DenyAll` (default everywhere). T-0094 owns the crate and may reshape it (issue F10).
- D2 **Authentication seam**: api `auth.rs::Authenticated` reads an `access::Principal` request EXTENSION only (never
  headers/body) → 401 when absent. Nothing inserts it until T-0093's session middleware, so in production every `/v1/`
  call is 401 today; tests insert it with a layer. `build_router` = deny-all; `build_router_with_access` for tests / T-0094.
- D3 **Company profile** = settings keys `company.display_name_ar/en` (T-0090 D9), own endpoint
  `GET/PUT /v1/tenancy/company-profile`, permission `platform.company.*`; not listed/changeable via the settings API.
  Logo: files module (later).
- D4 **Settings (spec §7)**, ISO weekdays 1=Mon…7=Sun: `general.timezone` Asia/Riyadh (IANA shape check, no tz DB),
  `general.currency` SAR only, `general.default_language` ar|en (ar), `display.calendar` HIJRI_FIRST|GREGORIAN_FIRST|BOTH
  (BOTH), `display.digits` WESTERN|ARABIC_INDIC (WESTERN), `work.week_start` 7, `work.weekend_days` [5,6],
  `work.weekly_hours` 48 (1–48), `security.session_idle_minutes` 30 (5–60), `security.session_absolute_minutes` 720
  (60–1440) — both per spec §13 G4 (idle 5–60 min, absolute 1–24 h; security B1), `security.mfa_policy` ADMINS|ALL_USERS (OWNER/HR_ADMIN always), `security.password_min_length` 12 (12–128).
  Cross-key: idle ≤ absolute (unreachable through the API with the G4 bounds; kept as defence in depth); week start
  not a weekend day. PATCH is all-or-nothing; `value: null` restores the default;
  setting the default value = restore (a stored row always differs from the default); one audit event per changed key.
  Password policy beyond min length waits for UX Q3.
- D5 **Legal entities**: list (cursor, oldest first) / get / create (201) / full replace (PUT); no delete (status
  INACTIVE). Validation mirrors the 0008 CHECKs (400 with field names, never values); duplicate UNN → 409
  `unified_number DUPLICATE`. Payroll IBAN read-only (`payroll_iban_last4`), input rejects any IBAN field (unknown
  field): writing it needs ADR-0013 crypto (issue F6).
- D6 **Feature flags**: read-only API + `is_enabled`; `FLAGS` registry empty (no flag invented ahead of a feature);
  no tenant API writes flags → a tenant can never set PLAN (security N2).
- D7 **Audit**: `record` in the caller's `TenantTx`; stores only CHANGED top-level fields; credential deny-list on key
  segments (password, secret, token, otp, recovery, hash, iban, session, pin, …) → `[REDACTED]`/`[CHANGED]`, with a
  policy-suffix exception (`…_min_length`, `…_minutes`, `…_policy`). Actor only from the Principal (N1). Request id
  stored when it is a UUID; client IP not yet (needs trusted-proxy rule, issue F7). `list`: filters actor/entity
  type+id/action/from/to, newest first, keyset cursor `(occurred_at, id)` in microseconds.
- D8 **Security alert** = audit row whose action is `security_alert.<resource>.<verb>` (`audit::SECURITY_ALERT`
  category). ORCH DECISION (security N4, PR #180): a change to any `security.*` setting (session timeouts, MFA
  policy, password min length) is audited as `security_alert.setting.update` INSTEAD of `tenancy.setting.update`
  (one row per changed key, same tx, same before/after) — `settings::audit_action`. Every change counts, not only
  weakening ones (simple, no judgement in code). No other mutation of this card is a spec §9 alert.
- D9 **Permission codes** (seeded by T-0094, issue F8): `platform.company.read/update`, `platform.settings.read/update`,
  `platform.audit.read`. Permission is checked before any stored data is read or written, so a denied caller learns
  nothing about the company's data. (Parsing of the request itself — e.g. a list cursor/filter — may run before the
  check; it only echoes the caller's own input. QA #180 #3.)
- D11 **Settings writers are serialized per tenant** (QA #180 #2): every settings/profile write takes
  `pg_advisory_xact_lock(SETTINGS_WRITE_LOCK_CLASS, hashtext(tenant_id))` before loading the stored values, then
  validates the cross-setting rules (week start not a weekend day, idle ≤ absolute) against the latest committed
  state. `FOR UPDATE` alone missed keys still at their default (no row). Transaction-scoped: released at
  commit/rollback, no leak; a hash collision only serializes two tenants' settings writes.
- D10 **Lock additions** (new files only, no overlap): `backend/crates/access/**`, `backend/crates/identity/**`,
  `backend/bins/api/src/{auth.rs,lib.rs,routes/tenancy.rs,routes/audit.rs}`, `backend/bins/api/{Cargo.toml,AREA.md}`,
  `backend/bins/api/tests/tenancy_api.rs`, `backend/Cargo.lock`, `backend/README.md`, `packages/api-client/src/*`
  (generated), `ai-workspace/context/code-structure.md` (crate rows). `middleware.rs` was not changed.

## T-0040 D2.5 mapping
| AC | Status here |
|----|-------------|
| A1 INSERT-only audit | met by T-0090 (0010 grants + trigger); this crate only INSERTs/SELECTs |
| A2 same tx, forced failure rolls back | **met** — `tenancy_db.rs::a_failed_audit_insert_rolls_the_mutation_back` (settings, legal-entity create + update, profile) |
| A3 no credential values; PII encrypted | **met for credentials** (deny-list, `redact.rs` tests + `audit_db.rs` table scan); PII ciphertext deferred (no crypto yet; this card's data holds no PII) → F5 |
| A4 shred definer | deferred → F1 (claude-db, needs G6) |
| A5 hash chain (optional) | deferred → F3 |
| A6 pre-tenant events | deferred → F2 (needs G1 / T-0098) |
| A7 log scan | **met for these endpoints** (`tenancy_api.rs` log scan); auth suite → T-0093 (F4) |

## Evidence (local, 2026-12-12, Postgres 17.6 container `backend-t0092-pg` on 127.0.0.1:55492)
1. `cargo test --workspace --locked` (TEST_DATABASE_ADMIN_URL → :55492): **all green**, 46 test binaries, 0 failed —
   incl. new: access unit 2, audit unit 10 + `tests/audit_db.rs` 4, tenancy unit 10 + `tests/tenancy_db.rs` 7,
   api `tests/tenancy_api.rs` 3; unchanged db suites green with the new code (sql_text_scan, catalog, isolation,
   platform_schema).
   - `tenancy_db.rs`: `settings_have_defaults_and_updates_are_typed_validated_and_audited`,
     `a_failed_audit_insert_rolls_the_mutation_back` (AC-A2: test trigger makes every audit insert fail → setting,
     legal entity and profile all rolled back), `deny_all_refuses_every_service_before_touching_data`,
     `legal_entities_crud_pagination_conflict_and_audit`, `one_company_never_sees_or_changes_another_companys_data`,
     `company_profile_read_update_and_audit`, `feature_flags_are_read_with_their_source`.
   - `audit_db.rs`: `record_stores_who_what_and_only_changed_non_secret_values` (table scan: no secret text in any
     column), `list_filters_paginates_and_stays_inside_the_tenant`, `reading_the_log_needs_the_permission`,
     `an_invalid_event_is_refused_and_nothing_is_written`.
   - `tenancy_api.rs`: `every_endpoint_needs_authentication` (10 operations → 401, also with a spoofed tenant header),
     `the_deny_all_default_forbids_every_endpoint` (10 → 403), `company_admin_flow_is_audited_isolated_and_logs_no_values`
     (201/409/400/404 cross-tenant, pagination, settings, flags, audit filters, log scan for request values).
2. `cargo clippy --workspace --all-targets --all-features -- -D warnings`: clean. `cargo fmt --all -- --check`: clean.
3. `npm --prefix contracts/tools run ci`: tests pass, "Contract check OK: lint clean, server matches
   contracts/openapi.yaml, client up to date", typecheck OK (after root `npm ci`). Client regenerated
   (`packages/api-client/src`).
4. Synthetic data only (`Synthetic …`, 700000000x, documentation IP 192.0.2.10). No migration change; nothing applied to AWS.

5. Fix round 1 (2026-12-12, Postgres 17.6 container `backend-t0092fix-pg` on 127.0.0.1:55493):
   `cargo test --locked -p tenancy -p audit -p api` — tenancy unit 12 (new `session_bounds_follow_spec_g4`,
   `security_settings_are_audited_as_security_alerts`), `tenancy_db.rs` 7/7, audit unit 10 + `audit_db.rs` 4,
   api unit 9 + all api test binaries incl. `tenancy_api.rs` 3/3 — 0 failed. `cargo clippy -p tenancy -p audit
   --all-targets --all-features -D warnings` clean; `cargo fmt --check` clean; `npm --prefix contracts/tools run
   check`: "Contract check OK … client up to date". Full `--workspace` run not repeated (only tenancy/contract text
   changed); CI covers it.

6. Fix round 2 (2026-12-10, QA #180 #2 settings race; Postgres 17 container `backend-t0092fix-pg` on
   127.0.0.1:55432): new `tenancy_db.rs::concurrent_settings_writers_cannot_break_cross_setting_rules` — a third
   connection holds the tenant lock, two writers (`weekend_days` [5,6,1] ‖ `week_start` 1, each valid alone) are
   started together; the test asserts both queue on the lock (pg_locks), exactly one succeeds, the other gets
   VALIDATION_FAILED/INCONSISTENT, the final state keeps week start off the weekend, one audit row. Negative check:
   with the lock statement removed the test FAILS ("both writers must wait…"). `cargo test --workspace`: all green,
   0 failed (tenancy_db 8/8). `cargo clippy --workspace --all-targets --all-features -D warnings` clean;
   `cargo fmt --all` clean. No contract change.

Not verified locally: CI run on the PR head (after push). New dependencies: none (utoipa feature `uuid` enabled).

## Log
- 2026-12-11 claude-orch: card created
- 2026-12-11 claude-orch: applied claude-qa PR #169 review F1–F7 + minors and claude-security T-0040 notes (#169 comments)
- 2026-12-12 claude-backend: claimed (active), stacked on T-0090 @ d0ba796
- 2026-12-12 claude-backend: crates + API + contract + tests + docs; all local checks green → REVIEW (claude-qa + claude-security)
- 2026-12-12 claude-backend: fix round 1 (claude-security #180): B1 idle bound 5–60 per spec §13 G4 + boundary tests
  (unit `session_bounds_follow_spec_g4`, DB 61/1441 refused, 60/1440 accepted); N2 legal-entity update added to the
  AC-A2 rollback test; N4 orch decision → `security.*` changes audited as `security_alert.setting.update` (D8).
  N1/N3/N5 not in scope (N3/N5 → T-0093). Stays REVIEW.
- 2026-12-10 claude-backend: fix round 2 (claude-qa #180 @ 63e7aa6): #2 per-tenant settings write lock (D11) +
  concurrency test; #3 D9 reworded. #5 (tick CI/sign-offs) left for after sign-offs. Stays REVIEW.
- 2026-12-11 claude-qa: merged PR #180 @ 73f8de3 → main a8505d4 (merge --no-ff, noreply identity); all sign-offs on
  that head; card → done. The `[~]` D2.5 row stays partial on purpose (deferrals tracked in issue 2026-12-12_0100).
