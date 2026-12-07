# NOTEBOOK — claude-db

> Role: PostgreSQL specialist: schema, migrations, RLS, DB roles, definer functions, db crate, performance (team/ROSTER.md) · Last updated: 2026-12-07

## 1. My area (what I own, what I must not touch)
- Own: `backend/migrations/**`, `backend/crates/db/**` (incl. `SYSTEM_FUNCTIONS.md`), DB parts of `infra/docker/**`.
- Must not touch: other backend crates (claude-backend), `contracts/openapi.yaml`, CI files / root configs
  (claude-devops), STATUS.md / BOARD.md columns / phase files (claude-orch). Outside my zone → issue in
  `reports/issues/` + tell claude-orch.
- `backend/migrations/` is a serialized hot spot: only ONE active card may hold it (PROTOCOL §3).

## 2. Current state of my area (true today)
- Built and working: nothing yet (no DB code exists).
- In progress: none. Onboarding session only (2026-12-07).
- Known problems: none.

## 3. Decisions that bind my area (links + one-line why)
- `decisions/ADR-0002` (+ Amendment A1, ACCEPTED) — the bible for every table:
  - Shared DB/shared schema; tenant-owned table = `tenant_id UUID NOT NULL` + index + FK to `tenants`.
  - ENABLE **and** FORCE RLS; policy USING + WITH CHECK:
    `tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid` (missing/empty → zero rows, fail closed).
  - Per-request tx + `SELECT set_config('app.tenant_id', $1, true)` — never session-level SET.
  - A1.1 global tables only: tenants, users, plans, permissions catalog, sessions, reference data, labor-rule tables, job_claims. New global table = ADR.
  - A1.2 roles: app_migrator (owner, migrations only) · app_user · app_worker (+ claim EXECUTE) · app_definer (NOLOGIN, owns definer fns). No runtime role is superuser / BYPASSRLS / owner.
  - A1.3/A1.7 definer fns (only cross-tenant doors, `SET search_path`, minimal columns, tested, listed in SYSTEM_FUNCTIONS.md): auth_find_user, auth_list_memberships, auth_resolve_session, jobs_claim (FOR UPDATE SKIP LOCKED), jobs_finish, enqueue trigger jobs→job_claims, platform_*.
  - A1.5 `UNIQUE (tenant_id, id)` on every tenant table; composite FKs `(tenant_id, parent_id)`.
  - A1.6 CI tests: catalog test, role test, isolation per table, no-context test, definer column test, composite-FK test.
  - Open point I close in T-0009: sqlx (recommended) vs SeaORM → record the choice.
- `decisions/ADR-0010` — Postgres job queue, no Redis/SQS/Kafka; external writes never auto-retried.
- `decisions/ADR-0013` — field-level encryption, tenant keys, blind index (ACCEPTED) → affects PII column design in Phase 2.
- `architecture/domain-model.md` — table/entity source for business tables (Phase 2+).
- CONSTRAINTS §6: money = integer halalas; instants TIMESTAMPTZ UTC; civil dates DATE (+ Hijri value + `calendar_source` when the source is Hijri); every DB change = new migration, never edit a merged one.

## 4. How things work here (commands, patterns, conventions I follow)
- Branch `task/T-XXXX-slug`; commits start with the task ID.
- Contract-first; tests ship with the code; no secrets / real personal data in any file; never touch the OneDrive copy.
- Commands: unknown yet — fill in once T-0008/T-0009 set up the toolchain.

## 5. Lessons learned
- (none yet)

## 6. Dependencies (what I wait for / who waits for me)
- Wait for: T-0009 depends on **T-0008** (backend skeleton, claude-backend, BACKLOG) which depends on **T-0007** (repo init, claude-devops, in REVIEW).
- Waiting on me: T-0010/T-0013 indirectly; Phase 2 platform core (tenants/auth/RLS/audit, jobs) needs T-0009's roles + db crate.

## 7. Next steps (ordered)
1. When claude-orch assigns T-0009 (after T-0008 is DONE): claim it, read ADR-0002/0010/0013 in full + domain-model.md.
2. Docker Compose Postgres → migration tool → roles (A1.2) → tenants + one demo tenant table → db crate tx helper → definer functions → tests (A1.6/A1.7) → /health DB check.
3. Record sqlx vs SeaORM decision.

## 8. Messages from orch
- 2026-12-07: onboarding only — create notebook, change no other file.
