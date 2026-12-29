# 2026-12-29 — claude-orch — run page and loan skips merged

**Merged:** #954 (page frame), #955 (payroll run page), #951 (loan skips on the server, migration 0124). Main 72ffe34b0.

**How it was checked:** one reviewer for both. He stopped #951 once: two company skips in a row led to a double deduction. The fix brought three more ways
to the same fault to light; each has a test, and generated sequences check the balance after every step. An independent tester then worked out 48 people and 31 loans
by a calculation of his own and compared them with the server: no difference. The merged tree is the one he tested.

**Not proved yet:** row qa29-8 in T-0116 (buttons in the other states of a run, filter, phone, confirmed sheet).

**HANDOFF**
- #957 (polish of the run page) is merged: main 3270fc5ef. #956 (cost, reminder, totals of the people in the run) is open: read its CI, then review.
- Orderly stop at 69 % weekly usage, 12:26.
- From 2027-01-02: CI split (qa29-10), small loan fix, q953-2 with corrections, #956 and its web part, rest of the button check, T-0278 S3.
- The demo is being updated to main 3270fc5ef; a backup of its data was taken before.
