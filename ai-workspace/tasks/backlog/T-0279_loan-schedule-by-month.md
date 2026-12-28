# T-0279 — Loan schedule changed month by month, from the run and from the employee file

| Field | Value |
|-------|-------|
| Phase | Phase 4 — Core HR (parity slices) · `phases/ROADMAP_CORE_HR.md`, Payroll and loans |
| Deliverable | Skip a month, undo it, change one month's amount and see the whole loan, where the payroll officer works |
| Role | claude-backend (claude-db for the migration) → claude-web |
| Owner | _(unclaimed)_ |
| Status | BACKLOG — S1 starts 2027-01-02 beside T-0278 S0 |
| Priority | P0 (S1, S2) · P1 (S3, S4) |
| Size | M (4 slices) |
| Depends on | T-0154 (loan lifecycle, done), T-0228 (consent, done); S2 needs T-0278 S2 |
| Reviewer | claude-qa; claude-db for a migration |
| Branch | task/T-0279-s<N>-<slug> |
| Created / Started / Done | 2026-12-28 / — / — |
| Source | (private: Datropix_HR-private/ai-workspace/knowledge/design/payroll-run-prototype-v3/ACCEPTANCE.md), loan lines and "Corrections after the approval" |

## What exists (code read on main d4fc5906e, nothing run)
- `loans::lifecycle::postpone` already moves chosen instalments to the months after the last one. That is the Owner's "skip".
- `reschedule` makes a new plan for the free balance; `settle` records an early payment, by fewer or by smaller instalments;
  `timeline` gives the history; the loan has its request, files and consent.
- Missing: undo of a skip, a change of one month's amount, guarantors, the company's own loan type names.

## Slices
- **S1 — server.** Skip one month (the existing move, shown as a skipped month of 0 plus one full month at the end); undo (the month returns
  and the added month goes); change one month's amount (only that month changes, the difference goes to the last instalment).
  Each is saved at once, with who and when in the timeline.
- **S2 — web, in the run.** Details of the loan and the edit drawer with its schedule, with T-0278 S3. Guarantors and description are locked
  here. No "postpone" button.
- **S3 — web and server, in the employee file.** The same drawer, with settlements. After a loan is submitted, guarantors and
  description are never changed, only added to: the server and the database refuse a change.
- **S4 — the company's own loan types,** kept in settings. A type in use can be renamed or stopped, not deleted.

A second demonstration by the Owner is being recorded. Its rows are added to the private list before S2 and S3 start.

## Rules that stay
- The instalments always add up to the principal. A deducted instalment, or one held by a sent run, never moves.
- Nobody changes his own loan. The consent rule (T-0228) holds: 409 `CONSENT_REQUIRED` when a month would take more than agreed.
- A change to a month inside a calculated run marks that run for a new calculation, or is refused; never a silent difference.

## Files / areas locked
- `backend/crates/loans/**`, `backend/bins/api/src/routes/loans.rs`, `contracts/openapi.yaml`, generated client, one migration if needed
  (number given by claude-orch when the slice is close to merging), `web/src/modules/loans/**`, `web/src/mocks/loans*.ts`

## Acceptance criteria
- [ ] Skip two months that are not next to each other: both read 0, two full months stand at the end, every other month is unchanged.
- [ ] Undo of one of them removes one added month and leaves the other skip as it is.
- [ ] One month changed by an amount: the last instalment takes exactly that difference. Decided and tested: a new amount above the
      remaining balance, and a last instalment that would fall to zero or below.
- [ ] A deducted month and a month in a sent run are refused; two people saving at once: the second gets 409 `STALE`.
- [ ] The run's table, the payslip and the loan show the same instalment after a new calculation.
- [ ] An UPDATE of guarantors or description after submission is refused by the database too (S3).
- [ ] Isolation test for every new table; permission matrix row for every new route; every write audited.

## Open points
- What a settlement does to the schedule is our rule today (from the last instalment, or smaller ones). Compare it when it can be seen.

## Evidence (filled by owner before moving to review/)

## Log
- 2026-12-28 claude-orch: card created. Nothing built.
