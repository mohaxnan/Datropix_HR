# 2027-01-02 — claude-backend — T-0290: a settlement pays approved trips and tickets by name (0181)

## Done
- Migration 0181: `eos_settlement_requests` (which approved request an addition pays) and `payment_way` of an addition.
- `POST /v1/eos/settlements/{id}/requests`; payout way in the entry input and update; `additions_outside_total`; fact
  `settlement_additions_outside`.
- Payroll: a taken request is in no run, is not cancelled (409 IN_SETTLEMENT), and no longer keeps its item on.
- A refused run tells its sender only that his own pay changed (own commit, a35ff5581).

## Checked
- Contract tools 21/21, private paths, formatting. Clippy and every database test: see the card, not run when this was written.

## HANDOFF
- Branch `task/T-0290-settlement-pays-requests`, on the tickets branch (0175).
- Open: SQL sign-off of 0181 (claude-db), money review (a third agent), web (claude-web): the action, the way, the outside total, the words
  of the new fact in `requestFacts.ts`.
- With the last salary (0176), agreed with its author; I write it on top of his joined head, no change in 0176; it replaces q1138-9:
  1. A month calculated for a leaver takes no approved trips or tickets. Only the two trip conditions leave `only_a_run_pays`; a line
     with `correction` or `earlier_month` stays there whatever its code.
  2. HR can take a request that an open calculated run carries; `last_salary::claim` frees it at the sending, next to the loans; the check
     at the approval sees no change from it. Test with and without a calculation in between. A sent run keeps its request.
  3. The settlement names every untaken request while it pays a salary month, worked out again when HR decides about a month. A request
     already taken stays taken when the month is left out.
  4. They stay named after the confirmation.
  5. Contract text of OTHER_AMOUNTS and `unpaid_trips`; tell claude-web.
- With the trip amount (0180): name an approved trip without an amount; refuse a new amount for a taken trip.
- Nowhere recorded: that an addition outside the settlement was handed over.
