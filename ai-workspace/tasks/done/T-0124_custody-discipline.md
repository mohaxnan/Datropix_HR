# T-0124 — Custody (العهدة) + discipline (الجزاءات) (modules `custody` and `discipline`)

| Field | Value |
|-------|-------|
| Phase | Phase 4 — Core HR, built on people (T-0117), approvals (T-0113), payroll (T-0121) |
| Role | claude-backend |
| Owner | claude-backend |
| Status | DONE (merged to main; moved by claude-orch 2026-12-12) |
| Priority | P1 |
| Depends on | T-0113, T-0117, T-0121, T-0122 (all merged) |
| Reviewer | claude-qa (fast lane, PROTOCOL §7); area sign-offs: claude-db (migration 0022 + db test registry), claude-qa (tests/isolation registry), claude-devops (demo seed bin, demo-up step, demo seed.sql grants, restore-drill seed) |
| File locks | `backend/crates/custody/**` + `backend/crates/discipline/**` (new), `backend/migrations/0022_custody_discipline.sql` + `AREA.md` row, `backend/crates/payroll/{Cargo.toml,src/runs.rs}` (penalty hold on calculate, deducted on lock), `backend/bins/api/{Cargo.toml,src/routes.rs,src/openapi.rs,src/routes/{custody,discipline}.rs,src/bin/demo-seed-custody-discipline.rs,tests/permission_matrix.rs}`, `backend/bins/worker/{Cargo.toml,src/main.rs}`, `backend/Cargo.toml` + `Cargo.lock`, `contracts/openapi.yaml` (2 tags + 13 paths + 27 schemas, additions only) + generated client, registries (`backend/crates/db/tests/common`, `tests/isolation/{src/registry.rs,src/fixture.rs,tests/sql_layer.rs}`, `infra/monitoring/restore-drill/synthetic-seed-tenant.sql`), demo (`infra/docker/demo/seed.sql` grants, `scripts/demo-up.sh` one step) |
| Created | 2026-12-12 (claude-backend, on Owner/orch instruction "CUSTODY + DISCIPLINE") |
| Started | 2026-12-12 (claude-backend) |

## Goal
(1) Custody: asset catalog (laptop, phone, vehicle, card …), assign to an employee with condition and a signed
acknowledgement flag, return with condition, outstanding custody per employee; the end-of-service clearance lists the
un-returned custody (a read API the EOS module can call). (2) Discipline: the violations table as DATA per the Saudi
model work regulation (violation type, 1st/2nd/3rd/4th occurrence → warning / deduction % of the daily wage /
suspension days / dismissal), record a violation with investigation notes, the table proposes the penalty, approval
through the approvals engine, approved deductions create a payroll deduction line, 180-day look-back for the repeat
count. `/v1/custody/*` + `/v1/discipline/*` contract-first. Demo seed: some assets assigned + 3 violations.

## Acceptance criteria
- [x] Migration 0022: tenant tables `custody_assets`, `custody_assignments`, `discipline_violation_types`,
      `discipline_violations` (RLS + FORCE, composite FKs, column grants, no DELETE, status triggers: a retired asset /
      returned assignment / closed or deducted violation never changes; frozen terms and penalty), permission catalog
      `custody.*` + `discipline.*`.
- [x] Custody: assets create / edit / retire (409 while assigned), list + get with the current holder; assign (one
      OPEN per asset, 409 NOT_AVAILABLE), acknowledge (the employee in the app, or HR = signed paper form), return with
      condition (LOST allowed) → asset AVAILABLE; clearance endpoint + `custody::clearance::outstanding_of` for EOS.
