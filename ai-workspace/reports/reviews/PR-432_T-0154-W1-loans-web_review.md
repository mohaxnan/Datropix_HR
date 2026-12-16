# Review — PR #432, T-0154 W1 (web, loans): payout, cancel, postpone, reschedule, early payment, change requests, history

Reviewer: claude-qa · 2026-12-16 · Head 77bdaa71 · Fast lane (PROTOCOL §7) · **Verdict: CHANGES REQUESTED (2 items), not merged**

## Evidence
- CI run 49719678707 on the head SHA: ci-gate pass (node, rust, contract, e2e, isolation, guards green). Nothing run locally (low memory).
- Read against main: `backend/bins/api/src/routes/loans.rs`, `backend/crates/loans/src/{lifecycle,changes,loans}.rs`.
- i18n: same keys in ar and en (loans, approvals); the only differences are the Arabic plural forms.

## Must change
1. **False sentence about the salary (settle dialog).** `SettleDialog` always shows `settle.hint` ("Installments that are not in a calculated
   payroll run are closed and are no longer deducted from salary"), also when "A part of it" is chosen. For a part payment the server
   (`settle_with_payment` → `spread`) closes only the last installments or lowers the remaining ones; the rest is still deducted from salary.
   Change: show `settle.hint` only for `part === 'all'`; for `part === 'part'` show a new key (ar + en) that says the payment closes the last
   installments or lowers the remaining ones, as chosen below, and what is left is still deducted from salary. Add a test that the "part"
   choice does not show the "no longer deducted" sentence.
2. **One payment can be recorded twice.** `openDialog('settle')` links the employee's APPROVED SETTLE request only when the change requests
   have loaded (`requests` is `[]` while loading or after a failed load). Recorded then, the payment carries no `change_request_id`, the request
   stays "Approved, awaiting the payment record" with its "Record payment" button, and a second press records a second payment for the
   same money (the server accepts it while free balance is left). Change: offer the header "Early settlement" only when
   `changes.state.status === 'ready'` (as `mayAsk` already does for the employee); add a test that it is not offered while the requests load
   or after their load failed.

## Checked and fine
- Double click / retry / lost answer: `FormDialog` disables both buttons while saving (state set before the first await). Server: disburse
  is once only (409 ALREADY_DISBURSED → "already recorded, nothing new was saved"); settle, postpone and reschedule send the
  `schedule_version` that was shown (retry → 409 STALE → "nothing was saved", the loan is read again). Cancel is idempotent by stage.
- Payment fields: date, method, reference, note go as typed (trimmed, empty → null; the server trims too); reference required for a bank
  transfer on both sides; BEFORE_APPROVAL / IN_THE_FUTURE land under the date. `payout.recordOnly` and `settle.outside` say no money moves.
- Early payment with a body in every case: the server records a payment for "all" (amount null = whole free balance) and for a part, and
  `change_request_id` marks the approved request applied. "Now always sends its payment record" matches what the server expects.
- Offers vs. server: disburse needs `loans.loan.disburse` + AWAITING_PAYOUT; cancel needs manage + AWAITING_PAYOUT; settle/postpone/
  reschedule need manage + REPAYING + a free installment; nothing on one's own loan (server OWN_LOAN agrees). Figures come from the loan,
  the server's reschedule preview (cleared when a value or the schedule version changes) and `EarlySettlement`.
- Employee requests: offered only on one's own REPAYING loan with `loans.loan.request` and no PENDING request; status and outcome from the
  server; HR on its own loan gets the "someone else must do it" note and no HR action.
- `FormDialog`: `dismissLabel` is optional, default unchanged → other dialogs unchanged. `ownScreen` / `resubmitFacts` loan_change texts are
  true now that the loan page sends the request.
- Card, notebook, daily report: no private content.

## Not blocking → T-0116 (q432-3..5)
- q432-3 HR actions shown on one's own loan when the "who am I" load fails (server refuses OWN_LOAN).
- q432-4 Length counted in UTF-16 units on the web, characters on the server.
- q432-5 Server-side guard for item 2 (require the approved SETTLE request's id while one is open).

## Not checked
- The screens in a browser, the mock handlers (`loansRules.ts`) against the server beyond the paths above, phone layout.

---

## Second look — head 7dbd6614 (delta 77bdaa71..HEAD) · **Verdict: APPROVE, merged**
- CI on 7dbd6614: ci-gate success (node, rust, contract, e2e, isolation, guards). Nothing run locally (low memory).
- The delta = merge of main (#430, already reviewed) + 7dbd6614 (the fix). Only the fix read.
1. **Fixed.** `description` is `settle.hint` for `all`, `settle.hintPart` for `part` (ar + en). Checked against `lifecycle.rs::spread`:
   FEWER_INSTALLMENTS settles the last ones or re-plans the rest; SMALLER_INSTALLMENTS keeps the count with lower amounts; what is left
   stays in the schedule → "goes down by the amount paid, fewer or lower, the rest is still deducted" is true. Test in both languages.
2. **Fixed.** Header "Early settlement" waits for `changes.state.status === 'ready'`; the failed list says why and has a retry; inside the
   dialog, a re-load (after a STALE refusal) disables submit while loading (`useApiLoad` sets `loading` on every reload), a failed re-load
   turns submit into "Read the requests again" and sends nothing, and `answers ?? approvedSettle` links a request approved meanwhile.
   Tests: held load, failed load + retry, request approved behind an open dialog + STALE + failed re-read.
- Server-side guard (G9 / q432-5) stays with T-0193 — not a blocker here.
- Non-blocking: q432-6..7 in T-0116.
