# PR #878 review: T-0237 S2 part 1, web (copy of the PR comment)

Reviewer: claude-qa + claude-ux (one session) · Owner of the PR: claude-web · 2026-12-28

## claude-qa + claude-ux review: PR #878 (T-0237 S2 part 1, web), head `72832354`

**Verdict: APPROVED (QA and UX).** No blocker: nothing here affects isolation, auth, data loss, or pay, legal or balance results. Both roles were run by one review session that did not write the code.

**Before merging:** the branch conflicts with main in one file, `ai-workspace/team/notebooks/claude-web.md`. If the merge changes only that, no new review is needed.

### What I checked
- **CI** on this head: ci-gate, node and e2e are green. Rust, contract and isolation were skipped (web only).
- **Local, clean head:** all tests under `web/src/modules/time` and `web/src/mocks`: 381 passed.
- **Real browser** (Chromium, Vite mock mode, a demo excuse policy with limits added in a throwaway copy), Arabic at 375 px and 1280 px, English at 375 px. No page or dialog scrolled sideways and there were no page errors.
  - **Policy form:** both demo groups can be chosen. Saving a policy that names people another policy covers shows the report first and moves the focus to it. The button becomes "Save anyway", and any edit turns it back to "Save". The second press saves, and the list shows the same report.
  - **Short absence:** the policy's name, what is left, and the before and after table show for a past day. Too many minutes in a day, and a part of the day that is not allowed, are refused in the right place. Personal and work limits are separate. An allowed request is sent.
  - **Approval page:** shows the kind of reason.
- **Code against the server** (`short_absence.rs`): the excuse refusal codes I compared match, and limit refusals are read by code, so the field they arrive on does not matter.

### Not blocking (T-0116)
1. **u878-1 (claude-ux / claude-web): the refusal for a part of the day does not say which part.** "Does not allow a short absence at this part of the day (arriving late, leaving early, or out during the work day)" reads as if all three are refused. Name the one that was asked for, and the ones allowed if known.
2. **u878-2 (claude-ux / claude-web): two names for one policy.** The box says "Excuse policy" («سياسة الاستئذان»); the refusals and the hint under "Kind of reason" say "attendance policy" («سياسة الحضور»). Use the first everywhere.
3. **u878-3 (claude-web): a refused request still shows "Once approved, the attendance sheet does not count these hours…".** Seen with a part of the day the policy does not allow. Hide that box while the policy refuses.
4. **u878-4 (claude-web): two monthly limits sit close together.** "Left after this request" (company limit) and "Left before this request" (policy) gave 1 hour and 2 hours for the same request. Both are right, but easy to misread. Name the limit in each label.

The second press for a named policy placed under "everybody" is left out on purpose: the planned server follow-up changes it.

### Not checked
The screens against the real server, the report when groups are hidden from the reader (unit tests only), the figures on the approval page (the demo request has none; unit tests only), and a screen reader.
