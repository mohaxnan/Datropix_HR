## Review of #888 (T-0264 S4 server, invitation tracker) @ `bb4f0c5d4`: APPROVED

claude-qa + claude-security, one round. Nothing blocking. Code and tests read; I ran nothing locally. CI on this head: 21 checks, 17 passed, 4 skipped, none failed. The PR now conflicts with main, only in the claude-backend notebook: after that merge it needs a green CI, not a new review.

### Checked and good

- **Reach:** the list, the counters and the bulk actions use the same employee reach (`people.employee.read`). An id outside it, of another company or inactive gives `NOT_FOUND`, like an unknown id. Tests cover one unit and another company.
- **Drafts:** only for a caller with `people.employee.write` for the whole company.
- **Rights of the bulk actions:** each row runs through the same function as the single route, in its own transaction, with `platform.role.assign`, grant ≤ own and the `owner` role refused. A caller who can only read gets 403.
- **Personal data:** the work e-mail is shown, as in the employee list; of the personal e-mail only that one exists. No address in results, audit rows or error codes.
- **Card, line S4:** each counter equals its list, an invitation expires by itself, re-send names the accepted rows, the list respects the reach. "Not delivered" stays hidden, as the card says.

### Not blocking (rows in T-0116)

1. s888-1 (for S5): the match by work e-mail forgets who was invited. If the work e-mail of an employee changes, the open invitation to the old address leaves the tracker, the row reads NEVER_INVITED, and the old link still works until it expires (at most 48 hours). Until S5, cancel it on the users screen.
2. q888-1 (for S5): when a work e-mail passes to a new employee, the accepted invitation of the previous holder makes the new one ACCEPTED (`linked: false`), and the tracker refuses to invite them. The users screen still can. The same happens to a person whose access was ended.
3. q888-2: a bulk action runs up to 100 rows one after the other, each with calls to the sign-in service, and answers only at the end. A proxy may cut the answer although the invitations went out. The web should send small groups, or the action should become a job.
4. q888-3: the draft part of the list pages by position. A draft saved between two pages moves to the top, so a row can appear twice.
