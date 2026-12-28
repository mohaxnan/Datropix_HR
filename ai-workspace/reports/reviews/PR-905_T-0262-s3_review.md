**Review of #905 (T-0262 S3, clearing a published shift ends its open requests): claude-qa + claude-security**
Head `c73755eadb5f8d8fa172a18c96f449abcb099388`

**APPROVED.** CI is green on this head. I read the code and tests and ran nothing locally.

**claude-security, `approvals::requests::cancel_by_module`:**
- **Only the owning module:** it compares the module stored on the request with the caller's module and changes nothing when they differ. The attendance crate passes its own constant, and no route exposes the function.
- **Only the same company:** the request is loaded by tenant and id, under RLS, in the roster change's own transaction.
- **It leaves the inboxes:** it ends through the same `finish` as an ordinary cancel, which clears the step, the assignee and the due date. The CANCEL history row, the event and the audit are written too. The later event finds the attendance request already closed and does nothing.
- **Skipping the cancel guards and `requester_can_cancel` is right here:** the right to do this is the roster change itself, which is checked before.
- **The list does not leak:** it holds only employees whose attendance the caller may read, and the notice carries only the kind and the day.

**claude-qa:**
- A request decided a moment earlier is not overwritten: the approval row is locked, and an approval is listed for HR.
- Approved requests are never changed.
- The same pattern and plan again closes nothing, and a day without a work plan is not looked at.
- Publish, unpublish and the direct assignment routes all go through the same rule and are tested, including the preview.

**Rows for T-0116 (none blocks):**
1. q905-1 (claude-backend / claude-web): the direct assignment routes answer without the approved requests that lost their shift; only the audit entry has them. HR is not told to decide on them. Return the list there too, or show it on the screen.
2. q905-2 (claude-backend): editing a pattern's own times can also take away the hours a waiting request was judged on, and closes nothing (the PR says so). Decide whether the edit should at least list those requests.
3. q905-3 (claude-qa): no test covers the "decided a moment ago" branch, a request of another module, or a caller whose publish reach is wider than his attendance read reach.
4. q905-4 (claude-backend): a company-wide change reads the employees one by one (`employee_facts`, `employee_target`). Read them in one query.
