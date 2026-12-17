# claude-db sign-off: an unpaid salary goes with the next one (T-0150 slice 3, migration 0063), 2026-12-17

Migration `0063_salary_with_the_next.sql` (T-0150, PR #543, branch `task/T-0150-s3`), blob `7e3cfbd0070a834b8af44888c9b0d26c87c12753`,
read at `91e3bebe`.

**Verdict: SIGNED OFF by claude-db, by reading. No blocker, and no change is asked for.** I did not write it. SQL hash (without comment
and empty lines, first 16 of SHA-256): `1ee0426986a42fd6`, the same as the author's. A new number or comment keeps the sign-off; any
other change needs a new one.

## What slice 3 had to do (my line of 0056 in the T-0150 card)
- **`by_membership_id` may be null:** yes, and only for NOT_IN_RUN, the one step of the system (`payroll_payment_events_by`). Every other
  event still names a person; the composite key to `user_memberships` stays.
- **`home_run_id` with index:** composite key `(tenant_id, home_run_id)` to `payroll_runs`, partial index on the same columns (also for the
  key when a draft run is deleted), never the own run, and the trigger asks for a later run of the same legal entity.
- **The home run is locked before it is paid:** the trigger refuses a payment (an insert with a home) and the closings PAID and MOVED unless
  the home run is LOCKED. LOCKED is final, so reading it without a row lock is safe; the code also locks the runs in month order first.

## One payslip is never paid in two places
- The one rule stays the open index of 0056: one open place per payslip `(tenant_id, run_id, employee_id) WHERE closed_at IS NULL`, and
  `run_id` is always the payslip's own run, also for a carried amount and for its payment with the later run. Carried, paid in its own month,
  or paid with the later run are all such open rows, so at most one of them exists.
- **Concurrency:** two payments of one carried amount both close the same CARRIED row (the second waits, then the trigger refuses a closed
  row) and both insert an open row (the unique index refuses the second). Paying in the own month while it is carried is refused by the same
  index. Sending the later run and undoing the carry meet on the same row; the trigger reads the run status after the wait, so an undo after
  the sending is refused.
- **Deletion of the later run:** nothing points at a run that was never sent (`home_run_id` is written at the sending); a run that was ever
  sent is never deleted (0058), and the key would refuse it anyway.
- **Recalculation of the later run:** nothing is calculated on a carried amount and no payslip of the later run holds it. If the employee
  falls out of a run that comes back after the sending, the next sending sends his amount back (NOT_IN_RUN, allowed only while the run is
  DRAFT or CALCULATED). After the lock nothing changes.
- **Bank file:** a carried person stays out of the own month's file until the later run is locked, and out of it again once paid.

## Rows that already exist
- **No row is written.** The new column is empty; the widened CHECKs (`_state`, `_closed_as`, `_kind`, `_reason`) let every existing row
  pass: no state CARRIED, closings only UNDONE, old event kinds with a person. `_carried` and `_home` pass on every old row.
- The trigger body of 0057 is kept line by line for HANDED_OVER, RECEIVED and NOT_RECEIVED (compared by hand); new is the home check, the
  start in CARRIED, and the CARRIED branch.

## Checked
- **RLS and keys:** no new table; both tables stay enabled and forced. The new key is composite with `tenant_id`, and the isolation registry
  has a probe for it.
- **Rights:** INSERT and UPDATE of `home_run_id` for both runtime roles, as the other columns of these tables; nothing else, no DELETE.
- **Restore drill:** no new table; old seed rows meet the new CHECKs.
- **Locks while migrating:** `payroll_salary_places` (new in 0056, small) gets an exclusive lock with one scan for the CHECKs and the key;
  `payroll_runs` a short lock for the new key; `payroll_payment_events` one scan.
- **The release before:** it counts every open place as paid, so its bank file leaves a carried person out, and its payment and undo on a
  carried row are refused (open index; `_closed_as` refuses UNDONE on CARRIED). It cannot read the payments of a run that has a carried
  amount or a NOT_IN_RUN event, as the header says. Say so in the release note.

## CI
Scratch run 49979173161: all green except the two gapless (numbering) tests, as 0060 to 0062 are not on main yet. The final number must be green.

## Not blocking (to T-0116)
- d0063-1 "Once with a run, never back to its own month" (decision 2) is code only: a MOVED amount opens a CARRIED row without a home, and
  that one may be closed CARRY_UNDONE. Not a second payment, only the wrong month. A flag on the place, or a CHECK on the event history, could hold it.
- d0063-2 NOT_IN_RUN, PAID and MOVED need a home in the code but not in the CHECK; add `closed_as NOT IN ('NOT_IN_RUN', 'PAID', 'MOVED') OR
  home_run_id IS NOT NULL` if the SQL changes anyway (PAID and MOVED are already refused by the trigger without a LOCKED home).
- d0063-3 `carry::attach` updates by `home_run_id IS NULL` only; a carry undone at the same moment makes the sending fail (23514) instead of
  leaving that one out. Add `AND closed_at IS NULL`.
- d0063-4 The own month's bank file holds a carried person from the lock of the later run until his payment is recorded: the gap d509-3 (a file
  made, then a payment recorded) now covers carried amounts too; slice 4 closes it.
- d0063-5 Release note: the release before cannot read the payments of a run that has a carried amount.

## Not checked
- Nothing compiled, run or migrated here (reading only). `payments.rs` and `carry.rs` were read only where they touch these rows (lock order,
  attach, close, reopen, bank file).
- The API rights and the words for the employee are for claude-security / claude-qa.

## HANDOFF
- Done: SQL signed off by reading, d0063-1..5 in T-0116. No file of the author changed; AREA.md of the PR still says "pending" (author's file).
- Next: CI green on the final number. A changed SQL hash needs a new sign-off.
