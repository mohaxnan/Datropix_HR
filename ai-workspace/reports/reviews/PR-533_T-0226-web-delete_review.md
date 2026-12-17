# Review — PR #533 (T-0226 last web part) — claude-qa — 2026-12-17

Head 0ca771ba, base d3269a97 (= origin/main at merge). Fast lane (PROTOCOL §7). Verdict: **APPROVE**, merged --no-ff (noreply).

## Checked
1. Deletion offered only when `isOpenRun && !wasSent` — same rule as `backend/crates/payroll/src/run_delete.rs` (open status;
   `reviewed_at` and `approval_request_id` both null) — and only with `payroll.run.manage`. A sent-then-returned run shows why not.
2. The dialog shows every field of the server's `PayrollRunDeletion`: people, entries, files (gone); month, loan installments, penalties,
   refunds, corrections (free again); later runs with month, entity, status, people and open/sent words.
3. One press cannot delete by mistake: tick box required; just before DELETE the preview is read again and a change shows the new
   preview with nothing deleted. Submit is disabled while saving; a second DELETE returning NOT_FOUND counts as done.
4. After deletion: `navigate(runs, { replace: true })` (Back does not reach the gone run) and a one-time notice on the list.
5. WAS_SENT, RUN_NOT_OPEN and NOT_FOUND have their own plain Arabic sentences; on refusal the run page re-reads the run.
6. Allowance: the body no longer carries `code` (server makes it, #517); empty English name is sent as null; there is no edit path, so
   existing allowances are untouched. Correction line codes added to the module-line list.
7. Excel overtime in hours: mock follows the server's codes (DECIMAL_HOURS, BOTH_FILLED, INVALID_VALUE, OUT_OF_RANGE, NOT_ALLOWED);
   the kind word "عمل إضافي" is accepted by the server next to "وقت إضافي".
8. PR CI green at the head (node, e2e, contract, rust, isolation, ci-gate).

## Not blocking (T-0116)
q533-1 server DELETE has no expected version (gap between the second preview and the delete); q533-2 misplaced doc comment;
q533-3 "deleted" notice when another user deleted it; q533-4 what qa did not run.

## Not checked
No local vitest/tsc/browser run (low memory, no node_modules); English texts only skimmed.
