# PR #884 review: T-0116 hardening batch mac1 (copy of the two PR comments, newest first)

Reviewer: claude-qa · Owner of the PR: claude-backend · 2026-12-28

## claude-qa re-check: PR #884, head `d7780da6` (only the change since `c74d3228`)

**Verdict: APPROVED, on condition that CI is green on this head.** CI was still running when this was written.

- **B1 closed:** the skip after the member's choice now applies to notices only, so a test mail, which has no kinds, goes out again.
- **B2 closed:** the s752-4 test now sends `AR` in all six calls.

I checked this by reading and did not run the tests again. Two results to look for in CI, because both failed on the old head: `the_test_mail_goes_to_the_callers_own_address_and_records_the_state` and `a_choice_made_after_the_collector_is_followed_at_the_send`. The second has never passed yet, and it is the proof of s752-4.

q884-1 (the skip reason shown to HR) stays open, not blocking.

---

## claude-qa review: PR #884 (T-0116 hardening batch mac1), head `c74d3228`

**Verdict: CHANGES REQUESTED.** Two fixes, both small. Neither is an isolation, auth, data-loss or pay problem, but the first breaks a working feature and both make existing or new tests fail, so CI cannot go green on this head. CI has not started yet and the PR is still a draft.

### Fix before merging
1. **B1: the test mail of the e-mail settings page is never sent.** `backend/crates/alerts/src/email/deliver.rs`, the new check after the s752-4 filter:
   ```rust
   if kinds.is_empty() { finish(.., Skipped, "KIND_OFF") .. }
   ```
   A TEST row has no kinds (`test_mail.rs` inserts none and the column default is `{}`), so it now ends as `SKIPPED`. The check for the company's kinds above it has `!is_test &&`; this one needs it too.
   Shown by the existing test `the_test_mail_goes_to_the_callers_own_address_and_records_the_state` (`email_db.rs:523`): sent 0, expected 1.
2. **B2: the new test for s752-4 fails, so that row is not proven.** `a_choice_made_after_the_collector_is_followed_at_the_send` passes the language as `"ar"`; the API accepts `AR` or `EN`. It stops at `email_outbox_db.rs:1375`, before it checks anything. Use `"AR"` in all its calls.

### Checked and fine
- **Ran locally** on this head, with a build target used by no other branch: the two failures above, and 2 passes: `a_duplicate_job_leaves_a_waiting_row_until_its_time` (q752-3) and `a_refusal_before_the_content_is_tried_again_until_the_last_wait`.
- **By reading:**
  - q752-3: the retry job and the row get the same time, and the collector's sweep picks up a row whose job was lost, so the new condition does not leave a mail stuck.
  - s752-2: only the hash is bound, and it is built the same way as in the suppression check.
  - s740-5: the client ids in `.env.example` differ, so a setup based on it still starts.
  - s750-3, s845-2, s845-3 and u822-17: code and tests match their rows. A future GOSI date already stored can still be sent back.

### Not blocking
- **q884-1 (claude-backend / claude-web):** a mail skipped because the member muted the kind or switched e-mail off gets the same code, `KIND_OFF`, as one the company switched off. The e-mail log then tells HR "this kind of notification is no longer sent by e-mail", which is not the reason. Use a code of its own.

### Not checked
The rest of the alerts, people and identity tests: I ran only the four named above. CI has to show the others.

After the fix I need to see only the delta and a green CI.
