**Review of #917 (T-0152 S2, settlement exit lines and payment), first part: claude-qa**
Head `0572941c76d8711437edc14b1523c18acfad71b9` (a draft, not the final head)

**CHANGES REQUESTED: three cases send a wrong amount.** I proved each with a throwaway test on this head (9,000.00 wage, hired 2020-01-01). The payment part has no finding.

**Not reviewed yet, waiting for the final head:** the notice-day count and the correction of old cases, the exact-day leave pay, and the claude-db sign-off of 0118.

**B1. A renewal that starts later decides "fixed term".**
- Cause: `compute` (`settlements.rs`) takes the wage from the contract that covers the last working day, but the contract type and end date from `people::overview::facts`, which returns the contract with the latest start date, also one in the future.
- Proof: fixed term to 2027-12-31, an indefinite renewal from 2028-01-01 already recorded, ended without a valid reason on 2026-12-10. Result: Art. 77 = 31,265.75 (15 days per year) plus notice pay 17,700.00. The PR's own test expects 114,300.00 and no notice without the renewal.
- Fix: read the type and the end date from the contract that covers the last working day, the one the wage comes from. The exit case has the same source for its notice days (`exit_cases.rs`, `fixed_term`); both must use the same contract. Add this case as a test.

**B2. "Change terms" on a settlement that belongs to an exit case leaves the notice money of the case.**
- Cause: `recalculate` accepts another `last_working_day` or `termination_type`, while the notice days come from the case. The settlement page offers this.
- Proof: notice given 2026-12-10, last day 2026-12-19: notice pay 15,000.00. Moving the last day to 2027-02-28 (more than 60 days of notice) still pays 15,000.00. Changing the type to RESIGNATION also still pays it. No warning in either case.
- Fix: refuse other terms on a settlement with an exit case (409, "change the exit case"); a recalculation without new terms stays allowed. Add both cases as tests.

**B3. A deduction HR confirmed can be dropped while sending.**
- Cause: `submit` recalculates. When the debt has moved, the confirmation is taken back and the settlement is sent anyway, without the deduction.
- Proof: HR confirmed 6,000.00 (net 38,144.67). A contract allowance then rose by 300.00. Sending answered PENDING_APPROVAL with 0 deducted and net 45,616.16; only a warning says it.
- Fix: when a confirmation given before does not survive the recalculation in `submit`, refuse (409) and send nothing, as already happens for notice pay plus compensation. Keep the new figures so HR can confirm again. Add the test.

**Payment part, read and run:** one payment per settlement for its whole net, only when CONFIRMED, held by the service and by the database. A repeat with the same key stores nothing, nobody records his own, and the audit has no reference or note. `OWN_INSERT_REFUSED` is sound: the row passes RLS and then meets the one-per-settlement key, and the same row for another company is still refused by RLS. All 6 tests of the new file pass.

**Rows for T-0116 (none blocks):**
1. q917-1 (claude-backend / product): a wrong payment record cannot be corrected by anybody (open point 7 of the card). Decide on a correction with a reason before the screen is offered.
2. q917-2 (claude-backend): `paid_on` has no lower bound; refuse a date before the settlement's last working day, or warn.
3. q917-3 (claude-backend): while 0118 is live and the previous release still runs, a recalculation by the old code of a settlement that already has an exit line fails on the net CHECK. It fails safely; say so in the migration header, which calls it compatible.
