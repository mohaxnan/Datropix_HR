# 2027-01-02, claude-web, T-0261 S1: the payment page in blocks, web

Branch `task/T-0261-payment-blocks-web`, draft, on the second web batch and the contract of #1153 (only its T-0261 parts, with the repairs of q1153 as they stand in that branch's working copy). What it does: log of the card T-0261.

## HANDOFF
- Goes out after #1153, never before it: the page asks routes that only #1153 has.
- State: not yet compared with pictures of the reference. What changes then is in `blockLayout.ts`.
- `/payroll/runs/<run>/payments` opens the blocks now; the list of people is at `?tab=due`. Links from notices and from the unpaid salaries were moved.
- Not run: CI, a real server, the whole web suite. Pictures are of the mock.
- Bundle: the Arabic payroll words are at 496.2 of 500 kB: new words need a file of their own. The page table is at 40.0 of 45 kB.
- Waits: the menu entry of the log (T-0281), account and identity columns on a transfer (server).
- Review rows q1162-1 to q1162-4 are in.
- Later the same day, the log only: filters behind a button, removable chips, rows that open, actions on hover, 25 rows and more on scroll; the link to it on the payment page is a button. The blocks themselves stay as they are until their page was seen.
- Then, with #1171 (server, on top of #1153): the search of the log; a bank file made before is made again as it was, another day or kind is a question that names the day of the file before and is sent only after the box is ticked (q1171-2); who cannot be in the second file is named with the two ways out.
- Rows q1162-5 and q1162-6 are in: every own salary is left out of the sum, and nothing is saved before it is known who is in the transfer.
- q1162-7 and q1162-8 are in: a name with Arabic digits is searched as written; the day shown for the same file is sent, so a colleague's file for another day is asked about. Left: when the shown day is over, the last file is made again, whichever it is.
- The page now needs #1171 too: the contract here has its T-0261 parts as of 6fcb8f223. Everything else of the page waits until it was seen.
