# T-0122 — End of service + loans / salary advances (modules `eos` and `loans`)

| Field | Value |
|-------|-------|
| Phase | Phase 4 — Core HR, built on people (T-0117), leave (T-0118), approvals (T-0113), payroll (T-0121) |
| Role | claude-backend |
| Owner | claude-backend |
| Status | DONE (merged to main; moved by claude-orch 2026-12-12) |
| Priority | P1 |
| Depends on | T-0113, T-0117, T-0118, T-0121 (all merged) |
| Reviewer | claude-qa (fast lane, PROTOCOL §7); area sign-offs: claude-db (migration 0021 + db test registry), claude-qa (tests/isolation registry), claude-devops (demo seed bin, demo-up step, demo seed.sql grants, restore-drill seed) |
| File locks | `backend/crates/loans/**` + `backend/crates/eos/**` (new), `backend/migrations/0021_eos_loans.sql` + `AREA.md` row, `backend/crates/payroll/{Cargo.toml,src/runs.rs}` (loan deduction on calculate, DEDUCTED on lock), `backend/crates/leave/src/payroll.rs` (annual balance read for EOS), `backend/bins/api/{Cargo.toml,src/routes.rs,src/openapi.rs,src/routes/{loans,eos}.rs,src/bin/demo-seed-eos-loans.rs,tests/permission_matrix.rs}`, `backend/bins/worker/{Cargo.toml,src/main.rs}`, `backend/Cargo.toml` + `Cargo.lock`, `contracts/openapi.yaml` (2 tags + 10 paths + 29 schemas, additions only) + generated client, registries (`backend/crates/db/tests/common`, `tests/isolation/{src/registry.rs,src/fixture.rs,tests/sql_layer.rs}`, `infra/monitoring/restore-drill/synthetic-seed-tenant.sql`), demo (`infra/docker/demo/seed.sql` grants, `scripts/demo-up.sh` one step) |
| Created | 2026-12-12 (claude-backend, on Owner/orch instruction "END OF SERVICE + LOANS") |
| Started | 2026-12-12 (claude-backend) |

## Goal
(1) End-of-service calculator per Saudi Labour Law Art. 84–85 as DATA-driven rules (½ month per year for the first
5 years, a full month after; resignation fractions < 2 y 0, 2–5 y ⅓, 5–10 y ⅔, ≥ 10 y full; termination types incl.
Art. 80 = 0, Art. 81, resignation, retirement, death; wage base = last basic + housing, configurable; leave
encashment for the unused annual balance); the result is a DRAFT settlement confirmed by a human through the
approvals engine (EOS stays manual); settlement PDF data. (2) Loans / advances: request via approvals, monthly
installment schedule, payroll deduction line created automatically in each payroll run, early settlement,
outstanding balance; the EOS settlement deducts outstanding loans. `/v1/eos/*` + `/v1/loans/*` contract-first. Demo
seed: 3 loans + one draft EOS.

## Acceptance criteria
- [x] Migration 0021: tenant tables `loans`, `loan_installments`, `eos_rules`, `eos_settlements` (RLS + FORCE,
      composite FKs, column grants, no DELETE, status triggers: a decided loan / closed installment / submitted
      settlement cannot change its amounts), permission catalog `loans.*` + `eos.*`.
- [x] EOS rules as data (per tenant, effective-dated jsonb, seeded on first use from the law defaults, flagged
      "verify before production"; new versions validated) — `GET/POST /v1/eos/rules`.
- [x] EOS calculation: Art. 84 periods pro rata by days, Art. 85 fractions, award policy per termination type,
      configurable wage base, Art. 111 leave encashment, outstanding loans deducted, integer halalas with explicit
      rounding; unit tests for every rule (3 y, 7 y, 1.5 y, every resignation tier, Art. 80, Art. 81 / death /
      retirement, loans + negative leave, wage base, invalid rules, JSON round trip).
- [x] Settlement flow: create DRAFT (one open per employee) → recalculate → submit (recalculated, approvals request
      `eos_settlement` in the same transaction) → worker job: approved = CONFIRMED + loans settled; rejected /
      cancelled → DRAFT; cancel a DRAFT; every write audited; document data endpoint.
- [x] Loans: request (self or on behalf) with schedule + approvals request `loan` in one transaction; decision job
      (ACTIVE / REJECTED / CANCELLED + schedule cancelled); outstanding / repaid; early settlement.
- [x] Payroll integration: each calculation holds the due installments and adds `LOAN_INSTALLMENT` /
      `ADVANCE_RECOVERY` deduction lines; lock → DEDUCTED, fully repaid loans COMPLETED (PAYROLL).
- [x] API `/v1/loans/*` (4 ops) + `/v1/eos/*` (10 ops) contract-first; generated client; permission matrix rows.
- [x] Tests: unit + one DB end-to-end test (loan → approvals → payroll deduction → early settlement → lock → EOS
      draft / reject / confirm → loans settled, DB freeze, rules versions, permissions, tenant isolation); db + isolation
      registries.
- [x] Demo seed: 3 ACTIVE loans + one RESIGNATION draft (bin `demo-seed-eos-loans`, demo-up step).

## Decisions (defaults taken, Owner asked for speed — reviewer may challenge)
- D1 Two crates / modules (`loans`, `eos`), both layer 3. Dependencies point one way: payroll → loans, eos → loans +
  leave + people. No module reads another module's tables (payroll calls `loans::payroll`, eos calls
  `loans::settlement`, `leave::payroll::annual_available_x100`, `people::payroll::employees_for_period`).
