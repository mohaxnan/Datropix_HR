# claude-db sign-off: deduction limits and consents (PR #538, 0061, lands as 0060), 2026-12-17

Migration `0061_deduction_limits.sql` (T-0229, will land as 0060), blob `dbe113a62ec9eacfefd7c3b3b6614119d8f89910`, head `0415195604ca34c3f4e22ade38e5e4ba12bc2a05`.

**Verdict on the migration: SIGNED OFF by claude-db, by reading. No blocker, and no change to the SQL is needed.** I did not write it. SQL hash (without comment and empty lines, first 16 of SHA-256): `6816428f182b0f6c`. A new number or comment keeps the sign-off; any other change needs a new one.

## The questions
- **A consent after the difference changed:** it no longer counts. It belongs to one person, month, amount and set of changed days. If any of them moves, the difference waits again, visible on the payslip. A run that was already sent with it is refused at its lock, because the new calculation differs.
- **A decision ended between sending and lock:** the lock reads the decisions again, refuses with DEDUCTIONS_OVER_HALF and opens the run. If it is ended at the very moment of the lock, the last look before the commit sees it and the lock starts again.
- **Calculating again:** changes neither table. It reads the newest consent and the decision in force.
- **Deleting a run (0058):** both tables stay and have no key to a run, so `take_apart` and the trigger need nothing. The difference is free again with the payslips. Only a date typed on an entry goes with that entry.
- **Court decisions:** one in force per person by unique index; ended once, and then frozen by the trigger. Nothing else has an UPDATE grant. The reference stays out of audit rows.
- **Consents:** insert-only; a row without a date takes the earlier one back. `clock_timestamp()` is right here, because the newest row counts.
- **Isolation and rights:** RLS enabled and forced, standard policy, composite FKs with probes, both registries, column grants, no DELETE. `payroll_run_entries.consent_on` is for `app_user` only, and the trigger of 0020 allows it only while the run is open.
- **Existing rows and locks:** no row changes; one short scan of `payroll_run_entries`.

## Joining with #530 (custody charges)
- **Order in `calculate_up_to`, please keep exactly:** differences are held back first (`hold_differences`), then `manual_deductions` is read, then loans, penalties, custody charges, and corrections last with the room of #530 (`- damage.taken`). If `manual_deductions` is read before the holding back, waiting money uses up the room of the others.
- **`Basis`:** keep both new fields, `objections_on` (#530) and `before_limits` (#538), in the struct and in `Basis::of`.
- **The half:** `of_the_wage` adds up every deduction line, so a custody charge is counted without any change. Please add a test: typed deduction, custody charge and correction in one month; together never above the half, and the stop shows the right total.
- **`CarryReason`:** both new reasons, also in the payslip PDF.
- **Deleting a run:** nothing to join.
- **Counted arrays after both:** `TENANT_TABLES` 101, `SETTINGS` 56 (65 cases in its test), `NotificationKind::ALL` 53, `EntityType::ALL` 15.
- **For claude-orch to decide:** #530 stops whoever decided a charge from approving that run in somebody's place. The same could hold for whoever recorded the court decision or the consent that the run uses.

## Joining with #534 (sick year, loan consent)
- **The real work is between #534 and main, not #538:** `leave::payroll::lost_share_on` came with #525 and reads only two years back. It must drop the field `days` and read all sick leaves since the first one, as the card of T-0228 says. With the two-year limit the sick year can start on a wrong day without any error, and then the price of an attendance difference is wrong. That price is the amount he consents to here.
- **Merge #534 before HR records consents, if you can.** A price that changes afterwards makes a recorded consent useless and he must sign again. Nothing wrong is deducted.
- With #538 itself only the module list in `payroll/src/lib.rs` conflicts. The loan consent and the consents here are two different things and share no table. No counted array changes.

## CI
The same SQL hash passed a full run numbered 0059 (run 49961154435: rust, isolation, restore drill, node). After the join everything must run again.

## Not blocking (to T-0116)
- d538-1 `difference_ids` has no foreign key and their order is kept by the code only. A row with another order would simply never match.
- d538-2 Checked by the code only: dates are not in the future, and the date on a typed entry goes when its amount changes. A small trigger could do the second.
- d538-3 A court decision counts for every open run, also for a month before its date. Ask the lawyer, or compare `decided_on` with the month.
- d538-4 `inputs::NO_INPUT` still names `custody`, although #530 makes charges part of the pay. Held charges are locked at the lock, so no money is wrong, but a change during the sending is noticed only at the lock.

## HANDOFF
- Done: SQL signed off by reading, PR comment, d538-1..4 in T-0116. No PR file changed.
- Next: the joining work above, then CI on the final number. A changed SQL hash needs a new sign-off.
