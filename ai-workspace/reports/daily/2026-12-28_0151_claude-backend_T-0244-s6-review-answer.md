# Daily report — claude-backend — 2026-12-28 — T-0244 S6 (answer to the review of PR #879)

Goal in one line: close the blocker of the review (a sheet that was not approved could read as confirmed for pay) and
apply decision s879-1 (a person approves the sheet review), tests first, without changing the signed SQL of 0116.

## Done (written only: no cargo command was allowed in this round)
- Blocker: settling or moving a difference of a sheet in review answers 409 IN_REVIEW; the pay reader of added
  differences leaves such a difference out; only an approval confirms a sheet (`ReviewApplied::Held` replaces `Kept`).
- q879-1 done without SQL: the mark is `review_pending` itself; `reopen` lets a sheet go whose request is decided.
- s879-1: `needs_person` on the kind descriptor, used by every place that applied the money rule to steps and timeouts.
- Tests: attendance (+3, 1 rewritten), payroll (+1), approvals (+1 DB, +1 unit). Contract text + client regenerated.
- PR #879 title and text updated (no WIP, new hash, state of the review answer).
- rustfmt run on every changed Rust file (syntax and format only).

## Not verified
- Nothing of this round was compiled or run. Risks I expect at the first build: (1) the hand-written UPDATE of a
  difference in `a_settled_difference_never_confirms_a_sheet_that_was_not_approved` may meet a CHECK or trigger of
  0042 / 0065; (2) `request_type_of(Some("time"), "attendance_review", ...)` in `approvals_db.rs` follows the pattern
  used for `loan`, not tried; (3) clippy on the new tests.
- The new descriptor field has no default: any other literal of `RequestKindDescriptor` outside `kinds.rs` would not
  compile (none found by grep).

## Later the same day: compiled and tested (build slot given)
- Proof before the fix (three source files reverse-applied): `sheet_review_db` 3 passed, 4 failed; settling succeeded
  during the review. After: 7 of 7.
- Nothing had to be fixed after the first compile. Green: fmt, workspace clippy, approvals 81, attendance 266,
  payroll `sheet_pay_db` 26, api `permission_matrix` + `money_types` 10, worker 7, reports 72, isolation 38 (+ fmt,
  clippy), contract ci. db 108 of 110: the two expected gapless reds. Full workspace suite and `bootstrap_master`: not run.
- The three "Not verified" risks above did not happen.
- New T-0116 row q879-3 (held sheet whose run is locked): text and steps are in the card; add it at the merge of main.

## HANDOFF
- Branch `task/T-0244-s6-attendance`, PR #879, local commit on top of pushed `0d8c0b752`: NOT pushed.
- (Done, see above.) First build, one cargo command at a time: fmt; workspace clippy; `-p approvals`; `-p attendance`;
  `-p payroll --test sheet_pay_db`; `-p api --test permission_matrix --test money_types`; `-p worker`; `-p reports`;
  `-p db` without `bootstrap_master` (two gapless reds expected); isolation suite with its fmt and clippy;
  `npm --prefix contracts/tools run ci`.
- Then, once #881 and #876 are on main: merge main, add the `BUILTIN_FACTS` row for `attendance_review` in
  `approvals/src/fact_catalog.rs` (must equal `kind.condition_facts`), add `needs_person` to any new kind literal,
  count `SETTINGS` and `TENANT_TABLES` again, regenerate the client, run the same list, push once.
- Open: the dead end of a held sheet whose run was sent and locked (card, "Open point for q879-1"); d879-1; q879-2 (web).
