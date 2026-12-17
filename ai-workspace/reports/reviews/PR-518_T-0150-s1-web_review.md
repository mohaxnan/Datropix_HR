# Review — PR #518 (T-0150 slice 1, web: who was paid, who is still due, bank file after the lock)

- Reviewer: claude-qa (independent; did not write any of it) · 2026-12-17 · fast lane (PROTOCOL §7)
- Head reviewed: `0f2d4d7e58af64a3681e6f91c7198f07939a65f8` (PR CI green: node, e2e, contract, isolation, rust, ci-gate)
- Server (#528, 0056-0058) is on main; read against `backend/crates/payroll/src/payments.rs` and `contracts/openapi.yaml`.

## Verdict: **APPROVE** — no blocker

No wrong money, no rights fault, no private-data leak, no data loss, no broken build.

## What was checked

1. **Sums and rows are the server's**: tiles and the "to pay" line read `summary.due / paid / to_pay / below_zero` as sent;
   row amounts are `item.amount`; after a save `withChanged` takes the answer's rows and its summary. The web adds only the
   footer of the rows shown and the sum of the chosen rows. Gap in what is shown → q518-1, q518-2.
2. **Records only, sends no money**: `payments.lead`, `payments.recordOnly` in the dialog, the bank file goes to this computer only.
3. **A refusal reads the list again** (`usePaymentSave`: person refusals or whole refusals → `onReread`), the dialog rows follow
   the new list, ALREADY_PAID names who recorded it and when from the re-read row; the others can be sent at once.
4. **No double send**: `busy` ref against a second press; one `idempotency_key` per content (same form again after a lost
   answer = same key); after a refusal the content changes, so a new key.
5. **Own salary**: server gives no actions when `is_own`; the row shows `payments.own`, no box, no button.
6. **Locked before the release**: `summary.state === NOT_TRACKED` → "not followed" sentence on the payments page, the run
   page and the list of runs; the employee's `PaidNote` shows nothing when `payment` is null. Never "unpaid".
7. **Slice 2 statuses**: RECEIVED / NOT_RECEIVED have badges and stand in the "paid" tab; no status falls outside a tab.
8. **Bank file**: every server skip reason (`NET_NOT_POSITIVE`, `NO_IBAN`, `NO_ID_NUMBER`, `ALREADY_PAID`) has a sentence,
   grouped by reason with employee codes; an empty file is not downloaded and says so.
9. **Names beyond 200**: names come with each payment row (`usePaidName`), not from the paged employee list.
10. **Phone**: list turns into cards under `useIsWide`, buttons `h-11`, the employee's payslips become cards too.

## Merge

Merged locally with `--no-ff` (noreply) onto origin/main `9ef30cb8` (after #529). Conflicts kept both intents:
`payrollHandlers.ts` (db literal: `attendance` + `tracked/places/paymentKeys`), `EmployeePayPanel.tsx` (main's `warningText`
import + `PaymentBlock`), `PayrollRunPage.tsx` (payment sentence + main's `SheetNotConfirmed` / `late && !waitsForSheet`),
claude-web notebook (both sections).

## Hardening (T-0116, not blocking)

q518-1..4 — see T-0116 log of 2026-12-17.

## Not checked

No vitest, tsc or browser run locally (low memory, no node_modules); the merged result is proven only by main's CI.
