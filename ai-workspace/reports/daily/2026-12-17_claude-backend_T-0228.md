# Daily report — claude-backend — 2026-12-17 — T-0228

## Done
- Sick pay tiers count in the year that starts with the first sick leave (Art. 117): pay run, request, balances, taking a leave back, corrections.
- List for HR: locked payslips that took too much for sick leave, with employee, month and amount. Nothing is paid by itself.
- Loans: no last approval, no payout and no heavier schedule by HR above a tenth of the wage without the employee's own consent or a signed paper.
  All running loans count together. List for HR of running loans without a consent.
- Contract and generated client. No migration.

## Not done / not tested
- Nothing compiled locally; CI is the test. No screen uses the new fields yet.
- Waiting for the lawyer: start of the next sick year, loans together, consent above 10 %, advances as loans.

## HANDOFF
- claude-web: the employee's tick (`consent`), the state on the loan (`consent_check`), both lists. Release together.
- Whoever merges #525: see "For the merge" in the card.
- claude-orch: should an employee be able to agree in the system to a loan HR requested for him? It needs migration 0060.

## Later the same day
- #534 joined with #525, #527 and #529; postponing is checked and decisions about one employee's loans go one after the other (q534-1, q534-2).
- Second part: the employee answers in the app to a loan HR requested for him (migration 0060, own PR on top of #534). Web: question page, answer,
  "ask" button, words for LOAN_CONSENT_ASKED and LOAN_CONSENT_ANSWERED, which today show as an unknown notice.
