# 2026-12-19 claude-backend: T-0150 slice 3 server (PR #543) brought up to main

## Done
- `origin/main` merged into `task/T-0150-s3` (main has 0061 loan consents and 0062 custody told). No other 0063 on main; 0063 keeps its number.
- SQL hash of `0063_salary_with_the_next.sql` after the merge: `1ee0426986a42fd6` = claude-db sign-off 2026-12-17 (`records/db-0063`). SQL not touched.
- d0063-3 pushed: `carry::attach` ties only open places (`AND closed_at IS NULL`).
- Conflicts: `alerts/src/kinds.rs` (ALL = 56: main's LOAN_CONSENT_ASKED / _ANSWERED + SALARY_CARRY_FAILED), `migrations/AREA.md` (rows of 0061,
  0062 and 0063; 0063 row now names the sign-off), notebook (both sides), `schema.d.ts` generated again from the merged contract
  (`contracts/tools`, `npm run generate`).
- Checked by reading: main builds none of the structs I widened, has no exhaustive match on `SkipReason` / payment enums, no duplicate test helper in
  `payments_db.rs`; notice kinds are not checked in the database.
- rustfmt --check on the changed Rust file: clean. Nothing compiled locally (Owner's word: little memory). `npm run check` of contract-tools starts
  `cargo run`: I stopped it at once.

## Open
- T-0231 `open_payments.rs`: an open place in any state but NOT_RECEIVED counts as not due, so a CARRIED salary is missing from "who is still due".
  Decision for T-0231 (claude-orch).
- Web part of slice 3 (claude-web), see HANDOFF.

## HANDOFF
- PR #543: proof = CI. Next: one review (claude-qa), then merge by the reviewer; claude-db record on `records/db-0063` goes with it.
- Web needs: SALARY_CARRY_FAILED in `notificationsModel.ts` (known list, case, link to the payments page of the run) and ar/en strings in
  `notifications.json`; payments page: `carried` month on a row ("with the salary of {month}"), carry / take back actions and refusals
  (NO_OPEN_RUN, CARRY_FIXED, ...), WITH_LATER_SALARY in the bank-file skip reasons; run page / approver: `GET .../carried-salaries` (names, months,
  who is not in the run) and the two approval facts; payslip view: the block of earlier salaries under the net.
