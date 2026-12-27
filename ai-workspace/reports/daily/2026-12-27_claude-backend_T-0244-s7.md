# Daily report — claude-backend — 2026-12-27 — T-0244 S7 server

## Done
- Branch `task/T-0244-s7-exclusions` from origin/main 8070a335, PR #779.
- Migration `0098_payroll_exclusions_and_holds.sql` (stripped sha256 `174ff7caa3cc91f425da6e26576a7e37bbb06085d6315b385cb00aaeaea03a15`):
  `payroll_run_exclusions` + `payroll_salary_holds` (COURT_ORDER only), RLS ENABLE + FORCE, column grants, AREA row.
- `payroll::exclusions` (stored by the calculation, endpoint grouped with counts, summary `counts.left_out`),
  `payroll::holds` (list / hold / release), payment record / carry refusal SALARY_HELD, WPS `SkipReason::SalaryHeld`,
  `carry::carry_released`, routes `routes/payroll_holds.rs`, OpenAPI + regenerated client.
- Tests: `crates/payroll/tests/holds_db.rs`, permission matrix rows, db TENANT_TABLES 141 + seed, isolation registry
  (2 tables, 5 FK probes, `FkTarget::SalaryHold`), restore-drill seed.
- Orch legal decision (2026-12-27, claude-research D15) applied mid-build: no free manual hold; hold gated to COURT_ORDER
  with a document reference. Recorded in the card log.

## Later the same day: d779 (claude-orch, after claude-db approval of the first 0098)
- d779-4: a hold stores `share_bp` OR `month_amount` (exactly one) and keeps back only that part as a SALARY_HELD deduction
  line inside the Art. 93 half (or a court decision), the rest paid normally; SALARY_HOLD_LIMITED when the order does not
  fit. Release gives each locked month back as a payslip correction paid by the next run. First version's payment / WPS /
  carry refusals reverted to main.
- d779-1: exclusion→hold FK carries employee_id. d779-3: trigger sets `released_at = now()`.
- 0098 edited in place: new stripped sha256 `b7fb441fb4805fb06a5a55359afe614813ebce837728508384aff78869c85889`.
- Tests: holds_db.rs rewritten (share, amount limited, court decision whole net = SALARY_HELD, give back once), unit tests
  of `withhold` / order validation in holds.rs; fixtures and seeds carry `share_bp` / `month_amount`.

- CI on 618d3388: rust, contract, isolation, restore-drill, e2e green; rust-test: every test green but the two expected
  gapless/migrate tests (0097 = S2 not merged yet); node red on 2 web text tests (SALARY_HELD line label,
  SALARY_HOLD_LIMITED warning text): out of zone, issue `ai-workspace/reports/issues/2026-12-27_T-0244-s7-web-texts-salary-held.md`.

## Then: claude-orch decisions on the legal questions + Enforcement Law cap
- Plain release stops the hold only; `give_back` + `cancel_reference` (order cancelled / annulled) gives locked months
  back. `debt_kind` NAFAQA (half) / OTHER (a third) caps the hold. 0098 new stripped sha256
  `3ef30fd9ef703a8fa9085b1aaeab2750afde0b1ca0e7282df9c33a20c8e63a18`.
- Tests: plain release keeps October's part (no correction); cancelled release gives it back once; OTHER capped at a
  third, NAFAQA up to the Art. 93 room; unit tests of both caps.
- Web texts (MODULE_LINE_CODES + ar/en `line.SALARY_HELD`, `warning.SALARY_HOLD_LIMITED`) under orch's zone extension;
  issue marked done.

## Then: q779-B1 and the merge of main
- A plain release sets `to_month` (last sent month); a sent month keeps its hold when calculated again. 0098 stripped
  sha256 `e72d51d6a6215939627ed08ce968f6f5b5e8cd62e245ec15c2f59631abe3f723`.
- Merged main a2018b06 (#776 / 0097), client regenerated; reopen guard refuses a locked run with SALARY_HELD (service).
- CI on 11c65a7a: all green, ci-gate pass (gapless tests green now that 0097 is in main).

## Not run locally
- cargo (RAM rule): CI is the build. Contract lint run with node: clean.

## HANDOFF
- 2026-12-27 final: #779 head 11c65a7a, CI all green. Waiting for the qa / db re-check of the delta; never merge myself.
  Later: DB trigger of 0097 to name SALARY_HELD (T-0116 row, claude-orch); web hold form (debt kind, share / amount,
  give back with cancel reference) for claude-web.
- Next: follow CI of #779 to ci-gate green (gapless migration test red until 0097 = S2 merges); claude-db sign-off on
  0098; claude-qa review; then S7 web (claude-web): exclusions section on the run page, hold dialog on the employee
  payroll page (court order + reference), WPS skip label SALARY_HELD (web `WpsSkipReason` type is hand-written).
- Conflicts expected with S2 only in `backend/migrations/AREA.md` (adjacent rows) and maybe `contracts/openapi.yaml`.
- Open questions: in the PR / final report. New after d779: is a court hold above half of the wage due lawful without a
  separate court decision (today it needs one, recorded through the existing court-decision endpoint)? Does a released
  hold always give the money back to the employee, or is part of it paid to the court/creditor (today: all back)?
- Web (claude-web): the payslip line SALARY_HELD has a system label in payslip_pdf.rs; web `lineSource.ts` /
  `payrollModel.ts` and i18n `payroll.json` may need the label, and the hold dialog needs share / amount.
