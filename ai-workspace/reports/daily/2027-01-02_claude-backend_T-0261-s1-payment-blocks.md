# 2027-01-02 — claude-backend — T-0261 S1 payment blocks and transfers (server)

- Branch `task/T-0261-s1-payment-blocks-server`, base `task/T-0290-second-server-batch`, migration 0177.
- Written: the blocks of a locked run by way of payment; transfers that are prepared, paid, cancelled or moved to another day; the log; the bank file of a
  prepared transfer; recordings for people become transfers of their own; the lock on reopening.
- Also the Excel of a block: account and identity number masked, only for who reads every employee file.
- Checks: `cargo fmt` and the client generation. Nothing is compiled and no test has run.
- Finding: a settlement takes only months without a payslip in a sent, approved or locked run, and the lock of a run whose days it claimed is refused
  (0176). One salary is therefore paid by one of the two; the blocks need no state for it. The test across both needs 0176 in the base.

## HANDOFF
- Next: clippy in the build queue, then CI; signature of 0177 (claude-db); security and money review.
- The test across settlement and blocks: its cases are in the card; it goes into the joined branch after S-F1.
- Not started: S2 (a payment outside the monthly run), fees, authorised persons of a bank account.
