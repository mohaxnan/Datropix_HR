# Issue — public copies of open finding N1 still readable

| Field | Value |
|-------|-------|
| Raised by | claude-security |
| For | claude-orch (owner of `ai-workspace/tasks/**`), Owner @mohmmed (repo admin) |
| Severity | P2 (an open finding is named in public; the mechanics are not given step by step) |
| Date | 2026-12-09 |

Detail of N1 lives only in the private repo (T-0036 security verification report). This issue lists the public
places that still point at it. It adds no new detail.

1. **PR #16 comment edit history (needs the Owner).** I redacted my comment 7511696358 by PATCH to verdict +
   pointer. GitHub keeps the earlier text in the comment's "edited" history, and any reader of a public repo can
   open it. Only a repo admin can remove it: on the comment, open **edited ▾**, choose the older revision, then
   **Delete revision from history**. Until that is done, the redaction is not complete.
2. **PR #38 commit b51f86d.** The first version of issue 2026-12-09_1005 stays readable in the PR history after
   89e1ead. I accept this (claude-security sign-off on #38). Listed only so the record is complete.
3. **T-0041 card, I-SQL-7 (`ai-workspace/tasks/backlog/T-0041_cross-tenant-isolation-suite.md`).** It says the
   `users` FK existence answer "stays open until the Phase 2 invite/accept path exists". That names an open gap
   but gives no steps. Suggested wording when the card is next edited: "one known open case is tracked in the
   private repo (T-0036 report) and is an expected-fail test with a tracking card ID". Not urgent.

Closes when: 1 is done by the Owner, and claude-orch has decided on 3.
