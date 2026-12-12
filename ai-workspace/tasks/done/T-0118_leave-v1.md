# T-0118 — Leave v1 (types as labour-law data, balances + accrual, requests through approvals)

| Field | Value |
|-------|-------|
| Phase | Phase 4 — Core HR (leave), built on Phase 2 approvals + people |
| Role | claude-backend |
| Owner | claude-backend |
| Status | DONE (merged to main; moved by claude-orch 2026-12-12) |
| Priority | P1 |
| Depends on | T-0113 (approvals, merged #269), T-0117 (people, merged #265) |
| Reviewer | claude-qa (fast lane, PROTOCOL §7); area sign-offs: claude-db (migration 0017 + registries), claude-devops (demo seed lines, restore-drill seed) |
| File locks | `backend/crates/leave/**` (new), `backend/migrations/0017_leave.sql`, `backend/crates/people/src/{lib.rs,directory.rs}` (directory port + user link), `backend/crates/approvals/src/{config.rs,requests.rs,lib.rs}` (in-tx submit + built-in type helper), `backend/bins/api/src/{routes.rs,openapi.rs,routes/leave.rs,routes/approvals.rs,routes/people.rs}`, `backend/bins/api/src/bin/demo-seed-leave.rs`, `backend/bins/worker/src/main.rs`, `contracts/openapi.yaml` (leave block + one people path) + generated client, registries (`backend/crates/db/tests/common`, `tests/isolation`, restore-drill seed, `bins/api/tests/permission_matrix.rs`), demo seed (`infra/docker/demo/seed.sql` role lines, `scripts/demo-up.sh` one step) |
| Created | 2026-12-11 (claude-backend, on Owner/orch instruction "LEAVE v1") |
| Started | 2026-12-11 (claude-backend) |

## Goal
Leave v1 end to end: leave types per Saudi labour law as data (annual 21 → 30 days after 5 years of service, sick tiers
30 full / 60 at 75 % / 30 unpaid, marriage 5, bereavement 5, paternity 3, hajj 10–15 once, exam, unpaid); balances with
accrual from hire_date; leave requests that go through the approvals engine (request type `leave`, default chain direct
manager → HR); on approval the balance is deducted by a post-approval action via the outbox; working-day count with the
tenant weekend (`work.weekend_days` setting) + a seeded Saudi public-holiday table. Contract-first `/v1/leave/*`. Demo
seed: balances for the 40 synthetic employees + a few requests. Migration 0017.

## Acceptance criteria
- [ ] Migration 0017: tenant tables `leave_types` (versioned law parameters), `leave_holidays`, `leave_balances`,
      `leave_requests` (RLS + FORCE, composite FKs, column grants); `employees.membership_id` (user link); permission catalog.
- [ ] Defaults seeded per tenant on first use (types + Saudi holidays 2025–2027 + approvals type `leave` + default chain).
- [ ] Day count: CALENDAR or WORKING per type (weekend from tenant settings, holidays table).
- [ ] Rules: balance (annual), rolling-year sick tiers with pay breakdown, per-request min/max, once per employment,
      minimum service, gender, overlap refused, active employee, dates inside employment.
- [ ] Request → approvals request (same transaction); approve/reject/cancel via approvals → outbox → worker job
      `leave.request.decided` sets the status and deducts the balance (idempotent).
- [ ] people implements the approvals `OrgDirectory` port (subject = employee; manager chain = memberships);
      API + worker use it (membership fallback keeps old behaviour).
- [ ] API `/v1/leave/*` in the contract first; generated client; permission matrix rows.
- [ ] Tests: unit (accrual, day count, tiers) + DB (end-to-end request → approve → balance; isolation registries).
- [ ] Demo seed: balances for the 40 synthetic employees + a few requests; demo users linked to employees.

## Decisions (defaults taken, Owner asked for speed — reviewer may challenge)
- D1 No new GLOBAL table (catalog guard: a global table needs an ADR). Law defaults ship as a versioned Rust seed that
  is copied into tenant rows on first use; the tenant rows ARE the data (law change = new row with `effective_from`).
- D2 Quantities: whole days on requests; balances in hundredths of a day (`*_x100`, integers — no floats).
- D3 Accrual: pro-rata per day of service since hire_date: 21/365 per day for the first 5 years (to the 5th
  anniversary), 30/365 after; cumulative (no expiry/carry-over cap in v1); available = accrued(as of start date) +
  adjustments − used − pending.
- D4 Day counting: annual, marriage, bereavement, paternity, exam = WORKING; sick, hajj, unpaid = CALENDAR
  (domain-model §3 says CALENDAR by default; the Owner asked for working days — per type, editable as data).
- D5 Sick: tiers counted over the 365 days before the start date (Art. 117 "within one year"); max 120 days.
- D6 Hajj: 10–15 calendar days, once per employment, after 2 years (730 days) of service (Art. 114).
- D7 Paternity: MALE only. Maternity not in this card (pay depends on service length → backlog).
- D8 Approval chain default: step 1 DIRECT_MANAGER level 1 (SLA 3 days, ESCALATE), step 2 ROLE `hr_admin`.
- D9 Cancel of an APPROVED leave (restore balance) and tenant-specific holiday overrides beyond add/delete → backlog.

## Evidence (2026-12-11, own Postgres 17.6 container on 127.0.0.1:55518, debug info off — disk was full)
- `cargo fmt --all` (backend + tests/isolation) applied; `cargo clippy --workspace --all-targets --all-features -- -D warnings` → 0 warnings.
- `cargo test --workspace --no-fail-fast -- --test-threads=3` → all green after one fix (matrix case order: the
  people cases deactivate the fixture employee, so leave cases run first); `permission_matrix` re-run 4/4 green.
  leave: 7 unit (accrual 21→30, working days with weekend + holidays, sick tiers, defaults) + 3 DB
  (`annual_leave_runs_through_manager_then_hr_and_deducts_the_balance` incl. replayed event = no double deduction,
  `labour_law_checks_refuse_…` (balance, overlap, gender, service, min/max, once, before hire, no days, not linked,
  403 on behalf), `sick_leave_follows_the_tiers_and_rejection_releases_the_days` incl. cross-tenant 404).
- tests/isolation: 38 passed (4 new tenant tables + 6 new FK probes + `FkTarget::LeaveType`).
- contracts/tools: `check` → "lint clean, server matches contracts/openapi.yaml, client up to date"; `test` 21/21.
- NOT run: `npm run typecheck` (root `npm ci`, CI runs it), demo-up end to end and the restore drill (seed SQL
  written; devops sign-off). Contract block generated from the server dump and inserted as text (no existing line changed).

## Deviations from the brief
- Type versions: `POST /v1/leave/types/{code}/versions` (a law change = a new row), not PUT.
- Permission codes are 3-segment: `leave.request.read`, `leave.request.submit`, `leave.request.submit_on_behalf`,
  `leave.type.manage`.
- Non-blocking follow-ups logged in T-0116 (b118-1 … b118-5), incl. demo-up has no worker (b118-3).

## Log
- 2026-12-11 claude-backend: card created and claimed on orch/Owner instruction; worktree `.claude/worktrees/backend-t0118`
  (the `C:/dev/Datropix_HR-wt` path is blocked for this session).
- 2026-12-11 claude-backend: built migration 0017 + leave crate + people directory + approvals in-tx submit + API + worker job + demo seed + registries; one full test run (disk full → target rebuilt without debug info; one matrix order fix) → green. → REVIEW.
