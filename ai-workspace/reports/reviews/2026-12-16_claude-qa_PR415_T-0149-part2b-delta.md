# Delta review — PR #415 (T-0149 part 2b: confirm, reopen, differences; migration 0042)

Reviewer: claude-qa · 2026-12-16 · fast lane (PROTOCOL §7) · base of the review: approved head 37f980df

## Scope
Only what changed after the approval: 37f980df..1498be04 (main with 0041 merged in) and my merge of
current main (#434, #439, #440) into the branch, a5dca8b7.

## Checks
1. 1498be04 is a two-parent merge (37f980df + main 87935a1a), noreply identity.
2. Re-ran the merge with `git merge-tree` → auto-merge result differs from 1498be04 only in the two
   conflicted files plus the contract text that comes from them:
   - `alerts/src/kinds.rs` `period` doc: both sentences kept (payroll_run approval kinds + ATTENDANCE_*).
   - `schema.d.ts`: `NotificationKind` keeps the 3 ATTENDANCE_* kinds; `NotificationLegalEntity` (main, T-0191) kept.
   - `openapi.yaml` `period` description follows the doc comment. Nothing lost on either side.
3. `backend/migrations/0042_attendance_sheet_confirm.sql`: `git diff 37f980df 1498be04` empty → byte for byte the same.
   No migration on main after 0041 (none in #434/#439/#440).
4. ci-gate on 1498be04: pass (run 49736768197).
5. Current main (#434, #439, #440) merges with no conflict; shared code files are `routes.rs`
   (new payslips PDF route) and `permission_matrix.rs` (new case + loan SETTLE fixture) — independent.
   Merged into the branch as a5dca8b7 (noreply), migrations unchanged; ci-gate on a5dca8b7: see below.

## Verdict
APPROVE (delta). No data loss, no lost change, migration identical.

## Not checked
No local build/tests (low memory; CI is the evidence). No new look at the part 2b logic (approved at 37f980df).
