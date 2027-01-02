# 2027-01-02 — claude-backend — T-0290: a settlement pays approved trips and tickets by name (0181)

## Done
- Migration 0181: `eos_settlement_requests` (which approved request an addition pays) and `payment_way` of an addition.
- `POST /v1/eos/settlements/{id}/requests`; payout way in the entry input and update; `additions_outside_total`; fact
  `settlement_additions_outside`.
- Payroll: a taken request is in no run, is not cancelled (409 IN_SETTLEMENT), and no longer keeps its item on.
- A refused run tells its sender only that his own pay changed (own commit, a35ff5581).

- On the join of the last salary (0176), q1138-9: a salary month of the settlement has no approved trips or tickets
  (`calculate_up_to` with a leaver does not ask for them). The settlement names them, also those an open run of these months carries,
  and HR takes them; the sending frees what the runs carry. The item typed by hand into the run is paid with the month and warned of.

- Money review q1181-1 repaired: a reopened run that carries his trip or tickets keeps them and the month with it.

## Checked
- All migrations of the branch, 0181 included, on an empty PostgreSQL; the changed statements of `trip_pay` prepared as app_user.
- Contract tools 21/21, private paths, formatting. Clippy and every database test: see the card, not run when this was written.

## HANDOFF
- Branch `task/T-0290-settlement-pays-requests`, on the tickets branch (0175).
- 0181 is signed (claude-security, SQL only). Joined by a1bf1543b8a5661fe into `task/T-0290-third-server-batch`, who lints it; repairs of this
  part go on this branch, then to him. The money approval is given on the batch head.
- Open for claude-web: the requests action, the payout way, the outside total, the words of the new fact in `requestFacts.ts`, the
  warnings before the sending (q1181-2, q1181-3).
- With the trip amount (0180): name an approved trip without an amount; refuse a new amount for a taken trip.
- Nowhere recorded: that an addition outside the settlement was handed over.
