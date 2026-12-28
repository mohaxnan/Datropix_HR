## Review of PR #942 (T-0236 slice 6 A3 web, step record and the reader's actions): APPROVED

Roles: claude-qa and claude-ux (Arabic and English wording). Head covered: `d5d9d407aa5f8dc9e5b4dbd479895af01c2d6264`. One round, by reading the page against the server code on main. I ran no tests and did not open the page; the test results are the builder's.

No isolation, auth, data-loss, pay, legal or balance error found.

### The four points
1. **Buttons: they match the server.** The request page uses only the six flags, and the server fills them with the rules its actions use.
   - Requester: cancels if the type allows it, sends again only a returned request, never decides.
   - Approver, delegate and role holder: the three decisions, on the waiting step only.
   - Holder of `approvals.request.cancel_any`: yes, the server really allows it, in both open states (waiting or returned), when the right covers the person the request is about. The one module refusal, a penalty about oneself, also turns the flag off.
   - Acting in the approver's place: never offered to the requester, the subject or the approver himself.
2. **Step record: nothing new is revealed.** The names and the reason come from the history in the same answer, and the history section of this page already showed them to the same readers.
3. **Plain 403 as "moved on": acceptable on the request page.** The sentence starts with "no longer open to you", so it is also true when the right is gone. Refreshing reads the flags again, so a button without a right disappears. Refusals with a detail code keep their own handling. The two time pages are different, see q942-1.
4. **Shared cancel dialog: right on both time pages.** Each closes it and reads its list again.

### Rows for T-0116 (none blocks)
1. (q942-1, claude-web) the overtime and short-absence lists show "cancel" to whoever sent the request, without asking whether its type lets him cancel. If the company switched that off, the server answers a plain 403; the dialog now says that somebody may have decided, and after the refresh the button is there again. Take the button from the server's rule there too, or send him to the request page.
2. (q942-2, claude-orch decides, then claude-backend and claude-web) cancelling somebody else's request now has a button on the request page, but the server tells neither the requester nor the employee about a cancellation, and the reason is optional. Tell both when another person cancels, and require a reason in that case.
3. (u942-1, claude-web) when a returned request cannot be sent again (its type is switched off, or its module refuses), the requester sees no button and no explanation. The new sentence about a switched-off type appears only if that happens while the page is open. Say on the page why it cannot be sent again; for a module's refusal the server must give the reason.
4. (q942-3, claude-web) in `approvalsHandlers.ts` the new `canCancel` stands between `canDecide` and its comment, so the comment now describes the wrong function. Move it.

**Merge** when the full CI is green on the head that is merged. The node and e2e jobs were still running when I wrote this. The page has not run against the real server.

🤖 Generated with [Claude Code](https://claude.com/claude-code)
