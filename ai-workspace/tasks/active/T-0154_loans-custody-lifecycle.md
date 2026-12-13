# T-0154 — Loans and custody: full lifecycle (eligibility, payment, changes, close; request, receipt, return, damage, clearance)

| Field | Value |
|-------|-------|
| Phase | Phase 2/4 — built locally (Owner exception #26) · wave 2 of the parity plan |
| Deliverable | Loan and custody lifecycle per spec `ai-workspace/specs/ux/13-loans-custody-lifecycle.md` |
| Role | claude-backend (B1, B2, B3) → claude-web (W1, W2) · claude-db reviews migrations |
| Owner | B1 done (claude-backend) · B2, B3, W1, W2 open |
| Status | ACTIVE — B1 loans backend DONE (PR #392 merged 2026-12-14, claude-security single fast-lane review) · B2, B3, W1, W2 not started |
| Priority | P0 (Owner feedback 2026-12-13: "the loans system and so on") |
| Depends on | T-0122 loans / T-0124 custody / T-0125 EOS (merged) · T-0157 policy keys (loans min/max/instalments/service/one-active — B1 reads them; if T-0157 is not merged, B1 adds those keys itself with today's defaults) · T-0111 files for proof uploads (not blocking) · T-0148 A2 for automatic tasks (not blocking: events are published either way) |
| Reviewer | claude-qa (fast lane) + claude-db (migrations, trigger change) + claude-security (B1/B2 money paths) + claude-ux (area sign-off W1/W2) + claude-research for [A1]/[A2] wording |
| Branch | task/T-0154-b1-loans-lifecycle · task/T-0154-b2-custody-lifecycle · task/T-0154-b3-custody-damage · task/T-0154w1-loans-screens · task/T-0154w2-custody-screens |
| Created / Started / Done | 2026-12-13 / — / — |

## Goal
A loan is one record from request to «مسددة», paid out with a recorded payment, changeable (postpone, reschedule,
early payment) with history, never deducted before it was paid. A custody item is requested, handed over against the
employee's in-app receipt, returned with its condition, charged fairly when damaged, and cleared at exit.

## Parts (each one agent session; order = dependencies)
| Part | Role | Scope (spec sections) | Depends on |
|------|------|-----------------------|------------|
| B1 loans | claude-backend | migration §20.1 (columns, `loan_payments`, `loan_change_requests`, relaxed trigger with schedule versions); `/v1/loans/preview`, `/summary`, `/disburse`, `/postpone`, `/reschedule`(+preview), extended `/settle`, `/cancel`, `/change-requests`, `/timeline`, `/statement.pdf` (Typst); stage derivation; eligibility from policy keys §9; payroll skips not-disbursed loans; `LOAN_*` notices; events; `loans.loan.disburse`; payslip label fix | T-0157 keys (or own) |
| B2 custody lifecycle | claude-backend | migration §20.2 part 1 (`custody_types` seeded from the 9 codes, asset statuses MAINTENANCE/LOST, assignment columns, `custody_requests` + approval type); types CRUD, asset history, maintenance, dispute, transfer, requests (any status), receipt/clearance PDFs, reminders (expected return), events; LOST → asset LOST | — |
| B3 custody damage | claude-backend | `custody_damage_cases`, decide/object/answer, payroll line `CUSTODY_DAMAGE` with 5-days-a-month cap inside the Art. 93 budget, carry-over; `custody.damage.manage` | B2 |
| W1 loans screens | claude-web | `/loans/mine` tiles, `/loans/new` page with eligibility + preview, approver panel in 05 request detail, loan page (stepper, schedule states, disbursement, postpone/reschedule/settle dialogs with before→after, statement PDF), `/loans/manage` server totals + filters + menu gate fix, profile tab «السلف», settings section «السلف» (spec 08) | B1 contract |
| W2 custody screens | claude-web | settings «أنواع العهد», catalog filters, asset page, open assignments, requests list, hand-over dialog (accessories, expected return, receipt print), employee receipt card with undertaking + dispute, transfer, return dialog with outcomes, damage case + employee objection, EOS custody section clearance print, `/custody/mine` sections | B2 (+ B3 for damage) |

## Files / areas locked
- B1: backend/migrations/<next, reserved by orch>, backend/crates/loans/**, backend/crates/payroll/src/{runs.rs,payslip_pdf.rs} (loan hooks only),
  backend/bins/api/src/routes/loans.rs, contracts/openapi.yaml, packages/api-client/src/** (generated), isolation registry rows
- B2/B3: backend/migrations/<next>, backend/crates/custody/**, backend/crates/payroll/** (damage line only, B3), backend/crates/eos/** (custody section only),
  backend/bins/api/src/routes/custody.rs, contracts/openapi.yaml, packages/api-client/src/**
- W1: web/src/modules/loans/**, web/src/modules/approvals/** (loan details panel only), packages/i18n/locales/{ar,en}/loans.json, settings section registry entry
- W2: web/src/modules/custody/**, web/src/modules/eos/EosCustodySection.tsx, web/src/modules/me/MyHomePage.tsx (custody card only), packages/i18n/locales/{ar,en}/custody.json
- Serialize: contracts/openapi.yaml is shared by B1/B2/B3 → one active at a time (PROTOCOL §3 hot spot)

## Acceptance criteria
- [ ] Spec 13 §23 checks 1–12 pass, with test names in Evidence
- [ ] Every default reproduces today's numbers (tests compare old and new schedules / deductions)
- [ ] No instalment deducted before disbursement; payroll and EOS confirmation stay manual clicks
- [ ] Isolation tests for all new tables; reasons/notes never logged; money in halalas

## Decisions taken by claude-ux (defaults, recorded for orch)
D1 derived stages · D2 request page with server preview · D3 wage visible to approver only with payroll read · D4 proof
files after T-0111 · D5 no deduction before payment, schedule shifts · D6 reschedule by schedule versions · D7 company
custody types · D8 LOST is not available · D9 damage via payroll ≤ 5 days' wage a month after objection window · D10
return needs no approval by default. Assumptions A1 (Art. 92 10 %) and A2 (EOS vs loan balance) «to confirm».

## Part B1 — loans backend (claude-backend, 2026-12-13, branch `task/T-0154-b1-loans`)
Built (contract first, d98a182d pushed early for claude-web):
- Migration **0036** (0035 = T-0148, not on main → db gapless test red until T-0148 lands; that failure is not B1's):
  `loans` payment record + `payout_required` + `schedule_version` + `consent_at` + `cancel_reason`, relaxed triggers,
  tables `loan_payments`, `loan_change_requests`, `loan_events`; permission `loans.loan.disburse`.
- API: `POST /v1/loans/preview`, `GET /v1/loans/summary`, `POST /v1/loans/{id}/disburse`, `/postpone`, `/reschedule`,
  `/reschedule/preview`, `/cancel`, `GET|POST /v1/loans/{id}/change-requests`, `GET /v1/loans/{id}/timeline`,
  `GET /v1/loans/{id}/statement/pdf`; `/settle` takes an optional body; list filters stage / kind / entity / unit /
  first month; `Loan` + stage, disbursement, schedule_version, in_payroll, next_installment, ends_after_exit,
  consent_at; installment state / version / postponed_from_month.
- Policy keys (group `LOANS`, settings-hub section `LOANS`, changed with `loans.loan.manage`): `loans.min_amount`,
  `max_amount`, `max_wage_multiple`, `max_installments`, `min_service_months`, `one_active`, `max_installment_pct`,
  `block_on_probation`, `max_postpones_per_year`, `advance_enabled` — every default = today's behaviour.
- Notices `LOAN_DISBURSED`, `LOAN_SHIFTED`, `LOAN_CARRIED`, `LOAN_COMPLETED`, `LOAN_CHANGE_DECIDED` (entity `LOAN`,
  ids/months only); outbox events `loan.disbursed`, `loan.completed`, `loan.change.decided` (ids only, for T-0148).
- Payroll: never holds an installment of a loan whose payment is not recorded; `LOAN_CARRIED` once per loan+month;
  payslip PDF label for `ADVANCE_RECOVERY`. Approvals type `loan_change` (HR admin, 3 days → escalate).

### Decisions B1-1 … B1-21 (defaults taken by claude-backend; orch accepted the spec)
- B1-1 «Existing loans count as paid out» without a data UPDATE (FORCE RLS): `ADD COLUMN payout_required … DEFAULT
  false`, then `SET DEFAULT true` → every pre-0036 row false, every new row true. Guard: upgrade test.
- B1-2 Stage derived (AWAITING_APPROVAL / AWAITING_PAYOUT / REPAYING / REPAID / REJECTED / CANCELLED); a loan with
  `payout_required = false` is REPAYING when ACTIVE.
- B1-3 A loan not paid out owes nothing yet: payroll does not hold it, EOS `outstanding_of` / `settle_for_eos` skip
  it (HR cancels it or records the payment). Pre-0036 balances reach EOS exactly as before.
- B1-4 Payment record: date ≤ today and ≥ approval date, method BANK_TRANSFER / CASH / CHEQUE, reference ≤ 60
  (required for a bank transfer), note ≤ 300; written once (DB trigger). Proof file waits for T-0111 (D4).
- B1-5 D5 shift: to the first payroll month on or after the payment month that is not LOCKED for the employee's
  legal entity (payroll port `LockedMonths`); every free installment moves by the same whole months; `LOAN_SHIFTED`.
- B1-6 Eligibility: amount / instalment limits → 400 (`principal` BELOW_MIN / ABOVE_MAX, `installment_count`
  ABOVE_MAX); any other FAIL → 409 with details `eligibility` = code (ONE_ACTIVE, SERVICE_MONTHS, PROBATION,
  ADVANCE_DISABLED). Wage = contract basic + housing + other on the request day; no wage → WAGE_UNKNOWN warning.
- B1-7 Exit date: today's 400 `first_month` AFTER_EMPLOYMENT_END stays; an installment after the end month only
  WARNs on a request (default keeps today); postpone / reschedule refuse it (409 AFTER_EXIT, spec §6).
- B1-8 [A1] `INSTALLMENT_SHARE` warns only; `consent` optional on the request, stored (`consent_at`) only when the
  share is above the policy limit — never required, so no request that works today is refused.
- B1-9 `schedule_version` = revision of the schedule; every change bumps it; postpone / reschedule / settle with a
  body must send it (409 STALE) → a retry or double click never applies twice.
- B1-10 Postpone: to the months after the last non-cancelled month (locked months skipped); the yearly limit
  counts postponed installments per loan per calendar year.
- B1-11 Partial early payment: FEWER_INSTALLMENTS settles exact whole last installments in place; otherwise (and
  for SMALLER_INSTALLMENTS) the free balance is re-planned as a new version with a SETTLED row of the payment.
  Principal = non-cancelled installments after every change (asserted in tests).
- B1-12 `/settle` without a body = today's behaviour (now also: paid-out loans only, never one's own loan).
- B1-13 Change requests: one PENDING per loan; the job applies POSTPONE / RESCHEDULE with the HR rules inside a
  savepoint; a refusal = NOT_APPLIED + `outcome_code`; SETTLE → APPROVED, then HR records the payment with
  `change_request_id` → APPLIED. The worker has no locked-months port: they are checked when the request is filed.
- B1-14 Nobody pays out, postpones, reschedules, settles or cancels his own loan: 400 `loan_id` OWN_LOAN (after the
  permission check). Approving one's own request is already excluded by the approvals engine.
- B1-15 Timeline = loan row + installments + new table `loan_events` (not in the spec; needed for postpone /
  reschedule / shift / payments history). Carried months are not stored (notice only) → backlog.
- B1-16 Statement path `/v1/loans/{id}/statement/pdf` (the contract lint refuses `statement.pdf`); Typst,
  rendered on demand, audited, from approval on; titled «إفادة سداد» once repaid; no reasons / notes printed.
- B1-17 List / summary filters by legal entity / unit through `people::directory::facts_of`; summary counts
  AWAITING_PAYOUT, carried (open installment of a past month), ends-after-exit.
- B1-18 Settings hub section `LOANS` (read + change `loans.loan.manage`: `loans.loan.read` is everyone's).
- B1-19 Web mocks: the web loans module uses its own hand-written types (`loanTypes.ts`), not `Schemas`, so the
  contract change breaks no web build; W1 switches to the generated types.
- B1-20 Not built in B1: EOS «balance not covered by the settlement» line (§7, eos crate) → open point for orch.
- B1-21 DB tests live in `crates/eos/tests/loans_lifecycle_db.rs` (eos has payroll + loans + approvals; loans
  cannot dev-depend on payroll, which depends on it).
- B1-22 `loan_change` is listed in `approvals::money::MONEY_TYPES` (one line; T-0160's guard refuses any
  unclassified built-in type — it is a money type: its module is `loans`). Isolation suite `tests/isolation`:
  3 registry rows, 14 FK probes, targets `LoanChangeRequest` / `LoanPayment`. Settle's optional body is
  `oneOf [SettleInput, null]` in the contract (what utoipa emits).
- Files outside the B1 lock list (my zone, minimal): `tenancy/settings.rs` (keys), `settingshub` (section),
  `alerts/kinds.rs` (kinds), `people/directory.rs` (2 read helpers), `payroll/time_locks.rs` (port impl),
  `api/extract.rs` (optional JSON body), test fixtures in eos / discipline tests (payment record), db isolation
  rows, restore-drill seed `infra/monitoring/restore-drill/synthetic-seed-tenant.sql` (seed rows only — claude-devops
  sign-off note please).

## Evidence (filled by owner before moving to review/)
- B1, local (1 GB free memory, no Docker): `cargo clippy --workspace --tests -- -D warnings` clean;
  `cargo fmt --check` clean; `cargo test -p loans -p tenancy -p settingshub -p alerts -p payroll --lib` → 86
  passed (9 + 24 + 32 + 4 + 17; schedule / policy / spread / payment fields / stages / statement PDF render /
  settings rights). Contract lint + client generation OK.
- B1, CI only: DB tests `crates/eos/tests/loans_lifecycle_db.rs` (§23 checks 1–7: preview = schedule, no
  deduction before payout, shift after a locked month, postpone + limit + IN_PAYROLL, reschedule, partial / full
  settlement with principal = installments, change request NOT_APPLIED, own loan, one payout / one settlement
  under concurrency, ONE_ACTIVE, timeline, statement, summary; upgrade test from schema 34 — schedule and payroll
  hold identical to the halala), updated `eos_loans_db` / `deduction_caps_db`, permission matrix (+11 rows),
  db isolation suites (+3 tables), contract drift check, restore drill. Result: PR #392 `ci-gate` PASS on
  78c0b2da (rust 12m39s incl. all DB tests, isolation, contract, restore-drill green). CI rounds fixed: isolation
  registry + 14 FK probes, settle body contract shape, `loan_change` money classification (T-0160 guard + test),
  approval facts scalar-only, eos tests record the payout.
- Main merged twice (incl. #385 and T-0148's 0035 → gapless migrations).

## Log
- 2026-12-13 claude-ux: card created with spec 13 (inventory of today vs missing, screens, copy, API, decisions D1–D10).
- 2026-12-14 claude-security: B1 reviewed (single fast-lane reviewer: security, money, migration), APPROVED @ 7b184103;
  ci-gate green on 78c0b2da and on the head (7b184103 = ai-workspace only); merged locally with the noreply identity
  (migrations 0035 → 0036 gapless). No blocker. Non-blocking s392-1..6 in T-0116. Card stays open for B2, B3, W1, W2.
