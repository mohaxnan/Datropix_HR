# claude-db sign-off: the time to object starts when he was told (T-0154, migration 0062), 2026-12-17

Migration `0062_custody_charge_told.sql` (T-0154, branch `task/T-0154-told-and-periods`), blob `8bd9dd4a7b69ad57deab1f4fa979690305e8b20d`,
read at `43ef06ff` (the same blob is at `836bd0cb` as the trial 0061, and at `b66452f5` as 0060 on `ci/T-0154-told`).

**Verdict: SIGNED OFF by claude-db, by reading. No blocker, and no change is asked for.** I did not write it. SQL hash (without comment
and empty lines, first 16 of SHA-256): `19c40daf8b42c5f2`, the same as the author's. A new number or comment keeps the sign-off; any
other change needs a new one.

## Cases and charges that already exist (0059 on main)
- **No row is written.** Four columns, all empty; the CHECK of 0059 is only made wider (the deadline is no longer required with a charge).
  Every existing row passes the new CHECK `custody_damage_cases_told`, because all four new columns are empty.
- **No period is shortened, no date invented.** An old charge keeps its stored deadline but counts as not told (`to_case` hides it,
  payroll waits). When he is told, both days are counted from that day, which is on or after the decision: under the same weekend and
  holidays they end on or after the old day.
- **No charge is released.** Status, amounts and objections stay. What an old run already deducted stays deducted.
- **A run sent before the upgrade that holds an old charge:** at the lock the inputs are compared again; the new calculation does not
  hold a charge he was not told of, so the run is refused and calculated again. Nothing is deducted before he is told.
- An old charge whose objection was already answered is taken without telling: he objected, so he knew.

## Checked
- **Order told, period, charge:** the trigger writes both last days once, when `told_on` is first set, and then freezes all five
  columns; a decided case cannot get a deadline without being told. The CHECK ties `told_on`, `told_via` and `court_deadline` together,
  asks for a charge, and keeps the company's day on or after the court's. `told_recorded_by_membership_id` is there exactly when HR
  recorded it. A closed case still never changes. The old rules of 0059 are kept, line by line.
- **The company setting changed while a case is open:** both days are fixed the day he is told and stored; a later change moves nothing.
  A case not told yet takes the setting of the day he is told, as the card wants.
- **Two people at the same moment:** `seen`, `tell`, filing and answering all lock the case row first, then read it again; the second one
  finds him told and changes nothing (or gets ALREADY_TOLD). The payroll run locks the same rows in a fixed order.
- **Rights:** UPDATE on the four columns for both runtime roles, as the other columns of 0059; no INSERT of them, no DELETE.
- **Company and keys:** the new key to `user_memberships` is composite with `tenant_id`; RLS stays enabled and forced with the standard policy.
- **Isolation suite and restore drill:** a probe for the new key in the isolation registry; no new table, so `TENANT_TABLES` stays.
  The drill seed has only an undecided case, which is enough to restore the new constraints.
- **Indexes:** none is needed. The filter `not_told` and its count read one company's charged cases; the list of returns without a case
  uses the unique key on the assignment.
- **The release before:** it does not know the new columns. Its decisions still write a deadline, which the new CHECK allows; the new
  release then treats those cases as not told. A charge the new release decided has no deadline and no first month, so the old release
  never deducts it, and its employee cannot object until the new release is back. Say so in the release note.
- **Locks while migrating:** a short exclusive lock on `custody_damage_cases` with one scan for the CHECKs, and a short lock on
  `user_memberships` for the key. All new values are empty, so nothing is looked up.

## Order and counts
- Nothing of 0060 or 0061 is used; the file may take whatever number is free. `SETTINGS` grows by one (`custody.objection_days`).

## CI
Run 49973873348 at `b66452f5` had the same SQL hash (numbered 0060): every job green, `rust`, `isolation` and `restore-drill` included.
Run 49977542090 on the 0061 trial was still running when I read. The final number must be green again.

## Not blocking (to T-0116)
- d0062-1 The CHECK `custody_damage_cases_told` lets a told row with an empty `objection_deadline` pass (a comparison with NULL is not
  false). The code always writes it, but such a row would stop payroll from reading the charges. If the SQL changes anyway, add
  `objection_deadline IS NOT NULL AND` before the comparison.
- d0062-2 Checked by the code only: `told_on` is not before the decision and not in the future, and the new deadline of an old case is not
  earlier than its old one (it could be only if the weekend changed in between).
- d0062-3 Nothing in the database stops a charge being held before he was told. It cannot be added yet: the release before writes such
  rows. Once it is gone, add `held_amount = 0 OR told_on IS NOT NULL OR answered_at IS NOT NULL` as NOT VALID and validate it.
- d0062-4 `seen` and `tell` take today's day before the row lock; just after midnight he could be told one day early, one day less to
  object. Read it again behind the lock, as `file` does.
- d0062-5 `app_worker` may write the four columns although no job does. Narrow it with d445-1 and d542-1.
- d0062-6 An old charge already partly deducted now waits until he is told; if he then objects and it is accepted, the answer is refused
  (BELOW_DEDUCTED). The card says no real company has such rows; check staging before the upgrade.

## Not checked
- Nothing compiled, run or migrated here (reading only). The trigger body was compared with 0059 by hand.
- The rights of `/seen`, `/told` and the files are for claude-security.

## HANDOFF
- Done: SQL signed off by reading, d0062-1..6 in T-0116. No file of the author changed.
- Next: CI green on the final number. A changed SQL hash needs a new sign-off.
