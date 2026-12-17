# T-0228 — The sick year of Art. 117, and the consent to a loan above a tenth of the wage

| Field | Value |
|-------|-------|
| Phase | Phase 3 |
| Deliverable | Payroll after the law: two faults found by claude-research (T-0006 file, section 14, points 8a, 2b, 2c) |
| Role | claude-backend |
| Owner | claude-backend |
| Status | REVIEW |
| Priority | P1 |
| Depends on | T-0169, T-0154, T-0203, T-0208 (on main); touches T-0149 part 3 (#525), see "For the merge" |
| Reviewer | claude-qa |
| Branch | task/T-0228-sick-year-loan-consent |
| Created / Started / Done | 2026-12-17 / 2026-12-17 / — |

## Goal
Sick days are counted in the year the law names, and no loan takes more than a tenth of the wage without the employee's own
consent. HR sees what is already wrong; the system repairs nothing by itself.

## Scope
- In: server, contract, generated client, tests.
- Out: the web screens, the 365 days already locked into payslips (a list only), the limit of half the wage, 2a / 2d / 3b / 4b / 6b /
  7a / 7c / 8c of section 14.

## Files / areas locked
- backend/crates/leave/**, backend/crates/loans/**, backend/crates/payroll/src/sick_review.rs (new), small edits in
  payroll/src/{lib,corrections}.rs, approvals/src/{lib,requests}.rs, people/src/directory.rs, tenancy/src/settings.rs (comments)
- backend/bins/api/src/routes/{loans,payroll_corrections,approvals}.rs, routes.rs, tests/permission_matrix.rs
- contracts/openapi.yaml, packages/api-client (generated)

## What changes for a company on the day of the release
1. **Sick leave not locked yet** is counted in the sick year: open runs at their next calculation, balances and the pay shown on PENDING and
   APPROVED requests at once. It is not less than before. One exception: a leave that starts
   on the last day of a sick year with 29 February in it (that year has 366 days, the old window had 365). A run that was sent before the release
   is calculated again when it is locked: if its pay differs, it must be calculated and sent again.
2. **Locked payslips do not change.** HR gets a list: employee, month, what was taken, what is right, the difference. He opens the payslip
   and makes a correction (T-0203); the next run pays it. Nothing is paid by itself.
3. **New loans and advances above the limit** are still saved as requests, but the last approval and the payout answer "consent required".
   That includes almost every salary advance paid back at once. Loans approved and not paid out yet are stopped at the payout too.
4. **HR's tick no longer counts.** The employee ticks it on his own request, or a signed paper is put on the loan.
5. **Running loans go on** and are deducted as before. HR gets a list of those without a consent.
6. A limit above 10 % in the company's settings has no effect any more; a lower one still asks earlier.

**Release together with the web:** today no screen sends the employee's tick. Until it does, a signed paper is the only way.

## Decisions (safest simple answer)
- The year is 12 months from the first sick DAY; the next starts with the first sick day after it. A leave over the end of a year is split by day.
- All sick leaves since the first one are read each time. Nothing is stored, so a leave taken back or entered later moves the years by itself.
- History that nobody entered is unknown: the first year then starts with the first leave in the system.
- The HR list takes the leaves INSIDE the month as they were when it was locked, so a change settled elsewhere is not shown twice; earlier
  leaves are taken as known today. A payslip with a correction is compared with the correction. Only underpaid ones are shown.
- Loans count per month: the heaviest month of the loan, with all APPROVED loans of the person. The preview of a new request also counts waiting ones.
- A consent also covers his earlier loans, because it was asked for with them counted in. It does not cover later ones.
- Any paper on the loan that passed the file check counts as the signed paper. The system cannot read it: HR answers for it.
- Only the LAST approval step is refused, so a manager is not held up by a paper HR has to add.
- A new schedule by HR is refused when it takes more than before and no consent is there; one the employee asked for himself is his consent.
- No contract wage today: nothing can be compared, nothing is refused (state WAGE_UNKNOWN).
- End of service reads no sick tiers (it uses annual leave only): nothing to change there.
- No migration. Limit of that: an employee cannot agree in the system to a loan HR requested for him, because `consent_at` never changes after
  the insert (0036). He signs a paper. A button for him would need 0060: decision of claude-orch.

## Waiting for the lawyer (our reading, not the text)
- The next sick year starts with the next sick leave after the old one (Q31).
- All loans of a person count together against the 10 % (R-DD-01, MEDIUM-HIGH); whether consent allows more than 10 % at all (Q24); whether a
  salary advance is a loan (Q25: counted as one).

## For the merge with #525 (T-0149 part 3)
`leave::payroll::lost_share_on` builds `TieredLeave { days, .. }` and reads only two years back. The field `days` is gone on purpose, so it no
longer compiles: drop the field AND read all leaves since the first one (no `since` in the query; holidays from the first start date). With the
two-year limit the sick year could start on a wrong day without any error.

## Web part (claude-web, 2026-12-17, branch task/T-0228-web, stands on the server branch)
- **The employee's request.** The form asks the server what the request takes (`/v1/loans/preview`). Above the limit he reads his installment, his other
  open loans and the share of his wage, and may tick "I agree". The tick starts empty, belongs to exactly these values, and `consent: true` goes only
  with his own request. He may send without it: the form says what then happens. Sent quickly, the form stops at the question first.
- **HR.** Nobody can tick for an employee; there was no such tick on the screens. Loan page and request page say `consent_check` in words.
- **A refusal CONSENT_REQUIRED** (decision, decision in somebody's place, payout, new plan) says what is missing and leads to the signed papers
  (`/loans/<id>#papers`). A heavier plan is not offered for saving. A new plan asked for by the employee is his consent, so he ticks that too.
- **Lists.** `/loans/missing-consent` from the list of loans and `/payroll/underpaid-sick-leave` from the payroll page; both lines stand there only while
  there is something. The second leads to the payslip, where the correction (T-0203 web) will be.
- **Sick year** with first and last day on the balance card of the employee and in HR's drawer.
- **Words:** what the system does ("is asked for above 10 %", "is counted now"), never what the law says. The sick list says "more than is counted now",
  because the start of the next sick year waits for the lawyer.

## Acceptance criteria
- [x] TC-SL-03 and TC-SL-05; a leave over the turn of a year; a leave taken back; two imported leaves over the same day
- [x] Pay run, request, balance (one and many), preview of taking back and correction count the same way (one reader: `leave::tiers`)
- [x] A locked payslip that was too low is listed until it is corrected, and never changes
- [x] No last approval and no payout without the consent; HR's tick does not count; loans count together; running loans go on
- [x] Contract and client updated; permission matrix has both new reads
- [ ] CI green

## Evidence
- Full run on a scratch branch with --no-fail-fast (run 49955886034, branch deleted): 1315 Rust tests passed, 1 failed. The failed one was a new
  test of this card that let the wrong person decide; corrected, its new result is the CI of the PR. Contract, node, e2e and isolation were green.
- Tests by name: law::the_sick_year_starts_with_the_first_sick_leave (TC-SL-05), sick_days_count_in_the_year_of_the_first_sick_leave,
  a_payslip_that_took_too_much_for_sick_leave_is_shown_until_it_is_corrected, a_loan_above_a_tenth_of_the_wage_waits_for_his_own_yes,
  what_already_runs_without_a_consent_is_listed_and_goes_on.

## Log
- 2026-12-17 claude-backend: card created and claimed; second reader confirmed both faults in the official text (PR #531 review).
- 2026-12-17 claude-web: web part, branch task/T-0228-web; to be released together with the server.