- D2 Rules = one jsonb document per version (`eos_rules`), validated in Rust (`EosRules::problems`) before every
  write; DB keeps it bounded (≤ 8 KB). Seeded version starts 2005-01-01 (law in force) with `needs_verification`;
  a version written by a person is not flagged. The version whose `effective_from` ≤ last working day applies.
- D3 Resignation fractions are exact rationals (1/3, 2/3) — not basis points — so ⅓ × award rounds once.
- D4 Default wage bases: award = BASIC + HOUSING (as the Owner asked); leave encashment = BASIC + HOUSING + OTHER /
  30 per day (Art. 111 "wage"); both configurable per rules version. Recurring payroll components (transport…) are
  not in the base in v1 (payroll-owned data; backlog).
- D5 Service = hire date … last working day inclusive, partial years pro rata by days / 365. Unpaid-leave periods
  are NOT deducted from service in v1 (backlog).
- D6 Termination types: CONTRACT_END, EMPLOYER_TERMINATION, ART_80_DISMISSAL (NONE), ART_81_EMPLOYEE_EXIT,
  RESIGNATION (tiers), RETIREMENT, DEATH, FORCE_MAJEURE — all FULL unless stated; the map is data.
- D7 Confirmation = the approvals decision (type `eos_settlement`, default chain OWNER, 3 days then escalate; the
  requester never decides). Submit recalculates first so the approver sees fresh numbers; the amounts are frozen by
  trigger once submitted. One open (not cancelled) settlement per employee (partial unique index).
- D8 Loans: approvals type `loan`, default chain direct manager → HR admin (missing manager → engine fallback).
  Kinds LOAN / ADVANCE; 1–120 installments, principal 1–10 000 000 SAR, first month ≥ this month. Equal
  installments, the last takes the rounding remainder.
- D9 Payroll hold: a run's calculation releases what it held, then holds every SCHEDULED installment of an ACTIVE
  loan due in / before its month that no other run holds; lock = DEDUCTED. Early settlement and EOS settle only the
  installments NO run holds (held ones are deducted by their run) — no double deduction. An installment held by a
  run that is never locked stays held (backlog line).
- D10 Payslip line codes `LOAN_INSTALLMENT` / `ADVANCE_RECOVERY` (summed per kind per employee).
- D11 EOS does not change the employee's status / end date (people's job); the settlement document is DATA (the web
  renders the PDF), `is_draft` until CONFIRMED.
- D12 Wire values = DB values; `ART_80_DISMISSAL` / `ART_81_EMPLOYEE_EXIT` keep the underscore before the digits
  (explicit serde rename — a unit test caught the default `ART80_…`).
- D13 Permissions: loans read / request (everyone, scoped), request_on_behalf (HR admin + officer), manage (HR
  admin); eos read (HR admin + officer), settlement manage + rule manage (HR admin). Company-wide EOS = scope ALL.

## Evidence
- `cargo fmt --all -- --check` clean; `cargo clippy --workspace --all-targets --all-features -- -D warnings` clean;
  `cargo clippy --all-targets` on `tests/isolation` clean.
- Unit tests: eos 15, loans 8, payroll 25, leave 8 — all green (`cargo test -p loans -p eos -p payroll -p leave --lib`).
- Contract: `npm --prefix contracts/tools run check -- --server-json <dump>` → "lint clean, server matches
  contracts/openapi.yaml, client up to date"; `git diff --patience --numstat contracts/openapi.yaml` = additions only.
- DB tests (`crates/eos/tests/eos_loans_db.rs`, `bins/api/tests/permission_matrix.rs`, db catalog/isolation tests,
  `tests/isolation`): compiled and linted; NOT run locally — the Docker daemon did not answer in this session
  (`docker ps` / `docker version` hung, cannot be started from my session). They run in CI (`backend` + `isolation`
  jobs); reviewer please read the CI result first.
- CI fix round (2026-12-12, commits 6b00a44 + next): (1) permission matrix 500 on POST .../recalculate = Postgres
  `permission denied for table eos_settlements` — the 0021 UPDATE column grant lacked `termination_type`,
  `last_working_day` (recalculate with new terms writes them); added. (2) restore-drill seed inserted
  `loans.status/decided_at` (not INSERT-granted) → now inserts PENDING then UPDATEs to ACTIVE like the decision job.
  (3) `eos_loans_db` "last day before hire" case used the senior (hired 2020) so it did not fail → uses the junior
  (hired 2025-06-01). Result: see the PR's ci-gate.
- QA B1 fix (2026-12-12, fast lane, no re-review): `eos/src/decision.rs` re-reads the free loan balance at approval
  (`loans::settlement::lock_outstanding_of` locks the ACTIVE loans' SCHEDULED installments first). If it differs from
  the frozen `loan_deduction` → settlement back to DRAFT with warning `LOANS_CHANGED`, no loan touched; HR
  recalculates and re-sends. Extra guard: if `settle_for_eos` settles another amount than the frozen one, the job
  fails with retry (tx rolled back) → the retry sends it to DRAFT. Test `approval_rechecks_the_loan_balance`
  covers both cases (payroll run holds an installment meanwhile; a new advance becomes ACTIVE meanwhile).
  fmt + clippy (eos, loans, all targets) clean; DB test runs in CI.

## Follow-ups (hardening backlog, one line each)
- Unpaid leave > 20 days not deducted from service; recurring payroll components not in the wage base.
- An installment held by a run that is never locked stays held (no release job).
- EOS does not end the employment in people (manual step); the final month's salary is the payroll run's job.
- `architecture/module-boundaries.md` module list does not name `loans` / `eos` yet (orch doc).
- B1 re-check compares the free TOTAL only: a swap of equal amounts (one installment held, another loan of the same
  amount approved) between submit and approval is not detected — the settled amount still equals the deduction.