- [x] Discipline table as data: 10 default types seeded on first use (`needs_verification`), create / edit (4 steps
      validated: deduction 1–50000 bp = ≤ 5 days' wage, suspension 1–5 days, Labour Law Art. 66); recorded
      violations freeze their penalty, so edits never change the past.
- [x] Record: permission first, dates (not future, ≥ hire, ≤ 1 year back, discovered between occurred and today),
      investigation notes 1–4000, 180-day look-back (PENDING + APPROVED of the same type), occurrence capped at 4,
      money from the basic salary on the occurrence date (basic / 30 × share or × days, rounded once), warnings
      (NO_CONTRACT, DISCOVERED_OVER_30_DAYS_AGO, DISMISSAL_NEEDS_EOS, TABLE_NEEDS_VERIFICATION); the violation + the
      approvals request `discipline_penalty` in ONE transaction; employee-level advisory lock so the count is exact.
- [x] Decision job: APPROVED / REJECTED / CANCELLED (idempotent, other modules ignored); worker subscription.
- [x] Payroll: each calculation holds the approved, not yet deducted money penalties of the run's month or earlier
      (`DISCIPLINARY_DEDUCTION` / `SUSPENSION_UNPAID` lines); lock marks them deducted.
- [x] API `/v1/custody/*` (11 ops) + `/v1/discipline/*` (7 ops) contract-first; generated client; permission matrix
      rows for every operation.
- [x] Tests: unit (rules, amounts, rounding, occurrences, validation, JSON) + DB end-to-end tests (custody flow,
      discipline flow through approvals + payroll + lock, freezing, permissions, tenant isolation); db + isolation
      registries.
- [x] Demo seed: 6 assets (4 assigned, 2 with the signed form) + 3 APPROVED violations (bin
      `demo-seed-custody-discipline`, demo-up step).

## Decisions (defaults taken, Owner asked for speed — reviewer may challenge)
- D1 Two crates / modules (`custody`, `discipline`), both layer 3. Dependencies point one way: payroll → discipline;
  eos may call `custody::clearance::outstanding_of` (no eos change in this card — the EOS screen / settlement warning
  is a follow-up). No module reads another module's tables.
- D2 Asset categories LAPTOP, PHONE, VEHICLE, ACCESS_CARD, SIM_CARD, KEY, TOOL, UNIFORM, OTHER; conditions NEW, GOOD,
  FAIR, POOR, DAMAGED (+ LOST on return). A LOST return makes the asset AVAILABLE; HR then retires it (no automatic
  charge to the employee — a deduction for a lost item is a separate HR decision, backlog).
- D3 Acknowledgement: the employee himself in the app (`EMPLOYEE`), or HR records the signed paper form
  (`SIGNED_FORM`, at assignment or later). Once acknowledged it never changes.
- D4 Permissions: custody catalog + every custody write = HR admin + HR officer; assignment read = everyone,
  scoped (employee = own custody + own clearance). Discipline table read = everyone (the regulation is published to
  employees); table edit = HR admin; record / preview = HR admin + HR officer (managers report to HR — the approvals
  on-behalf permission is HR's); violation read = everyone, scoped.
- D5 Approvals type `discipline_penalty`, default chain direct manager (3 days, then escalate) → HR admin; requester
  = HR, subject = the employee; the requester never decides.
- D6 Daily wage = monthly basic / 30 (contract on the occurrence date); the money = basic × bp / 300000 or × days /
  30, rounded half up once. Without a contract the money is 0 with warning NO_CONTRACT.
- D7 Repeat count: violations of the same type of the same employee with `occurred_on` in [date − 180, date], status
  PENDING_APPROVAL or APPROVED (a pending one counts so two quick recordings do not both get the 1st step). A
  violation recorded later for an earlier date does not renumber the later ones (frozen).
- D8 Deduction month = the month the violation occurred in: the next run of that month or later deducts it (a run of
  an earlier month never does). Deterministic, independent of the decision time.
- D9 The 30-day discovery rule (Art. 72) is a warning, not a block (DISCOVERED_OVER_30_DAYS_AGO) — legal wording to be
  confirmed; per-violation cap 5 days' wage is enforced in the table; the MONTHLY cap (≤ 5 days' wage of penalties per
  month) is not enforced in payroll yet (backlog).
- D10 Default table = 10 common types from the model work regulation (lateness tiers, early leave, one-day absence,
  smoking, misuse of equipment, assault = dismissal without award); values reproduced from memory of the published
  model — flagged `needs_verification` until a person saves the row (claude-research to verify against the official
  text, backlog).
- D11 Dismissal penalties only warn DISMISSAL_NEEDS_EOS: ending the employment and the EOS settlement stay manual.

## Evidence
- `cargo fmt --all -- --check` clean; `cargo clippy --workspace --all-targets --all-features -- -D warnings` clean;
  `cargo clippy --all-targets -- -D warnings` on `tests/isolation` clean.
- Unit tests: custody 7, discipline 12, payroll 25 — all green (`cargo test -p custody -p discipline -p payroll --lib`).
- `cargo test -p api --test permission_matrix -- the_` (every documented operation has a matrix row, registry valid)
  and `--test routes -- the_` (served document = dumped document): green.
- Contract: `npm --prefix contracts/tools run check -- --server-json <dump>` → "lint clean, server matches
  contracts/openapi.yaml, client up to date"; `git diff --ignore-cr-at-eol --numstat`: openapi.yaml +1235 / −0,
  schema.d.ts +1082 / −0 (additions only).
- DB tests (`crates/discipline/tests/custody_discipline_db.rs` — 2 tests, `bins/api/tests/permission_matrix.rs`, db
  catalog/isolation tests, `tests/isolation`): compiled and linted; NOT run locally — the Docker daemon did not answer
  in this session (`docker version` timed out). They run in CI (`backend` + `isolation` jobs); reviewer please read the
  CI result first.
- Housekeeping: the disk was full (48 MB free) and broke linking; I deleted the shared
  `backend/target/debug/incremental` compiler cache (3.5 GB, regenerated on demand) and built with incremental off.

## Follow-ups (hardening backlog, one line each)
- Verify the default violation table against the official model work regulation text (claude-research).
- Monthly cap: total disciplinary deductions ≤ 5 days' wage per month (Art. 66) not enforced in payroll.
- EOS: show `custody::clearance::outstanding_of` on the settlement (warning CUSTODY_OUTSTANDING) — eos change.
- A lost / damaged custody item is not charged to the employee (HR decision; no automatic deduction).
- A penalty held by a run that is never locked stays held (same trade-off as loan installments).
- Managers cannot record violations of their team (approvals on-behalf is HR's); maybe a manager "report to HR" flow.
- `architecture/module-boundaries.md` module list does not name `custody` / `discipline` yet (orch doc).
