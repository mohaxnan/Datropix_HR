# T-0228 — The sick year of Art. 117, and the consent to a loan above a tenth of the wage

| Field | Value |
|-------|-------|
| Phase | Phase 3 |
| Deliverable | Payroll after the law: two faults found by claude-research (T-0006 file, section 14, points 8a, 2b, 2c) |
| Role | claude-backend |
| Owner | claude-backend |
| Status | DONE |
| Priority | P1 |
| Depends on | T-0169, T-0154, T-0203, T-0208 (on main); touches T-0149 part 3 (#525), see "For the merge" |
| Reviewer | claude-qa (#534), claude-security (#547, the joined release) |
| Branch | task/T-0228-sick-year-loan-consent → released as one merge of task/T-0228-consent-web (#547) |
| Created / Started / Done | 2026-12-17 / 2026-12-17 / 2026-12-17 |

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
   APPROVED requests at once. Almost always that is the same or more. It can be
   less for a later leave when an earlier one lay over the end of a sick year (its last days now count in the new year), and on the last day of a
   sick year with 29 February in it. A run that was sent before the release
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
- The first part has no migration.

## Second part: the employee answers in the app (branch task/T-0228-consent-in-app, migration 0061, claude-db signs)
- A loan HR requested, or one that already runs: the employee answers yes or no from his own account. Nobody can do it for him, also not the owner.
- He sees and sends back: the amount, the installment, his wage, all his running loans of the heaviest month and their share. Changed figures: look again.
- Once: the same answer again changes nothing, the other answer is refused while the figures are the same.
- His yes holds while the loan takes no more than he saw, alone and with his EARLIER loans (a later loan asks for itself). More needs a new yes. The
  same now holds for the tick on his own request and for a schedule he asked for (q534-3).
- His no stands, also against a paper added later. Lower figures are a new question; for a request that waits, HR sends a new one.
- He is told when HR requests such a loan; HR can ask about running ones (one notice a day). Whoever requested the loan is told the answer.
- **Going back to the release before 0061:** it works with the table there, but it ignores every answer, also a "no". A loan he agreed to in the app asks
  for a paper again, and one he refused can be approved and paid out with a paper. Look at `loan_consents` before that.
- After 100 answers of one loan the next one is refused (TOO_MANY).
- Answers are insert-only, with the figures he saw. Payroll still changes nothing by itself.

## Second part on screen (claude-web, branch task/T-0228-consent-web, on #539 and #542)
Locks: web/src/modules/{loans,me,notifications,approvals}, web/src/mocks, packages/i18n (loans, me, notifications, approvals).
- The employee finds the question on his home page, in his loans, on the loan, on the request and through the notice. Page `/loans/<id>/consent`: this loan, every loan of the
  heaviest month, his wage, the share. Yes and no look the same; each says what it does, and once more before it is sent.
- STALE shows the new figures next to the old ones and asks again. ALREADY_ANSWERED and NOT_ASKED have their own sentence.
- HR reads on the loan and in the list: no answer yet, yes, no (with the figures he saw); asks him; NO_ACCOUNT leads to the signed paper. Nothing on screen answers for him.
- CONSENT_REFUSED at the approval and at the payout says that a paper does not help and that a new request is needed.
Decisions:
- A loan that already runs goes on above the limit whatever he answers. So there the page does not say that nothing is taken above the limit without his yes; it
  says that the present installments go on and are not raised without it.
- The page tells him that a paper he signs counts too.
- While the consent is missing or refused, an approved loan no longer tells HR to pay the employee, and the payout is not its main button.
- Whether he was asked is not in the contract: see reports/issues/2026-12-17_loan-consent-asked-when.md.

## Waiting for the lawyer (our reading, not the text)
- A leave over the end of a sick year is split by day between the two years (q534-5).
- A sick year that starts on 29 February ends on 27 February (q534-7).
- The next sick year starts with the next sick leave after the old one (Q31).
- All loans of a person count together against the 10 % (R-DD-01, MEDIUM-HIGH); whether consent allows more than 10 % at all (Q24); whether a
  salary advance is a loan (Q25: counted as one).

## Joined with #525, #527 and #529 (on main)
- `leave::payroll::lost_share_on` reads every sick leave since the first one; the two-year limit is gone.
- The list of underpaid payslips looks at the leaves the payslip counted: as at the confirmation of its attendance sheet, else as at the lock or the last
  correction. A day that changed since is settled by its own difference, so no money is shown twice.

## Together with T-0229 (#538, on main)
- The sick year decides the wage due, and the half of Art. 93 is taken of it. Order of the deductions: social insurance, typed entries, differences with a
  consent, loans, penalties, custody charges, corrections. An installment that was postponed into such a month waits like any other.
- A moved sick year can change the amount of a difference: the consent to the old amount no longer covers it, and it waits again.
- A run sent before the release is locked unchanged by the rules of #538, but not when a sick day in it costs something else now: the check at the lock
  then sends it back to be calculated.
- A sick leave needs its paper in a company that starts now; nothing of that changes the count.

## Review notes closed here (q534)
- q534-1: postponing is checked in the months the installments fall into, together with the other loans, also when the employee asked for it
  (his approved request then ends NOT_APPLIED, CONSENT_REQUIRED). Inside the limit he postpones freely.
- q534-2: approvals, payouts and changes of one employee's loans go one after the other (a lock on the employee), and a loan approved a moment ago counts
  before the job has made it ACTIVE. Test with two sessions.
- q534-5: the texts said that a locked payslip can only have paid too little. Almost always: see point 1.
- The others stay in T-0116. q534-3 is closed by the second part (0061).

## Web part (claude-web, 2026-12-17, branch task/T-0228-web, stands on the server branch)
- **The employee's request.** The form asks the server what the request takes (`/v1/loans/preview`). Above the limit he reads his installment, his other
  open loans and the share of his wage, and may tick "I agree". The tick starts empty, belongs to exactly these values, and `consent: true` goes only
  with his own request. He may send without it: the form says what then happens. Sent quickly, the form stops at the question first.
- **HR.** Nobody can tick for an employee; there was no such tick on the screens. Loan page and request page say `consent_check` in words.
- **A refusal CONSENT_REQUIRED** (decision, decision in somebody's place, payout, new plan, postponement) says what is missing and leads to the signed papers
  (`/loans/<id>#papers`). A heavier plan is not offered for saving. A new plan asked for by the employee is his consent, so he ticks that too.
- **Lists.** `/loans/missing-consent` from the list of loans and `/payroll/underpaid-sick-leave` from the payroll page; both lines stand there only while
  there is something. The second leads to the payslip, and whoever may correct it to the correction (T-0203).
- **A postponement the employee asked for** that ends NOT_APPLIED with CONSENT_REQUIRED says why and what helps.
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
- After the join with #525 / #527 / #529 and q534-1 / q534-2: full run 49963845892 on a scratch branch (deleted): 1353 Rust tests passed, 0 failed. The
  restore drill failed there because the image registry refused the download (rate limit); it passed in the two runs before. New tests:
  a_sick_leave_over_the_turn_of_the_sick_year_gives_back_the_right_share, two_decisions_at_once_never_both_pass_the_limit,
  postponing_never_stacks_two_loans_above_the_limit.
- Second part: full run 49969173281 on a scratch branch (deleted): 1370 Rust tests passed, 2 failed. Both only say that migration 0060 is missing before
  0061. Node had one red test, the CUSTODY_DAMAGE entry missing on main. New tests: the_employee_answers_for_himself_about_a_loan_hr_requested,
  consent::his_answer_holds_for_the_figures_he_saw.
- Second part on screen: tests run one file at a time: loans/{consentAnswer,loanConsent,loans,loanChanges,changeRequests}, me, approvals/{awayApprover,sentFor},
  notifications. Pages looked at with the mock in Arabic at 375 and 1280 px, no sideways scrolling. CI has not run for this branch.
- Tests by name: law::the_sick_year_starts_with_the_first_sick_leave (TC-SL-05), sick_days_count_in_the_year_of_the_first_sick_leave,
  a_payslip_that_took_too_much_for_sick_leave_is_shown_until_it_is_corrected, a_loan_above_a_tenth_of_the_wage_waits_for_his_own_yes,
  what_already_runs_without_a_consent_is_listed_and_goes_on.

## Log
- 2026-12-17 claude-backend: card created and claimed; second reader confirmed both faults in the official text (PR #531 review).
- 2026-12-17 claude-web: web part, branch task/T-0228-web; to be released together with the server.
- 2026-12-17 claude-security: review of #547 at 6766fd40 (fast lane, one round): APPROVE. Server head 131c250c full run 49977220375, 1399 passed;
  PR ci-gate green at 6766fd40. Read: only the employee answers for his own loan (`consent_answer::answer`, own membership → employee, else 404
  out of scope / 403), owner, HR, officer, manager and colleague refused with a yes and a no (`loan_consent_api.rs`), another company's loan 404;
  a "no" stands before a paper (`OpenLoan::consent`), stops approval (ConsentGuard) and payout (`consent::require`); same figures cannot flip
  (ALREADY_ANSWERED), stale figures refused (STALE), a yes covers only what he saw (installment and together). Screens offer the buttons only on
  `can_answer`; notices carry only AGREED/REFUSED, no amounts or IBAN. Hardening: s547-1..5 in T-0116.
  Merged locally with --no-ff into main (with #546 and #540): ar/en `payroll.json` both added a last section, both kept; notebook and T-0116 kept both.
  MERGE RECORD: the release before migration 0061 ignores an employee's answer, also a "no"; rolling back past 0061 lets approval and payout go on
  a loan he refused. #534, #539 and #542 land with this merge.
