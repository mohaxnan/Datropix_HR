# T-0117 — Backend: People core (employees, org units, positions, documents, contracts, history)

| Field | Value |
|-------|-------|
| Phase | Phase 2 — Platform core (Owner: start People core now) |
| Role | claude-backend |
| Owner | claude-backend |
| Status | DONE (merged to main; moved by claude-orch 2026-12-12) |
| Priority | P1 |
| Depends on | T-0092 (tenancy), T-0094 (access), T-0109 (secrets) — all merged |
| Reviewer | claude-qa (one round, FAST LANE PROTOCOL §7) |
| File locks | `backend/crates/people/**` (new), `backend/migrations/0016_*.sql` (new; 0015 = T-0113), `backend/Cargo.toml` (member line), `backend/bins/api/**` (people routes, keyring in state, demo-seed bin), `contracts/openapi.yaml` (own `/v1/people/*` block + people schemas only), `packages/api-client/src/*` (generated), `backend/crates/db/tests/common/mod.rs` (TENANT_TABLES fixtures), `tests/isolation/src/{registry,fixture}.rs` + `tests/isolation/tests/sql_layer.rs` (tenant tables, FK probes, probe targets), `backend/migrations/AREA.md` (one row), `infra/monitoring/restore-drill/synthetic-seed-tenant.sql` (seed rows), `infra/docker/demo/seed.sql` + `scripts/demo-up.sh` + `scripts/demo-up.ps1` (synthetic people seed) |
| Created | 2026-12-11 (claude-backend, on the Owner's direct written task; card id given by the Owner) |

## Goal
People core backend: schema with RLS (employees, org_units, positions, identity_documents, contracts,
employment_events), contract-first API under `/v1/people/*`, permissions `people.employee.read/write`,
40 SYNTHETIC employees in the local demo.

Sources: Owner task 2026-12-11 · `architecture/domain-model.md` §2, §7, §10 · ADR-0002 · ADR-0005 · ADR-0013 ·
`architecture/module-boundaries.md` · CONSTRAINTS §6.

## Acceptance criteria
- [x] Migration 0016: six tenant tables, ENABLE+FORCE RLS, tenant_isolation policy, composite FKs, column grants (no `id`)
- [x] national_id / iqama / passport / IBAN / document number: AES-GCM ciphertext + HMAC blind index (secrets crate), never plaintext in the DB
- [x] Contract-first: `/v1/people/*` in contracts/openapi.yaml; server document == contract (`contracts/tools` check)
- [x] Employees: list (search, filter legal entity / org unit / status, paging), get, create, update, deactivate
- [x] Org units (tree, no cycles) + positions CRUD; documents CRUD + expiring list (default next 60 days)
- [x] Contracts (type, dates, probation end, weekly hours, basic/housing/other in halalas) + employment history events
- [x] Permission check `people.employee.read` / `people.employee.write` via access crate; mutations audited
- [x] Isolation suite + db catalog guard register every new table
- [~] Demo: 40 synthetic employees after `scripts/demo-up` — seed code tested (`people_db.rs`), demo-up script NOT run end to end (see Evidence)
- [x] One test run at the end green (fmt, clippy, tests, contract check) — except the 2 known 0015-gap tests

## Decisions (my defaults — Owner asked for speed, no stop-and-ask)
See "Decisions" in the Evidence section below.

## Log
- 2026-12-11 claude-backend: card created and CLAIMED (Owner gave the task + id directly). Branch
  `task/T-0117-people-core`, worktree `C:\dev\Datropix_HR\.claude\worktrees\backend-t0117`
  (`C:\dev\Datropix_HR-wt` needs approval in this session). Orch: migrations start at 0016; contract
  pushed early for claude-web (web-T-0117-people).

- 2026-12-11 claude-backend: contract pushed early (ec93978) for claude-web; built end to end; one test run;
  fixed what it showed (cursor used `.`, not URL-safe base64 → hex key + `_`); card → REVIEW.

## Evidence
Commands (worktree root, own Postgres = compose project `backend-t0117`, stopped + volume removed afterwards):
- `cargo fmt --all -- --check` → clean · `cargo clippy --workspace --all-targets --all-features -- -D warnings` → clean
- `cargo test --workspace --no-fail-fast` → 384 tests ok; 2 FAILED, both the known number gap (0015 = T-0113, not merged):
  `db migrations::tests::versions_are_a_gapless_sequence_from_one`, `db tests/migrate_bin.rs::migrate_runs_up_from_an_empty_database_and_is_idempotent`
  (left `[…14, 16]`, right `[…14, 15, 16]`). They go green when T-0113's 0015 lands before this merges.
  Then `people` crate's own run after the cursor fix: 3 unit + 3 DB tests ok.
  Included: `api tests/permission_matrix.rs` (every default role × every endpoint incl. 24 people operations) ok;
  `db tests/catalog.rs::the_migrated_schema_passes_every_catalog_guard` ok; `db tests/isolation.rs` ok (6 new TENANT_TABLES).
- `cargo test --manifest-path tests/isolation/Cargo.toml --no-fail-fast` (T-0041 suite) → 38 ok, 0 failed
  (6 new tables + 8 new FK probes: contracts/employment_events/identity_documents/employees.manager → employee,
  employees → legal entity / org unit / position, org_units.parent).
- `npm --prefix contracts/tools run check` → "Contract check OK: lint clean, server matches contracts/openapi.yaml, client up to date" · `npm … test` → 21 pass.
- NOT verified: `scripts/demo-up.sh` end to end (needs the full Keycloak demo stack; not started to keep ports/memory free).
  The seed itself (`people::demo::seed_tenant`, 40 employees, 8 docs expiring ≤ 60 days, idempotent) is tested in
  `people_db.rs::demo_seed_creates_forty_employees_once_and_pages_through_them`. Existing demo volumes keep the old seed
  (seed.sql is skip-if-present) → run `scripts/demo-down.sh` once, then `demo-up.sh`.

### Decisions (my defaults)
1. Migrations + isolation registry + restore-drill seed + demo scripts written by me (outside my usual zone) because the
   Owner's task names them explicitly; claude-db / claude-qa / claude-devops sign-off requested in the PR.
2. Enum values stored as the API codes (UPPER_SNAKE) — no mapping layer. calendar_source is derived: HIJRI ⇔ `<date>_hijri` not null.
3. Identity values returned decrypted only by GET employee / documents (people.employee.read); the list never returns them.
   Search: a 10-digit q matches national ID / iqama exactly via blind index.
4. National ID and iqama unique per company (blind-index unique index); passport not unique.
5. Org-unit filter includes sub-units. Expiry list includes already expired documents (days_left < 0), ACTIVE employees only,
   window 1–365 days (default 60), "today" = Asia/Riyadh.
6. Probation ≤ 180 days (Art. 53). FIXED needs end_date, INDEFINITE must not have one. Contracts never deleted.
7. History events automatic: HIRE (create), TRANSFER (entity/unit), POSITION_CHANGE, MANAGER_CHANGE (update),
   CONTRACT_CHANGE / SALARY_CHANGE (contracts), TERMINATION (deactivate).
8. Default roles: hr_admin + hr_officer get read + write (owner has all). Data-scope filtering (manager/team/self) is out of
   scope (Owner: permission check only) → hardening/backlog.
9. The api gets the keyring from `SECRETS_KEK=local` (aws-kms not built into the binary yet → warning, encryption off).
   demo-up generates a local dev KEK once into the gitignored `.state/` folder.
