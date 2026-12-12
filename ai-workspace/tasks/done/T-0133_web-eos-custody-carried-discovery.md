# T-0133 — Web: EOS custody resolution, payroll carried-forward amounts, discipline Art. 69 date check

| Field | Value |
|-------|-------|
| Phase | Phase 4 — Core HR (shadow mode) |
| Deliverable | the screens T-0125 / T-0128 have a backend for but no UI (backlog w311-2 + finding D5 of PR #330) |
| Role | claude-web |
| Owner | claude-web |
| Status | DONE (merged to main; moved by claude-orch 2026-12-12) |
| Priority | P1 |
| Depends on | T-0125 (custody on the EOS settlement, payroll caps), T-0128 (Art. 69 422) — both on main |
| Reviewer | claude-qa (FAST LANE, one round) |
| Branch | task/T-0133-web-eos-custody-carried |
| Created / Started / Done | 2026-12-12 / 2026-12-12 / — |

## Goal
Finish the UI for T-0125: HR resolves un-returned custody on the EOS settlement, payroll shows what the legal caps
carry to next month, and the discipline form refuses a discovery date past the Art. 69 window before sending.

## Scope
- In:
  1. EOS settlement page: section listing the un-returned custody; per item a charge amount (deducted) or, for the
     rest, ONE waiver reason (10–1000 chars, audited by the server) → `PUT /v1/eos/settlements/{id}/custody`.
     Send for approval → 409 `CUSTODY_OUTSTANDING` → clear Arabic alert + focus jumps to the custody section.
     `CUSTODY_CHANGED` warning; custody deduction line (+ per-item rows + waived count) in the breakdown, i.e. in the
     printed A4 settlement.
  2. Payroll run preview (employees table) + payslip: amounts carried to next month (`facts.carried_forward`) with
     the reason (`ART_70_MONTHLY_PENALTY_CAP` / `ART_93_HALF_WAGE_CAP`) in plain Arabic; run-level summary line;
     warnings `PENALTIES_OVER_MONTHLY_CAP`, `DEDUCTIONS_OVER_HALF_WAGE`, `MANUAL_DEDUCTIONS_OVER_HALF_WAGE` labelled.
  3. Discipline record form: `discovered_on` more than 30 days ago → own message (Art. 69), checked on the date field
     as it is typed / on blur, before saving; the server 422 `DISCOVERED_OVER_30_DAYS_AGO` maps to the same message.
- Out: backend / contract changes; converting the rest of the hand-written payroll types to `Schemas[...]` (backlog).

## Files / areas locked
- web/src/modules/eos/** , web/src/mocks/eosHandlers.ts, web/src/mocks/mockApiClient.ts
- web/src/modules/payroll/{payrollTypes,payrollModel}.ts, PayrollRunPage.tsx, PayslipPage.tsx, CarriedForward.tsx (new),
  payroll.test.tsx, web/src/mocks/payrollHandlers.ts
- web/src/modules/discipline/{disciplineModel.ts,disciplineModel.test.ts,RecordViolationDialog.tsx,discipline.test.tsx},
  web/src/mocks/disciplineHandlers.ts
- packages/i18n/locales/{ar,en}/{eos,payroll,discipline}.json

## Decisions taken in this card (sensible defaults, Owner rule "speed")
- D1 Generated types only for the new shapes: `CustodyItem`, `CustodyCharge`, `SettlementCustodyInput`, the whole
  `eosTypes.ts`, and `PayslipFacts` / `CarriedLine` / `CarryReason` are `Schemas[...]`. The other payroll types stay
  hand-written (they match the contract; converting them is a separate clean-up).
- D2 One waiver reason for all uncharged items (the contract has one `override_reason`); empty charge = waive. The
  reason is sent only while an item is left uncharged.
- D3 On 409 `CUSTODY_OUTSTANDING` the page re-reads the settlement (the server's custody list is the truth), shows a
  role=alert message with a "go to the custody section" button, and moves focus to the section heading.
- D4 The custody editing section is screen-only (`print:hidden`); the printed settlement carries the deduction line,
  one row per charged item and "waived (n): no deduction".
- D5 Carried amounts ARE printed on the payslip (the employee should see why an installment / penalty was not taken).
- D6 Discipline hint corrected: an empty discovery date means TODAY on the server (contract default), not the violation
  date; mock aligned. The date input gets `min` = later of the violation date and today − 30.
- D7 Lazy-loading: all changes are inside the already-lazy eos / payroll / discipline page chunks; main bundle untouched.

## Acceptance criteria
- [x] EOS: list, charge, waive (10–1000), save → recalculated; 409 → message + focus; CUSTODY_CHANGED shown; deduction in print.
- [x] Payroll: carried amounts + reason on the run table and the payslip, ar + en.
- [x] Discipline: Art. 69 message on the field before sending; server 422 mapped.
- [x] MSW tests for all three; lint + typecheck + build green; main chunk ≤ 500 kB.

## Evidence (filled by owner before moving to review/)
- Tests (vitest, `--maxWorkers=1`, one file at a time — 8 GB machine; CI runs the full suite):
  - `eosModel.test.ts` + `payrollModel.test.ts` + `disciplineModel.test.ts` → 3 files, 64 passed
    (new: custody form/reason 10–1000/server-error mapping/409 detection; carried total + reasons; Art. 69 boundary
    today−30 ok, today−31 refused, server code mapped).
  - `eos.test.tsx` → 11 passed (new: 409 → Arabic alert + focus on the custody heading; charge 300 + waive with
    reason → recalculated, deduction line + "waived (1)" in the printed article, then sent; CUSTODY_CHANGED after the
    phone is returned during approval (en); read-only after sending; "none" state).
  - `payroll.test.tsx` → 10 passed (new: run table carried note "يُرحَّل للشهر القادم 650.00 ر.س — حد الجزاءات
    الشهري (المادة 70)، حد نصف الأجر (المادة 93)" + run summary; payslip carried table + Art. 70 explanation, printed).
  - `discipline.test.tsx` → 10 passed (new: message on the date field while typing, no POST sent, clears when fixed;
    server 422 `DISCOVERED_OVER_30_DAYS_AGO` → same message, field aria-invalid).
  - `me.test.tsx` (shares the mocks) → 14 passed.
- `npm run build -w @datropix/web` (tsc + vite + CSS check + budget) → OK; `check-bundle-budget: 111 chunk(s),
  largest index-*.js 494.7 kB ≤ 500 kB` (was 495.5).
- `npm run lint -w @datropix/web` (ESLint logical-CSS / tokens rules + Stylelint) → clean.
- i18n ar/en key parity for eos / payroll / discipline → 0 missing either way.
- Follow-up (not blocking): convert the remaining hand-written payroll types to `Schemas[...]` (D1).

## Log
- 2026-12-12 claude-web: card created and claimed (orch brief); continued the stopped session's work
  (EosCustodySection, eosApi/eosModel/eosTypes/eosUi, mocks, ar/eos.json); worktree moved to
  `.claude/worktrees/web-t0133` (the `-wt` path was blocked for test runs).
- 2026-12-12 claude-web: done; tests/build/lint green; moved to review (one PR, FAST LANE).
