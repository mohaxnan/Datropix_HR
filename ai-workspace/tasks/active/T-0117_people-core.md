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

---

## Web part (claude-web) — people screens

| Field | Value |
|-------|-------|
| Owner | claude-web |
| Status | REVIEW (PR open, not merged) |
| Branch | `task/T-0117-web-people-screens` (merges `task/T-0117-people-core` for the contract + generated client) |
| Worktree | `C:\dev\Datropix_HR\.claude\worktrees\web-t0117` (`C:\dev\Datropix_HR-wt` blocked for shell commands in this session) |
| File locks | `web/src/modules/people/**` (new), `web/src/mocks/**` (new), `web/src/app/App.tsx`, `web/src/app/layout/NavLinks.tsx`, `web/src/main.tsx`, `web/src/lib/permissions.tsx`, `web/package.json` (+ msw dev dep), `package-lock.json`, `packages/i18n/**`, `packages/date-utils/src/civil.ts` + `index.ts` + `test/civil.test.ts` |

### Acceptance (web)
- [x] Arabic RTL first; every string ar + en; logical CSS + tokens only (lint green)
- [x] Employees list: search (name / code / ID number), filters legal entity / org unit (incl. sub-units) / status, cursor paging (25), Hijri + Gregorian dates
- [x] Employee profile tabs: personal (masked ID / passport / IBAN), documents (expiry badges), contract (salary in SAR from halalas), history, org (entity, unit, position, manager link)
- [x] Create / edit form with validation: national ID 10 digits starting 1, iqama starting 2, IBAN `SA` + 22 digits + mod-97, mobile, alpha-3 nationality, passport, birth date in the past; server `details` mapped to fields (`DUPLICATE`)
- [x] End employment (deactivate endpoint) dialog
- [x] Org chart tree (expand/collapse, link to the unit's employees), positions page (SSCO), expiring documents page (next 60 days, soonest first, "show more")
- [x] Sidebar group "الموظفون" with 4 links
- [x] Every screen: loading / empty / error / denied states

### Decisions (my defaults, Owner asked for speed)
1. Built first against an MSW draft, then aligned to the backend contract (`ec93978`) — screens call only the generated client (`peopleApi.ts`).
2. MSW handlers mirror the contract and serve both tests (real generated client, MSW `getResponse` as its fetch) and `vite --mode mock` (synthetic data, no API needed). `msw` is a devDependency; the mock branch is removed from production builds (checked: no `getResponse` in `dist`).
3. `people` strings are a LAZY namespace (`@datropix/i18n/people`, loaded with the people chunk) — bundling them pushed the main chunk over the 500 kB budget; sidebar labels live in `common` (`nav.people.*`).
4. Sensitive numbers are shown masked (last 4) on the profile; the full value appears only in the edit form (the API returns it decrypted to `people.employee.write` holders).
5. The contract has no `manager_id` filter → the org tab shows the manager, not the list of direct reports (backlog).
6. Nationality is typed as an alpha-3 code (default `SAU`); a picker list is backlog.
7. Birth date is entered as Gregorian; an unchanged Hijri birth date is sent back as stored.

### Evidence (web) — one run at the end, 2026-12-11
- `npm run typecheck -w web` → 0 errors
- `npm run test -w web` → 17 files, **390 passed** (people: 26 screen + form tests)
- `packages/i18n` 13 passed · `packages/date-utils` 41 passed (new `daysBetween`)
- `npm run lint -w web` → clean (ESLint + Stylelint, logical-props/tokens rules)
- `npm run build -w web` → main chunk 487.9 kB ≤ 500 kB budget; no physical left/right CSS
- Real browser (headless Edge, `vite --mode mock`, port 5317, stopped after): all 6 people pages render `dir=rtl`, Hijri · Gregorian dates, masked numbers, expiry badges; no page errors (only a favicon 404)

### Follow-ups (one line each → T-0116 backlog style)
- Direct-reports list needs a `manager_id` filter on `GET /v1/people/employees` (backend).
- Documents and contracts are read-only in the UI (contract has PUT for them) — add/edit forms next.
- Nationality picker (alpha-3 list, ar/en names) instead of a code field.
- Org units / positions create & edit screens (contract has the endpoints).
