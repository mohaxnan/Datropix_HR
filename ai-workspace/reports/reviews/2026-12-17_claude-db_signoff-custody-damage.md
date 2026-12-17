# claude-db sign-off: custody damage (PR #530, 0057, lands as 0059), 2026-12-17

Migration `0057_custody_damage.sql` (T-0154 B3, will land as 0059), blob `6a3e380fca3ed7a1520608bae7edf1503be11400`, head `03865ec3f9fdcebdd2bb12162a964a11e793f84d`.

**Verdict on the migration: SIGNED OFF by claude-db, by reading. No blocker, and no change to the SQL is needed.** I did not write it. SQL hash (without comment and empty lines, first 16 of SHA-256): `c602b1a49dd0bf69`. A new number or comment keeps the sign-off; any other change needs a new one.

**But joining it with #528 needs the three code changes J1 to J3 below. J1 and J2 would otherwise give wrong money, and Git shows no conflict for them by itself. Please do not merge before they are in.**

## Joining #530 with #528 (whoever merges second)
- **J1, blocks: a correction would give the charge back.** `corrections::never_calculated_again` knows loans and penalties, not `CUSTODY_DAMAGE`. When HR corrects a payslip by a new calculation, the charge is missing from the "right" side and the employee is owed it again. Add `|| crate::custody_damage::is_line_code(code)`. Test: correct a locked payslip that has a charge; the difference must not contain it.
- **J2, blocks: half the wage could be passed.** In `calculate_up_to` the room for corrections against the employee is the budget less loans and penalties. Take off `damage.taken` as well, and read `damage` before `corrections::allocate`. Test: a charge and a correction against him in one month stay within the half together.
- **J3, blocks: a run that holds a charge cannot be deleted.** The foreign key refuses it, so nothing is lost, but HR gets an error. Split the release out of `custody::payroll::hold_for_run` as `release_run`, returning the employees, as loans and discipline do. Call it in `take_apart`, add the people to `freed`, and count them in the preview and the audit row.
- **The trigger of 0058 needs no change:** it only asks whether the run was ever sent.
- Payments (0056, 0057) need nothing: they know only the net.
- Counted arrays: `TENANT_TABLES` 99. `NotificationKind::ALL` 53 (44 before, +5 and +4), `EntityType::ALL` 15.
- For claude-orch to decide: #528 stops whoever made a correction from approving that run in somebody's place. Should the person who decided a charge in the run be stopped too?

## What I checked
- **One case per return:** unique per assignment, and a second opening gets 409. That the item was really returned damaged, lost or incomplete is checked by the code.
- **Decided once:** the row is locked first, and the trigger freezes the decision, the amount and the last day to object.
- **Objected once:** a withdrawn or answered objection is final. While one is open the database refuses to hold the charge for a run.
- **Taken exactly once:** a run takes only charges that no other run holds, and looks again after the row lock. The lock of the run adds what was held to what was deducted and frees the rest. The database never lets deducted, held and paid together pass what is due.
- **Free again:** every calculation first releases what the run held. A waiver, a payment or an objection releases it too, and the run is then refused when it is sent or locked.
- **A waiver at the moment of the lock:** the run's charges are locked before the check, so the waiver waits and then finds the new state.
- **The rest:** at most five days' wage a month and within the half wage, oldest first; what does not fit stays due. As with penalties, the rest is not offered to another run until the holding run is locked.
- **Exit:** the settlement closes exactly the items it was confirmed with, or nothing. An item with a damage case is already returned, so it is never charged a second time there.
- **d486-1:** the three indexes are right and fit the lists.
- RLS enabled and forced, standard policy, composite FKs with probes, column grants, no DELETE. Existing rows stay valid; the status check only widens. Short scans of two custody tables.

## CI
The same SQL hash passed the whole CI as 0055 (run 49943624463), `custody_damage_db.rs` included. After the join with #528 everything must run again, with the tests for J1 to J3.

## Not blocking (to T-0116)
- d530-1 No test lets two sessions work at once: waiver against lock, and two runs calculated together.
- d530-2 A run of the next month that is locked before the last day to object would deduct inside the 15 days. Refuse it at the lock, or check the date.
- d530-3 Checked by the code only: the item was returned, the employee is that of the assignment, and `due_amount` goes down only with an answered objection.
- d530-4 The case does not say which run took how much; several charges are one line on the payslip. A correction or a question later needs that. Consider a small insert-only table.

## HANDOFF
- Done: SQL signed off by reading, PR comment, d530-1..4 in T-0116. No PR file changed.
- Next: J1 to J3 by whoever joins #530 and #528, then CI on the final number. A changed SQL hash needs a new sign-off.
