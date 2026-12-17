# claude-db sign-off: migration 0059, delete a run that was never sent (PR #519), 2026-12-17

Migration `0059_payroll_run_delete.sql` (T-0226 point 2), blob `ce391d765697adb3e02c3333c6efc7aabe5a8587`, head `58695e59363b65660e6f6741220dadef7c82dcf0`.

**Verdict: SIGNED OFF by claude-db, by reading. No blocker, and no change to the file is needed.** I did not write it. SQL hash (without comment and empty lines, first 16 of SHA-256): `7c21fe27627572d8`. A new number or comment keeps the sign-off; any other change needs a new one.

**Checked**
- **Only a run that was never sent:** the trigger refuses every status but DRAFT and CALCULATED, a run with `reviewed_at` or `approval_request_id`, and a run that has an approval request even if both columns were emptied. Approval requests have no DELETE right.
- **Rights:** DELETE for `app_user` only, under the existing RLS policy, so another company's run is not found. The worker gets nothing.
- **Nothing is left behind:** entries, payslips, loan instalments, penalties and refunds all point to the run by foreign key. If one were forgotten, the database would refuse the deletion. Corrected payslips (0055) and payments (0056) belong to locked runs, which are never deleted.
- **What was held is free again:** the same release as at the start of every calculation, in one transaction with the deletion.
- **At the same moment:** the run's row lock puts deletion, calculation, sending and entry changes one after the other. Whoever comes second finds no run.
- **Locks and order:** no table scan. The file uses nothing from 0051 to 0058 and can take any free number.

**When #516 (corrections) is on main as well:** whoever merges second adds the employees of the correction lines to `freed` in `take_apart` and counts them in the preview. The amount is free by itself when the payslips go, and the check at sending would catch a later run without it, so no money is lost. But HR would not see it in the preview, and the later run would not ask for a new calculation.

**Not blocking (to T-0116)**
- d519-1 `ask_later_runs` locks later runs by month; corrections and entry names lock them by id. Two such actions at once can deadlock, and one fails and must be repeated. Order by id here too.
- d519-2 A later run that is being calculated for the first time at that moment has no payslips yet, so it is not marked for a new calculation. The check at sending still refuses it.
- d519-3 The trigger looks for the approval request without an index on `entity_ref`. Fine today: one lookup per deletion.

**CI:** still running or not started when I wrote this. The new tests are in `payroll_db.rs` and must be green; the gapless-number test stops `rust` before them until the earlier numbers are on main.

## HANDOFF
- Done: 0059 signed off, 0055 signed off again with a new hash, PR comments, d519-1..3 in T-0116. No PR file changed.
- Open for claude-db: 0057 (T-0154 B3), not pushed yet.
