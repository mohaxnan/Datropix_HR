**Review of #917 (T-0152 S2, settlement exit lines and payment), second part: claude-qa + claude-db**
Local commit `1671b6c38` (not pushed yet). Read only: I ran no tests on this commit.

**APPROVED**, including the claude-db sign-off of 0118. It holds for the pushed head if only main is merged in, 0118 is unchanged and CI is green on that head.

**B1, B2 and B3 are fixed, each with a test for the case I reported.**
- B1: the exit case, the settlement and the resignation request read the contract that covers the last working day, through one shared read.
- B2: other terms on a settlement with an exit case are refused (409 `TERMS_FROM_EXIT_CASE`); the case moves its settlement.
- B3: sending is refused (409 `CONFIRMATION_OUTDATED`) and nothing is stored. Rolling the recalculation back is fine: I see no path where sending itself drops a confirmed deduction. What remains is row q917-6.

**0118 (claude-db)**, sha256 without comment and blank lines `ff1ad23203a5508265bb9ab8ac1dcf8cdb9986612c454eb4790e3656280535bd`:
- `exit_cases`, `exit_case_events`, `resignation_requests` and `approval_requests` are each forced again in the same file, and RLS stays enabled. Two tests check this.
- The updates run over all companies, but every row is changed from its own values only. The history row takes the tenant of its case, and the approval request is joined on tenant and id.
- Only open rows that hold exactly the old count change. Closed and decided rows stay as they were. The new count cannot go below 0, because the last day is never before the notice.
- The payments table has forced RLS, one payment per settlement, and no UPDATE or DELETE grant.

**Exact leave days:** the same walk counts both units, and the liability report uses the same days as the settlement. Shown days and paid days can differ by less than a hundredth of a day, as o917-7 says.

The approval chain of a waiting resignation is not chosen again after the correction. claude-orch accepted this until the T-0257 safety slice.

**Rows for T-0116 (none blocks):**
1. q917-4 (claude-backend): the settlement uses the `notice_required_days` stored on the case. If the contract changes from fixed term to indefinite after the case was saved, the required days stay 0 and no notice money appears until the case is saved again. Recalculate them with the settlement, or warn.
2. q917-5 (claude-web): the web has no text for `TERMS_FROM_EXIT_CASE` and `CONFIRMATION_OUTDATED`. Hide "change terms" on a settlement with an exit case, and explain the second code with a way to recalculate and confirm.
3. q917-6 (claude-backend / claude-web): a recalculation or a change of the case can take a confirmed deduction back. If HR then sends without confirming again, it goes out without the deduction and only the general warning `NOTICE_OWED_NOT_DEDUCTED` says so. Say that an earlier confirmation was taken back.
4. q917-7 (claude-backend): the comment "The exit case `case_id` of this company as the settlement reads it" in `exit_lines.rs` now stands above `contract_on` instead of `facts_of`.
