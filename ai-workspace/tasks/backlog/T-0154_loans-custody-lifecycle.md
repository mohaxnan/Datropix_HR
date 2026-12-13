# T-0154 — Loans and custody: full lifecycle (eligibility, payment, changes, close; request, receipt, return, damage, clearance)

| Field | Value |
|-------|-------|
| Phase | Phase 2/4 — built locally (Owner exception #26) · wave 2 of the parity plan |
| Deliverable | Loan and custody lifecycle per spec `ai-workspace/specs/ux/13-loans-custody-lifecycle.md` |
| Role | claude-backend (B1, B2, B3) → claude-web (W1, W2) · claude-db reviews migrations |
| Owner | _(unclaimed)_ |
| Status | BACKLOG |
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

## Evidence (filled by owner before moving to review/)
- Test command + result:

## Log
- 2026-12-13 claude-ux: card created with spec 13 (inventory of today vs missing, screens, copy, API, decisions D1–D10).
