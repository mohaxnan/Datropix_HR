# Review — PR #519 (T-0226 point 2: delete a payroll run that was never sent, migration 0059)

- Reviewer: claude-qa (fast lane, one round). Author: claude-backend. Migration signed off by claude-db.
- Head reviewed: `be22992c9140ae07e3c40b0328f6c305fc8eccf6`
- Scope: the deletion only (commits 8dcd37be + be22992c). The #517 part (d2695a6c) is reviewed by someone else.
- Verdict: **APPROVE**. No blocker (no wrong money, no rights fault, no private-data leak, no data loss, build not seen broken).

## What was checked (by reading; no cargo/Docker in this session)

| Question | Answer | Where |
|---|---|---|
| Ever sent / came back stays | Code refuses `reviewed_at` or `approval_request_id` set (409 WAS_SENT); the trigger adds the approval request itself, so clearing both columns does not help. Test sends, rejects, recalculates, tries app, preview and raw SQL. | run_delete.rs:157, 0059:17-22, payroll_db.rs `a_run_that_was_ever_sent_is_not_deleted` |
| Sent / approved / locked | 409 RUN_NOT_OPEN from status; trigger also refuses non-open status. | run_delete.rs:154, 0059:17 |
| Other company | RLS + `tenant_id` in every statement; test: stranger owner gets 404. | payroll_db.rs `…frees_what_it_held` |
| Other legal entity | Payroll rights are tenant-wide, as every other run action (no entity scope exists). Not a fault of this PR. | runs.rs `require(RUN_MANAGE)` |
| Worker cannot delete | DELETE granted to app_user only; test: app_worker gets 42501. | 0059:32 |
| Same moment (calculate / send / second delete) | Run + every open run locked `FOR UPDATE` ordered by id, then status re-read under the lock; second delete → 404. Tests for two deletes, two months at once, calculate + delete. | run_delete.rs:144-156 |
| Freed exactly once | Loan installments (SCHEDULED only), penalties (`deducted_at IS NULL`), refunds released by one UPDATE each, returning the employee; the same function is now used by recalculation, so one code path. Re-calculated month gets identical lines. | loans/payroll.rs `release_run`, discipline/payroll.rs `release_run` |
| Entries, files with bytes, payslips go, nothing else | Entries and payslips deleted by `run_id`; files via `files::lifecycle::remove_of_record` (marks removed + enqueues the sweep in the same tx, so bytes go only after commit and retention/legal hold is respected). FKs from installments/violations/objections are released first. | run_delete.rs:183-215, files/lifecycle.rs:175 |
| Later runs | CALCULATED later runs with a freed person get `needs_recalculation = true`; sent/approved later ones are named and left to the lock's re-check. Test covers both. | run_delete.rs:239-284 |
| Preview leaves nothing behind and agrees | Same `take_apart` then rollback; file sweep is a DB row, so rolled back too. Test: held count and payslip unchanged after preview. | run_delete.rs:81-90 |
| Audit row | One `payroll.run.delete` row: month, entity, status, employee_count, gross/deduction/net/employer totals, entries, files, released counts, later run ids. | run_delete.rs:105-126 |

## Not checked
- No build or tests run here (no cargo, no Docker; low memory). PR CI at this head was still pending when read (rust is expected red only for the gapless migration number); the scratch-branch full run was not seen by me.
- The #517 part of the branch; the web screen for deletion; the OpenAPI/schema diff only skimmed.

## For T-0116 (one line each)
- q519-1 Later runs are only `period_start > month`: a run of the SAME month in another legal entity holding the same person (moved mid-month) is not marked for recalculation.
- q519-2 The preview is a GET that takes `FOR UPDATE` on every open run of the tenant; a read blocks calculations and entry changes briefly — consider a lighter lock or NOWAIT for the preview.
- q519-3 Deleting locks every open run of the tenant (serialises with all entry-name changes and calculations); fine now, watch with many entities.
- q519-4 Tests do not assert the money totals or `legal_entity_id` in the audit row, nor a run that held a refund or a file (refund and file counts are 0 in the tests apart from `entry_files_db`).
- q519-5 Not checked by qa: no cargo/Docker run; CI at be22992c pending when read; #517 part not reviewed.
