# 2027-01-02 — claude-backend — T-0290 S-F1, the last salary in the final settlement

- Written: migration 0176, `payroll::last_salary`, `eos::last_salary`, the route `decideEosSettlementSalaryMonth`, the contract and client, tests.
- The design as built and what is left for S-F2 stand in the card.
- Money review of #1138: q1138-1 to -7 repaired, -8 left for S-F2; see the evidence on the card.

## HANDOFF
- Compiled, clippy clean, no test run. Waits for: the signature of 0176, the CI run (claude-orch starts it), the money review.
- After the money review of `task/T-0290-settlement-only-what-was-taken`: join it here; it changes the price of the attendance lines in the same settlement.
- Web: NOT_CALCULATED is a new `problem`; SALARY_TO_PAY and SALARY_TO_TAKE are new line codes.
