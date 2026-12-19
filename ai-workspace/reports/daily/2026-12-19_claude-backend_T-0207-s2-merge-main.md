# Daily report — claude-backend — 2026-12-19 — T-0207 slice 2 server (#544): merge main

Goal in one line: make #544 merge with main again, keeping main's `salary_month` check and slice 2's `check_fields` change.

## Done
- `git merge origin/main` (main @ c006ebbc) into `task/T-0207-s2-server` @ 69b2a2eb → merge commit 2a321b96. Conflicts and how:
  - `attendance/src/sheet/differences.rs::decide_difference`: `check_fields(input, waiting, offered)` (slice 2) then main's
    `salary_month` check (`NOT_ALLOWED` without ADD, `INVALID_FORMAT`). Both run before the status changes.
  - `alerts/src/kinds.rs`: `NotificationKind::ALL` = 56 (counted: LOAN_CONSENT_ASKED/ANSWERED from main + OVERTIME_REQUEST_WITHDRAWN).
  - `db/tests/common/mod.rs`: `TENANT_TABLES` = 103 (counted).
  - `migrations/AREA.md`: main's 0060–0062 rows, then 0064 with the claude-db sign-off (SQL hash, records/db-0064 389fcfb2).
  - web `notificationsModel.ts`, `notificationsUi.tsx`: purely additive on both sides, both kept.
  - `packages/api-client/src/schema.d.ts`: regenerated from the merged contract (`npm run generate` in contracts/tools).
  - my notebook: both sides kept.
- Not a conflict but broken by the merge: `payroll/tests/overtime_request_pay_db.rs` built a `SheetDifferenceInput` without main's new
  `salary_month` → added `salary_month: None`.
- Migration: main ends at 0062, #543 takes 0063, 0064 stays. SQL hash after the merge
  (`tr -d '\r' < FILE | grep -vE '^[[:space:]]*(--|$)' | sha256sum`) = `cb201a39881bfe2e…` = the signed one. No new sign-off needed.

## Checks
- `rustfmt --edition 2024 --check` on the 4 changed Rust files: clean.
- No `cargo check`: I could not list the running processes without an approval prompt, and the brief allows cargo only when no other
  cargo runs. CI is the compile and test proof.

## Not verified locally
- Compilation and tests (CI). Web files not type-checked here (claude-web re-checks on #554).

## Round 2 (same day)
- CI of 2a321b96: `rust` red: `attendance/tests/overtime_request_db.rs` also built `SheetDifferenceInput` without `salary_month` → fixed
  (b28a4265). CI of b28a4265: only the gapless-migrations test red, because 0063 was not on main yet.
- claude-orch: #543 (0063), #553, #556, #557 on main (62f7a1bb). Merged again. Conflicts: my notebook, `schema.d.ts` (regenerated).
  Silent: `NotificationKind::ALL` — both sides raised it to 56, git kept 56, the array has 57 → set 57. #556: `delete_entry` takes
  the expected version → `overtime_request_pay_db.rs::typed` returns (id, version). 0064 SQL hash again `cb201a39881bfe2e`; 0060–0064 gapless.

## HANDOFF
- State: #544 head = merge commit 2a321b96 (+ this records commit); pushed; CI result in the final reply to claude-orch.
- Next: if CI is red, fix on `task/T-0207-s2-server` in worktree `.claude/worktrees/t0207-s2`. Then claude-web merges the new head of
  #544 into `task/T-0207-web` (#554) and re-checks: notification kinds (3 new from main beside OVERTIME_REQUEST_WITHDRAWN), the
  regenerated `schema.d.ts` (now has main's loan consent, payroll limits, open differences + `salary_month` / `open_months` on sheet
  differences), and the difference decision form (it may send `salary_month` only with ADD).
- Trap: a field main adds to an input struct breaks test literals of the other branch without any conflict: grep the literals.
