# T-0117 — Backend: People core (employees, org units, positions, documents, contracts, history)

| Field | Value |
|-------|-------|
| Phase | Phase 2 — Platform core (Owner: start People core now) |
| Role | claude-backend |
| Owner | claude-backend |
| Status | ACTIVE |
| Priority | P1 |
| Depends on | T-0092 (tenancy), T-0094 (access), T-0109 (secrets) — all merged |
| Reviewer | claude-qa (one round, FAST LANE PROTOCOL §7) |
| File locks | `backend/crates/people/**` (new), `backend/migrations/0016_*.sql` (new; 0015 = T-0113), `backend/Cargo.toml` (member line), `backend/bins/api/**` (people routes, keyring in state, demo-seed bin), `contracts/openapi.yaml` (own `/v1/people/*` block + people schemas only), `packages/api-client/src/*` (generated), `backend/crates/db/tests/common/mod.rs` (TENANT_TABLES fixtures), `tests/isolation/src/registry.rs` (tenant tables + FK probes), `infra/monitoring/restore-drill/synthetic-seed-tenant.sql` (seed rows), `infra/docker/demo/seed.sql` + `scripts/demo-up.sh` + `scripts/demo-up.ps1` (synthetic people seed) |
| Created | 2026-12-11 (claude-backend, on the Owner's direct written task; card id given by the Owner) |

## Goal
People core backend: schema with RLS (employees, org_units, positions, identity_documents, contracts,
employment_events), contract-first API under `/v1/people/*`, permissions `people.employee.read/write`,
40 SYNTHETIC employees in the local demo.

Sources: Owner task 2026-12-11 · `architecture/domain-model.md` §2, §7, §10 · ADR-0002 · ADR-0005 · ADR-0013 ·
`architecture/module-boundaries.md` · CONSTRAINTS §6.

## Acceptance criteria
- [ ] Migration 0016: six tenant tables, ENABLE+FORCE RLS, tenant_isolation policy, composite FKs, column grants (no `id`)
- [ ] national_id / iqama / passport / IBAN / document number: AES-GCM ciphertext + HMAC blind index (secrets crate), never plaintext in the DB
- [ ] Contract-first: `/v1/people/*` in contracts/openapi.yaml; server document == contract (`contracts/tools` check)
- [ ] Employees: list (search, filter legal entity / org unit / status, paging), get, create, update, deactivate
- [ ] Org units (tree, no cycles) + positions CRUD; documents CRUD + expiring list (default next 60 days)
- [ ] Contracts (type, dates, probation end, weekly hours, basic/housing/other in halalas) + employment history events
- [ ] Permission check `people.employee.read` / `people.employee.write` via access crate; mutations audited
- [ ] Isolation suite + db catalog guard register every new table
- [ ] Demo: 40 synthetic employees after `scripts/demo-up`
- [ ] One test run at the end green (fmt, clippy, tests, contract check)

## Decisions (my defaults — Owner asked for speed, no stop-and-ask)
See "Decisions" in the Evidence section below.

## Log
- 2026-12-11 claude-backend: card created and CLAIMED (Owner gave the task + id directly). Branch
  `task/T-0117-people-core`, worktree `C:\dev\Datropix_HR\.claude\worktrees\backend-t0117`
  (`C:\dev\Datropix_HR-wt` needs approval in this session). Orch: migrations start at 0016; contract
  pushed early for claude-web (web-T-0117-people).

## Evidence
_(filled at the end)_
