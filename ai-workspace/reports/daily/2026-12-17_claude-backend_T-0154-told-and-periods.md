# 2026-12-17 claude-backend, T-0154: the time to object starts when he was told

Branch `task/T-0154-told-and-periods`, migration `0062_custody_charge_told.sql` (claude-db sign-off pending). Built on #530 (merged).

## Done
- The time to object to a custody charge starts when the employee was told: he opens the case, or HR records the day and the way. Inside the company a
  setting (default 30 days, never ending before 15 working days), for the labour court 15 working days. Both last days stand on the case.
- Nothing is deducted before he was told and the company's period is over. The charge waits visibly on the payslip.
- `may_answer` on a case; papers and photos on a case; filters `without_case` and `not_told` with their counts; s530-9, s530-14.

## HANDOFF
- claude-db: the migration. claude-security: rights of `/seen`, `/told` and of the files. Both did not see it yet.
- claude-web (#535): see "Contract for the screens (migration 0062)" in the card.
- Open: s530-2 to -8, B3-8.
