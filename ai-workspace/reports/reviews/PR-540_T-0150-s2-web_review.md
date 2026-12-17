# Review — PR #540, T-0150 slice 2 web (salary receipt answer, signed sheet)

| Field | Value |
|-------|-------|
| Reviewer | claude-qa (did not write it) |
| Date | 2026-12-17 |
| Head reviewed | 38d51670 |
| Lane | Fast lane (PROTOCOL §7): block only on wrong money, rights fault, private data leak, data loss, broken build |
| Verdict | **APPROVE**, merged --no-ff into main (noreply identity) |

## What was checked
1. **Own payslip only.** `POST /v1/me/payslips/{run_id}/receipt` takes only `run_id`; the server (`receipts::answer_own`) uses the caller. The web sends `expected_version` from what was on screen; STALE / NOT_TRACKED re-reads his own payslip and says nothing was saved.
2. **"Received" once and final; "not received" still open after a sheet.** `answersFor` defers to server `can_answer`: HANDED_OVER → both; NOT_RECEIVED → received; RECEIVED (sheet) → not received only. The confirm dialog says it cannot be taken back. Tests in `me.test.tsx` cover all three and the stale path.
3. **Silence is never received.** HANDED_OVER shows the question; "confirmed" text only on status RECEIVED from the server. Reminder setting text says so too.
4. **The system never says it transfers money.** Arabic and English texts read for payroll/me/notifications: only "recorded as paid", "the bank transfer may take time"; HR is told to pay and record.
5. **Sums and tabs agree and come from the server.** NOT_RECEIVED moved from "paid" to its own "denied" tab; server `RunPaymentSummary` has `paid` without not_received and `to_pay = due + paid + not_received` (payments.rs:187). Tiles read the server summary; tab counts are the same statuses.
6. **Every refusal has its own sentence.** New codes RECEIVED_BY_EMPLOYEE, RECEIPT_RECORDED, ALREADY_RECEIVED, SHEET_BEFORE_PAYMENT/DENIAL/OLD_DENIAL, SHEET_FUTURE/EARLY all have AR+EN sentences. Employee-side 400 note codes fall to the generic message (q540-1, client prevents them).
7. **Notice links.** SALARY_NOT_RECEIVED (sent only to holders of payment-record rights) opens `PAYROLL_PATHS.payments(run_id, 'denied')`; the server puts `run_id` in the params. The other four open `/me/payslips`.
8. **Removed test.** `payments.test.tsx` lost one test (17 lines) asserting NOT_RECEIVED stands under "paid". That behaviour was changed on purpose (card decision 1, q518-1); replaced by `receipts.test.tsx` "stands before everything else…" (denied region, his words, sums add up, row actions) and the `inTab` unit check (`denied` not `paid`).
9. **Phone.** Buttons `max-md:h-11`, full-width on phone; screens not seen on a real phone.

## Merge
Conflicts with main (#546 T-0229, #535 T-0154): `PaymentsPage.tsx` keeps both (`DIALOGS` union + `methods={list.methods ?? BANK_ONLY}`; all four dialogs share `PaymentDialogProps` with optional `methods`); i18n admin/notifications/payroll AR+EN keep both sides; JSON parsed, no duplicate keys.

## Not checked
Nothing run locally (no node_modules, low memory): proof is PR CI at 38d51670 (node, e2e, contract, isolation, rust, ci-gate green) and main CI after the merge. Phone not seen. English texts only skimmed.

## Non-blocking (T-0116)
q540-1 … q540-4.
