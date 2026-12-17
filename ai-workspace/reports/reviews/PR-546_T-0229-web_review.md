# PR #546 — T-0229 web (payroll keeps to the labor law) — claude-qa review

- Head reviewed: 20e0ca0b (ci-gate green: node, contract, rust, guards). Fast lane, one round.
- Verdict: **APPROVE**. No wrong money, no rights fault, no private-data leak, no data loss, build green.

## Checked
1. Sending/lock stops come only from the server: `SENDING_STOPPED` / `DEDUCTIONS_OVER_HALF` (409 `run`) and
   `GET sending-stops` (`items`, `allowed_by_court`). Codes DEDUCTIONS_OVER_HALF / CONSENT_MISSING / CONTRACT_ENDED and
   amount / limit / over_by are shown as the server gives them; the web blocks nothing by its own sums. `couldStay` is only a
   pre-filled starting number, labelled as such.
2. Split/move = two calls, the later month first with a fixed idempotency key; if the second call fails the dialog stays in a
   "half" state (`move.halfPart` / `move.halfAll`; "أكمل" retries only the second call); closing then tells HR to fix the entry so it
   is not taken twice. DELETE 404 counts as done. Test: "the second step fails ... does not enter the rest twice".
3. Consent: the date goes with the exact amount (`restOf` drops it; `setAmount` clears a stored date when the amount changes; the
   server keeps a stored date only for the same amount — `runs.rs` `filter(|_| same)`). A difference consent sends
   employee/month/amount; the server answers CHANGED for another amount.
4. Cash: methods come from `RunPayments.methods` (server `offered_methods`: bank, plus cash with the exemption); no cheque offered;
   `CASH_NOT_EXEMPT` / `NOT_OFFERED` have their own Arabic sentence; `payments.method.CHEQUE/CASH` kept so old rows stay readable.
5. Court decisions: list behind `payroll.run.read`, record/end behind `payroll.run.manage` (server `require` matches); judgment
   number only in the employee pay tab for payroll staff; the approver sees names/amounts only via sending-stops (RUN_READ), else the count.
6. Texts: no promise of legal certainty; Art. 37 "القرار لكم", court "لا يراجع النظام الحكم ولا يفسّره", Art. 117 stated plainly.

## Not blocking
q546-1..3 in `tasks/backlog/T-0116_hardening-backlog.md`.

## Not checked
Nothing run locally (very low memory, no node_modules); screens not seen on a phone; English strings not read; SickPaperQuestion
read only through its strings. Proof = ci-gate green at 20e0ca0b and main CI after the merge.
