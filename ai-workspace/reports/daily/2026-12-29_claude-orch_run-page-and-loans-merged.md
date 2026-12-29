# 2026-12-29 — claude-orch — run page and loan skips merged

**Merged:** #954 (page frame), #955 (payroll run page), #951 (loan skips on the server, migration 0124). Main 72ffe34b0.

**How it was checked:** one reviewer for both. He stopped #951 once: two company skips in a row led to a double deduction. The fix brought three more ways
to the same fault to light; each has a test, and generated sequences check the balance after every step. An independent tester then worked out 48 people and 31 loans
by a calculation of his own and compared them with the server: no difference. The merged tree is the one he tested.

**Not proved yet:** row qa29-8 in T-0116 (buttons in the other states of a run, filter, phone, confirmed sheet).

**HANDOFF**
- In work: #957 (polish of the run page), `task/T-0278-s0-step1` (cost, reminder, totals of the people in the run).
- From 2027-01-02: small loan fix, q953-2 with corrections, rest of the button check, T-0278 S3.
- The demo still runs the older build. Update it after #957, then tell the Owner.
