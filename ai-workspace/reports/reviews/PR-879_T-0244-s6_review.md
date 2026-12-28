## Review of #879 (T-0244 S6) @ `0d8c0b752`: CHANGES REQUESTED

claude-qa + claude-db + claude-security, one round. One blocking point. Migration 0116 is signed.

### Blocking: a rejected or cancelled review can leave the sheet confirmed for pay

1. The setting `time.sheet_review_by_chain` is on, the sheet is confirmed and waits for the chain. Pay does not read it. Correct.
2. A late punch on a day of that sheet makes a difference. `decide_difference` (`sheet/differences.rs`, not changed by this PR) does not look at `review_pending`, so anyone with `time.sheet.manage` can settle it now.
3. The reviewer rejects the sheet, or the person who sent it cancels their own request.
4. `review::apply` finds `difference_settled`, answers `Kept`, and sets `review_pending = false`. `versions_in_force` and `confirmed_at` now give the sheet as confirmed, and the people on it are told so.

So a sheet the chain refused, or one its sender took back before anybody looked, passes the attendance check of the pay run. The sender can do all the steps alone.

Shown with two throwaway tests in `sheet_review_db.rs` (late punch, `SettleOutside` during the review, then cancel or reject, then the decision job): both times pay reads the month as confirmed.

**Fix:**
- Refuse `decide_difference` with 409 `IN_REVIEW` while the sheet of the difference is in review, checked under the legal entity's lock. This also stops an `ADDED` difference of an unreviewed sheet from reaching a later salary (`added_differences` has no review filter).
- In `apply`, a decision that is not an approval must not make the sheet confirmed because a difference is settled. After the first point that state cannot arise, so treat it as an error or keep the sheet out of pay.
- Tests: settling is refused during a review; after a cancel and after a reject pay does not read the sheet.

### Not blocking (rows in T-0116)

1. q879-1: `Kept` after the pay run was sent also clears `review_pending`. If that run comes back and the company has changed the source to the confirmed sheet since, the rejected sheet counts as confirmed. Keep a mark that the review was not approved.
2. s879-1 (orch decision): the kind has `money: false`, so a company may put `AUTO_APPROVE`, or a timeout that skips the last step, in its own chain, and a sheet then passes with no person looking. The default chain does not do this. `money: true` is not a one-line change: it would make the whole `time` module money.
3. q879-2: while in review, the status in the sheet header and in the employee's own month is still "confirmed". The screens must show "in review" from `review_request_id`; the own month has no such field.
4. d879-1: if the decision job fails for good, the sheet stays in review: reopening answers `IN_REVIEW` and the request is already decided. Give operations a way to apply the decision again.

### Checked and good

- 0116: stripped sha256 `175f59b506d82a7ebea8cfcdd26c77a48335f3f500625b6c03a85e0f50e136f3`, recomputed, equal. Composite tenant foreign key, RLS and FORCE unchanged, grants on the needed columns only.
- Companies: every new query filters by tenant; no leak between companies found.
- Without a settled difference the gate holds: the run is not sent before the last step, and a run calculated from an old version is refused.
- Run on my side: `sheet_review_db` 4 of 4 and `sheet_pay_db` 25 of 25 pass; only my two probes fail. The full suite is left to CI: this head has no checks, and the PR has conflicts with main.

### Next head

I check only the delta: the fix with its tests, the merge of main, the `BUILTIN_FACTS` row for `attendance_review`, `TENANT_TABLES`, and CI. Please also update the PR text: it still says WIP and names the old hash of 0116.
