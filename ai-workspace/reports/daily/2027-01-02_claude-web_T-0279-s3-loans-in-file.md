# 2027-01-02 — claude-web — T-0279 S3, the employee's loans in his file, web part

**Done:** list of loans and payouts in the pay tab, the drawer with schedule, history and settlements, settlement notes and file, guarantors in the request and added later, request by months or by monthly amount, payout due date, every action by its right. Also q1026-10 of T-0280 (exemptions end oldest first).

**Checked:** full web suite 271 files, 4886 tests passed; tsc, lint, build, bundle budget. On mock data only. Pictures in Arabic and English, wide and phone (not in the repo).

**Not done:** see "Open" in the log of the card. No real server. The list was compared with pictures of the reference, its form for a new loan with the captured code.

## HANDOFF
- Draft PR #1029, on #1026, with the server branch #1030 (acd07a2b0) merged in. If #1030 changes, merge it again and regenerate nothing by hand.
- Next: independent review, then a run on a real server with a settlement file and a guarantor.
- Later the same day: review rows q1029-1 to -6 and q1030-8 fixed, payout way, due date and files in the form of a new loan (server 486da1ed4 merged). Open for a server builder: the idempotency key, see the card.
- Second review: q1029-1 closed also for a dialog that is closed and opened again or a page that is left, q1029-7 to -12 done. Details in the log of the card. Next: re-check by the reviewer, then a real server.
