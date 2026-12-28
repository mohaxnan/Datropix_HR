**Review of #921 (T-0236 slice 6 A3, step record marks and reader action flags): claude-qa + claude-db**
Head `5410f1c7c4d6abfb313054f3a21a930d36868e2d`. Read only: I ran no tests; CI was still running on this head when I wrote this.

**APPROVED**, including the claude-db sign-off of 0120. Merge after 0116 to 0119 are on main, with CI green on the final head (clippy, contract drift and the gapless test included). It holds if only main is merged in and 0120 is unchanged.

**0120 (claude-db)**, sha256 without comment and blank lines `00c6adf7bcb19e5f5a54aedfcd1e60cae64f4e96ae3aae9d18cd9f98338692c3`: one CHECK is replaced by the same list plus `REMIND`. The dropped name is the one Postgres gave the inline CHECK of 0016, and no other migration touches it. No row, grant, policy or trigger changes.

**Who sees the marks:** `acted_as` is worked out from `actor`, `on_behalf_of` and `reason` of the same history row, which this reader already gets. So "in the approver's place" tells nobody more than before. New for everyone who can open the request is who pressed "remind"; that is the purpose of the slice, and the line names no recipient.

**A reminder gives no part in the request:** `acted_on` and the waiting time leave REMIND out, so pressing it opens no amount (tested). I read the other queries on the history as well: the rules for steps taken over look at APPROVE or at a reason, and a reminder has neither. The daily scan already skipped a request reminded today.

**The flags match the server:**
- `can_cancel` asks what `cancel` asks: the status, the requester and his type's setting or `cancel_any` over the subject, then the module's guard. `cancel` now uses the same helpers.
- `can_resubmit` covers requester, RETURNED, not a payroll run, and type enabled.
- `can_return` equals `can_decide`, as in `decide`. No module has a rule of its own against a return.
- The test tries every action that is not offered and expects a refusal.

No new rows for T-0116.
